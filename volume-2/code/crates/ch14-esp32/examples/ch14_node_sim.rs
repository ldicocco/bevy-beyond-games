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
use ch14_esp32::story::{Story, application, secs};
use ch14_node_logic::{LIMITS, Node};
use twin2_messages::HostMessage;

const SEED: u64 = 14;
const STEP_US: u64 = 2_000;
const END_US: u64 = 16_000_000;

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
