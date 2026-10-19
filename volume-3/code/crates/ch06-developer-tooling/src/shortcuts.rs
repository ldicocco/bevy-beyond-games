//! The operator's keys: Space pauses and resumes, `[` and `]` halve and
//! double the speed.
//!
//! Chapter 5 maps keys with bevy_enhanced_input; three keys read directly
//! are enough here. They send the same `CommandRequest`s as the console,
//! and they go quiet while egui has the keyboard, so that the space in
//! `speed 4`, typed into the console, does not pause the cell.

use bevy::prelude::*;
use bevy_egui::input::EguiWantsInput;

use crate::command::{
    CellCommand, CommandRequest, CommandSystems, RunControl, SPEED_RANGE, Via,
};

pub struct ShortcutPlugin;

impl Plugin for ShortcutPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, shortcut_requests.before(CommandSystems));
    }
}

// ANCHOR: shortcuts
fn shortcut_requests(
    keys: Res<ButtonInput<KeyCode>>,
    egui: Option<Res<EguiWantsInput>>,
    run: Res<RunControl>,
    mut requests: MessageWriter<CommandRequest>,
) {
    if egui.is_some_and(|egui| egui.wants_any_keyboard_input()) {
        return;
    }
    let (slower, faster) = (SPEED_RANGE.start(), SPEED_RANGE.end());
    let pressed = [
        // A concrete command, not a toggle: the audit log can repeat it.
        (
            KeyCode::Space,
            if run.paused {
                CellCommand::Resume
            } else {
                CellCommand::Pause
            },
        ),
        (
            KeyCode::BracketLeft,
            CellCommand::Speed((run.speed / 2.0).max(*slower)),
        ),
        (
            KeyCode::BracketRight,
            CellCommand::Speed((run.speed * 2.0).min(*faster)),
        ),
    ];
    for (key, command) in pressed {
        if keys.just_pressed(key) {
            requests.write(CommandRequest {
                command,
                via: Via::Shortcut,
            });
        }
    }
}
// ANCHOR_END: shortcuts
