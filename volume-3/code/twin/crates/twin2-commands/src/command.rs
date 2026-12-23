//! What a front end can ask of the twin, and what it is told back.

use std::fmt;

use bevy::ecs::entity::MapEntities;
use bevy::prelude::*;
use serde::{Deserialize, Serialize};

// ANCHOR: command
/// Everything the twin does on request, whoever asks. The variants say what
/// the user wants, not which key, button, console line or client sent it.
/// Commands that name a station carry its entity; a client of `twin2-net`
/// names it by its own entity, which the network maps to the server's.
#[derive(Serialize, Deserialize, Reflect, Clone, Debug, PartialEq)]
pub enum TwinCommand {
    /// Become the one operator who runs the line (Chapter 15).
    TakeControl,
    ReleaseControl,
    Pause,
    Resume,
    /// Simulated seconds per real second: the line's `SimSpeed`.
    SetSpeed(f64),
    /// Acknowledges the station's alarm: someone has seen it.
    Acknowledge {
        station: Entity,
    },
    /// The station's mean cycle time, in its `StationParams`.
    SetCycleTime {
        station: Entity,
        seconds: f32,
    },
    /// Saves the twin's state as a scenario (Volume 2, Chapter 3); an empty
    /// name lets the twin choose one.
    SaveScenario {
        name: String,
    },
    /// Replaces the twin's state with a saved scenario; an empty name loads
    /// the newest.
    LoadScenario {
        name: String,
    },
    /// Starts a new run of the same line, with another seed if one is given
    /// (Volume 2, Chapter 2).
    Restart {
        seed: Option<u64>,
    },
}
// ANCHOR_END: command

impl MapEntities for TwinCommand {
    fn map_entities<M: EntityMapper>(&mut self, mapper: &mut M) {
        match self {
            TwinCommand::Acknowledge { station }
            | TwinCommand::SetCycleTime { station, .. } => {
                *station = mapper.get_mapped(*station);
            }
            _ => {}
        }
    }
}

/// A short description, for logs, the desk and messages.
impl fmt::Display for TwinCommand {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TwinCommand::TakeControl => f.write_str("take control"),
            TwinCommand::ReleaseControl => f.write_str("release control"),
            TwinCommand::Pause => f.write_str("pause"),
            TwinCommand::Resume => f.write_str("resume"),
            TwinCommand::SetSpeed(speed) => write!(f, "set speed {speed}x"),
            TwinCommand::Acknowledge { .. } => f.write_str("acknowledge an alarm"),
            TwinCommand::SetCycleTime { seconds, .. } => {
                write!(f, "set a cycle time to {seconds} s")
            }
            TwinCommand::SaveScenario { name } if name.is_empty() => {
                f.write_str("save a scenario")
            }
            TwinCommand::SaveScenario { name } => write!(f, "save scenario {name}"),
            TwinCommand::LoadScenario { name } if name.is_empty() => {
                f.write_str("load the newest scenario")
            }
            TwinCommand::LoadScenario { name } => write!(f, "load scenario {name}"),
            TwinCommand::Restart { seed: Some(seed) } => {
                write!(f, "restart with seed {seed}")
            }
            TwinCommand::Restart { seed: None } => f.write_str("restart"),
        }
    }
}

impl TwinCommand {
    /// The description as a `String`: `to_string`, under the name that
    /// callers outside this workspace use.
    pub fn verb(&self) -> String {
        self.to_string()
    }
}

// ANCHOR: request
/// A request to run a command, as a desk sends it.
#[derive(Message, Event, Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct CommandRequest {
    /// Chosen by the sender, so that it can match the reply to its request.
    pub id: u32,
    pub command: TwinCommand,
}

impl MapEntities for CommandRequest {
    fn map_entities<M: EntityMapper>(&mut self, mapper: &mut M) {
        self.command.map_entities(mapper);
    }
}

/// The authority's answer, to the sender only.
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
// ANCHOR_END: request

// ANCHOR: speeds
/// The speeds that the Faster and Slower commands of a front end step
/// through. Any other speed in the authority's range can be set directly.
pub const SPEEDS: [f64; 11] = [
    0.5, 1.0, 2.0, 5.0, 10.0, 20.0, 60.0, 120.0, 300.0, 600.0, 1200.0,
];

/// The next speed up from `speed`, for a Faster shortcut or button.
pub fn faster(speed: f64) -> f64 {
    SPEEDS
        .iter()
        .copied()
        .find(|s| *s > speed)
        .unwrap_or(SPEEDS[SPEEDS.len() - 1])
}

/// The next speed down from `speed`.
pub fn slower(speed: f64) -> f64 {
    SPEEDS
        .iter()
        .rev()
        .copied()
        .find(|s| *s < speed)
        .unwrap_or(SPEEDS[0])
}
// ANCHOR_END: speeds
