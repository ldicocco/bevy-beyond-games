// harness: headless
//! The node's logic on the computer: the firmware's `ch14-node-logic`, on
//! the simulated bench, in simulated time, with a scripted application.
//!
//! No link and no threads: the program calls the node as the firmware's
//! scan task does, every 2 ms of simulated time, and hands it the
//! application's messages directly. It shows one frame on the wire, the
//! parts the barrier counts, and the node keeping itself safe: the relay
//! drops when the heartbeats stop and when the plate overheats, and a write
//! that would break the rules is refused.
//!
//! With `--serve`, it instead runs the simulated node in real time on a
//! pseudo-terminal until you stop it, and prints the port's path, for
//! `ch14_serial_node --pty PATH` or your own tools.
//!
//! Run with: `cargo run -p ch14-esp32 --example ch14_node_sim`

use ch14_esp32::sim::{SimConfig, SimIo, SimNode};
use ch14_node_logic::{
    INTERLOCK, Interlock, LIMITS, Node, PARTS, POINTS, RELAY, TEMPERATURE,
};
use twin2_messages::frame::{self, Deframer, MAX_FRAME};
use twin2_messages::{HostMessage, NodeMessage, Quality, Value};

const SEED: u64 = 14;
const STEP_US: u64 = 2_000;
const END_US: u64 = 16_000_000;

// ANCHOR: script
/// The application's side, in simulated time: heartbeats every 250 ms
/// except between 5 and 7 s, and three writes to the relay.
fn application(t_us: u64) -> Vec<HostMessage> {
    let mut messages = Vec::new();
    let silent = (5_000_000..7_000_000).contains(&t_us);
    if t_us.is_multiple_of(250_000) && !silent {
        messages.push(HostMessage::Heartbeat {
            seq: t_us / 250_000,
        });
    }
    let relay_on = |seq| HostMessage::Write {
        seq,
        point: RELAY,
        value: Value::Bool(true),
    };
    match t_us {
        1_500_000 => messages.push(relay_on(1)),
        7_500_000 => messages.push(relay_on(2)),
        14_500_000 => messages.push(relay_on(3)),
        _ => {}
    }
    messages
}
// ANCHOR_END: script

fn main() {
    if std::env::args().any(|a| a == "--serve") {
        serve();
        return;
    }
    // ANCHOR: run
    let mut io = SimIo::new(SEED);
    let mut node = Node::new("bench-1", LIMITS);
    let mut story = Story::default();
    let mut sent = Vec::new();
    for step in 0..=END_US / STEP_US {
        let t_us = step * STEP_US;
        io.advance(t_us);
        if t_us == 8_000_000 {
            io.bench.runaway = true;
            println!("{:7.3}  bench: the heater's thermostat fails", secs(t_us));
        }
        for message in application(t_us) {
            if let HostMessage::Write { seq, value, .. } = message {
                println!("{:7.3}  app:   write {seq}: relay := {value:?}", secs(t_us));
            }
            node.receive(message, &mut io, &mut |m| sent.push(m));
        }
        node.scan(&mut io, &mut |m| sent.push(m));
        for message in sent.drain(..) {
            story.tell(&message, t_us);
        }
    }
    println!("{:7.3}  done: {} parts counted", secs(END_US), node.parts());
    // ANCHOR_END: run
}

fn secs(t_us: u64) -> f64 {
    t_us as f64 / 1e6
}

/// Prints the node's messages that tell the story: its Hello, one frame on
/// the wire, and the changes of the parts count, the relay and the
/// interlock, with its answers. The refreshes, which repeat values, are not
/// printed.
#[derive(Default)]
struct Story {
    last: [Option<Value>; POINTS.len()],
    temp_c: f64,
    shown_frame: bool,
}

impl Story {
    fn tell(&mut self, message: &NodeMessage, t_us: u64) {
        let t = secs(t_us);
        let reading = match message {
            NodeMessage::Hello(hello) => {
                let points: Vec<&str> =
                    hello.points.iter().map(|p| p.name.as_str()).collect();
                println!(
                    "{t:7.3}  node:  hello, protocol {}, {}",
                    hello.protocol, hello.node
                );
                println!("         points: {}", points.join(" "));
                return;
            }
            NodeMessage::Ack { seq, refused: None } => {
                println!("{t:7.3}  node:  ack {seq}: done");
                return;
            }
            NodeMessage::Ack {
                seq,
                refused: Some(why),
            } => {
                println!("{t:7.3}  node:  ack {seq}: refused, {why:?}");
                return;
            }
            NodeMessage::Reading(reading) => reading,
        };
        if reading.point == TEMPERATURE
            && let Value::Int(milli) = reading.value
        {
            self.temp_c = f64::from(milli) / 1000.0;
            if !self.shown_frame && reading.quality == Quality::Good {
                self.shown_frame = true;
                show_frame(message);
            }
        }
        let index = usize::from(reading.point.0);
        let changed = match self.last[index] {
            Some(last) => last != reading.value,
            None => reading.point == INTERLOCK, // why the relay starts off
        };
        self.last[index] = Some(reading.value);
        if !changed {
            return;
        }
        match (reading.point, reading.value) {
            (PARTS, Value::Int(n)) => {
                println!(
                    "{t:7.3}  node:  part {n}, the barrier settled at {:.3} s",
                    secs(reading.at_us)
                );
            }
            (RELAY, Value::Bool(on)) => {
                let state = if on { "on" } else { "off" };
                println!("{t:7.3}  node:  relay {state} at {:.1} degC", self.temp_c);
            }
            (INTERLOCK, Value::Int(code)) => {
                let interlock = Interlock::from_code(code).unwrap();
                println!("{t:7.3}  node:  interlock: {}", interlock.describe());
            }
            _ => {}
        }
    }
}

/// One message as the node sends it on the serial link, and back.
fn show_frame(message: &NodeMessage) {
    let mut buf = [0u8; MAX_FRAME];
    let bytes = frame::encode(message, &mut buf).unwrap();
    let hex: Vec<String> = bytes.iter().map(|b| format!("{b:02x}")).collect();
    println!("         frame: {} ({} bytes)", hex.join(" "), bytes.len());
    let mut decoded = None;
    Deframer::<NodeMessage>::new().feed(bytes, |m| decoded = m.ok());
    if let Some(NodeMessage::Reading(r)) = decoded {
        let (point, value, at, quality) = (r.point.0, r.value, r.at_us, r.quality);
        println!("         decoded: point {point}, {value:?} at {at} us, {quality:?}");
    }
}

/// The simulated node in real time, on a pseudo-terminal, until Ctrl-C.
fn serve() {
    let node = SimNode::start(SimConfig::default());
    match node.port() {
        Some(port) => {
            println!("bench-1 on {port}: run `ch14_serial_node --pty {port}`")
        }
        None => println!("no pseudo-terminal"),
    }
    loop {
        std::thread::park();
    }
}
