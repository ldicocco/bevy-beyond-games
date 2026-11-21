//! The signal model: what a sensor or an actuator is in the ECS.
//!
//! A signal is an entity. Its [`Signal`] component says what the tag map
//! says about it; its [`Reading`] holds the latest value with the time the
//! value was true and a quality; an actuator also holds an [`ActuatorCommand`].
//! Two relationships place it: [`MountedOn`] the equipment it belongs to,
//! and [`FedBy`] the source that delivers its values.

use std::collections::{HashMap, VecDeque};
use std::fmt;
use std::str::FromStr;

use bevy::ecs::lifecycle::HookContext;
use bevy::ecs::world::DeferredWorld;
use bevy::prelude::*;
use serde::{Deserialize, Serialize};

// ANCHOR: value
/// The value of a signal, after scaling: binary (a light barrier, a
/// contactor) or a number in the signal's engineering unit (a temperature,
/// a speed, an encoder count). One type for all signals, so that one query
/// reaches every signal; the tag map says which kind each signal has.
#[derive(Clone, Copy, Debug, PartialEq, Reflect, Serialize, Deserialize)]
pub enum Value {
    Bool(bool),
    Number(f64),
}

/// The kind of value a signal carries. A unit of `bool` in the tag map
/// makes a binary signal; any other unit, a number.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Reflect)]
pub enum ValueKind {
    Bool,
    Number,
}
// ANCHOR_END: value

impl Value {
    /// Whether the value is binary or a number.
    pub fn kind(&self) -> ValueKind {
        match self {
            Value::Bool(_) => ValueKind::Bool,
            Value::Number(_) => ValueKind::Number,
        }
    }

    /// The binary value, or `None` for a number.
    pub fn as_bool(&self) -> Option<bool> {
        match *self {
            Value::Bool(b) => Some(b),
            Value::Number(_) => None,
        }
    }

    /// The number, or `None` for a binary value.
    pub fn as_number(&self) -> Option<f64> {
        match *self {
            Value::Number(x) => Some(x),
            Value::Bool(_) => None,
        }
    }

    /// The value as a number, for plots: `false` is 0 and `true` is 1.
    pub fn to_f64(&self) -> f64 {
        match *self {
            Value::Bool(b) => f64::from(u8::from(b)),
            Value::Number(x) => x,
        }
    }
}

impl ValueKind {
    /// The zero of this kind: `false` or 0.
    pub fn zero(self) -> Value {
        match self {
            ValueKind::Bool => Value::Bool(false),
            ValueKind::Number => Value::Number(0.0),
        }
    }
}

impl fmt::Display for Value {
    /// `true`, `false`, or the number with full precision (`{:.2}` and
    /// other format options apply to numbers).
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Value::Bool(b) => write!(f, "{b}"),
            Value::Number(x) => fmt::Display::fmt(x, f),
        }
    }
}

impl FromStr for Value {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "true" => Ok(Value::Bool(true)),
            "false" => Ok(Value::Bool(false)),
            _ => s
                .parse()
                .map(Value::Number)
                .map_err(|_| format!("not a value: `{s}`")),
        }
    }
}

// ANCHOR: quality
/// How far a reading can be trusted, after OPC UA's status codes: good,
/// uncertain or bad, with the cause when it is not good.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Reflect, Serialize, Deserialize)]
pub enum Quality {
    Good,
    Uncertain(Cause),
    Bad(Cause),
}

/// Why a reading is not good. Each cause has a close OPC UA status code,
/// which a server can report (Chapter 13).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Reflect, Serialize, Deserialize)]
pub enum Cause {
    /// No value has arrived yet (`BadWaitingForInitialData`).
    NoValue,
    /// No update within the signal's expected period
    /// (`UncertainLastUsableValue`).
    Stale,
    /// The link to the device dropped and is reconnecting
    /// (`UncertainNoCommunicationLastUsableValue`).
    LinkDown,
    /// The link has been down for too long (`BadCommunicationError`).
    LinkLost,
    /// The device itself flagged the value (`BadSensorFailure` and others).
    Device,
}
// ANCHOR_END: quality

impl Quality {
    /// 2 for good, 1 for uncertain, 0 for bad.
    pub fn level(&self) -> u8 {
        match self {
            Quality::Good => 2,
            Quality::Uncertain(_) => 1,
            Quality::Bad(_) => 0,
        }
    }

    /// Whether the reading can be fully trusted.
    pub fn is_good(&self) -> bool {
        *self == Quality::Good
    }

    /// Whether the reading must not be used, whatever the cause.
    pub fn is_bad(&self) -> bool {
        matches!(self, Quality::Bad(_))
    }

    /// The worse of two qualities; on a tie, `self` (its cause came first).
    pub fn worst(self, other: Quality) -> Quality {
        if other.level() < self.level() {
            other
        } else {
            self
        }
    }
}

impl fmt::Display for Cause {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Cause::NoValue => "no value",
            Cause::Stale => "stale",
            Cause::LinkDown => "link down",
            Cause::LinkLost => "link lost",
            Cause::Device => "device",
        })
    }
}

impl fmt::Display for Quality {
    /// `good`, `uncertain (stale)`, `bad (link lost)`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Quality::Good => f.write_str("good"),
            Quality::Uncertain(cause) => write!(f, "uncertain ({cause})"),
            Quality::Bad(cause) => write!(f, "bad ({cause})"),
        }
    }
}

impl FromStr for Quality {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let cause = |text: &str| -> Result<Cause, String> {
            Ok(match text {
                "no value" => Cause::NoValue,
                "stale" => Cause::Stale,
                "link down" => Cause::LinkDown,
                "link lost" => Cause::LinkLost,
                "device" => Cause::Device,
                other => return Err(format!("unknown cause `{other}`")),
            })
        };
        if s == "good" {
            Ok(Quality::Good)
        } else if let Some(text) = s.strip_circumfix("uncertain (", ')') {
            cause(text).map(Quality::Uncertain)
        } else if let Some(text) = s.strip_circumfix("bad (", ')') {
            cause(text).map(Quality::Bad)
        } else {
            Err(format!("not a quality: `{s}`"))
        }
    }
}

// ANCHOR: signal
/// Whether a signal reports what the plant does or changes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Reflect, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SignalKind {
    /// Reports a value: a temperature, a light barrier, a speed.
    Sensor,
    /// Accepts a command and reports feedback: a drive, a heater, a gate.
    Actuator,
}

/// What the tag map says about a signal. Immutable: changing it means
/// inserting a new value, which keeps the [`SignalIndex`] in step (its
/// hooks see every insert and every discard).
#[derive(Component, Reflect, Clone, Debug, PartialEq)]
#[reflect(Component)]
#[component(immutable, on_insert = index_signal, on_discard = unindex_signal)]
#[require(History, LimitState)]
pub struct Signal {
    /// The signal's name, unique in the plant: `cell.oven_temp`.
    pub tag: String,
    pub kind: SignalKind,
    pub value: ValueKind,
    /// Engineering unit: `degC`, `m/s`, `count`, or `bool`.
    pub unit: String,
    /// Where a device publishes or expects the value (opaque to this crate).
    pub address: String,
    /// Engineering value = raw value from the device * `scale` + `offset`.
    pub scale: f64,
    pub offset: f64,
    /// How often an update is expected; `None` for signals that report only
    /// when they change.
    pub period_s: Option<f64>,
    /// Actuators: how long the feedback may take to confirm a command.
    pub timeout_s: Option<f64>,
    /// Differences smaller than this are noise: feedback this close to a
    /// command confirms it, and a limit clears only this far back.
    pub deadband: f64,
    /// Limits that raise [`LimitCrossed`](crate::layer::LimitCrossed).
    pub low: Option<f64>,
    pub high: Option<f64>,
}
// ANCHOR_END: signal

impl Signal {
    /// Whether the signal accepts commands.
    pub fn is_actuator(&self) -> bool {
        self.kind == SignalKind::Actuator
    }
}

// ANCHOR: index
/// Every signal by tag and by address, kept up to date by the hooks of
/// [`Signal`]. Sources use it to find the entity behind a recorded tag or a
/// device address.
#[derive(Resource, Debug, Default, Clone)]
pub struct SignalIndex {
    by_tag: HashMap<String, Entity>,
    by_address: HashMap<String, Entity>,
}

impl SignalIndex {
    pub fn tag(&self, tag: &str) -> Option<Entity> {
        self.by_tag.get(tag).copied()
    }

    pub fn address(&self, address: &str) -> Option<Entity> {
        self.by_address.get(address).copied()
    }

    pub fn len(&self) -> usize {
        self.by_tag.len()
    }

    pub fn is_empty(&self) -> bool {
        self.by_tag.is_empty()
    }
}

fn index_signal(mut world: DeferredWorld, context: HookContext) {
    let signal = world.get::<Signal>(context.entity).cloned();
    let (Some(signal), Some(mut index)) =
        (signal, world.get_resource_mut::<SignalIndex>())
    else {
        return;
    };
    index.by_tag.insert(signal.tag, context.entity);
    index.by_address.insert(signal.address, context.entity);
}

fn unindex_signal(mut world: DeferredWorld, context: HookContext) {
    let signal = world.get::<Signal>(context.entity).cloned();
    let (Some(signal), Some(mut index)) =
        (signal, world.get_resource_mut::<SignalIndex>())
    else {
        return;
    };
    // Remove only what still points at this entity: a newer signal with the
    // same tag may already have taken its place.
    if index.by_tag.get(&signal.tag) == Some(&context.entity) {
        index.by_tag.remove(&signal.tag);
    }
    if index.by_address.get(&signal.address) == Some(&context.entity) {
        index.by_address.remove(&signal.address);
    }
}
// ANCHOR_END: index

// ANCHOR: reading
/// The latest value of a sensor, or the feedback of an actuator.
#[derive(Component, Reflect, Clone, Copy, Debug, PartialEq)]
#[reflect(Component)]
pub struct Reading {
    pub value: Value,
    /// When the value was true, on the application's timeline (seconds).
    pub at_s: f64,
    /// When the application received it, on the same timeline.
    pub arrived_s: f64,
    pub quality: Quality,
}
// ANCHOR_END: reading

impl Reading {
    /// The reading of a signal that has not reported yet.
    pub fn none(kind: ValueKind) -> Self {
        Self {
            value: kind.zero(),
            at_s: f64::NEG_INFINITY,
            arrived_s: f64::NEG_INFINITY,
            quality: Quality::Bad(Cause::NoValue),
        }
    }

    /// Whether any value has arrived yet.
    pub fn has_value(&self) -> bool {
        self.quality != Quality::Bad(Cause::NoValue)
    }
}

/// Recent readings, for plots: times are device times, values as numbers.
/// The layer adds a point for every sample and for every change of quality.
#[derive(Component, Reflect, Clone, Debug, Default)]
#[reflect(Component)]
pub struct History {
    pub points: VecDeque<HistoryPoint>,
}

/// One point of a [`History`]: when, the value as a number, and its quality.
#[derive(Reflect, Clone, Copy, Debug, PartialEq)]
pub struct HistoryPoint {
    pub at_s: f64,
    pub value: f64,
    pub quality: Quality,
}

impl History {
    /// Appends a point and forgets points older than `keep_s` before it.
    pub fn push(&mut self, point: HistoryPoint, keep_s: f64) {
        self.points.push_back(point);
        while self
            .points
            .front()
            .is_some_and(|first| first.at_s < point.at_s - keep_s)
        {
            self.points.pop_front();
        }
    }
}

// ANCHOR: command
/// On an actuator: the command the application wants, and where it is on
/// its way to the actuator. A command has not taken effect until the
/// feedback (the actuator's [`Reading`]) says so.
#[derive(Component, Reflect, Clone, Copy, Debug, PartialEq, Default)]
#[reflect(Component)]
pub struct ActuatorCommand {
    /// The value the application wants; `None` before the first command.
    pub value: Option<Value>,
    /// Counts the commands given to this actuator.
    pub seq: u64,
    pub state: CommandState,
    /// When the source sent the current command (application timeline).
    pub sent_s: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default, Reflect)]
pub enum CommandState {
    /// No command yet.
    #[default]
    Idle,
    /// Set by the application; the source sends it in `Dispatch`.
    Pending,
    /// Handed to the source: a driver's channel, the model, a log.
    Sent,
    /// The device confirmed that it received the command.
    Acknowledged,
    /// The feedback shows the commanded value.
    Confirmed,
    /// The command did not reach the actuator.
    Failed(Failure),
    /// The feedback did not confirm the command in time.
    TimedOut,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Reflect)]
pub enum Failure {
    /// The device answered that it will not do it.
    Rejected,
    /// The link to the device is closed.
    Disconnected,
    /// The source is read-only: writing to it was not enabled.
    ReadOnly,
    /// The actuator is replayed from a recording: the command was logged.
    Replay,
}
// ANCHOR_END: command

impl ActuatorCommand {
    /// Asks for `value`. Does nothing if that value is already commanded,
    /// whatever became of it, so a controller may ask every step without
    /// flooding the actuator; to try a failed or timed-out command again,
    /// call [`resend`](Self::resend). Returns whether a command was issued.
    pub fn set(&mut self, value: Value) -> bool {
        if self.value == Some(value) {
            return false;
        }
        self.value = Some(value);
        self.seq += 1;
        self.state = CommandState::Pending;
        true
    }

    /// Sends the commanded value again, for example after a reconnect: the
    /// device may have restarted, or someone may have changed it meanwhile.
    pub fn resend(&mut self) {
        if self.value.is_some() {
            self.seq += 1;
            self.state = CommandState::Pending;
        }
    }

    /// Moves the command to `to` and triggers
    /// [`CommandStateChanged`](crate::layer::CommandStateChanged). Sources
    /// call it when they send, a device acknowledges, or the layer confirms.
    pub fn transition(
        &mut self,
        entity: Entity,
        to: CommandState,
        now_s: f64,
        commands: &mut Commands,
    ) {
        if self.state == to {
            return;
        }
        let from = std::mem::replace(&mut self.state, to);
        if to == CommandState::Sent {
            self.sent_s = now_s;
        }
        commands.trigger(crate::layer::CommandStateChanged {
            entity,
            from,
            to,
            seq: self.seq,
            at_s: now_s,
        });
    }
}

impl fmt::Display for CommandState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CommandState::Idle => f.write_str("idle"),
            CommandState::Pending => f.write_str("pending"),
            CommandState::Sent => f.write_str("sent"),
            CommandState::Acknowledged => f.write_str("acknowledged"),
            CommandState::Confirmed => f.write_str("confirmed"),
            CommandState::Failed(failure) => write!(f, "failed ({failure:?})"),
            CommandState::TimedOut => f.write_str("timed out"),
        }
    }
}

// ANCHOR: relationships
/// Relationship: this signal is mounted on that piece of equipment (a
/// station, a belt, a cell). Signals go when their equipment goes.
#[derive(Component, Reflect, Debug, Clone, Copy, PartialEq, Eq)]
#[reflect(Component)]
#[relationship(relationship_target = MountedSignals)]
pub struct MountedOn(pub Entity);

/// On the equipment: its signals, kept by Bevy.
#[derive(Component, Reflect, Debug)]
#[reflect(Component)]
#[relationship_target(relationship = MountedOn, linked_spawn)]
pub struct MountedSignals(Vec<Entity>);

/// Relationship: this signal's values come from that source entity (the
/// simulation, a replay, a device link). One relationship per entity, so
/// exactly one source feeds each signal.
#[derive(Component, Reflect, Debug, Clone, Copy, PartialEq, Eq)]
#[reflect(Component)]
#[relationship(relationship_target = Feeds)]
pub struct FedBy(pub Entity);

/// On a source: the signals it feeds, kept by Bevy.
#[derive(Component, Reflect, Debug)]
#[reflect(Component)]
#[relationship_target(relationship = FedBy)]
pub struct Feeds(Vec<Entity>);
// ANCHOR_END: relationships

/// Whether a number is beyond one of its limits, for crossing detection.
#[derive(Component, Reflect, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[reflect(Component)]
pub struct LimitState {
    pub above_high: bool,
    pub below_low: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quality_round_trips_through_text() {
        for quality in [
            Quality::Good,
            Quality::Uncertain(Cause::Stale),
            Quality::Bad(Cause::LinkLost),
            Quality::Bad(Cause::NoValue),
        ] {
            assert_eq!(quality.to_string().parse::<Quality>(), Ok(quality));
        }
    }

    #[test]
    fn values_round_trip_through_text() {
        for value in [
            Value::Bool(true),
            Value::Number(0.1 + 0.2),
            Value::Number(-3.0),
        ] {
            assert_eq!(value.to_string().parse::<Value>(), Ok(value));
        }
        assert_eq!(format!("{:.2}", Value::Number(1.0 / 3.0)), "0.33");
        assert!("on".parse::<Value>().is_err());
        assert!("bad (gone)".parse::<Quality>().is_err());
    }

    #[test]
    fn the_history_forgets_points_older_than_it_keeps() {
        let mut history = History::default();
        for at_s in [0.0, 1.0, 2.0, 3.5] {
            let point = HistoryPoint {
                at_s,
                value: at_s,
                quality: Quality::Good,
            };
            history.push(point, 2.0);
        }
        let kept: Vec<f64> = history.points.iter().map(|p| p.at_s).collect();
        assert_eq!(kept, [2.0, 3.5]);
    }

    #[test]
    fn the_worse_quality_wins() {
        let stale = Quality::Uncertain(Cause::Stale);
        assert_eq!(Quality::Good.worst(stale), stale);
        assert_eq!(stale.worst(Quality::Uncertain(Cause::LinkDown)), stale);
        assert_eq!(stale.worst(Quality::Bad(Cause::LinkLost)).level(), 0);
    }

    #[test]
    fn a_command_is_issued_once_per_value() {
        let mut command = ActuatorCommand::default();
        assert!(command.set(Value::Bool(true)));
        command.state = CommandState::Confirmed;
        assert!(!command.set(Value::Bool(true)));
        assert!(command.set(Value::Bool(false)));
        command.state = CommandState::TimedOut;
        assert!(!command.set(Value::Bool(false)), "no silent retries");
        command.resend();
        assert_eq!((command.seq, command.state), (3, CommandState::Pending));
    }
}
