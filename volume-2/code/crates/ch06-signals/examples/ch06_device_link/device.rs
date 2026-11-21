//! The simulated device: the oven's temperature controller, reachable over
//! TCP on localhost. It runs on a thread of its own, with its own tokio
//! runtime and its own clock (milliseconds since it started), as separate
//! from the application as a real device.
//!
//! The protocol is JSON lines. Every 100 ms the device sends the oven's
//! temperature (input register 1, in tenths of a degree) and the state of
//! the heater's contactor (coil 0), stamped with its uptime. It accepts
//! writes to coil 0, answering each with an acknowledgment, and heartbeats.
//! It keeps itself safe: when no heartbeat arrives for 500 ms, it switches
//! the heater off, and it starts every boot with the heater off. After
//! 1.5 s it loses power for 0.8 s, and comes back with its clock at zero.

use std::net::SocketAddr;
use std::thread::JoinHandle;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};
use tokio::time::Instant;

const PERIOD: Duration = Duration::from_millis(100);
const UP_BEFORE_CUT: Duration = Duration::from_millis(1500);
const OUTAGE: Duration = Duration::from_millis(800);
const HEARTBEAT_TIMEOUT: Duration = Duration::from_millis(500);

// ANCHOR: wire
/// A raw value on the wire: a bit or a register.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Raw {
    Bit(bool),
    Register(f64),
}

/// What the device sends, one JSON object per line.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum FromDevice {
    Value {
        address: String,
        raw: Raw,
        uptime_ms: u64,
    },
    Ack {
        seq: u64,
        ok: bool,
    },
}

/// What the application sends.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ToDevice {
    Write { seq: u64, address: String, raw: Raw },
    Heartbeat { seq: u64 },
}
// ANCHOR_END: wire

/// The oven: first order toward 250 degrees with the heater on, 20 off.
struct Oven {
    temp_c: f64,
    heater: bool,
}

impl Oven {
    fn step(&mut self) {
        const TIME_CONSTANT_S: f64 = 2.0;
        let settle = if self.heater { 250.0 } else { 20.0 };
        self.temp_c += (settle - self.temp_c) * PERIOD.as_secs_f64() / TIME_CONSTANT_S;
    }
}

pub struct Device {
    pub addr: SocketAddr,
    thread: JoinHandle<u32>,
}

impl Device {
    /// Waits until the device has seen the application disconnect, and
    /// returns how many boots it went through.
    pub fn join(self) -> u32 {
        self.thread.join().expect("device thread panicked")
    }
}

/// Binds to a free port on localhost and starts the device thread.
pub fn start() -> Device {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
    let addr = listener.local_addr().expect("local address");
    listener.set_nonblocking(true).expect("non-blocking");
    let thread = std::thread::spawn(move || {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("device runtime");
        runtime.block_on(run(listener, addr))
    });
    println!("device: listening on 127.0.0.1 (OS-assigned port)");
    Device { addr, thread }
}

async fn run(listener: std::net::TcpListener, addr: SocketAddr) -> u32 {
    let mut listener = TcpListener::from_std(listener).expect("tokio listener");
    let mut oven = Oven {
        temp_c: 20.0,
        heater: false,
    };
    for boot in 1..=2 {
        // Every boot starts in the defined state: heater off.
        oven.heater = false;
        let booted = Instant::now();
        let deadline = (boot == 1).then(|| booted + UP_BEFORE_CUT);
        loop {
            let (stream, _) = listener.accept().await.expect("accept");
            match serve(stream, &mut oven, booted, deadline).await {
                Served::PowerCut => break,
                Served::ClientGone if deadline.is_none() => return boot,
                Served::ClientGone => {}
            }
        }
        drop(listener);
        println!("device: power cut");
        tokio::time::sleep(OUTAGE).await;
        listener = TcpListener::bind(addr).await.expect("rebind");
        println!("device: power back, boot {}, heater off", boot + 1);
    }
    unreachable!("the second boot ends when the application disconnects")
}

enum Served {
    PowerCut,
    ClientGone,
}

async fn serve(
    stream: TcpStream,
    oven: &mut Oven,
    booted: Instant,
    power_cut: Option<Instant>,
) -> Served {
    let (reader, mut writer) = stream.into_split();
    let mut lines = BufReader::new(reader).lines();
    let mut ticker = tokio::time::interval_at(Instant::now() + PERIOD, PERIOD);
    let mut last_heartbeat: Option<Instant> = None;
    loop {
        tokio::select! {
            _ = ticker.tick() => {
                if power_cut.is_some_and(|cut| Instant::now() >= cut) {
                    return Served::PowerCut;
                }
                // The watchdog: no heartbeat, no heater.
                let silent = last_heartbeat.is_some_and(|t| t.elapsed() > HEARTBEAT_TIMEOUT);
                if silent && oven.heater {
                    oven.heater = false;
                    println!("device: no heartbeat for 500 ms, heater off");
                }
                oven.step();
                let uptime_ms = booted.elapsed().as_millis() as u64;
                let values = [
                    ("ir:1", Raw::Register((oven.temp_c * 10.0).round())),
                    ("coil:0", Raw::Bit(oven.heater)),
                ];
                for (address, raw) in values {
                    let address = address.to_string();
                    let value = FromDevice::Value { address, raw, uptime_ms };
                    if send(&mut writer, &value).await.is_err() {
                        return Served::ClientGone;
                    }
                }
            }
            line = lines.next_line() => {
                let Ok(Some(line)) = line else {
                    return Served::ClientGone;
                };
                match serde_json::from_str::<ToDevice>(&line) {
                    Ok(ToDevice::Heartbeat { .. }) => last_heartbeat = Some(Instant::now()),
                    Ok(ToDevice::Write { seq, address, raw }) => {
                        let ok = address == "coil:0" && matches!(raw, Raw::Bit(_));
                        if let (true, Raw::Bit(on)) = (ok, raw) {
                            oven.heater = on;
                        }
                        if send(&mut writer, &FromDevice::Ack { seq, ok }).await.is_err() {
                            return Served::ClientGone;
                        }
                    }
                    Err(_) => {}
                }
            }
        }
    }
}

async fn send(
    writer: &mut tokio::net::tcp::OwnedWriteHalf,
    message: &FromDevice,
) -> std::io::Result<()> {
    let mut text = serde_json::to_string(message).expect("serialize");
    text.push('\n');
    writer.write_all(text.as_bytes()).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn raw_values_are_untagged() {
        // A bit is a JSON bool, a register a JSON number, with or without
        // a fraction.
        let write: ToDevice = serde_json::from_str(
            r#"{"type":"write","seq":3,"address":"coil:0","raw":true}"#,
        )
        .unwrap();
        let ToDevice::Write { seq, raw, .. } = write else {
            panic!("a write: {write:?}");
        };
        assert_eq!((seq, raw), (3, Raw::Bit(true)));
        let value: FromDevice = serde_json::from_str(
            r#"{"type":"value","address":"ir:1","raw":1823,"uptime_ms":100}"#,
        )
        .unwrap();
        let FromDevice::Value { raw, .. } = value else {
            panic!("a value: {value:?}");
        };
        assert_eq!(raw, Raw::Register(1823.0));
        let ack = serde_json::to_string(&FromDevice::Ack { seq: 3, ok: true }).unwrap();
        assert_eq!(ack, r#"{"type":"ack","seq":3,"ok":true}"#);
    }

    #[test]
    fn the_oven_settles_toward_the_heater_state() {
        let mut oven = Oven {
            temp_c: 20.0,
            heater: true,
        };
        (0..200).for_each(|_| oven.step());
        assert!((oven.temp_c - 250.0).abs() < 0.1, "{}", oven.temp_c);
        oven.heater = false;
        (0..200).for_each(|_| oven.step());
        assert!((oven.temp_c - 20.0).abs() < 0.1, "{}", oven.temp_c);
    }
}
