// harness: window frame=245 args="--demo"
//! The bench of `ch04_touch_orbit` under `bevy_panorbit_camera`, the
//! turntable crate, instead of Bevy's built-in camera and this chapter's
//! input plugin.
//!
//! One finger, or the left mouse button: orbit the bearing. Two fingers:
//! pan, and pinch to zoom; the right mouse button: pan. Wheel, or a trackpad
//! pinch on macOS: zoom. The panel shows the camera's numbers and where they
//! are going, and whether egui holds the pointer; the Views window turns the
//! camera to the front, right and top views, and Home puts it back.
//!
//! Options: `--demo` plays scripted touches, with the fingers drawn as
//! circles.
//!
//! Run with: `cargo run -p ch04-cameras --example ch04_turntable`

use std::f32::consts::FRAC_PI_2;

use bevy::prelude::*;
use bevy_egui::{EguiContexts, EguiPlugin, EguiPrimaryContextPass, egui};
use bevy_panorbit_camera::{
    ActiveCameraData, EguiWantsFocus, PanOrbitCamera, PanOrbitCameraPlugin,
};
use ch04_cameras::scene::{BenchCamera, BenchPlugin, HOME, PIVOT};
use ch04_cameras::scene_view::{
    SceneView, begin_scene_view, fit_scene_camera, spawn_egui_camera, touch_markers,
};
use ch04_cameras::script::{TouchScript, play_touch_script};
use ch04_cameras::turntable::{animate_to, jump_to, turntable_camera};
use ch04_cameras::views::ViewAngles;

// ANCHOR: main
fn main() {
    let demo = std::env::args().skip(1).any(|a| a == "--demo");

    let mut app = App::new();
    app.add_plugins(DefaultPlugins.set(WindowPlugin {
        primary_window: Some(Window {
            title: "Turntable camera".into(),
            resolution: (1600, 900).into(),
            ..default()
        }),
        ..default()
    }))
    .add_plugins((EguiPlugin::default(), PanOrbitCameraPlugin, BenchPlugin))
    .init_resource::<SceneView>()
    .add_systems(Startup, (spawn_egui_camera, spawn_camera))
    .add_systems(
        EguiPrimaryContextPass,
        (begin_scene_view, window_ui, touch_markers, fit_scene_camera).chain(),
    );
    if demo {
        app.init_resource::<TouchScript>()
            .add_systems(First, play_touch_script)
            .add_systems(Update, direct_demo);
    }
    app.run();
}
// ANCHOR_END: main

fn spawn_camera(mut commands: Commands) {
    // Inactive until the first egui pass has made room for the view.
    commands.spawn((
        turntable_camera(),
        Camera {
            is_active: false,
            ..default()
        },
    ));
}

/// The panels, the 3D view in what they leave, and the Views window over
/// the view. The view does not sense the pointer: the crate asks egui
/// whether egui wants it, and a view that sensed drags would always be
/// wanted.
fn window_ui(
    mut contexts: EguiContexts,
    mut view: ResMut<SceneView>,
    mut camera: Single<&mut PanOrbitCamera, With<BenchCamera>>,
    egui_wants: Res<EguiWantsFocus>,
    active: Res<ActiveCameraData>,
) -> Result {
    let ctx = contexts.ctx_mut()?.clone();
    let mut root = egui::Ui::new(
        ctx.clone(),
        "root".into(),
        egui::UiBuilder::new()
            .layer_id(egui::LayerId::background())
            .max_rect(ctx.viewport_rect()),
    );
    egui::Panel::bottom("hint").show(&mut root, |ui| {
        ui.label(
            "One finger or left drag: orbit.  Two fingers: pan and pinch.  \
             Right drag: pan.  Wheel or trackpad pinch: zoom.",
        );
    });
    egui::Panel::right("camera")
        .exact_size(330.0)
        .show(&mut root, |ui| {
            turntable_panel(ui, &mut camera, &egui_wants, active.entity.is_some());
        });
    egui::CentralPanel::default()
        .frame(egui::Frame::NONE)
        .show(&mut root, |ui| view.show_passive(ui));

    // ANCHOR: views_window
    let Some(rect) = view.rect else {
        return Ok(());
    };
    egui::Window::new("Views")
        .fixed_pos(rect.min + egui::vec2(12.0, 12.0))
        .resizable(false)
        .collapsible(false)
        .show(&ctx, |ui| {
            ui.horizontal(|ui| {
                // Front and Right look level, so the pitch limit stops them
                // just above the table; Top keeps the yaw.
                let radius = camera.target_radius;
                for (label, yaw, pitch) in [
                    ("Front", 0.0, 0.0),
                    ("Right", FRAC_PI_2, 0.0),
                    ("Top", camera.target_yaw, FRAC_PI_2),
                ] {
                    if ui.button(label).clicked() {
                        animate_to(&mut camera, ViewAngles { yaw, pitch, radius });
                    }
                }
                if ui.button("Home").clicked() {
                    jump_to(&mut camera, PIVOT, HOME);
                }
            });
        });
    Ok(())
    // ANCHOR_END: views_window
}

/// The camera's numbers, now and where they are going, its limits, and who
/// has the pointer.
fn turntable_panel(
    ui: &mut egui::Ui,
    camera: &mut PanOrbitCamera,
    egui_wants: &EguiWantsFocus,
    active: bool,
) {
    ui.heading("Turntable");
    let mut keep_above_table = camera.pitch_lower_limit.is_some();
    if ui
        .checkbox(&mut keep_above_table, "Keep above the table")
        .changed()
    {
        camera.pitch_lower_limit = keep_above_table.then(|| 5f32.to_radians());
    }
    ui.separator();

    // Rounded to a tenth, with no "-0.0".
    let degrees = |radians: f32| {
        let tenths = (radians.to_degrees() * 10.0).round();
        format!("{:.1}°", (tenths + 0.0) / 10.0)
    };
    let meters = |m: f32| format!("{m:.3} m");
    let rows = [
        (
            "Yaw",
            degrees(camera.yaw.unwrap_or(0.0)),
            degrees(camera.target_yaw),
        ),
        (
            "Pitch",
            degrees(camera.pitch.unwrap_or(0.0)),
            degrees(camera.target_pitch),
        ),
        (
            "Distance",
            meters(camera.radius.unwrap_or(0.0)),
            meters(camera.target_radius),
        ),
        (
            "Focus moved",
            meters(camera.focus.distance(PIVOT)),
            meters(camera.target_focus.distance(PIVOT)),
        ),
    ];
    egui::Grid::new("numbers").num_columns(3).show(ui, |ui| {
        ui.label("");
        ui.label("now");
        ui.label("target");
        ui.end_row();
        for (name, now, target) in rows {
            ui.label(name);
            ui.label(now);
            ui.label(target);
            ui.end_row();
        }
    });
    ui.separator();
    let pitch_limits = match camera.pitch_lower_limit {
        Some(low) => format!("{} to 90.0°", degrees(low)),
        None => "none (above -90.0°)".to_string(),
    };
    let yes_no = |b: bool| if b { "yes" } else { "no" };
    let rows = [
        (
            "Zoom limits",
            format!(
                "{:.2} to {:.2} m",
                camera.zoom_lower_limit,
                camera.zoom_upper_limit.unwrap_or(f32::INFINITY)
            ),
        ),
        ("Pitch limits", pitch_limits),
        (
            "egui wants the pointer",
            format!(
                "{} (last frame {})",
                yes_no(egui_wants.curr),
                yes_no(egui_wants.prev)
            ),
        ),
        ("Camera takes input", yes_no(active).to_string()),
    ];
    egui::Grid::new("limits").num_columns(2).show(ui, |ui| {
        for (name, value) in rows {
            ui.label(name);
            ui.label(value);
            ui.end_row();
        }
    });
}

/// The frame at which the script starts; the egui pass has placed the view
/// by then.
const START: u32 = 10;

/// `--demo`: one finger on the table turns the camera around the bearing;
/// two fingers pinch; one of them lifts, and the other one orbits; a finger
/// on the Views window leaves the camera alone; then Front animates.
fn direct_demo(
    mut frame: Local<u32>,
    view: Res<SceneView>,
    mut camera: Single<&mut PanOrbitCamera, With<BenchCamera>>,
    mut commands: Commands,
) {
    *frame += 1;
    if *frame == START
        && let Some(rect) = view.rect
    {
        let center = Vec2::new(rect.center().x, rect.center().y);
        let views_title = Vec2::new(rect.min.x + 60.0, rect.min.y + 24.0);
        let script = TouchScript::default()
            // One finger on the table, dragged right.
            .drag(
                10,
                90,
                1,
                center + Vec2::new(-380.0, 220.0),
                center + Vec2::new(-60.0, 250.0),
            )
            // Two fingers spread apart around the bearing...
            .down(115, 2, center - Vec2::new(90.0, 0.0))
            .down(115, 3, center + Vec2::new(90.0, 0.0))
            .slide(115, 20, 2, center - Vec2::new(150.0, 0.0))
            .slide(115, 20, 3, center + Vec2::new(150.0, 0.0))
            // ...one lifts, and the other one moves on.
            .up(137, 2)
            .slide(140, 60, 3, center + Vec2::new(-60.0, 60.0))
            .up(202, 3)
            // A finger on the Views window's title, dragged over the view.
            .drag(
                215,
                40,
                4,
                views_title,
                views_title + Vec2::new(200.0, 160.0),
            );
        commands.insert_resource(script);
    }
    if *frame == START + 270 {
        let radius = camera.target_radius;
        animate_to(
            &mut camera,
            ViewAngles {
                yaw: 0.0,
                pitch: 0.0,
                radius,
            },
        );
    }
}
