//! What the node and the host share: topic names and payloads, from
//! `sparkplug-rs` (which provides nothing more).

use sparkplug_rs::payload::Metric;
use sparkplug_rs::payload::metric::Value as MetricValue;
use sparkplug_rs::protobuf::Message;
use sparkplug_rs::{DataType, NodeMessageType, Payload, TopicName, TopicNamespace};

pub const GROUP: &str = "Line1";
pub const NODE: &str = "cell";
pub const REBIRTH: &str = "Node Control/Rebirth";
pub const BD_SEQ: &str = "bdSeq";

// ANCHOR: topic
/// `spBv1.0/Line1/NBIRTH/cell` and its siblings.
pub fn topic(kind: NodeMessageType) -> String {
    let name = TopicName::new_node_message(
        TopicNamespace::SPBV1_0,
        GROUP.to_string(),
        kind,
        NODE.to_string(),
    );
    name.to_string() // `ToString`, not `Display`, in sparkplug-rs 0.5
}
// ANCHOR_END: topic

/// The kind of a node message, from its topic.
pub fn kind(topic: &str) -> Option<NodeMessageType> {
    match topic.parse::<TopicName>().ok()? {
        TopicName::NodeMessage {
            node_message_type, ..
        } => Some(node_message_type),
        _ => None,
    }
}

// ANCHOR: metric
/// A metric with a name (births) or only an alias (data).
pub fn metric(
    name: Option<&str>,
    alias: Option<u64>,
    value: MetricValue,
    ms: u64,
) -> Metric {
    let datatype = match value {
        MetricValue::DoubleValue(_) => DataType::Double,
        MetricValue::BooleanValue(_) => DataType::Boolean,
        MetricValue::LongValue(_) => DataType::Int64,
        _ => DataType::Unknown,
    };
    let mut metric = Metric::new();
    metric.name = name.map(str::to_string);
    metric.alias = alias;
    metric.timestamp = Some(ms);
    metric.datatype = Some(datatype as u32);
    metric.value = Some(value);
    metric
}

pub fn payload(seq: Option<u64>, metrics: Vec<Metric>, ms: u64) -> Vec<u8> {
    let mut payload = Payload::new();
    payload.timestamp = Some(ms);
    payload.seq = seq;
    payload.metrics = metrics;
    payload.write_to_bytes().expect("a payload encodes")
}
// ANCHOR_END: metric

pub fn decode(bytes: &[u8]) -> Option<Payload> {
    Payload::parse_from_bytes(bytes).ok()
}

/// Milliseconds since the Unix epoch, as Sparkplug stamps payloads.
pub fn now_ms() -> u64 {
    let now = std::time::SystemTime::now();
    let since = now
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    since.as_millis() as u64
}
