// harness: window frame=720 args="--demo"
//! The production cell with a development inspector: every entity, resource
//! and asset of the running application in one window, the cell's speed and
//! its run state in two more.
//!
//! The inspector exists only with the crate's `inspector` feature, which is
//! on by default; `--no-default-features` builds the same program without
//! it, and without egui.
//!
//! Controls: F12 shows or hides the inspector. In the World Inspector, type
//! into the search field, open an entity to see its components and edit
//! them; drag the speed slider; pick a run state from the list.
//!
//! Options: `--demo` searches for the oven, enlarges the window and opens
//! the oven's entity, as a user would (for the screenshot).
//!
//! Run with: `cargo run -p ch01-inspectors --example ch01_world_inspector`

use bevy::prelude::*;
use ch01_inspectors::cell::CellPlugin;
use ch01_inspectors::view::CellViewPlugin;

#[cfg(feature = "inspector")]
mod demo;

// ANCHOR: main
fn main() {
    let mut app = App::new();
    app.add_plugins((DefaultPlugins, CellPlugin, CellViewPlugin));
    // A development tool: only in builds with the `inspector` feature.
    #[cfg(feature = "inspector")]
    app.add_plugins(ch01_inspectors::dev::DevInspectorPlugin);
    app.add_plugins(extras).run();
}
// ANCHOR_END: main

/// What this example adds: a hint, a camera that leaves room for the
/// inspector's windows, and the demo.
fn extras(app: &mut App) {
    app.add_systems(Startup, show_hint)
        .add_systems(PostStartup, frame_the_cell);
    #[cfg(feature = "inspector")]
    if std::env::args().any(|arg| arg == "--demo") {
        app.add_systems(Update, (demo::find_rows, demo::play).chain());
    }
}

fn show_hint(mut commands: Commands) {
    let hint = if cfg!(feature = "inspector") {
        "F12: show or hide the inspector"
    } else {
        "Built without the inspector feature"
    };
    commands.spawn((
        Text::new(hint),
        TextFont::from_font_size(FontSize::Px(15.0)),
        Node {
            position_type: PositionType::Absolute,
            bottom: px(10),
            right: px(12),
            ..default()
        },
    ));
}

/// The inspector's windows open on the left: show the cell on the right.
fn frame_the_cell(mut cameras: Query<&mut Transform, With<Camera3d>>) {
    for mut transform in &mut cameras {
        *transform = Transform::from_xyz(-6.0, 9.0, 14.0)
            .looking_at(Vec3::new(-6.5, 0.0, 0.0), Vec3::Y);
    }
}
