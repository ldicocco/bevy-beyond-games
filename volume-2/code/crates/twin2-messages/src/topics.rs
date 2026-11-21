//! Messages over MQTT: one topic per node and point.
//!
//! ```text
//! plant/status/<node>       node -> app   "online", or "offline" (its last will); retained
//! plant/heartbeat/<app>     app -> nodes  a counter, as text
//! plant/<node>/<point>      node -> app   NodeMessage::Reading of that point
//! plant/<node>/<point>/set  app -> node   HostMessage::Write to that point
//! plant/<node>/hello        node -> app   NodeMessage::Hello; retained
//! plant/<node>/ack          node -> app   NodeMessage::Ack
//! plant/<node>/describe     app -> node   HostMessage::Describe
//! ```
//!
//! The first two follow the plant's conventions for every MQTT participant
//! (Chapter 13): `status` and `heartbeat` are reserved at the first level,
//! and a node watches the heartbeat of the application that controls it.
//! Payloads are `postcard` messages without COBS (MQTT keeps message
//! boundaries itself), except the status and the heartbeat, which are text
//! that any MQTT tool shows. `hello`, `ack` and `describe` are reserved: no
//! point may have these names.

use core::fmt::Write;

use heapless::String;

/// The first level of every topic.
pub const ROOT: &str = "plant";

/// The payload of `status` while the node is connected.
pub const ONLINE: &str = "online";
/// The payload of `status` after the node is gone: its last will.
pub const OFFLINE: &str = "offline";

/// A topic name, stored inline.
pub type Topic = String<64>;

/// What a topic carries.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind<'a> {
    /// A participant's status; the name is the participant's.
    Status,
    /// An application's heartbeat; the name is the application's.
    Heartbeat,
    /// A node's `Hello`.
    Hello,
    /// A node's acknowledgments.
    Ack,
    /// Requests for a node's `Hello` and values.
    Describe,
    /// Readings of the node's point with this name.
    Point(&'a str),
    /// Writes to the node's point with this name.
    Set(&'a str),
}

fn topic(parts: &[&str]) -> Topic {
    let mut topic = Topic::new();
    // Names are short (16 + 12 bytes), so a 64-byte topic cannot overflow.
    let _ = topic.push_str(ROOT);
    for part in parts {
        let _ = write!(topic, "/{part}");
    }
    topic
}

/// A participant's availability: `online`, or `offline` as its last will.
pub fn status(name: &str) -> Topic {
    topic(&["status", name])
}

/// An application's sign of life, which the nodes it writes to watch.
pub fn heartbeat(app: &str) -> Topic {
    topic(&["heartbeat", app])
}

/// Where the node publishes its `Hello`, retained.
pub fn hello(node: &str) -> Topic {
    topic(&[node, "hello"])
}

/// Where the node acknowledges the application's writes.
pub fn ack(node: &str) -> Topic {
    topic(&[node, "ack"])
}

/// Where the application asks the node for its `Hello` and values.
pub fn describe(node: &str) -> Topic {
    topic(&[node, "describe"])
}

/// Where the node publishes the readings of `point`.
pub fn point(node: &str, point: &str) -> Topic {
    topic(&[node, point])
}

/// Where the application writes to `point`.
pub fn set(node: &str, point: &str) -> Topic {
    topic(&[node, point, "set"])
}

/// Every topic below one node, as a subscription filter (not its status).
pub fn all(node: &str) -> Topic {
    topic(&[node, "#"])
}

/// The writes to any point of one node, as a subscription filter.
pub fn all_sets(node: &str) -> Topic {
    topic(&[node, "+", "set"])
}

/// Splits a topic of this layout into a name (a node's, or for `Status`
/// and `Heartbeat` a participant's) and what the topic carries.
pub fn parse(topic: &str) -> Option<(&str, Kind<'_>)> {
    let mut parts = topic.split('/');
    if parts.next()? != ROOT {
        return None;
    }
    let first = parts.next()?;
    let second = parts.next()?;
    let (third, fourth) = (parts.next(), parts.next());
    let kind = match (first, second, third, fourth) {
        ("status", name, None, _) => return Some((name, Kind::Status)),
        ("heartbeat", name, None, _) => return Some((name, Kind::Heartbeat)),
        (_, "hello", None, _) => Kind::Hello,
        (_, "ack", None, _) => Kind::Ack,
        (_, "describe", None, _) => Kind::Describe,
        (_, point, None, _) => Kind::Point(point),
        (_, point, Some("set"), None) => Kind::Set(point),
        _ => return None,
    };
    Some((first, kind))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn topics_parse_back() {
        assert_eq!(point("bench-1", "temp").as_str(), "plant/bench-1/temp");
        assert_eq!(set("bench-1", "relay").as_str(), "plant/bench-1/relay/set");
        assert_eq!(status("bench-1").as_str(), "plant/status/bench-1");
        for (topic, name, kind) in [
            (status("n"), "n", Kind::Status),
            (heartbeat("twin"), "twin", Kind::Heartbeat),
            (hello("n"), "n", Kind::Hello),
            (ack("n"), "n", Kind::Ack),
            (describe("n"), "n", Kind::Describe),
            (point("n", "barrier"), "n", Kind::Point("barrier")),
            (set("n", "relay"), "n", Kind::Set("relay")),
        ] {
            assert_eq!(parse(&topic), Some((name, kind)));
        }
        assert_eq!(parse("factory/n/temp"), None);
        assert_eq!(parse("plant/n/relay/set/more"), None);
    }
}
