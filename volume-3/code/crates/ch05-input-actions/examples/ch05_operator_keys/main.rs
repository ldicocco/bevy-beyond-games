// harness: window frame=390 args="--demo --defaults"
//! Operator shortcuts as input actions, in Chapter 2's workbench, with
//! bevy_enhanced_input or, with `--leafwing`, leafwing-input-manager.
//!
//! Space pauses and resumes the cell, `.` steps it (hold to repeat), `[` and
//! `]` slow it down and speed it up, A acknowledges the oldest alarm. With
//! the scene focused (click into it): F frames the selected station, T and
//! S show it from the top and the side, Home resets the view, the arrow
//! keys select the next station. With the station table focused: Ctrl+C
//! (Cmd+C on macOS) copies the rows, the arrow keys move the selection.
//! Ctrl/Cmd+S saves the alarms, Ctrl/Cmd+O opens a recording, F1 shows
//! the shortcuts, where each one can be changed. Typing into the alarm
//! filter switches the single-key shortcuts off. The menus show every
//! command's shortcut; the Log tab lists every command and who asked.
//!
//! Options: `--leafwing` uses leafwing-input-manager; `--defaults` starts
//! with the default shortcuts and does not save changes; `--demo` plays a
//! short script of key presses.
//!
//! Run with: `cargo run -p ch05-input-actions --example ch05_operator_keys`

use bevy::prelude::*;
use bevy::settings::SettingsPlugin;
use ch05_input_actions::enhanced::EnhancedShortcutsPlugin;
use ch05_input_actions::leafwing::{LeafwingShortcutsPlugin, Maps};
use ch05_input_actions::ui::ToolUiPlugin;

mod demo;

/// The folder of the settings file, in the user's preferences directory.
const APP_NAME: &str = "org.bevy-beyond-games.operator-keys";

// ANCHOR: main
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let option = |name: &str| args.iter().any(|a| a == name);
    let leafwing = option("--leafwing");
    let defaults = option("--defaults");

    let mut app = App::new();
    app.add_plugins(window_plugins(if leafwing {
        "Operator keys (leafwing-input-manager)"
    } else {
        "Operator keys (bevy_enhanced_input)"
    }));
    if !defaults {
        app.add_plugins(SettingsPlugin::new(APP_NAME));
    }
    app.add_plugins(ToolUiPlugin {
        saved_shortcuts: !defaults,
    });
    // The input crate is one plugin; everything else is the same.
    if leafwing {
        app.add_plugins(LeafwingShortcutsPlugin { maps: Maps::One });
    } else {
        app.add_plugins(EnhancedShortcutsPlugin);
    }
    if option("--demo") {
        app.add_plugins(demo::DemoPlugin);
    }
    app.run();
}
// ANCHOR_END: main

/// Bevy's plugins, with the window and Chapter 2's assets (translations and
/// the sample recording).
fn window_plugins(title: &str) -> impl PluginGroup {
    DefaultPlugins
        .set(WindowPlugin {
            primary_window: Some(Window {
                title: title.into(),
                resolution: (1600, 900).into(),
                ..default()
            }),
            ..default()
        })
        .set(AssetPlugin {
            file_path: "../ch02-workbench/assets".into(),
            ..default()
        })
}
