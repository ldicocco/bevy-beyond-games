//! # twin2-node-logic: the station node of the twin, version 2
//!
//! The twin's own node (Volume 2, Chapter 14) sits on one station of the
//! real line and measures what the twin's model predicts: the parts the
//! station finishes, with a light barrier on its good-part exit, and the time
//! it works, with the machine's "cycle running" contact. Its readings feed
//! the twin's `<station>.good_count` and `<station>.busy` in shadow mode
//! (Chapter 17). Chapter 19's node, which controls the robot cell, is built
//! the same way and runs against the twin.
//!
//! The node only measures: it has no outputs, and refuses every write. Like
//! Chapter 14's bench node, it sees its hardware through one trait,
//! [`NodeIo`], so the same logic runs in the firmware (`twin2-node`), in a
//! simulation on a computer (`twin2_protocols::node::sim`) and in tests.

#![no_std]
#![forbid(unsafe_code)]

#[cfg(test)]
extern crate std;

#[cfg(feature = "mqtt")]
pub mod mqtt;

use twin2_messages::heapless;
use twin2_messages::{
    Hello, HostMessage, NodeMessage, NodeName, PROTOCOL, Point, PointInfo, PointName,
    Quality, Reading, Refusal, Value,
};

// ANCHOR: points
/// The node's points, in the order its `Hello` declares them. None is
/// writable.
pub const BARRIER: Point = Point(0);
pub const PARTS: Point = Point(1);
pub const BUSY: Point = Point(2);

/// `barrier`: a part interrupts the exit light barrier (bool);
/// `parts`: good parts counted since boot (int); `busy`: the machine's
/// "cycle running" contact is closed (bool).
pub const POINTS: [&str; 3] = ["barrier", "parts", "busy"];
// ANCHOR_END: points

// ANCHOR: node_io
/// The station node's inputs, as wired. The firmware reads two pins, the
/// simulation a simulated station, a test a script.
pub trait NodeIo {
    /// The node's clock: microseconds since boot.
    fn now_us(&self) -> u64;
    /// The exit light barrier: `true` while a part interrupts the beam.
    fn barrier(&mut self) -> bool;
    /// The machine's "cycle running" contact: `true` while it works.
    fn busy(&mut self) -> bool;
}
// ANCHOR_END: node_io

/// Rules compiled into the node.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    /// An input change counts only once it has held this long.
    pub debounce_us: u64,
    /// Every point is reported at least this often.
    pub refresh_us: u64,
}

pub const LIMITS: Limits = Limits {
    debounce_us: 10_000,
    refresh_us: 1_000_000,
};

/// Accepts a new level of a bouncing input once it has held for a while,
/// and dates it to when it began (the same as Chapter 14's bench node).
#[derive(Clone, Copy, Debug)]
pub struct Debouncer {
    stable: bool,
    candidate: bool,
    since_us: u64,
}

impl Debouncer {
    pub const fn new(level: bool) -> Self {
        Self {
            stable: level,
            candidate: level,
            since_us: 0,
        }
    }

    /// Feeds one raw sample; returns the time the new level began when the
    /// debounced level changes.
    pub fn update(&mut self, raw: bool, now_us: u64, hold_us: u64) -> Option<u64> {
        if raw != self.candidate {
            self.candidate = raw;
            self.since_us = now_us;
        }
        if self.candidate != self.stable && now_us - self.since_us >= hold_us {
            self.stable = self.candidate;
            return Some(self.since_us);
        }
        None
    }

    pub fn level(&self) -> bool {
        self.stable
    }
}

/// The station node's state and logic.
pub struct StationNode {
    name: NodeName,
    limits: Limits,
    barrier: Debouncer,
    busy: Debouncer,
    parts: i32,
    next_refresh_us: u64,
    last_at_us: u64,
    said_hello: bool,
}

impl StationNode {
    /// A node named `name` (at most 16 bytes; longer names are cut).
    pub fn new(name: &str, limits: Limits) -> Self {
        let mut node_name = NodeName::new();
        for c in name.chars() {
            if node_name.push(c).is_err() {
                break;
            }
        }
        Self {
            name: node_name,
            limits,
            barrier: Debouncer::new(false),
            busy: Debouncer::new(false),
            parts: 0,
            next_refresh_us: 0,
            last_at_us: 0,
            said_hello: false,
        }
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn parts(&self) -> i32 {
        self.parts
    }

    /// The node's introduction: protocol, name, uptime and points.
    pub fn hello(&self, now_us: u64) -> NodeMessage {
        let mut points = heapless::Vec::new();
        for name in POINTS {
            let name = PointName::try_from(name).expect("point names are short");
            let _ = points.push(PointInfo {
                name,
                writable: false,
            });
        }
        NodeMessage::Hello(Hello {
            protocol: PROTOCOL,
            node: self.name.clone(),
            uptime_us: now_us,
            points,
        })
    }

    // ANCHOR: scan
    /// One scan: debounce both inputs, count a good part each time one
    /// leaves through the barrier, and report what changed, dated to when
    /// it began; every point at least once per refresh period.
    pub fn scan(&mut self, io: &mut impl NodeIo, out: &mut impl FnMut(NodeMessage)) {
        let now = io.now_us();
        if !self.said_hello {
            self.said_hello = true;
            out(self.hello(now));
        }
        let hold = self.limits.debounce_us;
        if let Some(edge_us) = self.busy.update(io.busy(), now, hold) {
            self.report(BUSY, edge_us, out);
        }
        if let Some(edge_us) = self.barrier.update(io.barrier(), now, hold) {
            self.report(BARRIER, edge_us, out);
            if self.barrier.level() {
                self.parts += 1;
                self.report(PARTS, edge_us, out);
            }
        }
        if now >= self.next_refresh_us {
            self.next_refresh_us = now + self.limits.refresh_us;
            self.report_all(now, out);
        }
    }
    // ANCHOR_END: scan

    /// A message from the application. The node measures only: a write is
    /// refused, a heartbeat changes nothing.
    pub fn receive(
        &mut self,
        message: HostMessage,
        io: &mut impl NodeIo,
        out: &mut impl FnMut(NodeMessage),
    ) {
        let now = io.now_us();
        match message {
            HostMessage::Describe => {
                out(self.hello(now));
                self.report_all(now, out);
            }
            HostMessage::Heartbeat { .. } => {}
            HostMessage::Write { seq, point, .. } => {
                let refused = match usize::from(point.0) < POINTS.len() {
                    true => Refusal::NotWritable,
                    false => Refusal::UnknownPoint,
                };
                out(NodeMessage::Ack {
                    seq,
                    refused: Some(refused),
                });
            }
        }
    }

    fn report_all(&mut self, now: u64, out: &mut impl FnMut(NodeMessage)) {
        for point in [BARRIER, PARTS, BUSY] {
            self.report(point, now, out);
        }
    }

    /// Sends the value of `point`, true since `at_us`, never stamped earlier
    /// than a reading already sent (a host would take that for a restart).
    fn report(&mut self, point: Point, at_us: u64, out: &mut impl FnMut(NodeMessage)) {
        let at_us = at_us.max(self.last_at_us);
        self.last_at_us = at_us;
        let value = match point {
            BARRIER => Value::Bool(self.barrier.level()),
            PARTS => Value::Int(self.parts),
            _ => Value::Bool(self.busy.level()),
        };
        out(NodeMessage::Reading(Reading {
            point,
            value,
            at_us,
            quality: Quality::Good,
        }));
    }
}

#[cfg(test)]
mod tests {
    use std::vec::Vec;

    use super::*;

    struct Station {
        now_us: u64,
        barrier: bool,
        busy: bool,
    }

    impl NodeIo for Station {
        fn now_us(&self) -> u64 {
            self.now_us
        }
        fn barrier(&mut self) -> bool {
            self.barrier
        }
        fn busy(&mut self) -> bool {
            self.busy
        }
    }

    fn run(
        node: &mut StationNode,
        io: &mut Station,
        until_us: u64,
        sent: &mut Vec<NodeMessage>,
    ) {
        while io.now_us < until_us {
            io.now_us += 2_000;
            node.scan(io, &mut |m| sent.push(m));
        }
    }

    fn values(sent: &[NodeMessage], point: Point) -> Vec<(Value, u64)> {
        let readings = sent.iter().filter_map(|m| match m {
            NodeMessage::Reading(r) if r.point == point => Some((r.value, r.at_us)),
            _ => None,
        });
        readings.collect()
    }

    #[test]
    fn a_cycle_is_measured_and_its_part_counted() {
        let mut node = StationNode::new("line1-mill", LIMITS);
        let mut io = Station {
            now_us: 0,
            barrier: false,
            busy: false,
        };
        let mut sent = Vec::new();
        run(&mut node, &mut io, 100_000, &mut sent);
        io.busy = true; // the cycle starts at 100 ms...
        run(&mut node, &mut io, 2_100_000, &mut sent);
        io.busy = false; // ...and ends at 2.1 s; the part leaves at 2.5 s
        run(&mut node, &mut io, 2_500_000, &mut sent);
        io.barrier = true;
        run(&mut node, &mut io, 2_800_000, &mut sent);
        io.barrier = false;
        run(&mut node, &mut io, 3_000_000, &mut sent);
        // Each change is seen at the next scan, 2 ms later, and dated there.
        let busy: Vec<_> = values(&sent, BUSY);
        assert!(busy.contains(&(Value::Bool(true), 102_000)));
        assert!(busy.contains(&(Value::Bool(false), 2_102_000)));
        assert!(values(&sent, PARTS).contains(&(Value::Int(1), 2_502_000)));
        assert!(matches!(sent[0], NodeMessage::Hello(_)));
    }

    #[test]
    fn every_write_is_refused() {
        let mut node = StationNode::new("n", LIMITS);
        let mut io = Station {
            now_us: 0,
            barrier: false,
            busy: false,
        };
        let mut sent = Vec::new();
        for (seq, point) in [(1, PARTS), (2, Point(7))] {
            let write = HostMessage::Write {
                seq,
                point,
                value: Value::Bool(true),
            };
            node.receive(write, &mut io, &mut |m| sent.push(m));
        }
        let refused = [Refusal::NotWritable, Refusal::UnknownPoint];
        for (message, why) in sent.iter().zip(refused) {
            assert!(
                matches!(message, NodeMessage::Ack { refused: Some(r), .. } if *r == why)
            );
        }
    }
}
