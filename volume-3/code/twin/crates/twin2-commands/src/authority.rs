//! The authority: who may do what, and the one place where commands change
//! the twin. It runs where the simulation runs, in a standalone twin or in
//! the server of `twin2-net`.

use bevy::prelude::*;
use serde::{Deserialize, Serialize};
use twin2_core::prelude::*;

use crate::CommandSystems;
use crate::alarms::StationAlarm;
use crate::command::{CommandReply, CommandRequest, Outcome, TwinCommand};

// ANCHOR: role
/// What a user may do. A viewer watches; an operator runs the line and
/// acknowledges alarms; an engineer also changes the line and its runs.
#[derive(
    Serialize, Deserialize, Reflect, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord,
)]
pub enum Role {
    Viewer,
    Operator,
    Engineer,
}

/// The identity of a user, on the authority's entity for them: a connected
/// client (`twin2-net`), or the local user of a standalone twin.
#[derive(Component, Clone, Debug, PartialEq)]
pub struct Operator {
    pub name: String,
    pub role: Role,
}

/// On the line entity: who controls the line. One user at a time may run
/// it; the others watch, acknowledge alarms, or take control when it is
/// free. Volume 3's own component, inserted when the line spawns, since
/// Volume 2's model stays as released.
#[derive(Component, Serialize, Deserialize, Reflect, Clone, Debug, Default, PartialEq)]
#[reflect(Component, Default)]
#[type_path = "twin3"]
pub struct LineControl {
    pub holder: Option<String>,
}
// ANCHOR_END: role

// ANCHOR: check
/// Whether `who` may run `command` now. The one place that decides, and
/// pure, so that it can be tested without an app.
pub fn check(
    who: &Operator,
    control: &LineControl,
    command: &TwinCommand,
) -> Result<(), String> {
    let needs = match command {
        TwinCommand::TakeControl
        | TwinCommand::ReleaseControl
        | TwinCommand::Acknowledge { .. }
        | TwinCommand::Pause
        | TwinCommand::Resume
        | TwinCommand::SetSpeed(_)
        | TwinCommand::SaveScenario { .. } => Role::Operator,
        TwinCommand::SetCycleTime { .. }
        | TwinCommand::LoadScenario { .. }
        | TwinCommand::Restart { .. } => Role::Engineer,
    };
    if who.role < needs {
        return Err(format!("{:?} may not {}", who.role, command.verb()));
    }
    let holds_control = control.holder.as_deref() == Some(who.name.as_str());
    match command {
        TwinCommand::TakeControl => match &control.holder {
            Some(holder) if *holder != who.name => Err(format!("{holder} has control")),
            _ => Ok(()),
        },
        TwinCommand::ReleaseControl if !holds_control => {
            Err("you do not have control".into())
        }
        // Acknowledging says that someone saw the alarm; it changes nothing
        // in the line, so it needs no control.
        TwinCommand::Acknowledge { .. } | TwinCommand::ReleaseControl => Ok(()),
        _ if !holds_control => Err("take control first".into()),
        TwinCommand::SetSpeed(speed) if !(0.1..=1200.0).contains(speed) => {
            Err(format!("speed {speed} is outside 0.1 to 1200"))
        }
        TwinCommand::SetCycleTime { seconds, .. }
            if !(1.0..=3600.0).contains(seconds) =>
        {
            Err(format!("cycle time {seconds} s is outside 1 to 3600 s"))
        }
        TwinCommand::SaveScenario { name } | TwinCommand::LoadScenario { name }
            if name.contains(['/', '\\', '.']) =>
        {
            Err(format!("{name}: a scenario's name, not a path"))
        }
        _ => Ok(()),
    }
}
// ANCHOR_END: check

// ANCHOR: received
/// A request as the authority received it, with the entity of the user who
/// sent it (`Operator`).
#[derive(Message, Clone, Debug)]
pub struct ReceivedCommand {
    pub user: Entity,
    pub request: CommandRequest,
}

/// The reply the authority owes a user; the desk or the network delivers it.
#[derive(Message, Clone, Debug)]
pub struct ReplyTo {
    pub user: Entity,
    pub reply: CommandReply,
}

/// Every command the authority saw, applied or not, oldest first.
#[derive(Resource, Default, Debug)]
pub struct CommandLog(pub Vec<LogEntry>);

#[derive(Clone, Debug, PartialEq)]
pub struct LogEntry {
    /// The run's time, like the alarms' (Volume 2, Chapter 3).
    pub at_s: f64,
    pub who: String,
    pub role: Role,
    pub command: TwinCommand,
    pub outcome: Outcome,
}
// ANCHOR_END: received

pub struct AuthorityPlugin;

impl Plugin for AuthorityPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<ReceivedCommand>()
            .add_message::<ReplyTo>()
            .init_resource::<CommandLog>()
            .register_type::<LineControl>()
            .add_observer(add_line_control)
            .add_observer(release_on_disconnect)
            .add_systems(Update, apply_commands.in_set(CommandSystems::Apply));
    }
}

/// Every line gets a `LineControl`, nobody holding it.
fn add_line_control(add: On<Add<ProductionLine>>, mut commands: Commands) {
    commands.entity(add.entity).insert(LineControl::default());
}

type Line<'a> = (
    &'a mut RunState,
    &'a mut SimSpeed,
    &'a mut LineControl,
    &'a SimClock,
    &'a LineRun,
);

// ANCHOR: apply
/// Checks every received request, applies the ones that pass, and logs and
/// answers all of them.
#[allow(clippy::too_many_arguments)]
fn apply_commands(
    mut commands: Commands,
    mut received: MessageReader<ReceivedCommand>,
    mut replies: MessageWriter<ReplyTo>,
    mut log: ResMut<CommandLog>,
    mut config: Option<ResMut<LineConfig>>,
    users: Query<&Operator>,
    mut line: Query<Line, With<ProductionLine>>,
    mut stations: Query<(&mut StationParams, Option<&mut StationAlarm>), With<Station>>,
) {
    for ReceivedCommand { user, request } in received.read() {
        // A user without an identity cannot command anything.
        let Ok(who) = users.get(*user) else {
            continue;
        };
        let Ok((mut run, mut speed, mut control, clock, line_run)) = line.single_mut()
        else {
            replies.write(ReplyTo {
                user: *user,
                reply: CommandReply {
                    id: request.id,
                    outcome: Outcome::Rejected("the line is not ready".into()),
                },
            });
            continue;
        };
        let mut outcome = match check(who, &control, &request.command) {
            Ok(()) => Outcome::Applied,
            Err(reason) => Outcome::Rejected(reason),
        };
        let reject = |reason: &str| Outcome::Rejected(reason.to_string());
        if outcome == Outcome::Applied {
            match &request.command {
                TwinCommand::TakeControl => control.holder = Some(who.name.clone()),
                TwinCommand::ReleaseControl => control.holder = None,
                // The model's own run control (Volume 2, Chapter 1): the
                // line's `RunState`, which the clock follows.
                TwinCommand::Pause => *run = RunState::Paused,
                TwinCommand::Resume => *run = RunState::Running,
                TwinCommand::SetSpeed(value) => speed.0 = *value,
                TwinCommand::Acknowledge { station } => {
                    match stations.get_mut(*station) {
                        Ok((_, Some(mut alarm))) => {
                            if alarm.acknowledge(&who.name) {
                                commands.entity(*station).remove::<StationAlarm>();
                            }
                        }
                        Ok((_, None)) => outcome = reject("no alarm to acknowledge"),
                        Err(_) => outcome = reject("no such station"),
                    }
                }
                TwinCommand::SetCycleTime { station, seconds } => {
                    match stations.get_mut(*station) {
                        Ok((mut params, _)) => params.mean_cycle_s = *seconds,
                        Err(_) => outcome = reject("no such station"),
                    }
                }
                // The twin's own requests (Volume 2, Chapter 3), which
                // `twin2-scenarios` carries out; `ScenarioStatus` says how.
                TwinCommand::SaveScenario { name } => {
                    commands.trigger(SaveScenario {
                        name: name.clone(),
                        note: format!("saved by {}", who.name),
                    });
                }
                TwinCommand::LoadScenario { name } => {
                    commands.trigger(LoadScenario { name: name.clone() });
                }
                // A new seed changes the line's structure, so the core
                // rebuilds the line as a new run; the same seed needs the
                // rebuild asked for.
                TwinCommand::Restart { seed } => match (&mut config, seed) {
                    (Some(config), Some(seed)) if config.seed != *seed => {
                        config.seed = *seed;
                    }
                    _ => commands.queue(RebuildLine),
                },
            }
        }
        log.0.push(LogEntry {
            at_s: clock.now_s - line_run.started_at_s,
            who: who.name.clone(),
            role: who.role,
            command: request.command.clone(),
            outcome: outcome.clone(),
        });
        replies.write(ReplyTo {
            user: *user,
            reply: CommandReply {
                id: request.id,
                outcome,
            },
        });
    }
}
// ANCHOR_END: apply

// ANCHOR: release
/// A user who leaves gives up control: the line must not stay controlled by
/// someone who is no longer there.
fn release_on_disconnect(
    remove: On<Remove<Operator>>,
    users: Query<&Operator>,
    mut lines: Query<&mut LineControl>,
) {
    let Ok(who) = users.get(remove.entity) else {
        return;
    };
    for mut control in &mut lines {
        if control.holder.as_deref() == Some(who.name.as_str()) {
            control.holder = None;
        }
    }
}
// ANCHOR_END: release
