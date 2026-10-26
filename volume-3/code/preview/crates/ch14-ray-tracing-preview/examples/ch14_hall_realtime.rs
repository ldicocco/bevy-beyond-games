// harness: window frame=900
//! Chapter 13's hall in real time: Solari's lighting, MetalFX ray
//! reconstruction, and Bevy's free camera to walk the line. The hall, the
//! sky and the presentation camera are Chapter 13's own code.
//!
//! Run with: `cargo run -p ch14-ray-tracing-preview --example ch14_hall_realtime`
//! Keys:     1 denoiser on or off, 2 next quality mode, R ReSTIR on or off;
//!           Bevy's free camera: hold the right mouse button to look, WASD
//!           to move, E and Q up and down, Shift to run.

use bevy::camera_controller::free_camera::{FreeCamera, FreeCameraPlugin};
use bevy::prelude::*;
use ch14_ray_tracing_preview::controls::ControlsPlugin;
use ch14_ray_tracing_preview::hall::HallPlugin;
use ch14_ray_tracing_preview::hall_rays::{HallRaysPlugin, hall_eye};
use ch14_ray_tracing_preview::looks::{LooksPlugin, Quality, presentation_camera};
use ch14_ray_tracing_preview::photo::probe_ray_tracing;
use ch14_ray_tracing_preview::realtime::{RealtimeCamera, RealtimePlugin};
use ch14_ray_tracing_preview::sky::SkyPlugin;

// ANCHOR: main
fn main() {
    let support = probe_ray_tracing();
    if !support.is_supported() {
        println!("No real-time ray tracing on this machine: {support:?}");
        return;
    }
    App::new()
        .add_plugins((
            DefaultPlugins.set(WindowPlugin {
                primary_window: Some(Window {
                    title: "Solari in real time: the hall".into(),
                    ..default()
                }),
                ..default()
            }),
            FreeCameraPlugin,
        ))
        // The rasterizer's stand-in for bounced light: rays compute it now.
        .insert_resource(GlobalAmbientLight::NONE)
        .add_plugins((HallPlugin, SkyPlugin, LooksPlugin))
        .add_plugins((HallRaysPlugin, RealtimePlugin, ControlsPlugin))
        .add_systems(Startup, spawn_camera)
        .run();
}

fn spawn_camera(mut commands: Commands) {
    commands.spawn((
        // Chapter 13's presentation camera; `RealtimeCamera` takes off what
        // Solari replaces.
        presentation_camera(Quality::High),
        hall_eye(),
        FreeCamera {
            walk_speed: 2.0,
            run_speed: 8.0,
            ..default()
        },
        RealtimeCamera::default(),
    ));
}
// ANCHOR_END: main
