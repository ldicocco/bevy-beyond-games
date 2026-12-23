//! A controller in the loop (Volume 2, Chapter 19): an ESP32 that runs the
//! robot cell's control firmware, with its inputs written by the twin from
//! the simulated cell and its outputs taken as the cell's actuator
//! commands. To the twin it is one more client of the process image, like a
//! PLC over Modbus: a [`ProtocolServer`] whose writes the twin lets in only
//! for the actuators it names, behind the same watchdog.

use std::collections::{HashSet, VecDeque};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::io::AsyncReadExt;
use tokio::sync::watch;
use tokio::time::{Instant, interval, sleep_until, timeout_at};
use tokio_serial::{SerialPortBuilderExt, SerialStream};
use twin2_io::prelude::*;
use twin2_messages::frame::Deframer;
use twin2_messages::{self as wire, HostMessage, NodeMessage, PROTOCOL, Point};
use twin2_signals::prelude::*;

use super::FindPort;
use super::serial::send;
use crate::ProtocolServer;
use crate::image::{ClientRequest, Snapshot, Writes};

// ANCHOR: loop_map
/// Which of the twin's signals a controller in the loop reads and writes,
/// by the names of the node's points.
#[derive(Clone, Debug)]
pub struct LoopMap {
    /// The point that carries the switches as one word, and which tag each
    /// bit comes from.
    pub word: String,
    pub bits: Vec<(u8, String)>,
    /// Number inputs: point, and the tag whose reading it gets.
    pub numbers: Vec<(String, String)>,
    /// Outputs: point, and the actuator its value commands.
    pub outputs: Vec<(String, String)>,
}

impl LoopMap {
    /// The robot cell whose tags start with `prefix` (`cell`), for the
    /// firmware of `twin2-cell-logic`.
    pub fn cell(prefix: &str) -> Self {
        let tag = |name: &str| format!("{prefix}.{name}");
        let switches = [
            "part_at_pick",
            "place_occupied",
            "quill_up",
            "quill_down",
            "vacuum",
            "reset",
        ];
        Self {
            word: "inputs".to_string(),
            bits: (0..).zip(switches.map(tag)).collect(),
            numbers: vec![("arm_at".to_string(), tag("arm"))],
            outputs: ["arm", "quill", "vacuum"]
                .iter()
                .zip(["arm", "quill", "vacuum_valve"].map(tag))
                .map(|(point, tag)| (point.to_string(), tag))
                .collect(),
        }
    }

    /// The input points' values, from a snapshot of the process image: the
    /// word, then the numbers. A switch that is missing reads as off.
    pub fn inputs(&self, snapshot: &Snapshot) -> Vec<(String, wire::Value)> {
        let on = |tag: &str| {
            snapshot
                .get(tag)
                .is_some_and(|(_, point)| point.value == Value::Bool(true))
        };
        let word: i32 = self
            .bits
            .iter()
            .filter(|(_, tag)| on(tag))
            .map(|(bit, _)| 1 << bit)
            .sum();
        let mut values = vec![(self.word.clone(), wire::Value::Int(word))];
        for (point, tag) in &self.numbers {
            let number = snapshot
                .get(tag)
                .and_then(|(_, point)| point.value.as_number())
                .unwrap_or(0.0);
            values.push((point.clone(), wire::Value::Int(number.round() as i32)));
        }
        values
    }
}
// ANCHOR_END: loop_map

/// The round trips of the input writes, from the twin's `Write` to the
/// node's `Ack`: the link both ways, and the node's wait for its next scan.
/// A clone shares the measurements: the application keeps one and reads
/// what the driver measured.
#[derive(Clone, Default)]
pub struct RoundTrips(Arc<Mutex<RoundTripLog>>);

#[derive(Default)]
struct RoundTripLog {
    /// The session's writes that wait for their `Ack`, oldest first.
    pending: VecDeque<(u64, Instant)>,
    measured: Vec<Duration>,
    /// Writes that never got an `Ack`.
    unanswered: u64,
}

impl RoundTrips {
    /// A new session numbers its writes from 1 again.
    fn new_session(&self) {
        let mut log = self.0.lock().unwrap();
        log.unanswered += log.pending.len() as u64;
        log.pending.clear();
    }

    fn sent(&self, seq: u64) {
        let mut log = self.0.lock().unwrap();
        log.pending.push_back((seq, Instant::now()));
    }

    /// The node answers in order, so the writes before `seq` that still
    /// wait will get no answer.
    fn answered(&self, seq: u64) {
        let mut log = self.0.lock().unwrap();
        while let Some(&(sent, at)) = log.pending.front()
            && sent <= seq
        {
            log.pending.pop_front();
            if sent == seq {
                log.measured.push(at.elapsed());
            } else {
                log.unanswered += 1;
            }
        }
    }

    /// What was measured so far, or `None` before the first `Ack`.
    pub fn summary(&self) -> Option<RoundTripSummary> {
        let log = self.0.lock().unwrap();
        let mut measured = log.measured.clone();
        if measured.is_empty() {
            return None;
        }
        measured.sort();
        let at = |share: f64| measured[((measured.len() - 1) as f64 * share) as usize];
        Some(RoundTripSummary {
            answered: measured.len(),
            unanswered: log.unanswered,
            median: at(0.5),
            p99: at(0.99),
            max: at(1.0),
        })
    }
}

/// The round trips of a run, as [`RoundTrips::summary`] gives them.
#[derive(Clone, Copy, Debug)]
pub struct RoundTripSummary {
    pub answered: usize,
    pub unanswered: u64,
    pub median: Duration,
    pub p99: Duration,
    pub max: Duration,
}

impl std::fmt::Display for RoundTripSummary {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let ms = |d: Duration| d.as_secs_f64() * 1e3;
        write!(
            f,
            "{} writes, round trip {:.2} ms (median), {:.2} ms (99 %), {:.2} ms at most",
            self.answered,
            ms(self.median),
            ms(self.p99),
            ms(self.max)
        )?;
        if self.unanswered > 0 {
            write!(f, "; {} unanswered", self.unanswered)?;
        }
        Ok(())
    }
}

/// The twin's side of a controller in the loop, on a serial port.
pub struct NodeInTheLoop {
    find: FindPort,
    baud: u32,
    map: LoopMap,
    image: watch::Receiver<Arc<Snapshot>>,
    watchdog_s: Option<f64>,
    holding: HashSet<String>,
    round_trips: RoundTrips,
    /// The inputs are written again this often, even when nothing changed:
    /// the node trusts no input older than half a second of its own clock,
    /// which a simulated node runs faster than the wall's.
    refresh: Duration,
    /// This much silence from the node means it is gone.
    silence: Duration,
}

impl NodeInTheLoop {
    pub fn new(
        find: FindPort,
        baud: u32,
        map: LoopMap,
        image: watch::Receiver<Arc<Snapshot>>,
    ) -> Self {
        Self {
            find,
            baud,
            map,
            image,
            watchdog_s: None,
            holding: HashSet::new(),
            round_trips: RoundTrips::default(),
            refresh: Duration::from_millis(50),
            silence: Duration::from_secs(2),
        }
    }

    /// Puts the cell's actuators into their defined state when the node
    /// has said nothing for `seconds`.
    pub fn watchdog(mut self, seconds: f64) -> Self {
        self.watchdog_s = Some(seconds);
        self
    }

    /// Actuators that keep their last command when the watchdog trips.
    pub fn holding_on_watchdog(mut self, tags: HashSet<String>) -> Self {
        self.holding = tags;
        self
    }

    /// The round trips of the input writes, measured while the driver runs.
    pub fn round_trips(&self) -> RoundTrips {
        self.round_trips.clone()
    }
}

impl ProtocolServer for NodeInTheLoop {
    fn writes(&self) -> Writes {
        Writes::tags(self.map.outputs.iter().map(|(_, tag)| tag.clone()))
    }

    fn watchdog_s(&self) -> Option<f64> {
        self.watchdog_s
    }

    fn watchdog_holds(&self) -> HashSet<String> {
        self.holding.clone()
    }
}

/// An open port, and what the node's `Hello` said.
pub struct Connection {
    port: SerialStream,
    node: String,
    /// The node's uptime in its last `Hello`.
    uptime_us: u64,
    /// The node's points by index: name, and whether it is writable.
    points: Vec<(String, bool)>,
    deframer: Deframer<NodeMessage>,
    early: Vec<NodeMessage>,
}

// ANCHOR: check_hello
/// Takes a node into the loop only if it speaks this protocol, has every
/// point the map names, and lets the twin write its inputs. A node whose
/// inputs are not writable reads them from pins: it is wired to a real
/// cell, and the twin must not be its controller's world.
fn check_hello(
    map: &LoopMap,
    hello: &wire::Hello,
) -> Result<Vec<(String, bool)>, DriverError> {
    let node = hello.node.as_str();
    if hello.protocol != PROTOCOL {
        return Err(format!(
            "{node} speaks protocol {}, we speak {PROTOCOL}",
            hello.protocol
        )
        .into());
    }
    let points: Vec<(String, bool)> = hello
        .points
        .iter()
        .map(|p| (p.name.to_string(), p.writable))
        .collect();
    let find = |name: &str| points.iter().find(|(n, _)| n == name);
    let inputs = std::iter::once(&map.word).chain(map.numbers.iter().map(|(p, _)| p));
    for input in inputs {
        match find(input) {
            None => return Err(format!("{node} has no point `{input}`").into()),
            Some((_, false)) => {
                return Err(format!(
                    "{node} reads `{input}` from its pins: it is wired to a real \
                     cell, not to the twin, and stays out of the loop"
                )
                .into());
            }
            Some(_) => {}
        }
    }
    for (output, _) in &map.outputs {
        if find(output).is_none() {
            return Err(format!("{node} has no point `{output}`").into());
        }
    }
    Ok(points)
}
// ANCHOR_END: check_hello

impl Driver for NodeInTheLoop {
    type In = ClientRequest;
    type Out = ();
    type Connection = Connection;

    /// Opens the port, asks the node to introduce itself, and checks it.
    async fn connect(&mut self) -> Result<Connection, DriverError> {
        let path = (self.find)()?;
        let mut port = tokio_serial::new(&path, self.baud).open_native_async()?;
        send(&mut port, &HostMessage::Describe).await?;
        let mut deframer = Deframer::new();
        let mut received = Vec::new();
        let mut buf = [0u8; 256];
        let deadline = Instant::now() + Duration::from_secs(2);
        loop {
            let n = timeout_at(deadline, port.read(&mut buf))
                .await
                .map_err(|_| "no Hello from the node")??;
            if n == 0 {
                return Err("end of stream".into());
            }
            deframer.feed(&buf[..n], |m| received.extend(m.ok()));
            // Whatever the port held before the `Hello` is skipped.
            let mut messages = received
                .drain(..)
                .skip_while(|m| !matches!(m, NodeMessage::Hello(_)));
            if let Some(NodeMessage::Hello(hello)) = messages.next() {
                let early = messages.collect();
                let points = check_hello(&self.map, &hello)?;
                return Ok(Connection {
                    port,
                    node: hello.node.to_string(),
                    uptime_us: hello.uptime_us,
                    points,
                    deframer,
                    early,
                });
            }
        }
    }

    // ANCHOR: run
    /// Writes the node's inputs whenever they change, and at least every
    /// `refresh`; turns the outputs it reports into writes of the cell's
    /// actuators.
    async fn run(
        &mut self,
        mut connection: Connection,
        session: &mut Session<ClientRequest, ()>,
    ) -> Result<(), DriverError> {
        let point = |name: &str| {
            let index = connection.points.iter().position(|(n, _)| n == name)?;
            Some(Point(index as u8))
        };
        let inputs: Vec<(Point, String)> = std::iter::once(self.map.word.clone())
            .chain(self.map.numbers.iter().map(|(p, _)| p.clone()))
            .map(|name| (point(&name).expect("checked"), name))
            .collect();
        let outputs: Vec<(Point, String)> = self
            .map
            .outputs
            .iter()
            .map(|(name, tag)| (point(name).expect("checked"), tag.clone()))
            .collect();
        let mut received = std::mem::take(&mut connection.early);
        let mut buf = [0u8; 256];
        let mut sent: Vec<(String, wire::Value)> = Vec::new();
        let mut seq = 0u64;
        let mut refresh = interval(self.refresh);
        let mut deadline = Instant::now() + self.silence;
        let stopping = session.stopping();
        tokio::pin!(stopping);
        self.round_trips.new_session();
        loop {
            for message in received.drain(..) {
                match message {
                    NodeMessage::Reading(reading) => {
                        let tag = outputs.iter().find(|(p, _)| *p == reading.point);
                        if let Some((_, tag)) = tag {
                            let value = match reading.value {
                                wire::Value::Bool(b) => Value::Bool(b),
                                wire::Value::Int(i) => Value::Number(f64::from(i)),
                            };
                            let client = connection.node.clone();
                            let tag = tag.clone();
                            session
                                .send(ClientRequest::Write { tag, value, client })
                                .await?;
                        }
                    }
                    NodeMessage::Ack {
                        refused: Some(why), ..
                    } => {
                        return Err(
                            format!("the node refused an input: {why:?}").into()
                        );
                    }
                    // A node that boots while the twin connects sends its
                    // own `Hello`, then the answer to `Describe`: the same
                    // boot, as long as its clock did not start again.
                    NodeMessage::Hello(hello)
                        if hello.uptime_us >= connection.uptime_us =>
                    {
                        connection.uptime_us = hello.uptime_us;
                    }
                    NodeMessage::Hello(_) => return Err("the node restarted".into()),
                    NodeMessage::Ack { seq, .. } => self.round_trips.answered(seq),
                }
            }
            let write_all = tokio::select! {
                read = connection.port.read(&mut buf) => {
                    let n = read?;
                    if n == 0 {
                        return Err("end of stream".into());
                    }
                    deadline = Instant::now() + self.silence;
                    connection.deframer.feed(&buf[..n], |m| received.extend(m.ok()));
                    continue;
                }
                changed = self.image.changed() => {
                    changed?;
                    false
                }
                _ = refresh.tick() => true,
                _ = sleep_until(deadline) => return Err("node silent".into()),
                _ = &mut stopping => return Ok(()),
            };
            let values = self.map.inputs(&self.image.borrow());
            for (name, value) in &values {
                let changed = !sent.iter().any(|(n, v)| n == name && v == value);
                if !(changed || write_all) {
                    continue;
                }
                let (point, _) =
                    inputs.iter().find(|(_, n)| n == name).expect("mapped");
                seq += 1;
                let write = HostMessage::Write {
                    seq,
                    point: *point,
                    value: *value,
                };
                self.round_trips.sent(seq);
                send(&mut connection.port, &write).await?;
            }
            sent = values;
        }
    }
    // ANCHOR_END: run
}

#[cfg(test)]
mod tests {
    use super::*;
    use twin2_messages::heapless::Vec as HVec;
    use twin2_messages::{PointInfo, PointName};

    fn hello(writable_inputs: bool) -> wire::Hello {
        hello_with(
            &["inputs", "arm_at", "arm", "quill", "vacuum"],
            writable_inputs,
        )
    }

    /// A cell controller with these points, the first two its inputs.
    fn hello_with(names: &[&str], writable_inputs: bool) -> wire::Hello {
        let mut points = HVec::new();
        for (index, name) in names.iter().enumerate() {
            let name = PointName::try_from(*name).unwrap();
            let writable = index < 2 && writable_inputs;
            points.push(PointInfo { name, writable }).unwrap();
        }
        wire::Hello {
            protocol: PROTOCOL,
            node: "cell-ctl".try_into().unwrap(),
            uptime_us: 0,
            points,
        }
    }

    #[test]
    fn round_trips_count_the_writes_without_an_answer() {
        let trips = RoundTrips::default();
        assert!(trips.summary().is_none());
        (1..=3).for_each(|seq| trips.sent(seq));
        trips.answered(1);
        trips.answered(3);
        trips.sent(4);
        trips.new_session();
        trips.sent(1);
        trips.answered(1);
        let summary = trips.summary().unwrap();
        // 2 was skipped, 4 was in flight when the session ended.
        assert_eq!((summary.answered, summary.unanswered), (3, 2));
        assert!(summary.median <= summary.p99 && summary.p99 <= summary.max);
    }

    #[test]
    fn the_switches_pack_into_one_word() {
        use crate::image::{Layout, Point as ImagePoint, ServedSignal};
        let signals = [
            ("cell.arm", Value::Number(41.6)),
            ("cell.part_at_pick", Value::Bool(true)),
            ("cell.quill_down", Value::Bool(true)),
            ("cell.quill_up", Value::Bool(false)),
        ];
        let served = |&(tag, value): &(&str, Value)| ServedSignal {
            tag: tag.into(),
            equipment: "Cell".into(),
            kind: SignalKind::Sensor,
            value: value.kind(),
            unit: String::new(),
            address: String::new(),
            scale: 1.0,
            offset: 0.0,
        };
        let point = |value| ImagePoint {
            value,
            at_s: 0.0,
            quality: Quality::Good,
            command: None,
        };
        let snapshot = Snapshot {
            layout: Arc::new(Layout {
                version: 1,
                signals: signals.iter().map(served).collect(),
            }),
            points: signals.iter().map(|&(_, value)| point(value)).collect(),
            now_s: 0.0,
            step: 1,
            epoch: std::time::SystemTime::UNIX_EPOCH,
        };
        // part_at_pick is bit 0 and quill_down bit 3; the missing switches
        // read as off.
        let inputs = LoopMap::cell("cell").inputs(&snapshot);
        let expected = [
            ("inputs".to_string(), wire::Value::Int(0b1001)),
            ("arm_at".to_string(), wire::Value::Int(42)),
        ];
        assert_eq!(inputs, expected);
    }

    #[test]
    fn a_node_on_pins_stays_out_of_the_loop() {
        let map = LoopMap::cell("cell");
        assert!(check_hello(&map, &hello(true)).is_ok());
        let refused = check_hello(&map, &hello(false)).unwrap_err().to_string();
        assert!(refused.contains("from its pins"), "{refused}");
    }

    #[test]
    fn a_node_without_a_point_or_in_another_protocol_is_refused() {
        let map = LoopMap::cell("cell");
        let without_vacuum = hello_with(&["inputs", "arm_at", "arm", "quill"], true);
        let refused = check_hello(&map, &without_vacuum).unwrap_err().to_string();
        assert_eq!(refused, "cell-ctl has no point `vacuum`");
        let other = wire::Hello {
            protocol: PROTOCOL + 1,
            ..hello(true)
        };
        let refused = check_hello(&map, &other).unwrap_err().to_string();
        assert!(refused.contains("speaks protocol"), "{refused}");
    }
}
