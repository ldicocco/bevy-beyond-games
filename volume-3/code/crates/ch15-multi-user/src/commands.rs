//! Operator commands, roles and the authority's checks.
//!
//! Everything here is independent of the networking crate: a command is a
//! message from a client, the server checks it against the sender's role
//! and the line's state, applies it or rejects it with a reason, and logs
//! both. The adapters (`net_replicon.rs`, `net_lightyear.rs`) only carry the
//! messages and say who sent them.

use std::fmt;

use bevy::ecs::entity::MapEntities;
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use crate::model::*;

// ANCHOR: role
/// What a connected user may do. The server attaches it to the client's
/// entity when the client connects, from the connection's credentials.
#[derive(
    Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord,
)]
pub enum Role {
    Viewer,
    Operator,
    Engineer,
}

/// The identity of a connected client, on the server's entity for it.
#[derive(Component, Clone, Debug)]
pub struct Operator {
    pub name: String,
    pub role: Role,
}
// ANCHOR_END: role

// ANCHOR: command
/// A request from a client. It names model entities (an alarm, a station),
/// which the client knows by its own ids: the adapters map them to the
/// server's on the way in.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub enum LineCommand {
    TakeControl,
    ReleaseControl,
    Pause,
    Resume,
    SetSpeed(f32),
    Acknowledge(Entity),
    Reset(Entity),
    SetCycleTime { station: Entity, seconds: f32 },
}

#[derive(Message, Event, Serialize, Deserialize, Clone, Copy, Debug)]
pub struct CommandRequest {
    /// Chosen by the client, so it can match the reply to its request.
    pub id: u32,
    pub command: LineCommand,
}

impl MapEntities for CommandRequest {
    fn map_entities<M: EntityMapper>(&mut self, mapper: &mut M) {
        match &mut self.command {
            LineCommand::Acknowledge(entity) | LineCommand::Reset(entity) => {
                *entity = mapper.get_mapped(*entity);
            }
            LineCommand::SetCycleTime { station, .. } => {
                *station = mapper.get_mapped(*station);
            }
            _ => {}
        }
    }
}

/// The server's answer, to the sender only.
#[derive(Message, Event, Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct CommandReply {
    pub id: u32,
    pub outcome: Outcome,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub enum Outcome {
    Applied,
    Rejected(String),
}
// ANCHOR_END: command

// ANCHOR: check
/// The one place that decides whether a command may run. Pure, so that it
/// can be tested without a server, a client or a network.
pub fn check(
    who: &Operator,
    control: &LineControl,
    command: &LineCommand,
) -> Result<(), String> {
    let holds_control = control.holder.as_deref() == Some(who.name.as_str());
    let needs = match command {
        LineCommand::TakeControl
        | LineCommand::ReleaseControl
        | LineCommand::Acknowledge(_) => Role::Operator,
        LineCommand::Pause
        | LineCommand::Resume
        | LineCommand::SetSpeed(_)
        | LineCommand::Reset(_) => Role::Operator,
        LineCommand::SetCycleTime { .. } => Role::Engineer,
    };
    if who.role < needs {
        return Err(format!("{:?} may not {command}", who.role));
    }
    match command {
        LineCommand::TakeControl => match &control.holder {
            Some(holder) if *holder != who.name => Err(format!("{holder} has control")),
            _ => Ok(()),
        },
        LineCommand::ReleaseControl if !holds_control => {
            Err("you do not have control".into())
        }
        // Acknowledging tells everyone that someone saw the alarm; it
        // changes nothing in the line, so it needs no control.
        LineCommand::Acknowledge(_) | LineCommand::ReleaseControl => Ok(()),
        _ if !holds_control => Err("take control first".into()),
        LineCommand::SetSpeed(speed) if !(0.5..=20.0).contains(speed) => {
            Err(format!("speed {speed} is outside 0.5 to 20"))
        }
        LineCommand::SetCycleTime { seconds, .. }
            if !(1.0..=60.0).contains(seconds) =>
        {
            Err(format!("cycle time {seconds} s is outside 1 to 60 s"))
        }
        _ => Ok(()),
    }
}
// ANCHOR_END: check

/// A short description of a command for logs and messages.
impl fmt::Display for LineCommand {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LineCommand::TakeControl => f.write_str("take control"),
            LineCommand::ReleaseControl => f.write_str("release control"),
            LineCommand::Pause => f.write_str("pause"),
            LineCommand::Resume => f.write_str("resume"),
            LineCommand::SetSpeed(speed) => write!(f, "set speed {speed}"),
            LineCommand::Acknowledge(_) => f.write_str("acknowledge an alarm"),
            LineCommand::Reset(_) => f.write_str("reset a station"),
            LineCommand::SetCycleTime { seconds, .. } => {
                write!(f, "set a cycle time to {seconds} s")
            }
        }
    }
}

// ANCHOR: received
/// A command as the server received it: the adapters write one per request,
/// with the server-side entity of the client that sent it.
#[derive(Message, Clone, Copy, Debug)]
pub struct ReceivedCommand {
    pub client: Entity,
    pub request: CommandRequest,
}

/// The reply the server owes a client; the adapters deliver it.
#[derive(Message, Clone, Debug)]
pub struct ReplyTo {
    pub client: Entity,
    pub reply: CommandReply,
}

/// Every command the authority saw, applied or not.
#[derive(Resource, Default, Debug)]
pub struct CommandLog(pub Vec<LogEntry>);

#[derive(Clone, Debug)]
pub struct LogEntry {
    pub at_s: f64,
    pub who: String,
    pub role: Role,
    pub what: String,
    pub outcome: Outcome,
}
// ANCHOR_END: received

// ANCHOR: authority
pub struct AuthorityPlugin;

impl Plugin for AuthorityPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<ReceivedCommand>()
            .add_message::<ReplyTo>()
            .init_resource::<CommandLog>()
            .add_systems(Update, apply_commands)
            .add_observer(release_on_disconnect);
    }
}
// ANCHOR_END: authority

/// The model the commands act on: the line's run state, speed, control and
/// clock, its stations and its alarms.
#[derive(SystemParam)]
struct CommandedLine<'w, 's> {
    line: Single<
        'w,
        's,
        (
            &'static mut RunState,
            &'static mut SimSpeed,
            &'static mut LineControl,
            &'static SimClock,
        ),
    >,
    stations: Query<'w, 's, (&'static mut Station, &'static mut StationStatus)>,
    alarms: Query<'w, 's, (Entity, &'static Alarm)>,
}

fn apply_commands(
    mut commands: Commands,
    mut received: MessageReader<ReceivedCommand>,
    mut replies: MessageWriter<ReplyTo>,
    mut log: ResMut<CommandLog>,
    operators: Query<&Operator>,
    model: CommandedLine,
) {
    let CommandedLine {
        line,
        mut stations,
        alarms,
    } = model;
    let (mut run, mut speed, mut control, clock) = line.into_inner();
    // ANCHOR: apply_head
    for &ReceivedCommand { client, request } in received.read() {
        // A client without an identity cannot command anything. The
        // adapters attach one before replication starts, so this is a
        // second line of defense.
        let Ok(who) = operators.get(client) else {
            continue;
        };
        let mut outcome = match check(who, &control, &request.command) {
            Ok(()) => Outcome::Applied,
            Err(reason) => Outcome::Rejected(reason),
        };
        // ANCHOR_END: apply_head
        if outcome == Outcome::Applied {
            match request.command {
                LineCommand::TakeControl => control.holder = Some(who.name.clone()),
                LineCommand::ReleaseControl => control.holder = None,
                LineCommand::Pause => *run = RunState::Paused,
                LineCommand::Resume => *run = RunState::Running,
                LineCommand::SetSpeed(value) => speed.0 = value,
                LineCommand::Acknowledge(alarm) => match alarms.get(alarm) {
                    Ok(_) => {
                        commands.entity(alarm).insert(Acknowledged {
                            by: who.name.clone(),
                        });
                    }
                    Err(_) => outcome = Outcome::Rejected("no such alarm".into()),
                },
                LineCommand::Reset(station) => match stations.get_mut(station) {
                    Ok((_, mut status)) if *status == StationStatus::Faulted => {
                        // The part is still in the slot: hand it on.
                        *status = StationStatus::Blocked;
                        for (entity, alarm) in &alarms {
                            if alarm.station == station {
                                commands.entity(entity).despawn();
                            }
                        }
                    }
                    Ok(_) => {
                        outcome = Outcome::Rejected("station is not faulted".into())
                    }
                    Err(_) => outcome = Outcome::Rejected("no such station".into()),
                },
                LineCommand::SetCycleTime { station, seconds } => {
                    match stations.get_mut(station) {
                        Ok((mut station, _)) => station.cycle_s = seconds,
                        Err(_) => outcome = Outcome::Rejected("no such station".into()),
                    }
                }
            }
        }
        // ANCHOR: log_reply
        log.0.push(LogEntry {
            at_s: clock.seconds,
            who: who.name.clone(),
            role: who.role,
            what: request.command.to_string(),
            outcome: outcome.clone(),
        });
        replies.write(ReplyTo {
            client,
            reply: CommandReply {
                id: request.id,
                outcome,
            },
        });
        // ANCHOR_END: log_reply
    }
}

// ANCHOR: release
/// An operator who disconnects gives up control: the line must not stay
/// controlled by someone who is no longer there.
fn release_on_disconnect(
    remove: On<Remove<Operator>>,
    operators: Query<&Operator>,
    mut control: Single<&mut LineControl>,
) {
    if let Ok(who) = operators.get(remove.entity)
        && control.holder.as_deref() == Some(who.name.as_str())
    {
        control.holder = None;
    }
}
// ANCHOR_END: release
