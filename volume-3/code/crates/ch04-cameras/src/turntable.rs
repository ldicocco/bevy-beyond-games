//! The same bench with `bevy_panorbit_camera`, the turntable crate: its
//! camera with the limits of the built-in camera's bench, views set by its
//! numbers, and the trace's scripts played through its touch input.
//!
//! Bevy's built-in controller and the crate's component are both called
//! `PanOrbitCamera`. This module uses only the crate's; a file that needs
//! both imports one of them under another name.

use std::f32::consts::{PI, TAU};

use bevy::prelude::*;
use bevy_panorbit_camera::{PanOrbitCamera, PanOrbitCameraPlugin};

use crate::scene::{BenchCamera, BenchPlugin, HOME, PIVOT};
use crate::script::{TouchScript, play_touch_script};
use crate::trace::{
    Outcome, Scenario, camera_transform, headless_app, pivot_on_screen,
};
use crate::views::ViewAngles;

// ANCHOR: camera
/// The bench camera as a turntable: it orbits the bearing, whatever the
/// finger touches, within the limits of the built-in camera's bench.
pub fn turntable_camera() -> impl Bundle {
    (
        BenchCamera,
        PanOrbitCamera {
            focus: PIVOT,
            yaw: Some(HOME.yaw),
            pitch: Some(HOME.pitch),
            radius: Some(HOME.radius),
            zoom_lower_limit: 0.12,
            zoom_upper_limit: Some(2.0),
            pitch_lower_limit: Some(5f32.to_radians()),
            pitch_upper_limit: Some(90f32.to_radians()),
            // A trackpad pinch on macOS zooms, as with the input plugin.
            trackpad_pinch_to_zoom_enabled: true,
            ..default()
        },
    )
}
// ANCHOR_END: camera

// ANCHOR: views
/// Turns the camera to a view of its focus. Only the targets change, and
/// the camera follows them as it follows a gesture, smoothed. The yaw goes
/// the shorter way around, however many turns the user has made.
pub fn animate_to(camera: &mut PanOrbitCamera, view: ViewAngles) {
    let turn = (view.yaw - camera.target_yaw + PI).rem_euclid(TAU) - PI;
    camera.target_yaw += turn;
    camera.target_pitch = view.pitch;
    camera.target_radius = view.radius;
}

/// Puts the camera at a view of `focus` at once, as a screenshot needs: the
/// current values and the targets, with `force_update` so that the crate
/// applies them in its next update even though nothing moves.
pub fn jump_to(camera: &mut PanOrbitCamera, focus: Vec3, view: ViewAngles) {
    camera.focus = focus;
    camera.target_focus = focus;
    camera.yaw = Some(view.yaw);
    camera.target_yaw = view.yaw;
    camera.pitch = Some(view.pitch);
    camera.target_pitch = view.pitch;
    camera.radius = Some(view.radius);
    camera.target_radius = view.radius;
    camera.force_update = true;
}
// ANCHOR_END: views

// ANCHOR: trace
/// The bench and the turntable in the trace's headless app, with touches
/// from a script. The built-in controller's plugins are there too, with no
/// camera to drive. The crate smooths over virtual time, which the app
/// steps by exactly 1/60 s, so its smoothing can stay on.
pub fn turntable_trace_app(pitch_limit: bool) -> App {
    let mut app = headless_app((PanOrbitCameraPlugin, BenchPlugin));
    app.init_resource::<TouchScript>()
        .add_systems(First, play_touch_script);
    let mut camera = app.world_mut().spawn(turntable_camera());
    if !pitch_limit {
        let mut turntable = camera.get_mut::<PanOrbitCamera>().unwrap();
        turntable.pitch_lower_limit = None;
        turntable.pitch_upper_limit = None;
    }
    app.update();
    app
}

/// Plays a scenario through the turntable, then waits a second for the
/// smoothing to settle. The crate has no taps, no pivot to switch off and
/// no gate: it always orbits its focus, and the outcome lists no gestures.
pub fn run_turntable(scenario: &Scenario) -> Outcome {
    let mut app = turntable_trace_app(scenario.pitch_limit);
    let before = camera_transform(&mut app);
    let pivot_before = pivot_on_screen(&mut app);
    app.insert_resource(scenario.script.clone());
    for _ in 0..scenario.script.len() + 60 {
        app.update();
    }
    Outcome {
        gestures: Vec::new(),
        before,
        after: camera_transform(&mut app),
        pivot_before,
        pivot_after: pivot_on_screen(&mut app),
        drift_after_end: 0.0,
        selected: None,
    }
}
// ANCHOR_END: trace
