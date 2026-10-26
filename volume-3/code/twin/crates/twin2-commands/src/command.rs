//! What a front end can ask of the twin, and what it is told back.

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

impl TwinCommand {
    /// A short description, for logs, the desk and messages.
    pub fn verb(&self) -> String {
        match self {
            TwinCommand::TakeControl => "take control".into(),
            TwinCommand::ReleaseControl => "release control".into(),
            TwinCommand::Pause => "pause".into(),
            TwinCommand::Resume => "resume".into(),
            TwinCommand::SetSpeed(speed) => format!("set speed {speed}x"),
            TwinCommand::Acknowledge { .. } => "acknowledge an alarm".into(),
            TwinCommand::SetCycleTime { seconds, .. } => {
                format!("set a cycle time to {seconds} s")
            }
            TwinCommand::SaveScenario { name } if name.is_empty() => {
                "save a scenario".into()
            }
            TwinCommand::SaveScenario { name } => format!("save scenario {name}"),
            TwinCommand::LoadScenario { name } if name.is_empty() => {
                "load the newest scenario".into()
            }
            TwinCommand::LoadScenario { name } => format!("load scenario {name}"),
            TwinCommand::Restart { seed: Some(seed) } => {
                format!("restart with seed {seed}")
            }
            TwinCommand::Restart { seed: None } => "restart".into(),
        }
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
