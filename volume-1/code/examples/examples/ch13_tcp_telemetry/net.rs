//! The outside world of `ch13_tcp_telemetry`: a TCP server and simulated
//! sensors, all running on plain threads with blocking I/O. Apart from the two
//! `#[derive(Resource)]` lines, nothing in this module knows about Bevy.

use std::io::{BufRead, BufReader, Write};
use std::net::{Shutdown, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use bevy::prelude::Resource;
use chacha20::ChaCha8Rng;
use crossbeam_channel::{Receiver, Sender, TrySendError};
use rand::{RngExt, SeedableRng};
use serde::{Deserialize, Serialize};

/// (name, unit, nominal value, noise amplitude, alarm limit)
const SENSORS: [(&str, &str, f64, f64, f64); 3] = [
    ("press-1/temperature", "degC", 72.0, 6.0, 76.0),
    ("press-1/vibration", "mm/s", 2.0, 0.8, 2.6),
    ("oven/temperature", "degC", 180.0, 4.0, 183.0),
];
pub const SENSOR_COUNT: u64 = SENSORS.len() as u64;
pub const READINGS_PER_SENSOR: u32 = 250;
/// Small on purpose, so that the network threads feel backpressure.
const CHANNEL_CAPACITY: usize = 32;

// ANCHOR: wire
/// The line-based protocol: one JSON object per line.
#[derive(Serialize, Deserialize, Debug)]
#[serde(tag = "type", rename_all = "snake_case")]
enum WireMessage {
    Hello {
        sensor: String,
        unit: String,
        limit: f64,
    },
    Reading {
        seq: u32,
        value: f64,
    },
}

/// What the network threads report to the ECS.
pub enum NetEvent {
    SensorOnline {
        sensor: String,
        unit: String,
        limit: f64,
    },
    Reading {
        sensor: String,
        seq: u32,
        value: f64,
    },
    Malformed {
        sensor: String,
        error: String,
    },
}
// ANCHOR_END: wire

// ANCHOR: server
/// Owns the network threads so that they can be shut down in order.
#[derive(Resource)]
pub struct TelemetryServer {
    stop: Arc<AtomicBool>,
    acceptor: Option<JoinHandle<()>>,
    readers: Arc<Mutex<Vec<JoinHandle<()>>>>,
    /// Clones of the open sockets, used to unblock their reader threads.
    connections: Arc<Mutex<Vec<TcpStream>>>,
    /// How often a reader found the channel full and had to wait.
    pub full_channel_waits: Arc<AtomicU64>,
}

impl TelemetryServer {
    /// Starts the accept loop; returns the server and the receiving end of the
    /// channel through which all connections deliver their events.
    pub fn start(listener: TcpListener) -> (Self, Receiver<NetEvent>) {
        let (sender, receiver) = crossbeam_channel::bounded(CHANNEL_CAPACITY);
        let stop = Arc::new(AtomicBool::new(false));
        let readers: Arc<Mutex<Vec<JoinHandle<()>>>> = Arc::default();
        let connections: Arc<Mutex<Vec<TcpStream>>> = Arc::default();
        let waits: Arc<AtomicU64> = Arc::default();

        // A non-blocking listener lets the accept loop notice the stop flag.
        listener
            .set_nonblocking(true)
            .expect("non-blocking listener");
        let acceptor = thread::spawn({
            let (stop, readers, connections, waits) = (
                stop.clone(),
                readers.clone(),
                connections.clone(),
                waits.clone(),
            );
            move || {
                while !stop.load(Ordering::SeqCst) {
                    match listener.accept() {
                        Ok((stream, _peer)) => {
                            // Accepted sockets may inherit non-blocking mode.
                            stream.set_nonblocking(false).expect("blocking stream");
                            let clone = stream.try_clone().expect("clone stream");
                            connections.lock().unwrap().push(clone);
                            let (sender, waits) = (sender.clone(), waits.clone());
                            let reader = thread::spawn(move || {
                                read_lines(stream, sender, waits)
                            });
                            readers.lock().unwrap().push(reader);
                        }
                        Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                            thread::sleep(Duration::from_millis(2));
                        }
                        Err(e) => {
                            eprintln!("accept failed: {e}");
                            break;
                        }
                    }
                }
            }
        });
        let server = Self {
            stop,
            acceptor: Some(acceptor),
            readers,
            connections,
            full_channel_waits: waits,
        };
        (server, receiver)
    }
}
// ANCHOR_END: server

// ANCHOR: server_shutdown
impl TelemetryServer {
    /// Stops accepting, unblocks and joins every thread. Drop the channel's
    /// receiver *before* calling this, so no reader is stuck on a full channel.
    /// Returns the number of reader threads that were joined.
    pub fn shutdown(mut self) -> usize {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(acceptor) = self.acceptor.take() {
            acceptor.join().expect("acceptor thread panicked");
        }
        for stream in self.connections.lock().unwrap().drain(..) {
            // Wakes up a reader blocked in `read`. Fails harmlessly if the
            // peer has already closed the connection.
            let _ = stream.shutdown(Shutdown::Both);
        }
        let readers: Vec<_> = self.readers.lock().unwrap().drain(..).collect();
        let count = readers.len();
        for reader in readers {
            reader.join().expect("reader thread panicked");
        }
        count
    }
}
// ANCHOR_END: server_shutdown

// ANCHOR: reader
/// One thread per connection: parse lines, forward events, respect backpressure.
fn read_lines(stream: TcpStream, sender: Sender<NetEvent>, full_waits: Arc<AtomicU64>) {
    let mut sensor = String::from("<unknown>");
    for line in BufReader::new(stream).lines() {
        // An error here means the socket was closed or shut down: stop reading.
        let Ok(line) = line else { break };
        let event = match serde_json::from_str::<WireMessage>(&line) {
            Ok(WireMessage::Hello {
                sensor: name,
                unit,
                limit,
            }) => {
                sensor = name.clone();
                NetEvent::SensorOnline {
                    sensor: name,
                    unit,
                    limit,
                }
            }
            Ok(WireMessage::Reading { seq, value }) => NetEvent::Reading {
                sensor: sensor.clone(),
                seq,
                value,
            },
            Err(error) => NetEvent::Malformed {
                sensor: sensor.clone(),
                error: error.to_string(),
            },
        };
        // Try first without blocking, only to count how often we had to wait.
        let event = match sender.try_send(event) {
            Ok(()) => continue,
            Err(TrySendError::Full(event)) => {
                full_waits.fetch_add(1, Ordering::Relaxed);
                event
            }
            Err(TrySendError::Disconnected(_)) => break,
        };
        // Block until the ECS has made room. This is the backpressure: while we
        // wait we stop reading, the socket buffer fills, and the sender slows down.
        if sender.send(event).is_err() {
            break; // The ECS side is gone: we are shutting down.
        }
    }
}
// ANCHOR_END: reader

/// The simulated sensors: each one connects, says hello and streams readings.
#[derive(Resource)]
pub struct SensorFleet(Vec<JoinHandle<()>>);

impl SensorFleet {
    pub fn start(server: SocketAddr) -> Self {
        // Each sensor's index is the seed of its random readings.
        let handles = (0..)
            .zip(SENSORS)
            .map(|(seed, (name, unit, nominal, noise, limit))| {
                thread::spawn(move || {
                    run_sensor(server, seed, name, unit, nominal, noise, limit);
                })
            })
            .collect();
        Self(handles)
    }

    /// Waits for all sensor threads; returns how many there were.
    pub fn join(self) -> usize {
        let count = self.0.len();
        for sensor in self.0 {
            sensor.join().expect("sensor thread panicked");
        }
        count
    }
}

fn run_sensor(
    server: SocketAddr,
    seed: u64,
    name: &str,
    unit: &str,
    nominal: f64,
    noise: f64,
    limit: f64,
) {
    let mut stream = TcpStream::connect(server).expect("connect to telemetry server");
    let mut rng = ChaCha8Rng::seed_from_u64(seed);
    let hello = WireMessage::Hello {
        sensor: name.to_string(),
        unit: unit.to_string(),
        limit,
    };
    let mut lines = vec![serde_json::to_string(&hello).unwrap()];
    for seq in 0..READINGS_PER_SENSOR {
        let value = nominal + noise * (rng.random::<f64>() * 2.0 - 1.0);
        let reading = WireMessage::Reading { seq, value };
        let line = serde_json::to_string(&reading).unwrap();
        if name == "press-1/vibration" && seq == 17 {
            // Simulate a glitch on the wire: a truncated line.
            lines.push(line[..line.len() / 2].to_string());
        } else {
            lines.push(line);
        }
    }
    for line in lines {
        // `writeln!` blocks when the socket buffer is full: TCP flow control.
        if writeln!(stream, "{line}").is_err() {
            return; // The server closed the connection.
        }
    }
    // Dropping the stream closes the connection; the reader thread sees EOF.
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wire_messages_are_tagged_json_objects() {
        let reading = WireMessage::Reading { seq: 3, value: 1.5 };
        let line = serde_json::to_string(&reading).unwrap();
        assert_eq!(line, r#"{"type":"reading","seq":3,"value":1.5}"#);

        let line = r#"{"type":"hello","sensor":"oven","unit":"degC","limit":183.0}"#;
        let hello: WireMessage = serde_json::from_str(line).unwrap();
        assert!(matches!(
            hello,
            WireMessage::Hello { sensor, unit, limit }
                if sensor == "oven" && unit == "degC" && limit == 183.0
        ));
    }

    #[test]
    fn truncated_line_is_rejected() {
        let reading = WireMessage::Reading {
            seq: 17,
            value: 2.25,
        };
        let line = serde_json::to_string(&reading).unwrap();
        let truncated = &line[..line.len() / 2];
        assert!(serde_json::from_str::<WireMessage>(truncated).is_err());
    }

    #[test]
    fn every_line_of_the_fleet_reaches_the_channel() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let (server, receiver) = TelemetryServer::start(listener);
        let fleet = SensorFleet::start(address);

        // A hello and READINGS_PER_SENSOR lines from every sensor.
        let lines = SENSOR_COUNT * (u64::from(READINGS_PER_SENSOR) + 1);
        let (mut hellos, mut readings, mut malformed) = (0, 0, Vec::new());
        for _ in 0..lines {
            match receiver.recv_timeout(Duration::from_secs(10)).unwrap() {
                NetEvent::SensorOnline { .. } => hellos += 1,
                NetEvent::Reading { .. } => readings += 1,
                NetEvent::Malformed { sensor, .. } => malformed.push(sensor),
            }
        }
        assert_eq!((hellos, readings), (SENSOR_COUNT, lines - SENSOR_COUNT - 1));
        assert_eq!(malformed, ["press-1/vibration"]);

        // The orderly shutdown of `shutdown_network`.
        assert_eq!(fleet.join(), 3);
        drop(receiver);
        assert_eq!(server.shutdown(), 3);
    }
}
