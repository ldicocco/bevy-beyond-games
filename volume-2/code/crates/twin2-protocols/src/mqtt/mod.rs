//! MQTT: messages on topics, through a broker.
//!
//! The topic layout, under a root (`plant` by default):
//!
//! | topic | payload | retained | published by |
//! |---|---|---|---|
//! | `plant/cell/oven_temp` | [`ValueMessage`] (JSON) | yes | the owner of the signal |
//! | `plant/cell/heater/set` | [`CommandMessage`] (JSON) | never | whoever commands it |
//! | `plant/status/<node>` | `online` or `offline` | yes, and the last will | every node |
//! | `plant/heartbeat/<node>` | a counter | no | a node that writes |
//!
//! A tag's dots become slashes. `status` and `heartbeat` are reserved as
//! the first level below the root. The twin speaks MQTT 5 (the version of
//! Chapter 14's ESP32 nodes).

use serde::{Deserialize, Serialize};
use twin2_signals::prelude::*;

mod publisher;
mod source;

pub use publisher::MqttPublisher;
pub use source::MqttSource;

/// Re-exported for the options of [`MqttPublisher`] and [`MqttSource`].
pub use rumqttc::v5::MqttOptions;
/// Re-exported for [`MqttPublisher::qos`].
pub use rumqttc::v5::mqttbytes::QoS;

// ANCHOR: topics
/// The topic layout of one plant: every topic is derived from a tag or a
/// node name under one root.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Topics {
    pub root: String,
}

impl Default for Topics {
    fn default() -> Self {
        Self::new("plant")
    }
}

impl Topics {
    pub fn new(root: impl Into<String>) -> Self {
        Self { root: root.into() }
    }

    /// Where a signal's value is published: `plant/cell/oven_temp`.
    pub fn value(&self, tag: &str) -> String {
        format!("{}/{}", self.root, tag.replace('.', "/"))
    }

    /// Where an actuator's commands are published: `plant/cell/heater/set`.
    pub fn command(&self, tag: &str) -> String {
        format!("{}/set", self.value(tag))
    }

    /// A node's availability, retained, and its last will.
    pub fn status(&self, node: &str) -> String {
        format!("{}/status/{node}", self.root)
    }

    /// A writing node's sign of life.
    pub fn heartbeat(&self, node: &str) -> String {
        format!("{}/heartbeat/{node}", self.root)
    }
}
// ANCHOR_END: topics

// ANCHOR: payloads
/// The value of a signal, as published: engineering units, the time the
/// value was true (milliseconds since the Unix epoch, UTC) and its quality
/// as text (`good`, `uncertain (stale)`, `bad (link lost)`).
///
/// `{"value":182.3,"time":1760531234512,"quality":"good"}`
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ValueMessage {
    pub value: Json,
    pub time: i64,
    pub quality: String,
}

/// A command: `{"value":true}`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CommandMessage {
    pub value: Json,
}

/// A value as JSON writes it: `true` or `182.3`.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Json {
    Bool(bool),
    Number(f64),
}
// ANCHOR_END: payloads

impl From<Value> for Json {
    fn from(value: Value) -> Self {
        match value {
            Value::Bool(b) => Json::Bool(b),
            Value::Number(x) => Json::Number(x),
        }
    }
}

impl From<Json> for Value {
    fn from(value: Json) -> Self {
        match value {
            Json::Bool(b) => Value::Bool(b),
            Json::Number(x) => Value::Number(x),
        }
    }
}

/// A signal a source subscribes to: its tag, its address in the tag map,
/// and its scaling (MQTT carries engineering values; the device source
/// expects raw ones).
#[derive(Clone, Debug)]
struct Point {
    tag: String,
    address: String,
    scale: f64,
    offset: f64,
}

impl Point {
    fn from_signal(signal: &Signal) -> Self {
        Self {
            tag: signal.tag.clone(),
            address: signal.address.clone(),
            scale: signal.scale,
            offset: signal.offset,
        }
    }

    fn raw(&self, value: Value) -> Value {
        match value {
            Value::Number(x) => Value::Number((x - self.offset) / self.scale),
            other => other,
        }
    }

    fn engineering(&self, raw: Value) -> Value {
        match raw {
            Value::Number(x) => Value::Number(x * self.scale + self.offset),
            other => other,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn topics_follow_the_tags() {
        let topics = Topics::default();
        assert_eq!(topics.value("cell.oven_temp"), "plant/cell/oven_temp");
        assert_eq!(topics.command("cell.heater"), "plant/cell/heater/set");
        assert_eq!(topics.status("twin"), "plant/status/twin");
        assert_eq!(Topics::new("lab").heartbeat("panel"), "lab/heartbeat/panel");
    }

    #[test]
    fn scaling_goes_both_ways_and_leaves_bits_alone() {
        let point = Point {
            tag: "cell.speed".into(),
            address: "cell/speed".into(),
            scale: 0.001,
            offset: 0.0,
        };
        assert_eq!(point.raw(Value::Number(0.5)), Value::Number(500.0));
        assert_eq!(point.engineering(Value::Number(500.0)), Value::Number(0.5));
        assert_eq!(point.raw(Value::Bool(true)), Value::Bool(true));
        // A whole number in JSON is a number, not a bit.
        let command: CommandMessage = serde_json::from_str(r#"{"value":1}"#).unwrap();
        assert_eq!(command.value, Json::Number(1.0));
    }

    #[test]
    fn messages_are_plain_json() {
        let message = ValueMessage {
            value: Json::Number(182.3),
            time: 1_760_531_234_512,
            quality: Quality::Uncertain(Cause::Stale).to_string(),
        };
        let text = serde_json::to_string(&message).unwrap();
        assert_eq!(
            text,
            r#"{"value":182.3,"time":1760531234512,"quality":"uncertain (stale)"}"#
        );
        let command: CommandMessage =
            serde_json::from_str(r#"{"value":true}"#).unwrap();
        assert_eq!(Value::from(command.value), Value::Bool(true));
    }
}
