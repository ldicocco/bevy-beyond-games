// harness: window frame=900
//! The demo room of Bevy's Solari example, lit in real time by Solari and
//! cleaned up by MetalFX ray reconstruction, in a window you can fly through.
//!
//! Run with: `cargo run -p ch14-ray-tracing-preview --example ch14_solari_room`
//! Keys:     1 denoiser on or off, 2 next quality mode, R ReSTIR on or off;
//!           Bevy's free camera: hold the right mouse button to look, WASD
//!           to move, E and Q up and down, Shift to run.

use bevy::camera_controller::free_camera::{FreeCamera, FreeCameraPlugin};
use bevy::prelude::*;
use ch14_ray_tracing_preview::controls::ControlsPlugin;
use ch14_ray_tracing_preview::photo::probe_ray_tracing;
use ch14_ray_tracing_preview::realtime::{RealtimeCamera, RealtimePlugin};
use ch14_ray_tracing_preview::room::{RoomPlugin, room_camera_transform};

// ANCHOR: main
fn main() {
    // As in Chapter 13: decide before the app exists.
    let support = probe_ray_tracing();
    if !support.is_supported() {
        println!("No real-time ray tracing on this machine: {support:?}");
        return;
    }
    App::new()
        .add_plugins((
            DefaultPlugins.set(WindowPlugin {
                primary_window: Some(Window {
                    title: "Solari in real time: the demo room".into(),
                    ..default()
                }),
                ..default()
            }),
            FreeCameraPlugin,
        ))
        .add_plugins((RoomPlugin, RealtimePlugin, ControlsPlugin))
        .add_systems(Startup, spawn_camera)
        .run();
}

fn spawn_camera(mut commands: Commands) {
    commands.spawn((
        Camera3d::default(),
        Camera {
            clear_color: ClearColorConfig::Custom(Color::BLACK),
            ..default()
        },
        room_camera_transform(),
        FreeCamera {
            walk_speed: 3.0,
            run_speed: 10.0,
            ..default()
        },
        // MetalFX at the window's size, ReSTIR off: the defaults.
        RealtimeCamera::default(),
    ));
}
// ANCHOR_END: main
