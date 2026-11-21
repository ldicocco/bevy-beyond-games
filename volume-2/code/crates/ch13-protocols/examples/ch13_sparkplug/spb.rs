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

#[cfg(test)]
mod tests {
    use sparkplug_rs::NodeMessageType::{NBIRTH, NCMD, NDATA, NDEATH};

    use super::*;

    #[test]
    fn node_topics_name_the_group_the_kind_and_the_node() {
        assert_eq!(topic(NBIRTH), "spBv1.0/Line1/NBIRTH/cell");
        for message in [NBIRTH, NDEATH, NDATA, NCMD] {
            assert_eq!(kind(&topic(message.clone())), Some(message));
        }
        // Not a node message: plain MQTT, and a device's message.
        assert_eq!(kind("plant/cell/oven_temp"), None);
        assert_eq!(kind("spBv1.0/Line1/DDATA/cell/oven"), None);
    }

    #[test]
    fn a_payload_decodes_to_what_was_encoded() {
        let metrics = vec![
            metric(Some(BD_SEQ), None, MetricValue::LongValue(3), 1_000),
            metric(None, Some(1), MetricValue::DoubleValue(21.5), 1_250),
        ];
        let decoded = decode(&payload(Some(42), metrics, 1_500)).unwrap();
        assert_eq!((decoded.seq(), decoded.timestamp()), (42, 1_500));
        let [bd_seq, oven] = &decoded.metrics[..] else {
            panic!("two metrics");
        };
        assert_eq!((bd_seq.name(), bd_seq.long_value()), (BD_SEQ, 3));
        assert_eq!(bd_seq.datatype(), DataType::Int64 as u32);
        assert!(!oven.has_name());
        assert_eq!((oven.alias(), oven.timestamp()), (1, 1_250));
        assert_eq!(oven.double_value(), 21.5);
        assert_eq!(oven.datatype(), DataType::Double as u32);
        // A command without a sequence number has none.
        assert!(!decode(&payload(None, Vec::new(), 0)).unwrap().has_seq());
    }
}
