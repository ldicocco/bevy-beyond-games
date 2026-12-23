//! The client's side of commands: what the user asked for, and what came of
//! it.
//!
//! A view writes `Issue`; the desk gives it an id, keeps it as pending and
//! writes the `CommandRequest` that the adapter sends. When the server's
//! `CommandReply` comes back, the entry settles. Nothing changes in the
//! client's world when a command is applied: the change arrives through
//! replication, like any other change, and the desk only says that it was
//! accepted.

use std::time::Duration;

use bevy::prelude::*;

use crate::commands::{CommandReply, CommandRequest, LineCommand, Outcome};

// ANCHOR: desk
/// A command the local user wants to send.
#[derive(Message, Clone, Copy, Debug)]
pub struct Issue(pub LineCommand);

#[derive(Resource, Default, Debug)]
pub struct Desk {
    next_id: u32,
    pub entries: Vec<DeskEntry>,
}

#[derive(Clone, Debug)]
pub struct DeskEntry {
    pub id: u32,
    pub what: String,
    /// Wall time when the request left, for the round trip.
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
}

pub struct DeskPlugin;

impl Plugin for DeskPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<Issue>()
            .init_resource::<Desk>()
            .add_systems(PostUpdate, send_issued)
            .add_systems(PreUpdate, settle_replies);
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
            what: command.to_string(),
            sent: time.elapsed(),
            state: DeskState::Pending,
        });
        requests.write(CommandRequest {
            id,
            command: *command,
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
                after: time.elapsed() - entry.sent,
            },
            Outcome::Rejected(reason) => DeskState::Rejected {
                reason: reason.clone(),
            },
        };
    }
}
// ANCHOR_END: desk
