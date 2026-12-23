//! The mouse through the same recognizer: the left button orbits, the right
//! button pans, the wheel zooms.

use std::time::Duration;

use bevy::camera_controller::pan_orbit_camera::prelude::PanOrbitCamera;
use bevy::input::ButtonState;
use bevy::input::mouse::{MouseButtonInput, MouseScrollUnit, MouseWheel};
use bevy::input::touch::TouchPhase;
use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use ch04_cameras::scene::{BenchCamera, PIVOT, bench_camera};
use ch04_cameras::trace::{CENTER, camera_transform, trace_app};

fn window(app: &mut App) -> Entity {
    let mut windows = app
        .world_mut()
        .query_filtered::<Entity, With<PrimaryWindow>>();
    windows.single(app.world()).unwrap()
}

fn move_cursor(app: &mut App, position: Vec2) {
    let window = window(app);
    let mut window = app.world_mut().get_mut::<Window>(window).unwrap();
    window.set_cursor_position(Some(position));
}

fn button(app: &mut App, button: MouseButton, state: ButtonState) {
    let window = window(app);
    app.world_mut().write_message(MouseButtonInput {
        button,
        state,
        window,
    });
}

/// Holds `pressed` and moves the cursor 120 px right over 20 frames.
fn drag(app: &mut App, pressed: MouseButton) {
    move_cursor(app, CENTER);
    app.update();
    button(app, pressed, ButtonState::Pressed);
    app.update();
    for step in 1..=20 {
        move_cursor(app, CENTER + Vec2::X * 6.0 * step as f32);
        app.update();
    }
    button(app, pressed, ButtonState::Released);
    app.update();
    app.update();
}

#[test]
fn the_left_button_orbits_like_one_finger() {
    let mut app = trace_app(true);
    let before = camera_transform(&mut app);
    drag(&mut app, MouseButton::Left);
    let after = camera_transform(&mut app);
    let turned = before.rotation.angle_between(after.rotation);
    assert!((turned - 108.0 * 0.005).abs() < 1e-3);
    let distance = |t: Transform| t.translation.distance(PIVOT);
    assert!((distance(before) - distance(after)).abs() < 1e-4);
}

#[test]
fn the_right_button_pans() {
    let mut app = trace_app(true);
    let before = camera_transform(&mut app);
    drag(&mut app, MouseButton::Right);
    let after = camera_transform(&mut app);
    assert!(before.rotation.angle_between(after.rotation) < 1e-4);
    assert!(before.translation.distance(after.translation) > 0.01);
}

/// A zoom started by the wheel ends when its smoothed velocity is zero, so
/// it needs the controller's smoothing back.
fn smooth_zoom(app: &mut App) {
    let mut cameras = app.world_mut().query::<&mut PanOrbitCamera>();
    cameras.single_mut(app.world_mut()).unwrap().smoothing.zoom =
        Duration::from_millis(60);
}

/// One notch of the wheel, toward the screen.
fn wheel(app: &mut App) {
    let window = window(app);
    app.world_mut().write_message(MouseWheel {
        unit: MouseScrollUnit::Line,
        x: 0.0,
        y: 1.0,
        window,
        phase: TouchPhase::Moved,
    });
}

#[test]
fn the_wheel_zooms_toward_the_pivot() {
    let mut app = trace_app(true);
    smooth_zoom(&mut app);
    let before = camera_transform(&mut app);
    move_cursor(&mut app, CENTER);
    app.update();
    wheel(&mut app);
    for _ in 0..30 {
        app.update();
    }
    let after = camera_transform(&mut app);
    assert!(after.translation.distance(PIVOT) < before.translation.distance(PIVOT));
    assert!(before.rotation.angle_between(after.rotation) < 1e-4);
}

#[test]
fn the_wheel_still_zooms_after_the_camera_it_zoomed_is_gone() {
    let mut app = trace_app(true);
    smooth_zoom(&mut app);
    move_cursor(&mut app, CENTER);
    app.update();
    wheel(&mut app);
    app.update();
    // The zoom is still running when its camera is despawned, and a new
    // camera takes its place.
    let mut cameras = app
        .world_mut()
        .query_filtered::<Entity, With<BenchCamera>>();
    let old = cameras.single(app.world()).unwrap();
    app.world_mut().despawn(old);
    app.update();
    app.world_mut().spawn(bench_camera());
    smooth_zoom(&mut app);
    app.update();
    let before = camera_transform(&mut app);
    wheel(&mut app);
    for _ in 0..30 {
        app.update();
    }
    let after = camera_transform(&mut app);
    assert!(after.translation.distance(PIVOT) < before.translation.distance(PIVOT));
}
