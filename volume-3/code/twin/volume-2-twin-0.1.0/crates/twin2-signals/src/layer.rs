//! The layer's own work in [`SignalSystems::Evaluate`](crate::SignalSystems):
//! apply the samples that the sources delivered, judge quality, and follow
//! commands to their feedback. Everything it learns, it announces: edges,
//! limits, quality changes and command states as entity events.

use bevy::prelude::*;
use twin2_io::{LinkState, LinkStatus};

use crate::model::*;

// ANCHOR: sample
/// One value delivered by a source, in device time. Sources write these in
/// [`SignalSystems::Acquire`](crate::SignalSystems); the layer applies them
/// in order, and recorders read the same messages.
#[derive(Message, Clone, Copy, Debug, PartialEq)]
pub struct Sample {
    pub signal: Entity,
    pub value: Value,
    /// When the value was true (the device's time, mapped to the
    /// application's timeline).
    pub at_s: f64,
    /// When the application received it.
    pub arrived_s: f64,
    pub quality: Quality,
}
// ANCHOR_END: sample

// ANCHOR: events
/// A binary signal changed, at the device time of the sample that showed it.
#[derive(EntityEvent, Clone, Copy, Debug)]
pub struct Edge {
    pub entity: Entity,
    /// `true` for false -> true.
    pub rising: bool,
    pub at_s: f64,
}

/// A number went beyond one of its limits, or came back.
#[derive(EntityEvent, Clone, Copy, Debug)]
pub struct LimitCrossed {
    pub entity: Entity,
    pub limit: Limit,
    /// `true` when the value went beyond the limit, `false` when it is back.
    pub beyond: bool,
    pub value: f64,
    pub at_s: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Limit {
    Low,
    High,
}

/// The quality of a reading changed.
#[derive(EntityEvent, Clone, Copy, Debug)]
pub struct QualityChanged {
    pub entity: Entity,
    pub from: Quality,
    pub to: Quality,
    pub at_s: f64,
}

/// A command moved on: sent, acknowledged, confirmed, failed, timed out.
#[derive(EntityEvent, Clone, Copy, Debug)]
pub struct CommandStateChanged {
    pub entity: Entity,
    pub from: CommandState,
    pub to: CommandState,
    pub seq: u64,
    pub at_s: f64,
}
// ANCHOR_END: events

// ANCHOR: signal_clock
/// "Now" on the application's timeline, in seconds: what sources stamp
/// arrivals with and what staleness and timeouts are measured against. By
/// default it follows the generic `Time` of the signal schedule (simulated
/// time in `FixedUpdate`). An application whose model keeps a clock of its
/// own clears `follow_time` and writes `now_s` before `Acquire`.
#[derive(Resource, Clone, Copy, Debug, PartialEq, Reflect)]
#[reflect(Resource)]
pub struct SignalClock {
    pub now_s: f64,
    pub follow_time: bool,
}

impl Default for SignalClock {
    fn default() -> Self {
        Self {
            now_s: 0.0,
            follow_time: true,
        }
    }
}

/// Runs first in the signal schedule.
pub(crate) fn follow_time(time: Res<Time>, mut clock: ResMut<SignalClock>) {
    if clock.follow_time {
        clock.now_s = time.elapsed_secs_f64();
    }
}
// ANCHOR_END: signal_clock

/// How the layer judges signals.
#[derive(Resource, Clone, Copy, Debug, PartialEq, Reflect)]
#[reflect(Resource)]
pub struct SignalSettings {
    /// How much history each signal keeps for plots, in seconds.
    pub history_s: f64,
    /// A periodic signal silent for this many periods becomes uncertain...
    pub uncertain_after_periods: f64,
    /// ...and for this many, bad.
    pub bad_after_periods: f64,
}

impl Default for SignalSettings {
    fn default() -> Self {
        Self {
            history_s: 120.0,
            uncertain_after_periods: 2.0,
            bad_after_periods: 5.0,
        }
    }
}

// ANCHOR: apply_samples
/// Applies the samples of this step in the order they arrived: the newest
/// value by device time wins, and edges and limits are detected per sample,
/// not per frame, so a barrier that opens and closes within one step still
/// produces both edges.
pub(crate) fn apply_samples(
    mut samples: MessageReader<Sample>,
    mut signals: Query<(&Signal, &mut Reading, &mut History, &mut LimitState)>,
    settings: Res<SignalSettings>,
    mut commands: Commands,
) {
    for sample in samples.read() {
        let Ok((signal, mut reading, mut history, mut limits)) =
            signals.get_mut(sample.signal)
        else {
            continue;
        };
        if sample.value.kind() != signal.value {
            warn!(
                "{}: {:?} sample for a {:?} signal",
                signal.tag, sample.value, signal.value
            );
            continue;
        }
        // A late sample (older than the reading) never replaces a newer one.
        if sample.at_s < reading.at_s {
            continue;
        }
        let before = *reading;
        *reading = Reading {
            value: sample.value,
            at_s: sample.at_s,
            arrived_s: sample.arrived_s,
            quality: sample.quality,
        };
        let entity = sample.signal;
        if let (Value::Bool(old), Value::Bool(new)) = (before.value, sample.value)
            && before.has_value()
            && old != new
        {
            commands.trigger(Edge {
                entity,
                rising: new,
                at_s: sample.at_s,
            });
        }
        if let Value::Number(x) = sample.value
            && !sample.quality.is_bad()
        {
            check_limits(signal, &mut limits, entity, x, sample.at_s, &mut commands);
        }
        if before.quality != reading.quality {
            commands.trigger(QualityChanged {
                entity,
                from: before.quality,
                to: reading.quality,
                at_s: sample.arrived_s,
            });
        }
        let point = HistoryPoint {
            at_s: sample.at_s,
            value: sample.value.to_f64(),
            quality: sample.quality,
        };
        history.push(point, settings.history_s);
    }
}
// ANCHOR_END: apply_samples

/// Limits with a deadband: beyond `high` when above it, back only when the
/// value has fallen `deadband` below it, so noise cannot make it chatter.
fn check_limits(
    signal: &Signal,
    state: &mut LimitState,
    entity: Entity,
    x: f64,
    at_s: f64,
    commands: &mut Commands,
) {
    let mut report = |limit, beyond| {
        commands.trigger(LimitCrossed {
            entity,
            limit,
            beyond,
            value: x,
            at_s,
        });
    };
    if let Some(high) = signal.high {
        let above = if state.above_high {
            x > high - signal.deadband
        } else {
            x > high
        };
        if above != state.above_high {
            state.above_high = above;
            report(Limit::High, above);
        }
    }
    if let Some(low) = signal.low {
        let below = if state.below_low {
            x < low + signal.deadband
        } else {
            x < low
        };
        if below != state.below_low {
            state.below_low = below;
            report(Limit::Low, below);
        }
    }
}

// ANCHOR: judge_quality
/// Lowers the quality of readings that nobody refreshes: a periodic signal
/// that has gone silent, or any signal whose source is a link that is down.
/// The link's state is read here, after this step's samples were applied,
/// so the newest fact about the link wins. A lowered quality stays lowered
/// until a new sample arrives.
pub(crate) fn judge_quality(
    clock: Res<SignalClock>,
    settings: Res<SignalSettings>,
    mut signals: Query<(Entity, &Signal, &mut Reading, &mut History, Option<&FedBy>)>,
    links: Query<&LinkStatus>,
    mut commands: Commands,
) {
    let now = clock.now_s;
    for (entity, signal, mut reading, mut history, fed_by) in &mut signals {
        if !reading.has_value() {
            continue;
        }
        // The most a reading can be trusted now. When both apply in the same
        // step, the link's cause wins: a lost link explains a silent signal.
        let mut cap = Quality::Good;
        if let Some(link) = fed_by.and_then(|source| links.get(source.0).ok()) {
            cap = match link.state {
                LinkState::Connected => Quality::Good,
                LinkState::Connecting | LinkState::Reconnecting => {
                    Quality::Uncertain(Cause::LinkDown)
                }
                LinkState::Lost => Quality::Bad(Cause::LinkLost),
            };
        }
        if let Some(period) = signal.period_s {
            let silent = now - reading.arrived_s;
            if silent > settings.bad_after_periods * period {
                cap = cap.worst(Quality::Bad(Cause::Stale));
            } else if silent > settings.uncertain_after_periods * period {
                cap = cap.worst(Quality::Uncertain(Cause::Stale));
            }
        }
        // Only a lower level changes the quality; the first cause stays.
        let quality = reading.quality.worst(cap);
        if quality != reading.quality {
            commands.trigger(QualityChanged {
                entity,
                from: reading.quality,
                to: quality,
                at_s: now,
            });
            reading.quality = quality;
            let point = HistoryPoint {
                at_s: now,
                value: reading.value.to_f64(),
                quality,
            };
            history.push(point, settings.history_s);
        }
    }
}
// ANCHOR_END: judge_quality

// ANCHOR: check_commands
/// Follows sent commands to their feedback: confirmed when a good reading,
/// measured after the command was sent, shows the commanded value (within
/// the deadband), timed out when none does within the signal's timeout.
pub(crate) fn check_commands(
    clock: Res<SignalClock>,
    mut actuators: Query<(Entity, &Signal, &Reading, &mut ActuatorCommand)>,
    mut commands: Commands,
) {
    let now = clock.now_s;
    for (entity, signal, reading, mut command) in &mut actuators {
        if !matches!(
            command.state,
            CommandState::Sent | CommandState::Acknowledged
        ) {
            continue;
        }
        let Some(wanted) = command.value else {
            continue;
        };
        // Feedback measured before the command went out cannot show its
        // effect: on, off and on again would be confirmed by the first "on".
        let confirmed = reading.quality.is_good()
            && reading.at_s > command.sent_s
            && match (wanted, reading.value) {
                (Value::Bool(a), Value::Bool(b)) => a == b,
                (Value::Number(a), Value::Number(b)) => {
                    (a - b).abs() <= signal.deadband
                }
                _ => false,
            };
        if confirmed {
            command.transition(entity, CommandState::Confirmed, now, &mut commands);
        } else if signal
            .timeout_s
            .is_some_and(|timeout| now - command.sent_s > timeout)
        {
            command.transition(entity, CommandState::TimedOut, now, &mut commands);
        }
    }
}
// ANCHOR_END: check_commands
