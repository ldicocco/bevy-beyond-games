//! What a publication of one of Chapter 14's nodes means.
//!
//! Nodes publish `postcard` messages on the topics of
//! `twin2_messages::topics`: `plant/<node>/<point>` for readings,
//! `plant/<node>/hello` (retained) when they start, and `online` or
//! `offline` (their last will) on `plant/status/<node>`.

use twin2_messages::topics::{self, Kind};
use twin2_messages::{Hello, NodeMessage, PROTOCOL, Reading};

// ANCHOR: node_event
/// One publication of a node, decoded.
#[derive(Clone, Debug, PartialEq)]
#[allow(clippy::large_enum_variant)] // short-lived, on the stack
pub enum NodeEvent {
    /// `online`, or `offline` when the broker published the node's will.
    Status { node: String, online: bool },
    /// The node (re)started: its clock starts again at zero.
    Hello { node: String, hello: Hello },
    /// A reading of the point named in the topic.
    Reading {
        node: String,
        point: String,
        reading: Reading,
    },
    /// A node that speaks another version of the messages.
    WrongProtocol { node: String, protocol: u16 },
    /// Not a node's message (another topic, or bytes that do not decode).
    Other,
}

/// Decodes a publication received on one of a node's topics.
pub fn decode(topic: &str, payload: &[u8]) -> NodeEvent {
    let Some((node, kind)) = topics::parse(topic) else {
        return NodeEvent::Other;
    };
    let node = node.to_string();
    match kind {
        Kind::Status => NodeEvent::Status {
            node,
            online: payload == topics::ONLINE.as_bytes(),
        },
        Kind::Hello | Kind::Point(_) => match postcard::from_bytes(payload) {
            Ok(NodeMessage::Hello(hello)) if hello.protocol != PROTOCOL => {
                NodeEvent::WrongProtocol {
                    node,
                    protocol: hello.protocol,
                }
            }
            Ok(NodeMessage::Hello(hello)) => NodeEvent::Hello { node, hello },
            Ok(NodeMessage::Reading(reading)) => match kind {
                Kind::Point(point) => NodeEvent::Reading {
                    node,
                    point: point.to_string(),
                    reading,
                },
                _ => NodeEvent::Other,
            },
            _ => NodeEvent::Other,
        },
        _ => NodeEvent::Other,
    }
}
// ANCHOR_END: node_event

#[cfg(test)]
mod tests {
    use super::*;
    use twin2_messages::{Point, Quality, Value};

    #[test]
    fn readings_status_and_json_are_told_apart() {
        let reading = Reading {
            point: Point(2),
            value: Value::Int(21_500),
            at_us: 1_000_000,
            quality: Quality::Good,
        };
        let bytes = postcard::to_stdvec(&NodeMessage::Reading(reading)).unwrap();
        assert_eq!(
            decode("plant/bench-1/temp", &bytes),
            NodeEvent::Reading {
                node: "bench-1".into(),
                point: "temp".into(),
                reading
            }
        );
        assert_eq!(
            decode("plant/status/bench-1", b"offline"),
            NodeEvent::Status {
                node: "bench-1".into(),
                online: false
            }
        );
        // A JSON value of Chapter 13 on a topic of the same layout: its first
        // byte, `{`, is no variant of `NodeMessage`.
        let json = br#"{"value":21.5,"time":1,"quality":"good"}"#;
        assert_eq!(decode("plant/bench/temp", json), NodeEvent::Other);
    }

    #[test]
    fn a_hello_is_checked_for_its_protocol() {
        let NodeMessage::Hello(mut hello) =
            ch14_node_logic::Node::new("bench-1", ch14_node_logic::LIMITS).hello(250)
        else {
            panic!("not a Hello");
        };
        let bytes = postcard::to_stdvec(&NodeMessage::Hello(hello.clone())).unwrap();
        assert_eq!(
            decode("plant/bench-1/hello", &bytes),
            NodeEvent::Hello {
                node: "bench-1".into(),
                hello: hello.clone()
            }
        );
        hello.protocol = PROTOCOL + 1;
        let bytes = postcard::to_stdvec(&NodeMessage::Hello(hello)).unwrap();
        assert_eq!(
            decode("plant/bench-1/hello", &bytes),
            NodeEvent::WrongProtocol {
                node: "bench-1".into(),
                protocol: PROTOCOL + 1
            }
        );
        assert_eq!(
            decode("plant/status/bench-1", b"online"),
            NodeEvent::Status {
                node: "bench-1".into(),
                online: true
            }
        );
    }

    #[test]
    fn a_reading_counts_only_on_a_point_s_topic() {
        let reading = Reading {
            point: Point(4),
            value: Value::Bool(true),
            at_us: 5,
            quality: Quality::Good,
        };
        let bytes = postcard::to_stdvec(&NodeMessage::Reading(reading)).unwrap();
        assert_eq!(decode("plant/bench-1/hello", &bytes), NodeEvent::Other);
        // The application's own topics are not a node's publications.
        assert_eq!(decode("plant/bench-1/relay/set", &bytes), NodeEvent::Other);
        assert_eq!(decode("elsewhere", &bytes), NodeEvent::Other);
    }
}
