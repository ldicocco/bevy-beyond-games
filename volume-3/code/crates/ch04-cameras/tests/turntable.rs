//! The trace's scripts through `bevy_panorbit_camera`, and its views from
//! code, on the same bench as the built-in camera.

use bevy::prelude::*;
use bevy_panorbit_camera::PanOrbitCamera;
use ch04_cameras::scene::{BenchCamera, HOME, PIVOT};
use ch04_cameras::script::TouchScript;
use ch04_cameras::trace::{CENTER, Outcome, Scenario, camera_transform, scenarios};
use ch04_cameras::turntable::{
    animate_to, jump_to, run_turntable, turntable_trace_app,
};
use ch04_cameras::views::{ViewAngles, transform_around};

fn outcome(name: &str) -> Outcome {
    let scenario = scenarios().into_iter().find(|s| s.name == name).unwrap();
    run_turntable(&scenario)
}

/// Two fingers spread from `from` to `to` pixels apart, about the middle.
fn pinch(from: f32, to: f32) -> Scenario {
    let half = |d: f32| Vec2::X * d / 2.0;
    Scenario {
        name: "pinch",
        pivot: true,
        pitch_limit: true,
        gate_open: true,
        script: TouchScript::default()
            .down(0, 1, CENTER - half(from))
            .down(0, 2, CENTER + half(from))
            .slide(0, 20, 1, CENTER - half(to))
            .slide(0, 20, 2, CENTER + half(to))
            .up(21, 1)
            .up(21, 2),
    }
}

#[test]
fn one_finger_turns_a_full_turn_per_window_width() {
    // 120 of the trace window's 1280 pixels, from the first frame: no slop.
    let turned = outcome("1 finger 120 px right").turned();
    assert!((turned - 120.0 / 1280.0 * 360.0).abs() < 0.05);
    // Wherever the finger lands, the camera turns around its focus.
    let outcome = outcome("on the table, no pivot");
    assert!((outcome.pivot_after - outcome.pivot_before).length() < 0.5);
}

#[test]
fn the_zoom_limit_holds_exactly() {
    let (_, after) = outcome("pinch 200 -> 2000 px").distance();
    assert!((after - 0.12).abs() < 1e-4);
}

#[test]
fn a_pinch_zooms_by_pixels_not_by_ratio() {
    // Spreading by 200 pixels zooms as far from 200 as from 400 pixels
    // apart, though the fingers' distance doubles in one case and grows by
    // half in the other.
    let (_, from_200) = run_turntable(&pinch(200.0, 400.0)).distance();
    let (_, from_400) = run_turntable(&pinch(400.0, 600.0)).distance();
    assert!((from_200 - from_400).abs() < 1e-4);
    assert!(from_200 > 0.21);
}

#[test]
fn the_finger_left_after_a_pinch_orbits() {
    let outcome = outcome("pinch, lift 1, move other");
    assert!(outcome.turned() > 30.0);
}

#[test]
fn the_pitch_limit_holds_exactly() {
    let (_, limited) = outcome("1 finger 300 px up").pitch();
    assert!((limited - 5.0).abs() < 0.01);
    let (_, free) = outcome("same, no pitch limit").pitch();
    assert!(free < 0.0);
}

#[test]
fn a_view_goes_the_shorter_way_around() {
    let mut camera = PanOrbitCamera {
        target_yaw: 6.0,
        ..default()
    };
    animate_to(&mut camera, ViewAngles { yaw: 0.0, ..HOME });
    // Not back by six radians, but on by 0.28 to a full turn.
    assert!((camera.target_yaw - std::f32::consts::TAU).abs() < 1e-5);
}

#[test]
fn a_jump_matches_the_built_in_cameras_view() {
    // The crate's yaw, pitch and radius are those of `ViewAngles`, so the
    // same three numbers put both cameras in the same place.
    let mut app = turntable_trace_app(true);
    let view = ViewAngles {
        yaw: -2.5,
        pitch: 1.2,
        radius: 1.5,
    };
    let mut cameras = app
        .world_mut()
        .query_filtered::<&mut PanOrbitCamera, With<BenchCamera>>();
    jump_to(
        &mut cameras.single_mut(app.world_mut()).unwrap(),
        PIVOT,
        view,
    );
    app.update();
    let expected = transform_around(PIVOT, view);
    let actual = camera_transform(&mut app);
    assert!(actual.translation.distance(expected.translation) < 1e-5);
    assert!(actual.rotation.angle_between(expected.rotation) < 1e-4);
}
