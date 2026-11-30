// harness: window frame=150
//! An egui inspector for a small geometric-algebra scene: a vector `a`, a plane
//! (bivector) `B`, and what you can derive from them.
//!
//! Demonstrates: egui panels and windows next to a 3D view, sliders and drag
//! values bound to ECS components and resources without spurious change
//! detection, a table (`egui::Grid`), a live plot (`egui_plot`), a 3D viewport
//! fitted to the space the panels leave free, and input arbitration between
//! egui, picking and a custom camera control.
//!
//! Controls: edit values in the panels; drag the white sphere (the tip of `a`)
//! in the 3D view; right-drag to orbit, scroll to zoom; Space toggles rotation.
//!
//! Run with: `cargo run -p egui-tools --bin ch23_ga_inspector`

use std::collections::VecDeque;

use bevy::camera::visibility::RenderLayers;
use bevy::camera::{CameraOutputMode, Viewport};
use bevy::ecs::system::SystemParam;
use bevy::input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll};
use bevy::prelude::*;
use bevy::render::render_resource::BlendState;
use bevy_egui::input::{egui_wants_any_keyboard_input, egui_wants_any_pointer_input};
use bevy_egui::{
    EguiContexts, EguiGlobalSettings, EguiPlugin, EguiPrimaryContextPass,
    PrimaryEguiContext, egui,
};
use egui_plot::{Legend, Line, Plot, PlotPoints};
use egui_tools::ga::{self, Bivector};

const HISTORY_SECS: f64 = 6.0;

fn main() {
    App::new()
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: "GA inspector".into(),
                resolution: (1280, 760).into(),
                ..default()
            }),
            ..default()
        }))
        .add_plugins((EguiPlugin::default(), MeshPickingPlugin))
        .insert_resource(ClearColor(Color::srgb_u8(20, 22, 27)))
        .init_resource::<Rotor>()
        .init_resource::<Display>()
        .init_resource::<Orbit>()
        .init_resource::<History>()
        .init_resource::<PlaneUpdates>()
        .add_systems(Startup, setup)
        .add_systems(
            Update,
            (
                // ANCHOR: run_conditions
                // Camera control must not react while egui uses the mouse
                // (dragging a slider), and the shortcut must not fire while you
                // type into a text field.
                orbit_camera.run_if(not(egui_wants_any_pointer_input)),
                toggle_rotation.run_if(not(egui_wants_any_keyboard_input)),
                // ANCHOR_END: run_conditions
                advance_rotor,
                sync_tip,
                orient_plane,
                draw_vectors,
            ),
        )
        .add_systems(EguiPrimaryContextPass, inspector_ui)
        .run();
}

// ANCHOR: data
/// The vector `a`. It lives on the draggable tip entity.
#[derive(Component, Clone, Copy, PartialEq)]
struct VectorA(Vec3);

/// The plane element `B`. It lives on the translucent plane entity.
#[derive(Component, Clone, Copy, PartialEq)]
struct PlaneB(Bivector);

/// The rotor `R = exp(-B angle / 2)` applied to `a`.
#[derive(Resource, Clone, Copy, PartialEq)]
struct Rotor {
    angle_deg: f32,
    speed_deg: f32,
    running: bool,
}

/// Which derived vectors to draw.
#[derive(Resource, Clone, Copy, PartialEq)]
struct Display {
    projection: bool,
    rejection: bool,
    reflection: bool,
    rotated: bool,
}
// ANCHOR_END: data

impl Default for Rotor {
    fn default() -> Self {
        Self {
            angle_deg: 0.0,
            speed_deg: 90.0,
            running: true,
        }
    }
}

impl Default for Display {
    fn default() -> Self {
        Self {
            projection: true,
            rejection: true,
            reflection: false,
            rotated: true,
        }
    }
}

#[derive(Resource)]
struct Orbit {
    yaw: f32,
    pitch: f32,
    distance: f32,
}

impl Default for Orbit {
    fn default() -> Self {
        Self {
            yaw: -0.75,
            pitch: 0.35,
            distance: 7.0,
        }
    }
}

/// Recent samples of the rotated vector, for the plot: (time, x, y, z).
#[derive(Resource, Default)]
struct History(VecDeque<[f64; 4]>);

/// How often `Changed<PlaneB>` fired: a live check of our change detection.
#[derive(Resource, Default)]
struct PlaneUpdates(u32);

#[derive(Component)]
struct WorldCamera;

#[derive(Component)]
struct TipMaterial(Handle<StandardMaterial>);

// ANCHOR: cameras
fn setup(
    mut commands: Commands,
    mut egui_settings: ResMut<EguiGlobalSettings>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    // By default bevy_egui attaches its context to the first camera. We want a
    // dedicated UI camera instead, so the 3D camera can get a smaller viewport.
    egui_settings.auto_create_primary_context = false;
    commands.spawn((WorldCamera, Camera3d::default(), Transform::default()));
    commands.spawn((
        PrimaryEguiContext,
        Camera2d,
        RenderLayers::none(), // render no world entities, only egui
        Camera {
            order: 1, // after (on top of) the 3D camera
            output_mode: CameraOutputMode::Write {
                blend_state: Some(BlendState::ALPHA_BLENDING),
                clear_color: ClearColorConfig::None,
            },
            clear_color: ClearColorConfig::Custom(Color::NONE),
            ..default()
        },
    ));
    // ANCHOR_END: cameras

    commands.spawn((
        DirectionalLight {
            illuminance: 6_000.0,
            ..default()
        },
        Transform::from_xyz(3.0, 6.0, 4.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));
    commands.insert_resource(GlobalAmbientLight {
        brightness: 400.0,
        ..default()
    });

    // The plane B: a translucent square, oriented by `orient_plane`.
    commands.spawn((
        Name::new("B"),
        PlaneB(Bivector::wedge(Vec3::X, Vec3::new(0.0, 1.0, 0.3))),
        Mesh3d(meshes.add(Plane3d::new(Vec3::Z, Vec2::splat(1.0)))),
        MeshMaterial3d(materials.add(StandardMaterial {
            base_color: Color::srgba(0.35, 0.55, 1.0, 0.35),
            alpha_mode: AlphaMode::Blend,
            cull_mode: None,
            double_sided: true,
            unlit: true,
            ..default()
        })),
        Transform::default(),
        Pickable::IGNORE,
    ));

    // The tip of a: a sphere you can drag with the mouse.
    let tip_material = materials.add(Color::WHITE);
    commands
        .spawn((
            Name::new("a"),
            VectorA(Vec3::new(1.0, 0.8, 1.3)),
            Mesh3d(meshes.add(Sphere::new(0.09))),
            MeshMaterial3d(tip_material.clone()),
            TipMaterial(tip_material),
            Transform::default(),
        ))
        .observe(drag_tip)
        .observe(
            |over: On<PointerOver>,
             tips: Query<&TipMaterial>,
             mut mats: ResMut<Assets<StandardMaterial>>| {
                if let Ok(tip) = tips.get(over.entity)
                    && let Some(mut m) = mats.get_mut(&tip.0)
                {
                    m.base_color = Color::srgb(1.0, 0.8, 0.2);
                }
            },
        )
        .observe(
            |out: On<PointerOut>,
             tips: Query<&TipMaterial>,
             mut mats: ResMut<Assets<StandardMaterial>>| {
                if let Ok(tip) = tips.get(out.entity)
                    && let Some(mut m) = mats.get_mut(&tip.0)
                {
                    m.base_color = Color::WHITE;
                }
            },
        );
}

// ANCHOR: drag_tip
/// Dragging the tip moves `a` in the plane facing the camera. egui shows the
/// new values next frame without any extra code: it re-reads them every frame.
fn drag_tip(
    drag: On<PointerDrag>,
    camera: Single<(&Camera, &GlobalTransform), With<WorldCamera>>,
    mut vectors: Query<&mut VectorA>,
) {
    let (camera, camera_transform) = *camera;
    let Ok(mut vector) = vectors.get_mut(drag.entity) else {
        return;
    };
    let Ok(ray) = camera.viewport_to_world(camera_transform, drag.pointer.position)
    else {
        return;
    };
    let facing = InfinitePlane3d::new(camera_transform.back());
    if let Some(point) = ray.plane_intersection_point(vector.0, facing) {
        vector.0 = point;
    }
}
// ANCHOR_END: drag_tip

fn orbit_camera(
    buttons: Res<ButtonInput<MouseButton>>,
    motion: Res<AccumulatedMouseMotion>,
    scroll: Res<AccumulatedMouseScroll>,
    mut orbit: ResMut<Orbit>,
    mut camera: Single<&mut Transform, With<WorldCamera>>,
) {
    if buttons.pressed(MouseButton::Right) {
        orbit.yaw -= motion.delta.x * 0.005;
        orbit.pitch = (orbit.pitch + motion.delta.y * 0.005).clamp(-1.4, 1.4);
    }
    orbit.distance = (orbit.distance * (1.0 - scroll.delta.y * 0.02)).clamp(2.0, 30.0);
    let rotation = Quat::from_euler(EulerRot::YXZ, orbit.yaw, -orbit.pitch, 0.0);
    let target = Vec3::new(0.0, 0.5, 0.0);
    **camera =
        Transform::from_translation(target + rotation * Vec3::Z * orbit.distance)
            .looking_at(target, Vec3::Y);
}

fn toggle_rotation(keys: Res<ButtonInput<KeyCode>>, mut rotor: ResMut<Rotor>) {
    if keys.just_pressed(KeyCode::Space) {
        rotor.running = !rotor.running;
    }
}

fn advance_rotor(
    mut rotor: ResMut<Rotor>,
    mut history: ResMut<History>,
    time: Res<Time>,
    vectors: Query<&VectorA>,
    planes: Query<&PlaneB>,
) {
    if rotor.running {
        let step = rotor.speed_deg * time.delta_secs();
        rotor.angle_deg = (rotor.angle_deg + step).rem_euclid(360.0);
    }
    let (Ok(a), Ok(b)) = (vectors.single(), planes.single()) else {
        return;
    };
    let r = ga::rotate(a.0, b.0, rotor.angle_deg.to_radians()).as_dvec3();
    let t = time.elapsed_secs_f64();
    history.0.push_back([t, r.x, r.y, r.z]);
    while history.0.front().is_some_and(|s| s[0] < t - HISTORY_SECS) {
        history.0.pop_front();
    }
}

fn sync_tip(mut tips: Query<(&VectorA, &mut Transform), Changed<VectorA>>) {
    for (vector, mut transform) in &mut tips {
        transform.translation = vector.0;
    }
}

// ANCHOR: orient_plane
/// Runs its body only when `PlaneB` changed. With a careless egui system this
/// would be every frame; the counter shows in the UI.
fn orient_plane(
    mut planes: Query<(&PlaneB, &mut Transform), Changed<PlaneB>>,
    mut updates: ResMut<PlaneUpdates>,
) {
    for (plane, mut transform) in &mut planes {
        let normal = plane.0.dual().normalize_or(Vec3::Z);
        transform.rotation = Quat::from_rotation_arc(Vec3::Z, normal);
        // A bivector's magnitude is an area: scale the square's side by its root.
        transform.scale = Vec3::splat(1.6 * plane.0.norm().sqrt().max(0.05));
        updates.0 += 1;
    }
}
// ANCHOR_END: orient_plane

fn draw_vectors(
    vectors: Query<&VectorA>,
    planes: Query<&PlaneB>,
    rotor: Res<Rotor>,
    display: Res<Display>,
    mut gizmos: Gizmos,
) {
    let (Ok(a), Ok(b)) = (vectors.single(), planes.single()) else {
        return;
    };
    let (a, b) = (a.0, b.0);
    gizmos.grid(
        Quat::from_rotation_x(std::f32::consts::FRAC_PI_2),
        UVec2::splat(10),
        Vec2::splat(0.5),
        Color::srgba(1.0, 1.0, 1.0, 0.06),
    );
    gizmos.axes(Transform::IDENTITY, 1.0);
    gizmos.arrow(Vec3::ZERO, a, Color::WHITE);
    let p = ga::project(a, b);
    if display.projection {
        gizmos.arrow(Vec3::ZERO, p, Color::srgb(0.35, 0.65, 1.0));
    }
    if display.rejection {
        gizmos.arrow(p, a, Color::srgb(0.4, 0.9, 0.5));
    }
    if display.reflection {
        gizmos.arrow(Vec3::ZERO, ga::reflect(a, b), Color::srgb(0.85, 0.5, 1.0));
    }
    if display.rotated {
        let r = ga::rotate(a, b, rotor.angle_deg.to_radians());
        gizmos.arrow(Vec3::ZERO, r, Color::srgb(1.0, 0.75, 0.2));
    }
}

// ANCHOR: inspector_ui
/// Everything the inspector shows and edits.
#[derive(SystemParam)]
struct Inspected<'w, 's> {
    vectors: Query<'w, 's, (&'static mut VectorA, &'static mut Name)>,
    planes: Query<'w, 's, &'static mut PlaneB>,
    rotor: ResMut<'w, Rotor>,
    display: ResMut<'w, Display>,
    history: Res<'w, History>,
    plane_updates: Res<'w, PlaneUpdates>,
}

fn inspector_ui(
    mut contexts: EguiContexts,
    inspected: Inspected,
    mut camera: Single<&mut Camera, With<WorldCamera>>,
) -> Result {
    let Inspected {
        mut vectors,
        mut planes,
        mut rotor,
        mut display,
        history,
        plane_updates,
    } = inspected;
    let ctx = contexts.ctx_mut()?;
    // egui 0.36 shows panels inside a `Ui`; this one covers the window.
    let mut root = egui::Ui::new(
        ctx.clone(),
        "root".into(),
        egui::UiBuilder::new()
            .layer_id(egui::LayerId::background())
            .max_rect(ctx.viewport_rect()),
    );
    let (mut vector, mut name) = vectors.single_mut()?;
    let mut plane = planes.single_mut()?;

    egui::Panel::top("toolbar").show(&mut root, |ui| {
        ui.horizontal(|ui| {
            ui.strong("GA inspector");
            ui.separator();
            // Edit a copy of the resource; `set_if_neq` writes it back only if
            // a checkbox was actually toggled.
            let mut shown = *display;
            ui.checkbox(&mut shown.projection, "projection");
            ui.checkbox(&mut shown.rejection, "rejection");
            ui.checkbox(&mut shown.reflection, "reflection");
            ui.checkbox(&mut shown.rotated, "rotated");
            display.set_if_neq(shown);
            ui.separator();
            ui.label(format!(
                "Changed<PlaneB> has fired {} time(s)",
                plane_updates.0
            ));
        });
    });

    egui::Panel::left("inspector")
        .default_size(270.0)
        .show(&mut root, |ui| {
            ui.heading("Inspector");
            // ANCHOR: edit_components
            // Components: same pattern. Copy, edit the copy, write back if different.
            let mut label = name.as_str().to_string();
            ui.horizontal(|ui| {
                ui.label("name");
                ui.text_edit_singleline(&mut label);
            });
            if label != name.as_str() {
                name.set(label);
            }
            let mut a = vector.0;
            egui::CollapsingHeader::new("vector a")
                .default_open(true)
                .show(ui, |ui| {
                    for (axis, value) in ["e1", "e2", "e3"].into_iter().zip(a.as_mut())
                    {
                        ui.add(
                            egui::DragValue::new(value)
                                .speed(0.01)
                                .prefix(format!("{axis}: ")),
                        );
                    }
                });
            vector.set_if_neq(VectorA(a));

            let mut b = plane.0;
            egui::CollapsingHeader::new("bivector B")
                .default_open(true)
                .show(ui, |ui| {
                    for (label, value) in [
                        ("e23", &mut b.e23),
                        ("e31", &mut b.e31),
                        ("e12", &mut b.e12),
                    ] {
                        ui.add(
                            egui::DragValue::new(value)
                                .speed(0.01)
                                .prefix(format!("{label}: ")),
                        );
                    }
                    if ui.button("normalize").clicked() {
                        let n = b.dual().normalize_or(Vec3::Z);
                        b = Bivector {
                            e23: n.x,
                            e31: n.y,
                            e12: n.z,
                        };
                    }
                });
            plane.set_if_neq(PlaneB(b));
            // ANCHOR_END: edit_components

            let mut r = *rotor;
            egui::CollapsingHeader::new("rotor R = exp(-B t/2)")
                .default_open(true)
                .show(ui, |ui| {
                    ui.add(
                        egui::Slider::new(&mut r.angle_deg, 0.0..=360.0)
                            .text("angle (deg)"),
                    );
                    ui.add(
                        egui::Slider::new(&mut r.speed_deg, -180.0..=180.0)
                            .text("deg/s"),
                    );
                    ui.checkbox(&mut r.running, "rotate (Space)");
                });
            rotor.set_if_neq(r);
        });

    // ANCHOR: plot
    egui::Panel::bottom("plot")
        .default_size(190.0)
        .show(&mut root, |ui| {
            ui.label("components of R a ~R over the last seconds");
            let series = |i: usize| -> PlotPoints {
                history.0.iter().map(|s| [s[0], s[i]]).collect()
            };
            Plot::new("rotated")
                .legend(Legend::default())
                .include_y(-2.0)
                .include_y(2.0)
                .allow_scroll(false)
                .show(ui, |plot| {
                    plot.line(
                        Line::new("e1", series(1))
                            .color(egui::Color32::from_rgb(230, 90, 90)),
                    );
                    plot.line(
                        Line::new("e2", series(2))
                            .color(egui::Color32::from_rgb(90, 200, 110)),
                    );
                    plot.line(
                        Line::new("e3", series(3))
                            .color(egui::Color32::from_rgb(90, 140, 240)),
                    );
                });
        });
    // ANCHOR_END: plot

    // ANCHOR: table
    let (a, b) = (vector.0, plane.0);
    egui::Window::new("Derived quantities")
        // Pinned to the top-right corner (an anchored window cannot be dragged).
        .anchor(egui::Align2::RIGHT_TOP, egui::vec2(-12.0, 44.0))
        .show(ctx, |ui| {
            egui::Grid::new("quantities")
                .striped(true)
                .num_columns(2)
                .show(ui, |ui| {
                    let angle =
                        (ga::reject(a, b).length() / a.length()).asin().to_degrees();
                    let rows = [
                        ("|a|", format!("{:.3}", a.length())),
                        ("|B|", format!("{:.3}", b.norm())),
                        ("a . B", fmt_vec(ga::inner(a, b))),
                        ("a ^ B", format!("{:.3} e123", ga::outer(a, b))),
                        ("projection", fmt_vec(ga::project(a, b))),
                        ("rejection", fmt_vec(ga::reject(a, b))),
                        ("angle(a, B)", format!("{angle:.1} deg")),
                    ];
                    for (quantity, value) in rows {
                        ui.label(quantity);
                        ui.monospace(value);
                        ui.end_row();
                    }
                });
        });
    // ANCHOR_END: table

    // ANCHOR: viewport
    // Whatever the panels left free is the 3D viewport (egui points -> pixels).
    let free = root.available_rect_before_wrap();
    let scale = ctx.pixels_per_point();
    let viewport = Viewport {
        physical_position: UVec2::new(
            (free.min.x * scale) as u32,
            (free.min.y * scale) as u32,
        ),
        physical_size: UVec2::new(
            (free.width() * scale) as u32,
            (free.height() * scale) as u32,
        ),
        ..default()
    };
    if camera
        .viewport
        .as_ref()
        .map(|v| (v.physical_position, v.physical_size))
        != Some((viewport.physical_position, viewport.physical_size))
    {
        camera.viewport = Some(viewport);
    }
    // ANCHOR_END: viewport
    Ok(())
}
// ANCHOR_END: inspector_ui

fn fmt_vec(v: Vec3) -> String {
    format!("({:6.3}, {:6.3}, {:6.3})", v.x, v.y, v.z)
}
