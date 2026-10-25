//! A simulated node, for readers without a board: the node's logic from
//! `ch14-node-logic`, on a simulated bench, behind a real link.
//!
//! - The serial link is a pseudo-terminal pair: the node holds one end, and
//!   the application opens the other by its path, as it would open the
//!   ESP32's USB port.
//! - The MQTT link runs the node's own MQTT session (`minimq`, the code the
//!   firmware runs) against a broker on a TCP socket.
//!
//! The node runs on a thread of its own with its own clock, as separate from
//! the application as a board. Its controls play what happens on a bench:
//! a cable pulled, a sensor's wires cut, a heater that runs away, a reset.

mod bench;
mod sht40;

use std::io::{Read, Write};
use std::net::SocketAddr;
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

pub use bench::{Bench, SimIo};
use ch14_node_logic::{Interlock, LIMITS, Node, NodeIo, mqtt};
use embassy_sync::blocking_mutex::raw::NoopRawMutex;
use embassy_sync::channel::Channel;
use embedded_io_adapters::tokio_1::FromTokio;
use serialport::{SerialPort, TTYPort};
pub use sht40::{Air, NoWait, SimSht40};
use twin2_io::DriverError;
use twin2_messages::frame::{self, Deframer, MAX_FRAME};
use twin2_messages::{HostMessage, NodeMessage};

use crate::serial::FindPort;

/// The node scans every 2 ms, as the firmware does.
const SCAN: Duration = Duration::from_millis(2);

/// The baud rate to open the simulated node's port with. A real ESP32's
/// USB port ignores it; a pseudo-terminal on macOS refuses to have one set
/// (`serialport` then reports "Not a typewriter"), and 0 leaves it alone.
pub const PTY_BAUD: u32 = if cfg!(target_os = "macos") {
    0
} else {
    115_200
};

/// How the simulated node reaches the application.
#[derive(Clone, Debug)]
pub enum SimLink {
    /// A pseudo-terminal, like the ESP32's USB port.
    Serial,
    /// MQTT, through the broker at this address; the node watches the
    /// heartbeat of the application named `app`.
    Mqtt { broker: SocketAddr, app: String },
}

#[derive(Clone, Debug)]
pub struct SimConfig {
    pub name: String,
    pub seed: u64,
    pub link: SimLink,
    /// Print what the node does on its own (`node: ...`).
    pub verbose: bool,
}

impl Default for SimConfig {
    fn default() -> Self {
        Self {
            name: "bench-1".into(),
            seed: 14,
            link: SimLink::Serial,
            verbose: true,
        }
    }
}

/// The bench's controls, shared between the node's thread and its handle.
#[derive(Default)]
struct Controls {
    port: Mutex<Option<String>>,
    unplugged: AtomicBool,
    sensor_cut: AtomicBool,
    runaway: AtomicBool,
    restart: AtomicBool,
    stop: AtomicBool,
    relay: AtomicBool,
    interlock: AtomicI32,
}

// ANCHOR: sim_node
/// A simulated node on its own thread. Dropping the handle stops it.
pub struct SimNode {
    controls: Arc<Controls>,
    thread: Option<JoinHandle<()>>,
}

impl SimNode {
    pub fn start(config: SimConfig) -> Self {
        let serial = matches!(config.link, SimLink::Serial);
        let controls = Arc::new(Controls::default());
        let shared = controls.clone();
        let thread = std::thread::spawn(move || match config.link.clone() {
            SimLink::Serial => run_serial(config, shared),
            SimLink::Mqtt { broker, app } => run_mqtt(config, shared, broker, app),
        });
        let node = Self {
            controls,
            thread: Some(thread),
        };
        // The serial node's port exists once its thread has opened it.
        let deadline = Instant::now() + Duration::from_secs(2);
        while serial && node.port().is_none() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(1));
        }
        node
    }

    /// The path of the node's port, while its cable is plugged in.
    pub fn port(&self) -> Option<String> {
        self.controls.port.lock().unwrap().clone()
    }

    /// Finds the port for `SerialNode`, as `find_esp32` finds a board.
    pub fn find_port(&self) -> FindPort {
        let controls = self.controls.clone();
        Box::new(move || -> Result<String, DriverError> {
            let port = controls.port.lock().unwrap().clone();
            port.ok_or_else(|| "no port: the cable is out".into())
        })
    }

    /// Pulls the cable out, or plugs it back in. The node keeps running (it
    /// has its own supply), but its port disappears.
    pub fn set_cable(&self, plugged: bool) {
        self.controls.unplugged.store(!plugged, Ordering::Relaxed);
    }

    /// Cuts the sensor's wires, or mends them.
    pub fn set_sensor(&self, connected: bool) {
        self.controls
            .sensor_cut
            .store(!connected, Ordering::Relaxed);
    }

    /// Makes the heated plate run away while the relay is on.
    pub fn set_runaway(&self, runaway: bool) {
        self.controls.runaway.store(runaway, Ordering::Relaxed);
    }

    /// Resets the node, as its reset button would: a new boot, a new clock.
    pub fn restart(&self) {
        self.controls.restart.store(true, Ordering::Relaxed);
    }

    /// The relay's contact, as the bench sees it.
    pub fn relay(&self) -> bool {
        self.controls.relay.load(Ordering::Relaxed)
    }

    pub fn interlock(&self) -> Option<Interlock> {
        Interlock::from_code(self.controls.interlock.load(Ordering::Relaxed))
    }
}
// ANCHOR_END: sim_node

impl Drop for SimNode {
    fn drop(&mut self) {
        self.controls.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// The parts of one scan that do not depend on the link.
struct Core {
    name: String,
    node: Node,
    io: SimIo,
    start: Instant,
    verbose: bool,
    relay: bool,
}

impl Core {
    fn new(config: &SimConfig) -> Self {
        Self {
            name: config.name.clone(),
            node: Node::new(&config.name, LIMITS),
            io: SimIo::new(config.seed),
            start: Instant::now(),
            verbose: config.verbose,
            relay: false,
        }
    }

    // ANCHOR: sim_scan
    /// One scan: the bench's controls, the messages that arrived, the logic.
    fn scan(
        &mut self,
        controls: &Controls,
        received: impl IntoIterator<Item = HostMessage>,
        out: &mut Vec<NodeMessage>,
    ) {
        if controls.restart.swap(false, Ordering::Relaxed) {
            self.node = Node::new(&self.name, LIMITS);
            self.io.restart_clock();
            self.io.set_relay(false);
            self.relay = false;
            self.say("reset: a new boot, relay off");
        }
        self.io
            .set_sensor_connected(!controls.sensor_cut.load(Ordering::Relaxed));
        self.io.bench.runaway = controls.runaway.load(Ordering::Relaxed);
        self.io.advance(self.start.elapsed().as_micros() as u64);
        let mut send = |message| out.push(message);
        for message in received {
            self.node.receive(message, &mut self.io, &mut send);
        }
        self.node.scan(&mut self.io, &mut send);
        self.report(controls);
    }
    // ANCHOR_END: sim_scan

    /// Tells what happened to the relay, and why when the node decided.
    fn report(&mut self, controls: &Controls) {
        let (relay, interlock) = (self.node.relay_on(), self.node.interlock());
        if relay != self.relay {
            self.relay = relay;
            match (relay, interlock) {
                (true, _) => self.say("relay on"),
                (false, Interlock::None) => self.say("relay off"),
                (false, why) => self.say(&format!("relay off: {}", why.describe())),
            }
        }
        controls.relay.store(relay, Ordering::Relaxed);
        controls
            .interlock
            .store(interlock as i32, Ordering::Relaxed);
    }

    /// Prints with the time since the simulated node was started (not its
    /// own clock, which a reset sets back to zero).
    fn say(&self, what: &str) {
        if self.verbose {
            let t = self.start.elapsed().as_secs_f64();
            println!("{t:5.2}  node: {what}");
        }
    }
}

// ANCHOR: pty_link
/// The node's end of a pseudo-terminal pair. The other end has a path, which
/// the application opens like any serial port.
struct PtyLink {
    port: TTYPort,
    deframer: Deframer<HostMessage>,
}

impl PtyLink {
    fn open() -> serialport::Result<(Self, String)> {
        let (mut port, other_end) = TTYPort::pair()?;
        let path = other_end.name().unwrap_or_default();
        // Reads and writes return at once: the scan never waits for the link.
        port.set_timeout(Duration::ZERO)?;
        let mut link = Self {
            port,
            deframer: Deframer::new(),
        };
        // As the firmware does at boot: a zero ends whatever came before.
        let _ = link.port.write_all(&[0]);
        Ok((link, path))
    }

    fn receive(&mut self) -> Vec<HostMessage> {
        let mut received = Vec::new();
        let mut buf = [0u8; 256];
        while let Ok(n) = self.port.read(&mut buf) {
            if n == 0 {
                break;
            }
            self.deframer.feed(&buf[..n], |m| received.extend(m.ok()));
        }
        received
    }

    fn send(&mut self, message: &NodeMessage) {
        let mut buf = [0u8; MAX_FRAME];
        if let Ok(bytes) = frame::encode(message, &mut buf) {
            // Nobody reading, and the buffer full: the frame is dropped, and
            // the next refresh repeats it, as on the board.
            let _ = self.port.write_all(bytes);
        }
    }
}
// ANCHOR_END: pty_link

fn run_serial(config: SimConfig, controls: Arc<Controls>) {
    let mut core = Core::new(&config);
    let mut link: Option<PtyLink> = None;
    let mut next = Instant::now();
    let mut out = Vec::new();
    while !controls.stop.load(Ordering::Relaxed) {
        next += SCAN;
        std::thread::sleep(next.saturating_duration_since(Instant::now()));
        let plugged = !controls.unplugged.load(Ordering::Relaxed);
        if plugged && link.is_none() {
            if let Ok((opened, path)) = PtyLink::open() {
                link = Some(opened);
                *controls.port.lock().unwrap() = Some(path);
            }
        } else if !plugged && link.is_some() {
            link = None; // the port disappears with its cable
            *controls.port.lock().unwrap() = None;
        }
        let received = link.as_mut().map(PtyLink::receive).unwrap_or_default();
        core.scan(&controls, received, &mut out);
        for message in out.drain(..) {
            if let Some(link) = link.as_mut() {
                link.send(&message);
            }
        }
    }
}

// ANCHOR: mqtt_link
/// The MQTT node: the scan and the node's MQTT session (the firmware's code,
/// from `ch14-node-logic`) as two futures on one thread, with the same two
/// channels between them as on the board.
fn run_mqtt(
    config: SimConfig,
    controls: Arc<Controls>,
    broker: SocketAddr,
    app: String,
) {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("runtime");
    let inbox = Channel::<NoopRawMutex, HostMessage, 8>::new();
    let outbox = Channel::<NoopRawMutex, NodeMessage, 32>::new();
    let name = config.name.clone();
    let scan = async {
        let mut core = Core::new(&config);
        let mut ticker = tokio::time::interval(SCAN);
        let mut out = Vec::new();
        while !controls.stop.load(Ordering::Relaxed) {
            ticker.tick().await;
            let received = std::iter::from_fn(|| inbox.try_receive().ok());
            let received: Vec<_> = received.collect();
            core.scan(&controls, received, &mut out);
            for message in out.drain(..) {
                let _ = outbox.try_send(message);
            }
        }
    };
    let link = async {
        let (mut rx, mut tx) = ([0u8; 512], [0u8; 1024]);
        let mut session = mqtt::session(&name, &mut rx, &mut tx);
        loop {
            if !controls.unplugged.load(Ordering::Relaxed)
                && let Ok(stream) = tokio::net::TcpStream::connect(broker).await
            {
                let served = mqtt::serve(
                    &mut session,
                    FromTokio::new(stream),
                    &name,
                    &app,
                    &inbox,
                    &outbox,
                );
                let unplugged = async {
                    while !controls.unplugged.load(Ordering::Relaxed) {
                        tokio::time::sleep(Duration::from_millis(10)).await;
                    }
                };
                // Pulling the cable drops the socket without a goodbye: the
                // broker publishes the node's last will.
                tokio::select! {
                    _ = served => {}
                    _ = unplugged => {}
                }
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
    };
    runtime.block_on(async {
        tokio::select! {
            _ = scan => {}
            _ = link => {}
        }
    });
}
// ANCHOR_END: mqtt_link
