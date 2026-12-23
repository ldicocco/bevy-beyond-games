//! The gateway's translation, without any networking: from Chapter 14's
//! node messages (`postcard`, raw integers, the node's clock) to Chapter 13's
//! JSON values (engineering units, wall-clock time, a quality).
//!
//! The program around it (`examples/ch16_gateway.rs`) moves the bytes; this
//! type decides what to publish, so the decisions can be tested on their own.

use std::collections::{BTreeSet, HashMap};

use twin2_messages::{Quality as WireQuality, Value as WireValue, topics};

use crate::clock::DeviceClock;
use crate::json::{Json, ValueMessage, value_topic};
use crate::node::{NodeEvent, decode};
use crate::tags::TagMap;

/// One message to publish.
#[derive(Clone, Debug, PartialEq)]
pub struct Outgoing {
    pub topic: String,
    pub payload: Vec<u8>,
}

/// What one incoming publication led to.
#[derive(Debug, Default)]
pub struct Handled {
    pub publish: Vec<Outgoing>,
    /// Something worth a line in the log.
    pub note: Option<String>,
}

// ANCHOR: gateway
/// Follows the nodes named in a tag map and translates their readings.
pub struct Gateway {
    tags: TagMap,
    root: String,
    /// One clock per node: each node counts from its own boot.
    clocks: HashMap<String, DeviceClock>,
    /// Nodes whose `Hello` arrived in this session.
    introduced: BTreeSet<String>,
    /// The last message published for each tag, to mark it bad when its
    /// node goes away.
    last: HashMap<String, (String, ValueMessage)>,
}
// ANCHOR_END: gateway

impl Gateway {
    /// A gateway for the nodes of `tags` (addresses `<node>/<point>`),
    /// publishing under `root` (Chapter 13's `plant`).
    pub fn new(tags: TagMap, root: impl Into<String>) -> Self {
        Self {
            tags,
            root: root.into(),
            clocks: HashMap::new(),
            introduced: BTreeSet::new(),
            last: HashMap::new(),
        }
    }

    /// The nodes the tag map names.
    pub fn nodes(&self) -> BTreeSet<String> {
        let addresses = self.tags.rows().iter().map(|row| row.address.as_str());
        addresses
            .filter_map(|a| a.split_once('/').map(|(node, _)| node.to_string()))
            .collect()
    }

    /// The topic filters to subscribe to: each node's status and its own
    /// topics.
    pub fn subscriptions(&self) -> Vec<String> {
        let nodes = self.nodes().into_iter();
        nodes
            .flat_map(|n| [topics::status(&n).to_string(), topics::all(&n).to_string()])
            .collect()
    }

    // ANCHOR: handle
    /// Handles one publication that arrived at `arrived_s` (seconds since the
    /// Unix epoch, from the gateway's clock).
    pub fn handle(&mut self, topic: &str, payload: &[u8], arrived_s: f64) -> Handled {
        match decode(topic, payload) {
            NodeEvent::Reading {
                node,
                point,
                reading,
            } => {
                let address = format!("{node}/{point}");
                let Some(row) = self.tags.by_address(&address) else {
                    return Handled::default(); // a point the plant does not use
                };
                let clock = self.clocks.entry(node).or_default();
                let at_s = clock.map(reading.at_us as f64 / 1e6, arrived_s);
                let message = ValueMessage {
                    value: match reading.value {
                        WireValue::Bool(b) => Json::Bool(b),
                        WireValue::Int(raw) => {
                            Json::Number(row.engineering(f64::from(raw)))
                        }
                    },
                    time: (at_s * 1000.0).round() as i64,
                    quality: match reading.quality {
                        WireQuality::Good => "good",
                        WireQuality::Uncertain => "uncertain (device)",
                        WireQuality::Bad => "bad (device)",
                    }
                    .into(),
                };
                let topic = value_topic(&self.root, &row.tag);
                self.last
                    .insert(row.tag.clone(), (topic.clone(), message.clone()));
                Handled {
                    publish: vec![json(topic, &message)],
                    note: None,
                }
            }
            NodeEvent::Hello { node, hello } => {
                // A node describes itself when it boots and after every
                // reconnect; only an uptime shorter than the time it already
                // reported means a new boot, and a new clock.
                let uptime_s = hello.uptime_us as f64 / 1e6;
                let clock = self.clocks.entry(node.clone()).or_default();
                let note = if self.introduced.insert(node.clone()) {
                    let points = hello.points.len();
                    Some(format!(
                        "{node}: protocol {}, {points} points",
                        hello.protocol
                    ))
                } else if uptime_s < clock.last_device_s() {
                    clock.reset();
                    Some(format!("{node} restarted: its clock is learned again"))
                } else {
                    None
                };
                Handled {
                    publish: Vec::new(),
                    note,
                }
            }
            NodeEvent::Status {
                node,
                online: false,
            } => self.node_gone(&node),
            NodeEvent::Status { node, online: true } => Handled {
                publish: Vec::new(),
                note: Some(format!("{node} is online")),
            },
            NodeEvent::WrongProtocol { node, protocol } => Handled {
                publish: Vec::new(),
                note: Some(format!("{node} speaks protocol {protocol}: ignored")),
            },
            NodeEvent::Other => Handled::default(),
        }
    }
    // ANCHOR_END: handle

    // ANCHOR: node_gone
    /// The node's last will: its values stay as they were, with their time,
    /// and say that nobody measures them any more.
    fn node_gone(&mut self, node: &str) -> Handled {
        let prefix = format!("{node}/");
        let mut publish = Vec::new();
        for row in self.tags.rows() {
            if !row.address.starts_with(&prefix) {
                continue;
            }
            if let Some((topic, message)) = self.last.get_mut(&row.tag) {
                message.quality = "bad (link lost)".into();
                publish.push(json(topic.clone(), message));
            }
        }
        let n = publish.len();
        let s = if n == 1 { "" } else { "s" };
        let note = format!("{node} is offline: {n} value{s} marked bad");
        Handled {
            publish,
            note: Some(note),
        }
    }
    // ANCHOR_END: node_gone
}

fn json(topic: String, message: &ValueMessage) -> Outgoing {
    Outgoing {
        topic,
        payload: serde_json::to_vec(message).expect("JSON"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use twin2_messages::{NodeMessage, Point, Reading};

    fn reading(point: u8, value: WireValue, at_us: u64) -> Vec<u8> {
        let reading = Reading {
            point: Point(point),
            value,
            at_us,
            quality: WireQuality::Good,
        };
        postcard::to_stdvec(&NodeMessage::Reading(reading)).unwrap()
    }

    #[test]
    fn readings_become_scaled_dated_json() {
        let mut gateway =
            Gateway::new(TagMap::parse(crate::BENCH_TAGS).unwrap(), "plant");
        assert_eq!(
            gateway.subscriptions(),
            ["plant/status/bench-1", "plant/bench-1/#"]
        );
        // Node time 2 s, arrived at Unix time 1000.01 s.
        let bytes = reading(2, WireValue::Int(21_500), 2_000_000);
        let handled = gateway.handle("plant/bench-1/temp", &bytes, 1000.01);
        assert_eq!(handled.publish[0].topic, "plant/bench/temp");
        assert_eq!(
            String::from_utf8(handled.publish[0].payload.clone()).unwrap(),
            r#"{"value":21.5,"time":1000010,"quality":"good"}"#
        );
        // The last will: the value stays, its quality says the node is gone.
        let handled = gateway.handle("plant/status/bench-1", b"offline", 1001.0);
        assert_eq!(
            handled.note.as_deref(),
            Some("bench-1 is offline: 1 value marked bad")
        );
        assert_eq!(
            String::from_utf8(handled.publish[0].payload.clone()).unwrap(),
            r#"{"value":21.5,"time":1000010,"quality":"bad (link lost)"}"#
        );
        // Points the tag map does not name are not published.
        let handled = gateway.handle("plant/bench-2/temp", &bytes, 1002.0);
        assert!(handled.publish.is_empty());
    }

    fn hello(uptime_us: u64, protocol: u16) -> Vec<u8> {
        let node = ch14_node_logic::Node::new("bench-1", ch14_node_logic::LIMITS);
        let mut message = node.hello(uptime_us);
        if let NodeMessage::Hello(hello) = &mut message {
            hello.protocol = protocol;
        }
        postcard::to_stdvec(&message).unwrap()
    }

    #[test]
    fn only_a_shorter_uptime_means_a_new_clock() {
        let mut gateway =
            Gateway::new(TagMap::parse(crate::BENCH_TAGS).unwrap(), "plant");
        let mut note = |topic: &str, payload: &[u8], arrived_s: f64| {
            let handled = gateway.handle(topic, payload, arrived_s);
            (handled.note, handled.publish)
        };
        let protocol = twin2_messages::PROTOCOL;
        let (first, publish) = note("plant/bench-1/hello", &hello(10, protocol), 999.0);
        assert_eq!(first.as_deref(), Some("bench-1: protocol 1, 6 points"));
        assert!(publish.is_empty());
        let temp = reading(2, WireValue::Int(21_500), 2_000_000);
        note("plant/bench-1/temp", &temp, 1000.01);
        // A reconnect: the node's Hello again, with a longer uptime.
        let (again, _) =
            note("plant/bench-1/hello", &hello(3_000_000, protocol), 1001.0);
        assert_eq!(again, None);
        // A reset: a shorter uptime. The next reading, 2.5 s after the new
        // boot, is dated by a new offset, not by the old one.
        let (reset, _) = note("plant/bench-1/hello", &hello(500_000, protocol), 2000.0);
        assert_eq!(
            reset.as_deref(),
            Some("bench-1 restarted: its clock is learned again")
        );
        let temp = reading(2, WireValue::Int(21_500), 2_500_000);
        let (_, publish) = note("plant/bench-1/temp", &temp, 2002.0);
        assert_eq!(
            String::from_utf8(publish[0].payload.clone()).unwrap(),
            r#"{"value":21.5,"time":2002000,"quality":"good"}"#
        );
    }

    #[test]
    fn each_node_has_its_values_and_its_clock() {
        // Two nodes, the name of one a prefix of the other's.
        let text = "tag,unit,address,scale\n\
                    one.temp,degC,bench-1/temp,0.001\n\
                    ten.temp,degC,bench-10/temp,0.001\n";
        let mut gateway = Gateway::new(TagMap::parse(text).unwrap(), "plant");
        assert_eq!(
            gateway.subscriptions(),
            [
                "plant/status/bench-1",
                "plant/bench-1/#",
                "plant/status/bench-10",
                "plant/bench-10/#"
            ]
        );
        // Both arrive at 10 s: bench-1 booted 9 s earlier, bench-10 5 s.
        let early = reading(2, WireValue::Int(21_500), 1_000_000);
        gateway.handle("plant/bench-1/temp", &early, 10.0);
        let later = reading(2, WireValue::Int(22_000), 5_000_000);
        gateway.handle("plant/bench-10/temp", &later, 10.0);
        // The last will of bench-1 marks its value only.
        let gone = gateway.handle("plant/status/bench-1", b"offline", 11.0);
        let topics: Vec<&str> = gone.publish.iter().map(|o| o.topic.as_str()).collect();
        assert_eq!(topics, ["plant/one/temp"]);
        // A late reading of bench-1 is dated by its own clock's offset (9 s),
        // not by the other node's.
        let late = reading(2, WireValue::Int(21_500), 2_000_000);
        let handled = gateway.handle("plant/bench-1/temp", &late, 20.0);
        assert_eq!(
            String::from_utf8(handled.publish[0].payload.clone()).unwrap(),
            r#"{"value":21.5,"time":11000,"quality":"good"}"#
        );
    }

    #[test]
    fn statuses_and_strangers_are_noted() {
        let mut gateway =
            Gateway::new(TagMap::parse(crate::BENCH_TAGS).unwrap(), "plant");
        let online = gateway.handle("plant/status/bench-1", b"online", 1.0);
        assert_eq!(online.note.as_deref(), Some("bench-1 is online"));
        let newer = hello(10, twin2_messages::PROTOCOL + 1);
        let refused = gateway.handle("plant/bench-1/hello", &newer, 2.0);
        assert_eq!(
            refused.note.as_deref(),
            Some("bench-1 speaks protocol 2: ignored")
        );
        // Gone before it published anything: nothing to mark bad.
        let gone = gateway.handle("plant/status/bench-1", b"offline", 3.0);
        assert!(gone.publish.is_empty());
        assert_eq!(
            gone.note.as_deref(),
            Some("bench-1 is offline: 0 values marked bad")
        );
    }
}
