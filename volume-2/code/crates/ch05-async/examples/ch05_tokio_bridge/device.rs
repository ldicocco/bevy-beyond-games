//! The simulated device: a temperature probe on a small test oven, reachable
//! over TCP on localhost. It runs on a thread of its own, with its own tokio
//! runtime, so that it is as separate from the application as a real device.
//!
//! The protocol is JSON lines. On every connection the device first sends a
//! `hello` with its identity and boot counter, then a `reading` every
//! `PERIOD`. It accepts `{"setpoint_c": ...}` lines and confirms the
//! setpoint in each following reading. After `READINGS_BEFORE_CUT` readings
//! it loses power for `OUTAGE`, comes back with the next boot counter, and
//! then runs until the application disconnects.

use std::net::SocketAddr;
use std::thread::JoinHandle;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};

pub const PERIOD: Duration = Duration::from_millis(50);
pub const READINGS_BEFORE_CUT: u32 = 30;
pub const OUTAGE: Duration = Duration::from_millis(1000);

// ANCHOR: wire
/// What the device sends, one JSON object per line.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FromDevice {
    Hello(Hello),
    Reading(Reading),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Hello {
    pub model: String,
    pub serial: String,
    /// Incremented every time the device starts.
    pub boot: u32,
    pub period_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Reading {
    /// Counts readings since the device started.
    pub seq: u32,
    /// The device's own clock: milliseconds since it started.
    pub uptime_ms: u64,
    pub temp_c: f32,
    /// The setpoint the device is working to: the feedback for our command.
    pub setpoint_c: f32,
}

/// What the application sends: a new setpoint.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SetSetpoint {
    pub setpoint_c: f32,
}
// ANCHOR_END: wire

/// The oven's physics: first order, towards the setpoint.
struct Oven {
    temp_c: f32,
    setpoint_c: f32,
    seq: u32,
}

impl Oven {
    fn cold() -> Self {
        Self {
            temp_c: 20.0,
            setpoint_c: 20.0,
            seq: 0,
        }
    }

    fn step(&mut self) -> Reading {
        const TIME_CONSTANT_S: f32 = 0.4;
        let dt = PERIOD.as_secs_f32();
        self.temp_c += (self.setpoint_c - self.temp_c) * dt / TIME_CONSTANT_S;
        self.seq += 1;
        Reading {
            seq: self.seq,
            uptime_ms: u64::from(self.seq) * PERIOD.as_millis() as u64,
            temp_c: self.temp_c,
            setpoint_c: self.setpoint_c,
        }
    }
}

/// The running device: its address, and the thread it runs on.
pub struct Device {
    pub addr: SocketAddr,
    thread: JoinHandle<u32>,
}

impl Device {
    /// Waits until the device has seen the application disconnect, and
    /// returns how many readings it sent since its last start.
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
    for boot in 1..=2 {
        let mut oven = Oven::cold();
        let quota = (boot == 1).then_some(READINGS_BEFORE_CUT);
        loop {
            let (stream, _) = listener.accept().await.expect("accept");
            if serve(stream, boot, &mut oven, quota).await == Served::Quota {
                break;
            }
            if quota.is_none() {
                return oven.seq; // the application has gone
            }
        }
        // Power cut: the connection and the listener go away together.
        drop(listener);
        println!("device: power cut after {} readings", oven.seq);
        tokio::time::sleep(OUTAGE).await;
        listener = TcpListener::bind(addr).await.expect("rebind");
        println!("device: power back, boot {}", boot + 1);
    }
    unreachable!("the second boot ends when the application disconnects")
}

#[derive(PartialEq)]
enum Served {
    /// The device sent its quota of readings for this boot.
    Quota,
    /// The client closed the connection.
    ClientGone,
}

async fn serve(
    stream: TcpStream,
    boot: u32,
    oven: &mut Oven,
    quota: Option<u32>,
) -> Served {
    let (reader, mut writer) = stream.into_split();
    let mut lines = BufReader::new(reader).lines();
    let hello = FromDevice::Hello(Hello {
        model: "TP-200".into(),
        serial: "4711".into(),
        boot,
        period_ms: PERIOD.as_millis() as u64,
    });
    if send(&mut writer, &hello).await.is_err() {
        return Served::ClientGone;
    }
    let mut ticker =
        tokio::time::interval_at(tokio::time::Instant::now() + PERIOD, PERIOD);
    loop {
        tokio::select! {
            _ = ticker.tick() => {
                let reading = FromDevice::Reading(oven.step());
                if send(&mut writer, &reading).await.is_err() {
                    return Served::ClientGone;
                }
                if quota.is_some_and(|quota| oven.seq >= quota) {
                    return Served::Quota;
                }
            }
            line = lines.next_line() => match line {
                Ok(Some(line)) => {
                    if let Ok(command) = serde_json::from_str::<SetSetpoint>(&line) {
                        oven.setpoint_c = command.setpoint_c;
                    }
                }
                Ok(None) | Err(_) => return Served::ClientGone,
            },
        }
    }
}

async fn send(
    writer: &mut tokio::net::tcp::OwnedWriteHalf,
    line: &FromDevice,
) -> std::io::Result<()> {
    let mut text = serde_json::to_string(line).expect("serialize");
    text.push('\n');
    writer.write_all(text.as_bytes()).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_are_externally_tagged_json_lines() {
        let mut oven = Oven::cold();
        oven.setpoint_c = 185.0;
        let text = serde_json::to_string(&FromDevice::Reading(oven.step())).unwrap();
        assert!(
            text.starts_with(r#"{"reading":{"seq":1,"uptime_ms":50,"#),
            "{text}"
        );
        let command: SetSetpoint =
            serde_json::from_str(r#"{"setpoint_c":185.0}"#).unwrap();
        assert_eq!(command.setpoint_c, 185.0);
    }

    #[test]
    fn the_oven_approaches_its_setpoint_without_overshoot() {
        let mut oven = Oven::cold();
        oven.setpoint_c = 185.0;
        let readings: Vec<Reading> = (0..40).map(|_| oven.step()).collect();
        assert!(readings.windows(2).all(|w| w[0].temp_c < w[1].temp_c));
        let last = readings.last().unwrap();
        assert!(
            last.temp_c <= 185.0 && last.temp_c > 184.0,
            "{}",
            last.temp_c
        );
        assert_eq!(last.uptime_ms, 40 * 50);
    }
}
