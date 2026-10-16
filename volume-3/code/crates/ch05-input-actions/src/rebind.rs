//! Rebinding: the shortcuts window, capturing the next chord, checking it
//! against the other shortcuts, and keeping the user's changes in the
//! settings.

use std::time::Duration;

use bevy::input::ButtonState;
use bevy::input::keyboard::KeyboardInput;
use bevy::prelude::*;
use bevy::settings::SaveSettingsDeferred;
use bevy_egui::egui;

use crate::command::{CellCommand, CommandRequest, CommandSystems, Via};
use crate::focus::KeyFocus;
use crate::shortcuts::{
    Chord, Context, Mods, SHORTCUTS, ShortcutSettings, Shortcuts, chord_label,
    is_modifier,
};
use crate::ui::ToolData;

// ANCHOR: rebind
/// The shortcuts window, and the shortcut being changed in it.
#[derive(Resource, Default)]
pub struct Rebind {
    pub open: bool,
    pub capture: Option<Capture>,
}

/// Waiting for the next chord for `SHORTCUTS[index]`; `conflict` holds the
/// chord and the shortcut that already uses it, until the user decides.
#[derive(Clone, Copy, Debug)]
pub struct Capture {
    pub index: usize,
    pub conflict: Option<(Chord, usize)>,
}
// ANCHOR_END: rebind

pub struct RebindPlugin {
    pub saved: bool,
}

impl Plugin for RebindPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Rebind>().add_systems(
            Update,
            (capture_chord, rebind_commands, follow_capture)
                .chain()
                .after(CommandSystems),
        );
        if self.saved {
            app.add_systems(Startup, load_shortcuts)
                .add_systems(Update, save_shortcuts.after(rebind_commands));
        }
    }
}

// ANCHOR: load
/// The user's changes, from the settings loaded at start.
fn load_shortcuts(
    settings: Option<Res<ShortcutSettings>>,
    mut shortcuts: ResMut<Shortcuts>,
) {
    let Some(settings) = settings else {
        return;
    };
    let (loaded, problems) = Shortcuts::with_changes(&settings);
    for problem in problems {
        warn!("settings: {problem}");
    }
    if *shortcuts != loaded {
        *shortcuts = loaded;
    }
}

/// Writes the changes when the shortcuts change, half a second later.
fn save_shortcuts(
    shortcuts: Res<Shortcuts>,
    settings: Option<ResMut<ShortcutSettings>>,
    mut commands: Commands,
) {
    let Some(mut settings) = settings else {
        return;
    };
    if shortcuts.is_changed() {
        let changes = shortcuts.changes();
        if *settings != changes {
            *settings = changes;
            commands.queue(SaveSettingsDeferred(Duration::from_millis(500)));
        }
    }
}
// ANCHOR_END: load

// ANCHOR: capture_chord
/// While capturing, the next key that goes down, with the modifiers held,
/// is the new chord. Modifiers alone are not a chord, and Enter and Esc
/// stay with the dialog.
fn capture_chord(
    mut rebind: ResMut<Rebind>,
    mut reader: MessageReader<KeyboardInput>,
    keys: Res<ButtonInput<KeyCode>>,
    mut shortcuts: ResMut<Shortcuts>,
) {
    let Some(capture) = rebind.capture else {
        reader.clear();
        return;
    };
    if capture.conflict.is_some() {
        return;
    }
    for event in reader.read() {
        let key = event.key_code;
        if event.state != ButtonState::Pressed
            || event.repeat
            || is_modifier(key)
            || matches!(key, KeyCode::Enter | KeyCode::Escape)
        {
            continue;
        }
        let chord = Chord {
            key,
            mods: Mods::held(&keys),
        };
        let context = SHORTCUTS[capture.index].context;
        match shortcuts.conflict(chord, context, capture.index) {
            None => {
                shortcuts.set(capture.index, vec![chord]);
                rebind.capture = None;
            }
            Some(other) => {
                rebind.capture = Some(Capture {
                    conflict: Some((chord, other)),
                    ..capture
                });
            }
        }
        return;
    }
}
// ANCHOR_END: capture_chord

// ANCHOR: rebind_commands
/// Confirm takes the chord from the other shortcut; Cancel keeps both.
fn rebind_commands(
    mut requests: MessageReader<CommandRequest>,
    mut rebind: ResMut<Rebind>,
    mut shortcuts: ResMut<Shortcuts>,
) {
    for request in requests.read() {
        match request.command {
            CellCommand::ShowShortcuts => rebind.open = true,
            CellCommand::Confirm => {
                if let Some(Capture {
                    index,
                    conflict: Some((chord, other)),
                }) = rebind.capture
                {
                    let mut kept = shortcuts.chords(other).to_vec();
                    kept.retain(|c| *c != chord);
                    shortcuts.set(other, kept);
                    shortcuts.set(index, vec![chord]);
                    rebind.capture = None;
                }
            }
            CellCommand::Cancel => rebind.capture = None,
            _ => {}
        }
    }
}

/// Capturing is modal: only the dialog's context has the keyboard.
fn follow_capture(rebind: Res<Rebind>, mut focus: ResMut<KeyFocus>) {
    let modal = rebind.capture.is_some();
    if focus.modal != modal {
        focus.modal = modal;
    }
}
// ANCHOR_END: rebind_commands

/// The shortcuts window: every shortcut with its chords and a button that
/// starts capturing a new one.
pub fn shortcuts_window(ctx: &egui::Context, tool: &mut ToolData) {
    let mut open = tool.rebind.open;
    egui::Window::new("Keyboard shortcuts")
        .open(&mut open)
        .resizable(false)
        .collapsible(false)
        .default_pos([520.0, 90.0])
        .show(ctx, |ui| {
            let capturing = tool.rebind.capture.map(|c| c.index);
            egui::Grid::new("shortcuts")
                .striped(true)
                .num_columns(4)
                .show(ui, |ui| {
                    let mut last = None;
                    for (index, spec, chords) in tool.shortcuts.iter() {
                        // Each context's name once, above its shortcuts.
                        if last == Some(spec.context) {
                            ui.label("");
                        } else {
                            ui.weak(format!("{:?}", spec.context));
                        }
                        last = Some(spec.context);
                        ui.label(spec.name);
                        let keys: Vec<String> = chords
                            .iter()
                            .map(|c| chord_label(*c, &tool.labels))
                            .collect();
                        if keys.is_empty() {
                            ui.weak("none");
                        } else {
                            ui.monospace(keys.join(", "));
                        }
                        if capturing == Some(index) {
                            ui.strong("press a key");
                        } else if spec.context == Context::Dialog {
                            // Enter and Esc answer the capture itself.
                            ui.weak("fixed");
                        } else if ui.button("Change...").clicked() {
                            tool.rebind.capture = Some(Capture {
                                index,
                                conflict: None,
                            });
                        }
                        ui.end_row();
                    }
                });
            ui.separator();
            capture_prompt(ui, tool);
            if tool.rebind.capture.is_none() && ui.button("Reset all").clicked() {
                *tool.shortcuts = Shortcuts::default();
            }
        });
    tool.rebind.open = open;
}

// ANCHOR: capture_prompt
fn capture_prompt(ui: &mut egui::Ui, tool: &mut ToolData) {
    let Some(capture) = tool.rebind.capture else {
        ui.weak("Change... waits for the next key, with Ctrl, Cmd, Shift or Alt held.");
        return;
    };
    let name = SHORTCUTS[capture.index].name;
    let Some((chord, other)) = capture.conflict else {
        ui.label(format!("Press the new shortcut for {name}. Esc cancels."));
        return;
    };
    let other = &SHORTCUTS[other];
    ui.label(format!(
        "{} is already {} ({:?}), which is active together with {name}.",
        chord_label(chord, &tool.labels),
        other.name,
        other.context,
    ));
    ui.horizontal(|ui| {
        let mut answer = |text: &str, command| {
            if ui.button(text).clicked() {
                tool.requests.write(CommandRequest {
                    command,
                    via: Via::Menu,
                });
            }
        };
        answer("Move it here (Enter)", CellCommand::Confirm);
        answer("Keep both (Esc)", CellCommand::Cancel);
    });
}
// ANCHOR_END: capture_prompt
