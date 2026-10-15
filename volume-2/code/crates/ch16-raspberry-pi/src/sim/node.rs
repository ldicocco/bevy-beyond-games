//! A simulated node: Chapter 14's node logic and its MQTT session, the code
//! the firmware runs, on a thread of the computer, against the simulated
//! bench. Adapted from Chapter 14's `ch14-esp32/src/sim/mod.rs` (MQTT link
//! only).

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use ch14_node_logic::{Interlock, LIMITS, Node, mqtt};
use embassy_sync::blocking_mutex::raw::NoopRawMutex;
use embassy_sync::channel::Channel;
use embedded_io_adapters::tokio_1::FromTokio;
use twin2_messages::{HostMessage, NodeMessage};

use super::bench::SimIo;

/// The node scans every 2 ms, as the firmware does.
const SCAN: Duration = Duration::from_millis(2);

#[derive(Clone, Debug)]
pub struct SimNodeConfig {
    /// The node's name, such as `bench-1`.
    pub name: String,
    pub seed: u64,
    /// The broker, as `host:port`.
    pub broker: String,
    /// The application whose heartbeat the node watches.
    pub app: String,
    /// Print what the node does on its own (`node: ...`).
    pub verbose: bool,
    /// The time printed lines count from.
    pub epoch: Instant,
}

/// The bench's controls, shared with the node's thread.
#[derive(Default)]
struct Controls {
    unplugged: AtomicBool,
    runaway: AtomicBool,
    restart: AtomicBool,
    stop: AtomicBool,
}

// ANCHOR: sim_node
/// A simulated node on its own thread. Dropping the handle stops it.
pub struct SimNode {
    controls: Arc<Controls>,
    thread: Option<JoinHandle<()>>,
}

impl SimNode {
    pub fn start(config: SimNodeConfig) -> Self {
        let controls = Arc::new(Controls::default());
        let shared = controls.clone();
        let thread = std::thread::spawn(move || run(config, shared));
        Self {
            controls,
            thread: Some(thread),
        }
    }

    /// Pulls the node's network cable, or plugs it back in.
    pub fn set_cable(&self, plugged: bool) {
        self.controls.unplugged.store(!plugged, Ordering::Relaxed);
    }

    /// Makes the heated plate run away while the relay is on: a thermostat
    /// that failed.
    pub fn set_runaway(&self, runaway: bool) {
        self.controls.runaway.store(runaway, Ordering::Relaxed);
    }

    /// Presses the node's reset button: a new boot, a new clock.
    pub fn restart(&self) {
        self.controls.restart.store(true, Ordering::Relaxed);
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

/// The node's state that does not depend on the link.
struct Core {
    name: String,
    node: Node,
    io: SimIo,
    start: Instant,
    config: SimNodeConfig,
    relay: bool,
}

impl Core {
    fn scan(
        &mut self,
        controls: &Controls,
        received: Vec<HostMessage>,
    ) -> Vec<NodeMessage> {
        if controls.restart.swap(false, Ordering::Relaxed) {
            self.node = Node::new(&self.name, LIMITS);
            self.io.restart_clock();
            self.relay = false;
            self.say("reset: a new boot, relay off");
        }
        self.io.bench.runaway = controls.runaway.load(Ordering::Relaxed);
        self.io.advance(self.start.elapsed().as_micros() as u64);
        let mut out = Vec::new();
        let mut send = |message| out.push(message);
        for message in received {
            self.node.receive(message, &mut self.io, &mut send);
        }
        self.node.scan(&mut self.io, &mut send);
        let (relay, interlock) = (self.node.relay_on(), self.node.interlock());
        if relay != self.relay {
            self.relay = relay;
            let plate = self.io.bench.plate_c;
            match (relay, interlock) {
                (true, _) => self.say(&format!("relay on at {plate:.1} degC")),
                (false, Interlock::None) => self.say("relay off"),
                (false, why) => self
                    .say(&format!("relay off at {plate:.1} degC: {}", why.describe())),
            }
        }
        out
    }

    fn say(&self, what: &str) {
        if self.config.verbose {
            let t = self.config.epoch.elapsed().as_secs_f64();
            println!("{t:5.2}  node: {what}");
        }
    }
}

/// The scan and the node's MQTT session (from `ch14-node-logic`) as two
/// futures on one thread, with the board's two channels between them.
fn run(config: SimNodeConfig, controls: Arc<Controls>) {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("runtime");
    let inbox = Channel::<NoopRawMutex, HostMessage, 8>::new();
    let outbox = Channel::<NoopRawMutex, NodeMessage, 32>::new();
    let name = config.name.clone();
    let app = config.app.clone();
    let broker = config.broker.clone();
    let scan = async {
        let mut core = Core {
            name: config.name.clone(),
            node: Node::new(&config.name, LIMITS),
            io: SimIo::new(config.seed),
            start: Instant::now(),
            config: config.clone(),
            relay: false,
        };
        let mut ticker = tokio::time::interval(SCAN);
        while !controls.stop.load(Ordering::Relaxed) {
            ticker.tick().await;
            let received: Vec<_> =
                std::iter::from_fn(|| inbox.try_receive().ok()).collect();
            for message in core.scan(&controls, received) {
                let _ = outbox.try_send(message);
            }
        }
    };
    let link = async {
        let (mut rx, mut tx) = ([0u8; 512], [0u8; 1024]);
        let mut session = mqtt::session(&name, &mut rx, &mut tx);
        loop {
            if !controls.unplugged.load(Ordering::Relaxed)
                && let Ok(stream) = tokio::net::TcpStream::connect(&broker).await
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
