//! Chapter 13's JSON payloads, which applications and the twin publish:
//! `{"value":21.5,"time":1792097626950,"quality":"good"}` on a tag's topic.
//!
//! The types are `twin2_protocols::mqtt::{ValueMessage, Json}`, written out
//! here because that crate brings the workspace's full Bevy. A test pins the
//! text, so the two cannot drift apart unnoticed.

use serde::{Deserialize, Serialize};

/// The value of a signal: engineering units, the time it was true
/// (milliseconds since the Unix epoch) and its quality as text.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ValueMessage {
    pub value: Json,
    pub time: i64,
    pub quality: String,
}

/// A value as JSON writes it: `true` or `21.5`.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Json {
    Bool(bool),
    Number(f64),
}

/// Chapter 13's topic of a tag: the root, then the tag with `.` as `/`.
pub fn value_topic(root: &str, tag: &str) -> String {
    format!("{root}/{}", tag.replace('.', "/"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_text_is_chapter_13s() {
        let message = ValueMessage {
            value: Json::Number(182.3),
            time: 1_760_531_234_512,
            quality: "uncertain (stale)".into(),
        };
        assert_eq!(
            serde_json::to_string(&message).unwrap(),
            r#"{"value":182.3,"time":1760531234512,"quality":"uncertain (stale)"}"#
        );
        assert_eq!(value_topic("plant", "bench.temp"), "plant/bench/temp");
    }
}
