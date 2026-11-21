//! The file format: how a recording lays out signals, events and the tag map
//! in an MCAP file.
//!
//! - One channel per signal, `/signals/<tag with dots as slashes>`, whose
//!   messages are the samples the signal layer applied. A message's *log
//!   time* is the sample's arrival (`arrived_s`), its *publish time* the time
//!   the value was true (`at_s`); both are also in the message, exactly.
//! - Three event channels: quality changes, command states and link states.
//! - The tag map as a CSV attachment, and what the numbers mean as a metadata
//!   record. A second metadata record, written when the recording is
//!   finished, marks a complete file.
//!
//! Every message is JSON, described by a JSON Schema, so that generic tools
//! (the `mcap` command line, Foxglove) can read it without this crate.

use std::collections::BTreeMap;
use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use twin2_io::LinkState;
use twin2_signals::prelude::*;

// ANCHOR: layout
/// The name and version of the format, in the recording's metadata.
pub const FORMAT: &str = "twin2-recording";
pub const FORMAT_VERSION: &str = "1";

/// Every signal has a channel of its own: `/signals/cell/oven_temp` for the
/// tag `cell.oven_temp` (the tag itself is in the channel's metadata).
pub const SIGNALS_PREFIX: &str = "/signals/";
/// What the layer concluded about readings and commands, and the links'
/// states: one channel each, the tag or link name in every message.
pub const QUALITY_TOPIC: &str = "/events/quality";
pub const COMMANDS_TOPIC: &str = "/events/commands";
pub const LINKS_TOPIC: &str = "/events/links";

/// The tag map travels inside the recording, as a CSV attachment...
pub const TAG_MAP_ATTACHMENT: &str = "tags.csv";
/// ...with a metadata record saying what the numbers mean, and another one
/// written last, when the recording was finished properly.
pub const INFO_METADATA: &str = "twin2.recording";
pub const END_METADATA: &str = "twin2.recording.end";

/// Messages are JSON, described by JSON Schemas.
pub const MESSAGE_ENCODING: &str = "json";
pub const SCHEMA_ENCODING: &str = "jsonschema";
// ANCHOR_END: layout

/// The channel of a signal's samples.
pub fn signal_topic(tag: &str) -> String {
    format!("{SIGNALS_PREFIX}{}", tag.replace('.', "/"))
}

// ANCHOR: times
/// MCAP stores times as nanoseconds since an epoch that the file's users
/// agree on. Here it is the application's timeline: seconds since the
/// application started (simulated time in the twin), as the signal layer
/// uses it. Negative times do not occur on that timeline; they are clamped.
pub fn to_nanos(seconds: f64) -> u64 {
    (seconds.max(0.0) * 1e9).round() as u64
}

pub fn to_seconds(nanos: u64) -> f64 {
    nanos as f64 / 1e9
}
// ANCHOR_END: times

// ANCHOR: sample_message
/// The message of a sample, on its signal's channel:
/// `{"value":143.2,"at_s":12.0,"arrived_s":12.5,"quality":"good"}`.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct SampleMessage {
    /// A JSON number or `true`/`false`, in the signal's engineering unit.
    #[serde(with = "plain_value")]
    pub value: Value,
    /// When the value was true, and when the application received it.
    pub at_s: f64,
    pub arrived_s: f64,
    /// `good`, `uncertain (stale)`, `bad (link lost)`, ...
    #[serde(with = "as_text")]
    pub quality: Quality,
}
// ANCHOR_END: sample_message

impl SampleMessage {
    pub fn from_sample(sample: &RecordedSample) -> Self {
        Self {
            value: sample.value,
            at_s: sample.at_s,
            arrived_s: sample.arrived_s,
            quality: sample.quality,
        }
    }

    pub fn into_sample(self, tag: &str) -> RecordedSample {
        RecordedSample {
            tag: tag.to_string(),
            value: self.value,
            at_s: self.at_s,
            arrived_s: self.arrived_s,
            quality: self.quality,
        }
    }
}

// ANCHOR: events
/// A reading's quality changed (`QualityChanged`, by tag).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct QualityEvent {
    pub tag: String,
    #[serde(with = "as_text")]
    pub from: Quality,
    #[serde(with = "as_text")]
    pub to: Quality,
    pub at_s: f64,
}

/// A command moved on (`CommandStateChanged`, by tag, with its value).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct CommandEvent {
    pub tag: String,
    #[serde(with = "plain_option")]
    pub value: Option<Value>,
    pub seq: u64,
    #[serde(with = "as_text")]
    pub from: State,
    #[serde(with = "as_text")]
    pub to: State,
    pub at_s: f64,
}

/// A link changed state (`LinkStateChanged`, by the link's name). `at_s`
/// is the first step of the signal layer that saw the new state.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct LinkEvent {
    pub link: String,
    #[serde(with = "as_text")]
    pub from: Link,
    #[serde(with = "as_text")]
    pub to: Link,
    pub attempt: u32,
    pub reason: Option<String>,
    pub at_s: f64,
}
// ANCHOR_END: events

/// A [`CommandState`] that reads and writes itself as text
/// (`sent`, `timed out`, `failed (Replay)`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct State(pub CommandState);

impl fmt::Display for State {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

impl FromStr for State {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Ok(State(match s {
            "idle" => CommandState::Idle,
            "pending" => CommandState::Pending,
            "sent" => CommandState::Sent,
            "acknowledged" => CommandState::Acknowledged,
            "confirmed" => CommandState::Confirmed,
            "timed out" => CommandState::TimedOut,
            "failed (Rejected)" => CommandState::Failed(Failure::Rejected),
            "failed (Disconnected)" => CommandState::Failed(Failure::Disconnected),
            "failed (ReadOnly)" => CommandState::Failed(Failure::ReadOnly),
            "failed (Replay)" => CommandState::Failed(Failure::Replay),
            other => return Err(format!("not a command state: `{other}`")),
        }))
    }
}

/// A [`LinkState`] that reads and writes itself as text (`Connected`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Link(pub LinkState);

impl fmt::Display for Link {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?}", self.0)
    }
}

impl FromStr for Link {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Ok(Link(match s {
            "Connecting" => LinkState::Connecting,
            "Connected" => LinkState::Connected,
            "Reconnecting" => LinkState::Reconnecting,
            "Lost" => LinkState::Lost,
            other => return Err(format!("not a link state: `{other}`")),
        }))
    }
}

// ANCHOR: signal_channel
/// What a signal's channel says about it, in the channel's metadata: enough
/// for a generic viewer to label a plot, and for a replay to know where the
/// values came from.
#[derive(Clone, Debug, PartialEq)]
pub struct SignalChannel {
    pub tag: String,
    pub kind: SignalKind,
    pub value: ValueKind,
    pub unit: String,
    pub address: String,
    /// The name of the source that fed the signal when the recording first
    /// saw it (`simulation`, a link's name), and what kind of source it was:
    /// `simulation`, `device`, `replay` or `other`.
    pub source: String,
    pub source_kind: String,
}
// ANCHOR_END: signal_channel

impl SignalChannel {
    pub fn new(signal: &Signal, source: &str, source_kind: &str) -> Self {
        Self {
            tag: signal.tag.clone(),
            kind: signal.kind,
            value: signal.value,
            unit: signal.unit.clone(),
            address: signal.address.clone(),
            source: source.to_string(),
            source_kind: source_kind.to_string(),
        }
    }

    pub fn topic(&self) -> String {
        signal_topic(&self.tag)
    }

    pub fn metadata(&self) -> BTreeMap<String, String> {
        let kind = match self.kind {
            SignalKind::Sensor => "sensor",
            SignalKind::Actuator => "actuator",
        };
        BTreeMap::from([
            ("tag".to_string(), self.tag.clone()),
            ("kind".to_string(), kind.to_string()),
            ("unit".to_string(), self.unit.clone()),
            ("address".to_string(), self.address.clone()),
            ("source".to_string(), self.source.clone()),
            ("source_kind".to_string(), self.source_kind.clone()),
        ])
    }

    /// Reads the metadata of a signal channel; `None` if it is not one.
    pub fn from_metadata(metadata: &BTreeMap<String, String>) -> Option<Self> {
        let get = |key: &str| metadata.get(key).cloned().unwrap_or_default();
        let kind = match metadata.get("kind")?.as_str() {
            "sensor" => SignalKind::Sensor,
            "actuator" => SignalKind::Actuator,
            _ => return None,
        };
        let unit = get("unit");
        Some(Self {
            tag: metadata.get("tag")?.clone(),
            kind,
            value: if unit == "bool" {
                ValueKind::Bool
            } else {
                ValueKind::Number
            },
            unit,
            address: get("address"),
            source: get("source"),
            source_kind: get("source_kind"),
        })
    }
}

/// The tag map row of a signal, so that a recording carries the tag map of
/// the signals it saw. Defaults (scale 1, offset 0, deadband 0) are written
/// as empty cells, as in a hand-written file.
pub fn tag_row(signal: &Signal, station: &str) -> TagRow {
    let numeric = signal.value == ValueKind::Number;
    TagRow {
        tag: signal.tag.clone(),
        station: station.to_string(),
        kind: signal.kind,
        unit: signal.unit.clone(),
        address: signal.address.clone(),
        scale: (numeric && signal.scale != 1.0).then_some(signal.scale),
        offset: (numeric && signal.offset != 0.0).then_some(signal.offset),
        period_s: signal.period_s,
        timeout_s: signal.timeout_s,
        deadband: (numeric && signal.deadband != 0.0).then_some(signal.deadband),
        low: signal.low,
        high: signal.high,
    }
}

/// The tag map as CSV text, in the columns of Chapter 6.
pub fn tag_map_csv(rows: &[TagRow]) -> Result<Vec<u8>, csv::Error> {
    let mut writer = csv::Writer::from_writer(Vec::new());
    for row in rows {
        writer.serialize(row)?;
    }
    writer.into_inner().map_err(|e| e.into_error().into())
}

// ANCHOR: schemas
/// JSON Schemas of the messages, stored in the file so that viewers know
/// the fields and their types.
pub const NUMBER_SAMPLE_SCHEMA: &str = r#"{
  "title": "twin2.NumberSample",
  "description": "A sample of a numeric signal, in the unit of its channel",
  "type": "object",
  "properties": {
    "value": { "type": "number" },
    "at_s": { "type": "number", "description": "when the value was true (s)" },
    "arrived_s": { "type": "number", "description": "when it arrived (s)" },
    "quality": { "type": "string" }
  },
  "required": ["value", "at_s", "arrived_s", "quality"]
}"#;
// ANCHOR_END: schemas

pub const BOOL_SAMPLE_SCHEMA: &str = r#"{
  "title": "twin2.BoolSample",
  "description": "A sample of a binary signal",
  "type": "object",
  "properties": {
    "value": { "type": "boolean" },
    "at_s": { "type": "number", "description": "when the value was true (s)" },
    "arrived_s": { "type": "number", "description": "when it arrived (s)" },
    "quality": { "type": "string" }
  },
  "required": ["value", "at_s", "arrived_s", "quality"]
}"#;

pub const QUALITY_SCHEMA: &str = r#"{
  "title": "twin2.QualityChanged",
  "type": "object",
  "properties": {
    "tag": { "type": "string" },
    "from": { "type": "string" },
    "to": { "type": "string" },
    "at_s": { "type": "number" }
  },
  "required": ["tag", "from", "to", "at_s"]
}"#;

pub const COMMAND_SCHEMA: &str = r#"{
  "title": "twin2.CommandStateChanged",
  "type": "object",
  "properties": {
    "tag": { "type": "string" },
    "value": { "type": ["number", "boolean", "null"] },
    "seq": { "type": "integer" },
    "from": { "type": "string" },
    "to": { "type": "string" },
    "at_s": { "type": "number" }
  },
  "required": ["tag", "value", "seq", "from", "to", "at_s"]
}"#;

pub const LINK_SCHEMA: &str = r#"{
  "title": "twin2.LinkStateChanged",
  "type": "object",
  "properties": {
    "link": { "type": "string" },
    "from": { "type": "string" },
    "to": { "type": "string" },
    "attempt": { "type": "integer" },
    "reason": { "type": ["string", "null"] },
    "at_s": { "type": "number" }
  },
  "required": ["link", "from", "to", "attempt", "reason", "at_s"]
}"#;

/// Serializes a type through its `Display` and `FromStr`.
mod as_text {
    use super::*;

    pub fn serialize<T: fmt::Display, S: Serializer>(
        value: &T,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        serializer.collect_str(value)
    }

    pub fn deserialize<'de, T, D>(deserializer: D) -> Result<T, D::Error>
    where
        T: FromStr<Err = String>,
        D: Deserializer<'de>,
    {
        let text = String::deserialize(deserializer)?;
        text.parse().map_err(serde::de::Error::custom)
    }
}

/// A [`Value`] as a plain JSON number or boolean.
#[derive(Serialize, Deserialize)]
#[serde(untagged)]
enum Plain {
    Bool(bool),
    Number(f64),
}

impl From<Value> for Plain {
    fn from(value: Value) -> Self {
        match value {
            Value::Bool(b) => Plain::Bool(b),
            Value::Number(x) => Plain::Number(x),
        }
    }
}

impl From<Plain> for Value {
    fn from(value: Plain) -> Self {
        match value {
            Plain::Bool(b) => Value::Bool(b),
            Plain::Number(x) => Value::Number(x),
        }
    }
}

mod plain_value {
    use super::*;

    pub fn serialize<S: Serializer>(
        value: &Value,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        Plain::from(*value).serialize(serializer)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Value, D::Error> {
        Plain::deserialize(deserializer).map(Value::from)
    }
}

mod plain_option {
    use super::*;

    pub fn serialize<S: Serializer>(
        value: &Option<Value>,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        value.map(Plain::from).serialize(serializer)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Option<Value>, D::Error> {
        Option::<Plain>::deserialize(deserializer).map(|v| v.map(Value::from))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sample_is_plain_json_and_exact() {
        let message = SampleMessage {
            value: Value::Number(0.1 + 0.2),
            at_s: 12.000000000000002,
            arrived_s: 12.5,
            quality: Quality::Uncertain(Cause::Stale),
        };
        let json = serde_json::to_string(&message).unwrap();
        assert_eq!(
            json,
            r#"{"value":0.30000000000000004,"at_s":12.000000000000002,"arrived_s":12.5,"quality":"uncertain (stale)"}"#
        );
        assert_eq!(
            serde_json::from_str::<SampleMessage>(&json).unwrap(),
            message
        );
        let switch = r#"{"value":true,"at_s":1,"arrived_s":1,"quality":"good"}"#;
        let parsed: SampleMessage = serde_json::from_str(switch).unwrap();
        assert_eq!(parsed.value, Value::Bool(true));
    }

    #[test]
    fn states_survive_their_text() {
        for state in [
            CommandState::Sent,
            CommandState::TimedOut,
            CommandState::Failed(Failure::Replay),
        ] {
            assert_eq!(State(state).to_string().parse::<State>(), Ok(State(state)));
        }
        let lost = Link(LinkState::Lost);
        assert_eq!(lost.to_string().parse::<Link>(), Ok(lost));
    }

    #[test]
    fn tag_rows_round_trip_through_signals() {
        let text = "tag,station,kind,unit,address,scale,offset,period_s,timeout_s,deadband,low,high\n\
                    cell.oven_temp,Cell,sensor,degC,ir:1,0.1,,1,,1,,200\n\
                    cell.heater,Cell,actuator,bool,coil:0,,,0.5,2,,,\n";
        let rows = twin2_signals::tags::parse_tag_rows(text).unwrap();
        let map = TagMap::new(&rows).unwrap();
        let again: Vec<TagRow> = map
            .signals
            .iter()
            .zip(&map.stations)
            .map(|(signal, station)| tag_row(signal, station))
            .collect();
        assert_eq!(again, rows);
        // The CSV text differs (`1.0` for `1`), the rows do not.
        let csv = String::from_utf8(tag_map_csv(&again).unwrap()).unwrap();
        assert_eq!(twin2_signals::tags::parse_tag_rows(&csv).unwrap(), rows);
    }

    #[test]
    fn every_command_and_link_state_survives_its_text() {
        let failures = [
            Failure::Rejected,
            Failure::Disconnected,
            Failure::ReadOnly,
            Failure::Replay,
        ];
        let states = [
            CommandState::Idle,
            CommandState::Pending,
            CommandState::Sent,
            CommandState::Acknowledged,
            CommandState::Confirmed,
            CommandState::TimedOut,
        ]
        .into_iter()
        .chain(failures.map(CommandState::Failed));
        for state in states {
            assert_eq!(State(state).to_string().parse::<State>(), Ok(State(state)));
        }
        for state in [
            LinkState::Connecting,
            LinkState::Connected,
            LinkState::Reconnecting,
            LinkState::Lost,
        ] {
            assert_eq!(Link(state).to_string().parse::<Link>(), Ok(Link(state)));
        }
        assert!("done".parse::<State>().is_err());
        assert!("connected".parse::<Link>().is_err());
    }

    #[test]
    fn a_command_without_a_value_is_null() {
        let event = CommandEvent {
            tag: "oven.heater".into(),
            value: None,
            seq: 3,
            from: State(CommandState::Sent),
            to: State(CommandState::Failed(Failure::Disconnected)),
            at_s: 2.5,
        };
        let json = serde_json::to_string(&event).unwrap();
        assert_eq!(
            json,
            r#"{"tag":"oven.heater","value":null,"seq":3,"from":"sent","to":"failed (Disconnected)","at_s":2.5}"#
        );
        assert_eq!(serde_json::from_str::<CommandEvent>(&json).unwrap(), event);
        let unknown = json.replace("sent", "posted");
        assert!(serde_json::from_str::<CommandEvent>(&unknown).is_err());
    }

    #[test]
    fn a_signal_channel_survives_its_metadata() {
        for (kind, value, unit) in [
            (SignalKind::Sensor, ValueKind::Number, "degC"),
            (SignalKind::Actuator, ValueKind::Bool, "bool"),
        ] {
            let channel = SignalChannel {
                tag: "cell.oven_temp".into(),
                kind,
                value,
                unit: unit.into(),
                address: "ir:1".into(),
                source: "oven-io".into(),
                source_kind: "device".into(),
            };
            assert_eq!(channel.topic(), "/signals/cell/oven_temp");
            let metadata = channel.metadata();
            assert_eq!(SignalChannel::from_metadata(&metadata), Some(channel));
        }
        // An event channel's metadata is empty: no signal.
        assert_eq!(SignalChannel::from_metadata(&BTreeMap::new()), None);
    }

    #[test]
    fn times_are_whole_nanoseconds_from_zero_on() {
        assert_eq!(to_nanos(1.5), 1_500_000_000);
        assert_eq!(to_nanos(0.1 + 0.2), 300_000_000);
        assert_eq!(to_nanos(-3.0), 0);
        assert_eq!(to_seconds(2_250_000_000), 2.25);
    }
}
