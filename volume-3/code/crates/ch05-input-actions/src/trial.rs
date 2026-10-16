//! The trial: the same key presses through both input crates, in headless
//! apps stepped by hand at 60 frames per second. The example
//! `ch05_shortcut_trial` prints the results; the tests check them.

use std::time::Duration;

use bevy::input::keyboard::{Key, KeyboardInput};
use bevy::input::{ButtonState, InputPlugin};
use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use ch02_workbench::cell::CellPlugin;
use ch02_workbench::view::View;

use crate::ShortcutCorePlugin;
use crate::command::{CellCommand, CommandLog};
use crate::enhanced::EnhancedShortcutsPlugin;
use crate::focus::KeyFocus;
use crate::leafwing::{LeafwingShortcutsPlugin, Maps};
use crate::shortcuts::{Chord, RequireKeyPress, SHORTCUTS, Shortcuts};

/// The adapters of the trial.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InputCrate {
    Enhanced,
    /// One input map per context, like bevy_enhanced_input's contexts.
    LeafwingPerContext,
    /// One input map for all contexts.
    Leafwing,
}

// ANCHOR: trial_app
/// A headless app with the cell, the shortcuts and one input crate. Time
/// advances by exactly 1/60 s per update, so every run is the same.
pub fn trial_app(input: InputCrate, require_press: bool) -> App {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, InputPlugin))
        .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f64(
            1.0 / 60.0,
        )))
        .add_plugins((CellPlugin, ShortcutCorePlugin))
        .insert_resource(RequireKeyPress(require_press));
    match input {
        InputCrate::Enhanced => app.add_plugins(EnhancedShortcutsPlugin),
        InputCrate::LeafwingPerContext => app.add_plugins(LeafwingShortcutsPlugin {
            maps: Maps::PerContext,
        }),
        InputCrate::Leafwing => {
            app.add_plugins(LeafwingShortcutsPlugin { maps: Maps::One })
        }
    };
    app.finish();
    app.cleanup();
    app.update();
    app
}
// ANCHOR_END: trial_app

// ANCHOR: step
/// One step of a scenario.
#[derive(Clone, Debug)]
pub enum Step {
    Press(KeyCode),
    Release(KeyCode),
    /// Runs this many frames.
    Frames(u32),
    Focus(KeyFocus),
    /// Replaces the chords of a shortcut, as the rebinding dialog does.
    Rebind(&'static str, Vec<Chord>),
}

pub struct Scenario {
    pub name: &'static str,
    pub steps: Vec<Step>,
}
// ANCHOR_END: step

const PRIMARY: KeyCode = if cfg!(target_os = "macos") {
    KeyCode::SuperLeft
} else {
    KeyCode::ControlLeft
};

fn focus(tab: View) -> Step {
    Step::Focus(KeyFocus {
        tab: Some(tab),
        ..default()
    })
}

/// A key pressed for four frames, then released.
fn tap(key: KeyCode) -> Vec<Step> {
    vec![
        Step::Press(key),
        Step::Frames(4),
        Step::Release(key),
        Step::Frames(2),
    ]
}

/// A chord: the modifiers go down first and come up last.
fn chord(mods: &[KeyCode], key: KeyCode) -> Vec<Step> {
    let mut steps: Vec<Step> = mods.iter().map(|m| Step::Press(*m)).collect();
    steps.push(Step::Frames(1));
    steps.extend(tap(key));
    steps.extend(mods.iter().rev().map(|m| Step::Release(*m)));
    steps.push(Step::Frames(2));
    steps
}

pub fn scenarios() -> Vec<Scenario> {
    let typing = Step::Focus(KeyFocus {
        tab: Some(View::Alarms),
        typing: true,
        modal: false,
    });
    let modal = Step::Focus(KeyFocus {
        tab: Some(View::Scene),
        typing: false,
        modal: true,
    });
    vec![
        Scenario {
            name: "Space",
            steps: [vec![focus(View::Scene)], tap(KeyCode::Space)].concat(),
        },
        Scenario {
            name: "Space, typing in a field",
            steps: [vec![typing.clone()], tap(KeyCode::Space)].concat(),
        },
        Scenario {
            name: "Primary+S, typing in a field",
            steps: [vec![typing], chord(&[PRIMARY], KeyCode::KeyS)].concat(),
        },
        Scenario {
            name: "Primary+S, scene",
            steps: [vec![focus(View::Scene)], chord(&[PRIMARY], KeyCode::KeyS)]
                .concat(),
        },
        Scenario {
            name: "Primary+Shift+S, scene",
            steps: [
                vec![focus(View::Scene)],
                chord(&[PRIMARY, KeyCode::ShiftLeft], KeyCode::KeyS),
            ]
            .concat(),
        },
        // ANCHOR: up_first
        Scenario {
            name: "Primary+S, Primary up first",
            steps: vec![
                focus(View::Scene),
                Step::Press(PRIMARY),
                Step::Frames(1),
                Step::Press(KeyCode::KeyS),
                Step::Frames(3),
                Step::Release(PRIMARY),
                Step::Frames(3),
                Step::Release(KeyCode::KeyS),
                Step::Frames(2),
            ],
        },
        // ANCHOR_END: up_first
        Scenario {
            name: "Primary+C, table",
            steps: [
                vec![focus(View::Stations)],
                chord(&[PRIMARY], KeyCode::KeyC),
            ]
            .concat(),
        },
        Scenario {
            name: "Primary+C, scene",
            steps: [vec![focus(View::Scene)], chord(&[PRIMARY], KeyCode::KeyC)]
                .concat(),
        },
        Scenario {
            name: "Period held for 1 s",
            steps: vec![
                focus(View::Scene),
                Step::Press(KeyCode::Period),
                Step::Frames(60),
                Step::Release(KeyCode::Period),
                Step::Frames(2),
            ],
        },
        Scenario {
            name: "Space, Enter, dialog open",
            steps: [vec![modal], tap(KeyCode::Space), tap(KeyCode::Enter)].concat(),
        },
        Scenario {
            name: "Pause rebound to held P",
            steps: [
                vec![
                    focus(View::Scene),
                    Step::Press(KeyCode::KeyP),
                    Step::Frames(2),
                    Step::Rebind("pause", vec![Chord::key(KeyCode::KeyP)]),
                    Step::Frames(3),
                    Step::Release(KeyCode::KeyP),
                    Step::Frames(2),
                ],
                tap(KeyCode::KeyP),
            ]
            .concat(),
        },
    ]
}

// ANCHOR: run
/// Runs a scenario in a fresh app and returns the commands it ran, in order.
pub fn run(
    input: InputCrate,
    scenario: &Scenario,
    require_press: bool,
) -> Vec<CellCommand> {
    let mut app = trial_app(input, require_press);
    for step in &scenario.steps {
        match step {
            Step::Press(key) => send_key(app.world_mut(), *key, ButtonState::Pressed),
            Step::Release(key) => {
                send_key(app.world_mut(), *key, ButtonState::Released)
            }
            Step::Frames(n) => {
                for _ in 0..*n {
                    app.update();
                }
            }
            Step::Focus(focus) => *app.world_mut().resource_mut::<KeyFocus>() = *focus,
            Step::Rebind(id, chords) => {
                let index = SHORTCUTS.iter().position(|s| s.id == *id).unwrap();
                let mut shortcuts = app.world_mut().resource_mut::<Shortcuts>();
                shortcuts.set(index, chords.clone());
            }
        }
    }
    let log = app.world().resource::<CommandLog>();
    log.0.iter().map(|(_, request)| request.command).collect()
}
// ANCHOR_END: run

/// A key going down or up, as the window backend reports it, with the
/// character the key prints on a US keyboard. There is no window here;
/// `ButtonInput`, which both input crates read, does not care.
pub fn send_key(world: &mut World, key_code: KeyCode, state: ButtonState) {
    send_key_to(world, Entity::PLACEHOLDER, key_code, state);
}

/// The same, for a window: egui takes text only from messages for the
/// window of its context.
pub fn send_key_to(
    world: &mut World,
    window: Entity,
    key_code: KeyCode,
    state: ButtonState,
) {
    let logical_key = us_layout(key_code);
    let text = match (&logical_key, state) {
        (Key::Character(c), ButtonState::Pressed) => Some(c.clone()),
        (Key::Space, ButtonState::Pressed) => Some(" ".into()),
        _ => None,
    };
    world.write_message(KeyboardInput {
        key_code,
        logical_key,
        state,
        text,
        repeat: false,
        window,
    });
}

fn us_layout(key_code: KeyCode) -> Key {
    let name = format!("{key_code:?}");
    if let Some(letter) = name.strip_prefix("Key") {
        return Key::Character(letter.to_lowercase().into());
    }
    match key_code {
        KeyCode::Space => Key::Space,
        KeyCode::Period => Key::Character(".".into()),
        KeyCode::Enter => Key::Enter,
        KeyCode::Escape => Key::Escape,
        KeyCode::Backspace => Key::Backspace,
        KeyCode::F1 => Key::F1,
        KeyCode::SuperLeft => Key::Super,
        KeyCode::ControlLeft => Key::Control,
        KeyCode::ShiftLeft => Key::Shift,
        _ => Key::Unidentified(bevy::input::keyboard::NativeKey::Unidentified),
    }
}

/// The commands as a short text: `Step x9, Pause`.
pub fn summary(commands: &[CellCommand]) -> String {
    let mut parts: Vec<(CellCommand, usize)> = Vec::new();
    for command in commands {
        match parts.last_mut() {
            Some((last, n)) if last == command => *n += 1,
            _ => parts.push((*command, 1)),
        }
    }
    if parts.is_empty() {
        return "-".to_owned();
    }
    parts
        .iter()
        .map(|(command, n)| {
            if *n == 1 {
                command.label().to_owned()
            } else {
                format!("{} x{n}", command.label())
            }
        })
        .collect::<Vec<_>>()
        .join(", ")
}
