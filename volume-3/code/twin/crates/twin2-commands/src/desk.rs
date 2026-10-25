//! The sender's side of commands: what the user asked for, and what came of
//! it.
//!
//! A front end writes `Issue`; the desk gives it an id, keeps it as pending
//! and writes the `CommandRequest` that goes to the authority, in the same
//! process or over the network. When the `CommandReply` comes back, the
//! entry settles. The desk changes nothing in the twin: an applied command
//! shows in the model itself, like any other change.

use std::time::Duration;

use bevy::prelude::*;

use crate::CommandSystems;
use crate::command::{CommandReply, CommandRequest, Outcome, TwinCommand};

// ANCHOR: desk
/// A command the local user wants to run.
#[derive(Message, Clone, Debug, PartialEq)]
pub struct Issue(pub TwinCommand);

#[derive(Resource, Default, Debug)]
pub struct Desk {
    next_id: u32,
    /// Every command this desk sent, oldest first.
    pub entries: Vec<DeskEntry>,
}

#[derive(Clone, Debug)]
pub struct DeskEntry {
    pub id: u32,
    pub command: TwinCommand,
    /// Real time when the request left, for the round trip.
    pub sent: Duration,
    pub state: DeskState,
}

#[derive(Clone, Debug, PartialEq)]
pub enum DeskState {
    Pending,
    Applied { after: Duration },
    Rejected { reason: String },
}

impl Desk {
    pub fn pending(&self) -> usize {
        self.entries
            .iter()
            .filter(|entry| entry.state == DeskState::Pending)
            .count()
    }

    /// The newest entry, which a status line shows.
    pub fn last(&self) -> Option<&DeskEntry> {
        self.entries.last()
    }
}
// ANCHOR_END: desk

pub struct DeskPlugin;

impl Plugin for DeskPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<Issue>()
            .add_message::<CommandRequest>()
            .add_message::<CommandReply>()
            .init_resource::<Desk>()
            .configure_sets(
                Update,
                (
                    CommandSystems::Send,
                    CommandSystems::Apply,
                    CommandSystems::Settle,
                )
                    .chain(),
            )
            .add_systems(Update, send_issued.in_set(CommandSystems::Send))
            .add_systems(Update, settle_replies.in_set(CommandSystems::Settle));
    }
}

fn send_issued(
    time: Res<Time<Real>>,
    mut issued: MessageReader<Issue>,
    mut desk: ResMut<Desk>,
    mut requests: MessageWriter<CommandRequest>,
) {
    for Issue(command) in issued.read() {
        desk.next_id += 1;
        let id = desk.next_id;
        desk.entries.push(DeskEntry {
            id,
            command: command.clone(),
            sent: time.elapsed(),
            state: DeskState::Pending,
        });
        requests.write(CommandRequest {
            id,
            command: command.clone(),
        });
    }
}

fn settle_replies(
    time: Res<Time<Real>>,
    mut replies: MessageReader<CommandReply>,
    mut desk: ResMut<Desk>,
) {
    for reply in replies.read() {
        let Some(entry) = desk.entries.iter_mut().find(|entry| entry.id == reply.id)
        else {
            continue;
        };
        entry.state = match &reply.outcome {
            Outcome::Applied => DeskState::Applied {
                after: time.elapsed().saturating_sub(entry.sent),
            },
            Outcome::Rejected(reason) => DeskState::Rejected {
                reason: reason.clone(),
            },
        };
    }
}
