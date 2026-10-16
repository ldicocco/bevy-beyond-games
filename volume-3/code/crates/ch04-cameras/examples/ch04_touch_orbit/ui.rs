//! The window around the 3D view: a panel with the camera's settings and
//! readouts, a Views window over the scene, and circles where fingers touch.

use std::collections::VecDeque;

use bevy::camera_controller::pan_orbit_camera::extensions::look_to::LookToTrigger;
use bevy::camera_controller::pan_orbit_camera::prelude::*;
use bevy::math::DVec3;
use bevy::prelude::*;
use bevy_egui::{EguiContexts, EguiPrimaryContextPass, egui};
use ch04_cameras::gesture::GestureEvent;
use ch04_cameras::input::{OrbitPivot, PointerGate};
use ch04_cameras::limits::{DistanceLimits, PitchLimits};
use ch04_cameras::scene::{BenchCamera, HOME, PIVOT, Part, Selected, bench_camera};
use ch04_cameras::scene_view::{
    SceneView, begin_scene_view, fit_scene_camera, spawn_egui_camera,
};
use ch04_cameras::views::set_view;
use motion::CurrentMotion;
use zoom::length_per_pixel_at_view_space_pos;

pub struct CameraUiPlugin {
    pub pivot: bool,
}

impl Plugin for CameraUiPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<SceneView>()
            .insert_resource(CameraSettings {
                pivot: self.pivot,
                keep_above_table: true,
            })
            .init_resource::<GestureLog>()
            .add_systems(Startup, (spawn_egui_camera, spawn_camera, gizmos_on_top))
            .add_systems(Update, (apply_settings, log_gestures))
            .add_systems(
                EguiPrimaryContextPass,
                (begin_scene_view, window_ui, touch_markers, fit_scene_camera).chain(),
            );
    }
}

// ANCHOR: settings
/// What the panel's controls choose; applied to the camera as components.
#[derive(Resource)]
pub struct CameraSettings {
    /// Orbit the bearing, instead of the point under the pointer.
    pub pivot: bool,
    pub keep_above_table: bool,
}

fn apply_settings(
    settings: Res<CameraSettings>,
    camera: Single<Entity, With<BenchCamera>>,
    mut commands: Commands,
) {
    if !settings.is_changed() {
        return;
    }
    let mut camera = commands.entity(*camera);
    if settings.pivot {
        camera.insert(OrbitPivot(PIVOT));
    } else {
        camera.remove::<OrbitPivot>();
    }
    if settings.keep_above_table {
        camera.insert(PitchLimits {
            min: 5f32.to_radians(),
            max: 90f32.to_radians(),
        });
    } else {
        camera.remove::<PitchLimits>();
    }
}
// ANCHOR_END: settings

/// The anchor indicator is a gizmo; drawn on top, it shows even when the
/// anchor is inside the part, as the bearing's middle is.
fn gizmos_on_top(mut store: ResMut<GizmoConfigStore>) {
    let (config, _) = store.config_mut::<DefaultGizmoConfigGroup>();
    config.depth_bias = -1.0;
}

fn spawn_camera(mut commands: Commands) {
    // Inactive until the first egui pass has made room for the view.
    commands.spawn((
        bench_camera(),
        Camera {
            is_active: false,
            ..default()
        },
    ));
}

/// The last gestures, newest first, with moves counted.
#[derive(Resource, Default)]
struct GestureLog(VecDeque<(String, u32)>);

fn log_gestures(mut events: MessageReader<GestureEvent>, mut log: ResMut<GestureLog>) {
    for event in events.read() {
        let text = match event {
            GestureEvent::Begin { kind, at } => {
                format!("{kind:?} at {:.0}, {:.0}", at.x, at.y)
            }
            GestureEvent::Move { .. } => {
                if let Some((text, count)) = log.0.front_mut()
                    && text == "Move"
                {
                    *count += 1;
                    continue;
                }
                "Move".to_string()
            }
            GestureEvent::End => "End".to_string(),
            GestureEvent::Tap { at } => format!("Tap at {:.0}, {:.0}", at.x, at.y),
        };
        log.0.push_front((text, 1));
        log.0.truncate(12);
    }
}

// ANCHOR: readouts
/// What the panel shows about the camera.
fn motion_name(motion: &CurrentMotion) -> &'static str {
    match motion {
        CurrentMotion::Stationary => "still",
        CurrentMotion::Momentum { .. } => "gliding",
        _ if motion.is_orbiting() => "orbiting",
        _ if motion.is_panning() => "panning",
        _ => "zooming",
    }
}
// ANCHOR_END: readouts

// ANCHOR: window_ui
/// The panels, the 3D view in what they leave, and a small window floating
/// over the view with the view buttons.
fn window_ui(
    mut contexts: EguiContexts,
    mut view: ResMut<SceneView>,
    mut gate: ResMut<PointerGate>,
    mut settings: ResMut<CameraSettings>,
    mut camera: Single<
        (
            Entity,
            &Camera,
            &mut Transform,
            &mut PanOrbitCamera,
            &DistanceLimits,
        ),
        With<BenchCamera>,
    >,
    mut look_to: MessageWriter<LookToTrigger>,
    selected: Res<Selected>,
    parts: Query<&Part>,
    log: Res<GestureLog>,
) -> Result {
    let ctx = contexts.ctx_mut()?.clone();
    let mut root = egui::Ui::new(
        ctx.clone(),
        "root".into(),
        egui::UiBuilder::new()
            .layer_id(egui::LayerId::background())
            .max_rect(ctx.viewport_rect()),
    );
    let (entity, camera, transform, controller, limits) = &mut *camera;
    egui::Panel::bottom("hint").show(&mut root, |ui| {
        ui.label(
            "One finger or left drag: orbit.  Two fingers: pan and pinch.  \
             Right drag: pan.  Wheel or trackpad pinch: zoom.  Tap: select.",
        );
    });
    egui::Panel::right("camera")
        .exact_size(330.0)
        .show(&mut root, |ui| {
            let part = selected.0.and_then(|e| parts.get(e).ok());
            camera_panel(ui, &mut settings, camera, transform, controller, limits);
            ui.label(format!("Selected: {}", part.map_or("nothing", |p| p.0)));
            ui.separator();
            ui.label("Gestures, newest first");
            for (text, count) in &log.0 {
                match count {
                    1 => ui.monospace(text),
                    n => ui.monospace(format!("{text} x{n}")),
                };
            }
        });
    egui::CentralPanel::default()
        .frame(egui::Frame::NONE)
        .show(&mut root, |ui| view.show(ui, &mut gate));
    // ANCHOR_END: window_ui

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
                for (label, facing) in [
                    ("Front", DVec3::NEG_Z),
                    ("Right", DVec3::NEG_X),
                    ("Top", DVec3::NEG_Y),
                ] {
                    if ui.button(label).clicked() {
                        let rotation = transform.rotation.as_dquat();
                        look_to.write(LookToTrigger::auto_snap_up_direction(
                            facing, *entity, &rotation, controller,
                        ));
                    }
                }
                if ui.button("Home").clicked() {
                    set_view(transform, controller, PIVOT, HOME);
                }
            });
        });
    Ok(())
    // ANCHOR_END: views_window
}

/// The settings and what the camera does.
fn camera_panel(
    ui: &mut egui::Ui,
    settings: &mut CameraSettings,
    camera: &Camera,
    transform: &Transform,
    controller: &PanOrbitCamera,
    limits: &DistanceLimits,
) {
    ui.heading("Camera");
    ui.label("Orbit around");
    ui.radio_value(&mut settings.pivot, false, "the point under the finger");
    ui.radio_value(&mut settings.pivot, true, "the bearing");
    ui.checkbox(&mut settings.keep_above_table, "Keep above the table");
    ui.separator();

    let view_from_world = transform.compute_affine().inverse();
    let pivot_in_view = view_from_world.transform_point3(PIVOT).as_dvec3();
    let pixel =
        length_per_pixel_at_view_space_pos(camera, pivot_in_view).unwrap_or(0.0);
    let pitch = (-transform.forward().y).asin().to_degrees();
    let zoom = &controller.zoom_limits;
    let rows = [
        (
            "Motion",
            motion_name(&controller.current_motion).to_string(),
        ),
        (
            "Distance to bearing",
            format!("{:.3} m", transform.translation.distance(PIVOT)),
        ),
        ("Pixel at bearing", format!("{:.3} mm", pixel * 1000.0)),
        ("View pitch", format!("{pitch:.1}°")),
        (
            "Zoom limits",
            format!("{:.2} to {:.2} m", limits.near, limits.far),
        ),
        (
            "as pixel sizes",
            format!(
                "{:.3} to {:.3} mm",
                zoom.min_size_per_pixel * 1000.0,
                zoom.max_size_per_pixel * 1000.0
            ),
        ),
    ];
    egui::Grid::new("readouts").num_columns(2).show(ui, |ui| {
        for (name, value) in rows {
            ui.label(name);
            ui.label(value);
            ui.end_row();
        }
    });
    ui.separator();
}

/// Circles where fingers touch, and a dot between two of them, so that
/// screenshots of the demo show the gestures.
fn touch_markers(mut contexts: EguiContexts, touches: Res<Touches>) -> Result {
    let ctx = contexts.ctx_mut()?;
    let layer = egui::LayerId::new(egui::Order::Foreground, egui::Id::new("touches"));
    let painter = ctx.layer_painter(layer);
    let fill = egui::Color32::from_white_alpha(70);
    let stroke = egui::Stroke::new(2.0, egui::Color32::WHITE);
    let mut points: Vec<egui::Pos2> = touches
        .iter()
        .map(|t| egui::pos2(t.position().x, t.position().y))
        .collect();
    points.sort_by(|a, b| a.x.total_cmp(&b.x));
    for point in &points {
        painter.circle(*point, 22.0, fill, stroke);
    }
    if let [a, b, ..] = points[..] {
        painter.circle_filled(a.lerp(b, 0.5), 5.0, egui::Color32::WHITE);
    }
    Ok(())
}
