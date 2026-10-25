//! The twin's station node on the computer, for readers without a board
//! and for tests: the logic of `twin2-node-logic`, the firmware's own, on a
//! simulated station, behind a real link (a pseudo-terminal, or MQTT).
//!
//! The simulated station stands in for the real one: it loads a part, works
//! on it for a log-normal time, and lets it out through the exit light
//! barrier, unless the part is scrap. Its defaults are the Mill of the plant
//! `line1-slow-mill` (60 s on average where the twin's model says 55 s), so
//! that shadow mode has something to find.
//!
//! The node's clock runs `speed` times faster than the wall clock, like the
//! twin served at `--speed`: both timelines then agree.

use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use rand::rngs::StdRng;
use rand::{RngExt, SeedableRng};
use rand_distr::{Distribution, LogNormal};
use twin2_messages::{HostMessage, NodeMessage};
use twin2_node_logic::{LIMITS, NodeIo, POINTS, StationNode};

use super::FindPort;
use crate::Topics;

/// The node scans every 2 ms of wall time, as the firmware does.
const SCAN: Duration = Duration::from_millis(2);

/// The baud rate to open a simulated node's pseudo-terminal with: a
/// pseudo-terminal on macOS refuses to have one set, and 0 leaves it alone.
pub const PTY_BAUD: u32 = if cfg!(target_os = "macos") {
    0
} else {
    115_200
};

// ANCHOR: sim_station
/// A station of the real line, simulated: its cycle (log-normal, with a
/// mean and a coefficient of variation), its scrap, and the seconds it
/// takes to load the next part and to let a finished one out.
#[derive(Clone, Debug)]
pub struct SimStation {
    pub mean_cycle_s: f64,
    pub cycle_cv: f64,
    pub scrap_rate: f64,
    pub load_s: f64,
    pub unload_s: f64,
}

impl Default for SimStation {
    /// The Mill of `line1-slow-mill`: 60 s, where the model says 55 s.
    fn default() -> Self {
        Self {
            mean_cycle_s: 60.0,
            cycle_cv: 0.20,
            scrap_rate: 0.01,
            load_s: 5.0,
            unload_s: 1.0,
        }
    }
}
// ANCHOR_END: sim_station

/// Where the simulated station is in its cycle, in node seconds.
enum Phase {
    Loading { until: f64 },
    Working { until: f64 },
    Unloading { until: f64, good: bool },
}

/// The station's inputs, as the node's pins would read them.
struct SimStationIo {
    station: SimStation,
    rng: StdRng,
    cycle: LogNormal<f64>,
    phase: Phase,
    now_us: u64,
}

impl SimStationIo {
    fn new(station: SimStation, seed: u64) -> Self {
        let sigma2 = (1.0 + station.cycle_cv * station.cycle_cv).ln();
        let mu = station.mean_cycle_s.ln() - sigma2 / 2.0;
        let cycle = LogNormal::new(mu, sigma2.sqrt()).expect("a valid cycle");
        let until = station.load_s;
        Self {
            station,
            rng: StdRng::seed_from_u64(seed),
            cycle,
            phase: Phase::Loading { until },
            now_us: 0,
        }
    }

    /// Moves the station to `now_us`, phase by phase.
    fn advance(&mut self, now_us: u64) {
        self.now_us = now_us;
        let t = now_us as f64 / 1e6;
        loop {
            self.phase = match self.phase {
                Phase::Loading { until } if t >= until => Phase::Working {
                    until: until + self.cycle.sample(&mut self.rng),
                },
                Phase::Working { until } if t >= until => Phase::Unloading {
                    until: until + self.station.unload_s,
                    good: self.rng.random::<f64>() >= self.station.scrap_rate,
                },
                Phase::Unloading { until, .. } if t >= until => Phase::Loading {
                    until: until + self.station.load_s,
                },
                _ => return,
            };
        }
    }
}

impl NodeIo for SimStationIo {
    fn now_us(&self) -> u64 {
        self.now_us
    }

    fn barrier(&mut self) -> bool {
        matches!(self.phase, Phase::Unloading { good: true, .. })
    }

    fn busy(&mut self) -> bool {
        matches!(self.phase, Phase::Working { .. })
    }
}

/// How the simulated node reaches the application.
#[derive(Clone, Debug)]
pub enum SimLink {
    /// A pseudo-terminal pair, like the ESP32's USB port (Unix only).
    Pty,
    /// MQTT through the broker at `host:port`, under these topics.
    Mqtt {
        host: String,
        port: u16,
        topics: Topics,
    },
}

#[derive(Clone, Debug)]
pub struct SimNodeConfig {
    pub name: String,
    pub station: SimStation,
    pub seed: u64,
    /// The node's clock runs this many times faster than the wall clock.
    pub speed: f64,
    pub link: SimLink,
}

impl SimNodeConfig {
    /// The default station behind a pseudo-terminal, at real speed.
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            station: SimStation::default(),
            seed: 14,
            speed: 1.0,
            link: SimLink::Pty,
        }
    }
}

#[derive(Default)]
struct Shared {
    port: Mutex<Option<String>>,
    stop: AtomicBool,
    parts: AtomicI32,
}

// ANCHOR: sim_node
/// The station node on a thread of its own. Dropping it stops it, without a
/// goodbye: over MQTT, the broker then publishes its last will.
pub struct SimStationNode {
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
}

impl SimStationNode {
    pub fn start(config: SimNodeConfig) -> Self {
        let pty = matches!(config.link, SimLink::Pty);
        let shared = Arc::new(Shared::default());
        let node = shared.clone();
        let thread = std::thread::spawn(move || run(config, node));
        let started = Self {
            shared,
            thread: Some(thread),
        };
        // A pseudo-terminal exists once the thread has opened it.
        let deadline = Instant::now() + Duration::from_secs(2);
        while pty && started.port().is_none() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(1));
        }
        started
    }

    /// The path of the node's pseudo-terminal, for `SerialNode`.
    pub fn port(&self) -> Option<String> {
        self.shared.port.lock().unwrap().clone()
    }

    /// Finds the port for `SerialNode`, as `find_esp32` finds a board.
    pub fn find_port(&self) -> FindPort {
        let shared = self.shared.clone();
        Box::new(move || {
            let port = shared.port.lock().unwrap().clone();
            port.ok_or_else(|| "the simulated node has no port".into())
        })
    }

    /// Good parts the node has counted.
    pub fn parts(&self) -> i32 {
        self.shared.parts.load(Ordering::Relaxed)
    }
}
// ANCHOR_END: sim_node

impl Drop for SimStationNode {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// The node, its station and its clock: one scan at a time.
struct Core {
    node: StationNode,
    io: SimStationIo,
    started: Instant,
    speed: f64,
}

impl Core {
    fn new(config: &SimNodeConfig) -> Self {
        Self {
            node: StationNode::new(&config.name, LIMITS),
            io: SimStationIo::new(config.station.clone(), config.seed),
            started: Instant::now(),
            speed: config.speed,
        }
    }

    fn scan(
        &mut self,
        received: Vec<HostMessage>,
        shared: &Shared,
    ) -> Vec<NodeMessage> {
        let now_us = self.started.elapsed().as_secs_f64() * self.speed * 1e6;
        self.io.advance(now_us as u64);
        let mut out = Vec::new();
        for message in received {
            self.node
                .receive(message, &mut self.io, &mut |m| out.push(m));
        }
        self.node.scan(&mut self.io, &mut |m| out.push(m));
        shared.parts.store(self.node.parts(), Ordering::Relaxed);
        out
    }
}

fn run(config: SimNodeConfig, shared: Arc<Shared>) {
    match config.link.clone() {
        SimLink::Pty => run_pty(&config, &shared),
        SimLink::Mqtt { host, port, topics } => {
            run_mqtt(&config, &shared, host, port, topics);
        }
    }
}

#[cfg(all(unix, feature = "serial"))]
fn run_pty(config: &SimNodeConfig, shared: &Shared) {
    use std::io::{Read, Write};

    use serialport::{SerialPort, TTYPort};
    use twin2_messages::frame::{self, Deframer, MAX_FRAME};

    let Ok((mut port, other_end)) = TTYPort::pair() else {
        return;
    };
    // Reads and writes return at once: the scan never waits for the link.
    if port.set_timeout(Duration::ZERO).is_err() {
        return;
    }
    // The application opens the other end by its path, as a board's port.
    *shared.port.lock().unwrap() = other_end.name();
    drop(other_end);
    // As the firmware does at boot: a zero ends whatever came before.
    let _ = port.write_all(&[0]);
    let mut deframer = Deframer::<HostMessage>::new();
    let mut core = Core::new(config);
    let mut next = Instant::now();
    let mut buf = [0u8; 256];
    while !shared.stop.load(Ordering::Relaxed) {
        next += SCAN;
        std::thread::sleep(next.saturating_duration_since(Instant::now()));
        let mut received = Vec::new();
        while let Ok(n) = port.read(&mut buf) {
            if n == 0 {
                break;
            }
            deframer.feed(&buf[..n], |m| received.extend(m.ok()));
        }
        for message in core.scan(received, shared) {
            let mut frame_buf = [0u8; MAX_FRAME];
            if let Ok(bytes) = frame::encode(&message, &mut frame_buf) {
                // Nobody reading, and the buffer full: dropped, as on a board.
                let _ = port.write_all(bytes);
            }
        }
    }
}

#[cfg(not(all(unix, feature = "serial")))]
fn run_pty(_config: &SimNodeConfig, _shared: &Shared) {
    // Pseudo-terminals are a Unix device, and serial ports need the feature
    // `serial`: use the MQTT link otherwise.
}

// ANCHOR: sim_mqtt
/// The node over MQTT, as the firmware's MQTT link publishes it: a status
/// with a last will, the `Hello` retained, one topic per point.
fn run_mqtt(
    config: &SimNodeConfig,
    shared: &Shared,
    host: String,
    port: u16,
    topics: Topics,
) {
    use rumqttc::v5::mqttbytes::QoS;
    use rumqttc::v5::mqttbytes::v5::{LastWill, Packet};
    use rumqttc::v5::{AsyncClient, Event, MqttOptions};
    use twin2_messages::topics::{OFFLINE, ONLINE};

    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("runtime");
    let name = config.name.clone();
    let node_topic = |rest: &str| format!("{}/{name}/{rest}", topics.root);
    let status = topics.status(&name);
    let mut options = MqttOptions::new(name.clone(), host, port);
    options
        .set_keep_alive(Duration::from_secs(5))
        .set_last_will(LastWill::new(
            status.clone(),
            OFFLINE,
            QoS::AtLeastOnce,
            true,
            None,
        ));
    runtime.block_on(async {
        let (client, mut events) = AsyncClient::new(options, 256);
        // The client's event loop runs on a task of its own: `poll` must not
        // be cancelled while it connects, as a `select!` with the 2 ms scan
        // would do on a busy machine, again and again.
        let (event_tx, mut event_rx) = tokio::sync::mpsc::unbounded_channel();
        tokio::spawn(async move {
            loop {
                let event = events.poll().await;
                let failed = event.is_err();
                if event_tx.send(event).is_err() {
                    break;
                }
                if failed {
                    tokio::time::sleep(Duration::from_millis(200)).await;
                }
            }
        });
        let mut core = Core::new(config);
        let mut ticker = tokio::time::interval(SCAN);
        let mut received = Vec::new();
        let mut connected = false;
        while !shared.stop.load(Ordering::Relaxed) {
            tokio::select! {
                Some(event) = event_rx.recv() => match event {
                    Ok(Event::Incoming(Packet::ConnAck(_))) => {
                        connected = true;
                        let _ = client.try_subscribe(node_topic("describe"), QoS::AtLeastOnce);
                        let _ = client.try_publish(&status, QoS::AtLeastOnce, true, ONLINE);
                        received.push(HostMessage::Describe);
                    }
                    Ok(Event::Incoming(Packet::Publish(publish))) => {
                        let message = postcard::from_bytes::<HostMessage>(&publish.payload);
                        received.extend(message.ok());
                    }
                    Ok(_) => {}
                    Err(_) => connected = false,
                },
                _ = ticker.tick() => {
                    let messages = core.scan(std::mem::take(&mut received), shared);
                    for message in messages.into_iter().filter(|_| connected) {
                        let (topic, retain) = match &message {
                            NodeMessage::Hello(_) => (node_topic("hello"), true),
                            NodeMessage::Ack { .. } => (node_topic("ack"), false),
                            NodeMessage::Reading(r) => {
                                (node_topic(POINTS[usize::from(r.point.0)]), false)
                            }
                        };
                        if let Ok(payload) = postcard::to_stdvec(&message) {
                            let _ = client.try_publish(topic, QoS::AtMostOnce, retain, payload);
                        }
                    }
                }
            }
        }
        // No goodbye: the broker publishes the will, as for a lost node.
    });
}
// ANCHOR_END: sim_mqtt

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_station_works_loads_and_lets_good_parts_out() {
        let mut io = SimStationIo::new(SimStation::default(), 1);
        let (mut busy_s, mut parts, mut was_out) = (0.0, 0, false);
        for step in 0..(3600 * 10) {
            io.advance(step * 100_000);
            if io.busy() {
                busy_s += 0.1;
            }
            let out = io.barrier();
            if out && !was_out {
                parts += 1;
            }
            was_out = out;
        }
        // An hour: about 55 cycles of 66 s, 60 s of them working.
        let per_part = busy_s / f64::from(parts);
        assert!((50..60).contains(&parts), "{parts} parts");
        assert!((55.0..66.0).contains(&per_part), "{per_part} s per part");
    }
}
