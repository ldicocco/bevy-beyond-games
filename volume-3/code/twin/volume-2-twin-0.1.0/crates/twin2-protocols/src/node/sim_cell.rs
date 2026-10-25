//! The robot cell's controller on the computer (Volume 2, Chapter 19): the
//! logic of `twin2-cell-logic`, the firmware's own, in the loop, behind a
//! pseudo-terminal, as the ESP32 would be behind its USB port. For readers
//! without a board, and for tests: software in the loop.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use twin2_cell_logic::{Cause, CellNode, LoopIo, Step};
use twin2_messages::{HostMessage, NodeMessage};

use super::FindPort;

/// The node scans every 2 ms of wall time, as the firmware does.
const SCAN: Duration = Duration::from_millis(2);

#[derive(Default)]
struct Shared {
    port: Mutex<Option<String>>,
    stop: AtomicBool,
    /// A hung board: it neither scans nor talks.
    silent: AtomicBool,
    /// The sequence's step and counts, for whoever watches.
    status: Mutex<Option<CellStatus>>,
}

/// What the simulated controller is doing: its step, why it stopped if it
/// did, and the parts it has picked and placed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CellStatus {
    pub step: Step,
    pub cause: Option<Cause>,
    pub picked: u32,
    pub placed: u32,
}

// ANCHOR: sim_cell_node
/// The cell's controller on a thread of its own. Dropping it stops it: to
/// the twin, a controller that falls silent.
pub struct SimCellNode {
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
}

impl SimCellNode {
    /// A controller named `name`, whose clock runs `speed` times faster
    /// than the wall clock, like a twin served at `--speed`.
    pub fn start(name: &str, speed: f64) -> Self {
        let shared = Arc::new(Shared::default());
        let node = shared.clone();
        let name = name.to_string();
        let thread = std::thread::spawn(move || run_pty(&name, speed, &node));
        let started = Self {
            shared,
            thread: Some(thread),
        };
        let deadline = Instant::now() + Duration::from_secs(2);
        while started.port().is_none() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(1));
        }
        started
    }

    /// The path of the node's pseudo-terminal.
    pub fn port(&self) -> Option<String> {
        self.shared.port.lock().unwrap().clone()
    }

    /// Finds the port for `NodeInTheLoop`, as `find_esp32` finds a board.
    pub fn find_port(&self) -> FindPort {
        let shared = self.shared.clone();
        Box::new(move || {
            let port = shared.port.lock().unwrap().clone();
            port.ok_or_else(|| "the simulated controller has no port".into())
        })
    }

    /// The sequence's step, and the parts it has picked and placed.
    pub fn status(&self) -> Option<CellStatus> {
        *self.shared.status.lock().unwrap()
    }

    /// A switch that hangs the controller (`true`) and lets it run again,
    /// for fault drills: a hung board neither scans nor talks.
    pub fn silence_switch(&self) -> impl Fn(bool) + Send + Sync + 'static {
        let shared = self.shared.clone();
        move |silent| shared.silent.store(silent, Ordering::Relaxed)
    }
}
// ANCHOR_END: sim_cell_node

impl Drop for SimCellNode {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

#[cfg(unix)]
fn run_pty(name: &str, speed: f64, shared: &Shared) {
    use std::io::{Read, Write};

    use serialport::{SerialPort, TTYPort};
    use twin2_messages::frame::{self, Deframer, MAX_FRAME};

    let Ok((mut port, other_end)) = TTYPort::pair() else {
        return;
    };
    if port.set_timeout(Duration::ZERO).is_err() {
        return;
    }
    *shared.port.lock().unwrap() = other_end.name();
    drop(other_end);
    // As the firmware does at boot: a zero ends whatever came before.
    let _ = port.write_all(&[0]);
    let mut deframer = Deframer::<HostMessage>::new();
    let mut node = CellNode::new(name);
    let mut io = LoopIo::default();
    let started = Instant::now();
    let mut next = Instant::now();
    let mut buf = [0u8; 256];
    while !shared.stop.load(Ordering::Relaxed) {
        next += SCAN;
        std::thread::sleep(next.saturating_duration_since(Instant::now()));
        if shared.silent.load(Ordering::Relaxed) {
            continue;
        }
        io.now_us = (started.elapsed().as_secs_f64() * speed * 1e6) as u64;
        let mut out: Vec<NodeMessage> = Vec::new();
        while let Ok(n) = port.read(&mut buf) {
            if n == 0 {
                break;
            }
            let mut received = Vec::new();
            deframer.feed(&buf[..n], |m| received.extend(m.ok()));
            for message in received {
                node.receive(message, &mut io, &mut |m| out.push(m));
            }
        }
        node.scan(&mut io, &mut |m| out.push(m));
        let sequence = node.sequence();
        *shared.status.lock().unwrap() = Some(CellStatus {
            step: sequence.step,
            cause: sequence.cause,
            picked: sequence.picked,
            placed: sequence.placed,
        });
        for message in out {
            let mut frame_buf = [0u8; MAX_FRAME];
            if let Ok(bytes) = frame::encode(&message, &mut frame_buf) {
                let _ = port.write_all(bytes);
            }
        }
    }
}

#[cfg(not(unix))]
fn run_pty(_name: &str, _speed: f64, _shared: &Shared) {
    // Pseudo-terminals are a Unix device: on Windows, run the controller on
    // a board.
}
