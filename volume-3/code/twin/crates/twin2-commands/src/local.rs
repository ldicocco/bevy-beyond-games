//! A standalone twin: the desk and the authority in one process.
//!
//! Commands take the same path as on a server (Chapter 14): the desk sends
//! a request, the authority checks it against the user's role and the
//! line's control, and a reply settles the desk. Only the hop between them
//! is a function call instead of a network, so a pause from a shortcut is
//! checked, logged and answered exactly as a pause from a remote operator.

use bevy::prelude::*;
use twin2_core::prelude::*;

use crate::CommandSystems;
use crate::alarms::AlarmPlugin;
use crate::authority::{
    AuthorityPlugin, LineControl, Operator, ReceivedCommand, ReplyTo, Role,
};
use crate::command::{CommandReply, CommandRequest};
use crate::desk::DeskPlugin;

// ANCHOR: local_plugin
/// The command layer of a standalone twin, for one local user who controls
/// every line from the moment it spawns. A server for remote operators
/// (`twin2-net`) has a local user too, for its console and BRP, who takes
/// control like anyone else.
pub struct LocalCommandsPlugin {
    pub name: String,
    pub role: Role,
    /// Whether the local user holds control of every new line.
    pub control: bool,
}

impl Default for LocalCommandsPlugin {
    fn default() -> Self {
        Self {
            name: "local".into(),
            role: Role::Engineer,
            control: true,
        }
    }
}

/// The local user's entity.
#[derive(Component, Debug)]
pub struct LocalUser;

impl Plugin for LocalCommandsPlugin {
    fn build(&self, app: &mut App) {
        let user = Operator {
            name: self.name.clone(),
            role: self.role,
        };
        app.add_plugins((DeskPlugin, AuthorityPlugin, AlarmPlugin))
            .insert_resource(LocalControl(self.control))
            .add_systems(
                Update,
                (
                    to_authority
                        .after(CommandSystems::Send)
                        .before(CommandSystems::Apply),
                    to_desk
                        .after(CommandSystems::Apply)
                        .before(CommandSystems::Settle),
                ),
            )
            .add_observer(control_new_lines);
        app.world_mut().spawn((LocalUser, user));
    }
}
// ANCHOR_END: local_plugin

// ANCHOR: hop
/// The desk's requests reach the authority as the local user's.
fn to_authority(
    mut requests: MessageReader<CommandRequest>,
    user: Single<Entity, With<LocalUser>>,
    mut received: MessageWriter<ReceivedCommand>,
) {
    for request in requests.read() {
        received.write(ReceivedCommand {
            user: *user,
            request: request.clone(),
        });
    }
}

/// The authority's replies to the local user reach the desk.
fn to_desk(
    mut replies: MessageReader<ReplyTo>,
    user: Single<Entity, With<LocalUser>>,
    mut to_desk: MessageWriter<CommandReply>,
) {
    for ReplyTo { user: to, reply } in replies.read() {
        if *to == *user {
            to_desk.write(reply.clone());
        }
    }
}
// ANCHOR_END: hop

#[derive(Resource)]
struct LocalControl(bool);

/// Alone at the twin, the local user holds control of every line, unless
/// they are a viewer.
fn control_new_lines(
    add: On<Add<LineControl>>,
    local: Res<LocalControl>,
    user: Single<&Operator, With<LocalUser>>,
    mut lines: Query<&mut LineControl, With<ProductionLine>>,
) {
    if local.0
        && user.role > Role::Viewer
        && let Ok(mut control) = lines.get_mut(add.entity)
    {
        control.holder = Some(user.name.clone());
    }
}
