// harness: window frame=150
//! The magnetic field of a dipole as a 3D arrow field, with a moving probe.
//!
//! Demonstrates: 3D gizmos (`arrow`, `circle`, `arc_3d`, `grid`, `text`), retained
//! gizmos (`GizmoAsset` + `Gizmo` component) for static geometry, a gizmo config
//! group with `depth_bias` for an always-on-top overlay, and an oriented
//! translucent disc mesh showing the field's plane (its bivector).
//!
//! Controls: [F] field arrows, [L] field lines, [P] probe overlay.
//!
//! Run with: `cargo run --example ch19_vector_field`

use std::f32::consts::{FRAC_PI_2, PI, TAU};

use bevy::camera::visibility::RenderLayers;
use bevy::gizmos::gizmos::GizmoBuffer;
use bevy::prelude::*;

// ANCHOR: field
/// Magnetic field of a point dipole with moment `m` along +Y, in arbitrary
/// units: B(r) = (3 (m . r^) r^ - m) / |r|^3.
fn dipole_field(position: Vec3) -> Vec3 {
    let moment = Vec3::Y;
    let r = position.length();
    let r_hat = position / r;
    (3.0 * moment.dot(r_hat) * r_hat - moment) / (r * r * r)
}

/// Maps |B| (which spans several decades) to a perceptual blue-magenta-yellow ramp.
fn magnitude_color(magnitude: f32) -> Color {
    // log10 |B| from -2.5 (weak, far away) to 0 (strong, close to the dipole).
    let t = ((magnitude.log10() + 2.5) / 2.5).clamp(0.0, 1.0);
    let stops = [
        Oklaba::from(Color::srgb(0.20, 0.25, 0.75)),
        Oklaba::from(Color::srgb(0.80, 0.25, 0.60)),
        Oklaba::from(Color::srgb(1.00, 0.85, 0.25)),
    ];
    let color = if t < 0.5 {
        stops[0].mix(&stops[1], t * 2.0)
    } else {
        stops[1].mix(&stops[2], t * 2.0 - 1.0)
    };
    color.into()
}
// ANCHOR_END: field

/// Immediate-mode overlay drawn around the probe; always on top.
#[derive(Default, Reflect, GizmoConfigGroup)]
struct ProbeGizmos;

#[derive(Component)]
struct Probe;

/// The translucent disc spanning the field's plane at the probe.
#[derive(Component)]
struct FieldPlaneDisc;

/// Retained gizmo layers that can be switched on and off.
#[derive(Component)]
enum StaticLayer {
    Arrows,
    FieldLines,
}

fn main() {
    App::new()
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: "ch19 - dipole vector field".into(),
                ..default()
            }),
            ..default()
        }))
        .insert_resource(ClearColor(Color::srgb(0.05, 0.06, 0.08)))
        .insert_resource(GlobalAmbientLight {
            brightness: 300.0,
            ..default()
        })
        // ANCHOR: probe_group
        .insert_gizmo_config(
            ProbeGizmos,
            GizmoConfig {
                line: GizmoLineConfig {
                    width: 3.5,
                    ..default()
                },
                // -1 = always drawn in front of other geometry (an "x-ray" overlay).
                depth_bias: -1.0,
                ..default()
            },
        )
        // ANCHOR_END: probe_group
        .add_systems(
            Startup,
            (spawn_scene, spawn_field_arrows, spawn_field_lines),
        )
        .add_systems(
            Update,
            (
                // The billboard label needs this frame's camera rotation.
                (orbit_camera, draw_probe_overlay).chain(),
                move_probe,
                draw_floor_grid,
                toggle_layers,
            ),
        )
        .run();
}

fn spawn_scene(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    commands.spawn((
        Camera3d::default(),
        Transform::from_xyz(0.0, 4.0, 13.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));
    commands.spawn((
        DirectionalLight {
            illuminance: 4000.0,
            ..default()
        },
        Transform::from_xyz(3.0, 8.0, 5.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));

    // The dipole itself: a bar magnet, north (red) half on top.
    let half = meshes.add(Cylinder::new(0.18, 0.35));
    for (y, color) in [
        (0.175, Color::srgb(0.85, 0.2, 0.2)),
        (-0.175, Color::srgb(0.2, 0.35, 0.85)),
    ] {
        commands.spawn((
            Mesh3d(half.clone()),
            MeshMaterial3d(materials.add(color)),
            Transform::from_xyz(0.0, y, 0.0),
        ));
    }

    // The probe: a small glowing sphere.
    commands.spawn((
        Probe,
        Mesh3d(meshes.add(Sphere::new(0.12))),
        MeshMaterial3d(materials.add(StandardMaterial {
            base_color: Color::WHITE,
            emissive: LinearRgba::rgb(2.0, 2.0, 2.0),
            ..default()
        })),
        Transform::default(),
    ));

    // ANCHOR: disc
    // The field plane at the probe: a Circle mesh (it lies in the XY plane,
    // normal +Z) that we rotate so its normal follows B. Translucent and
    // double-sided so we can see the arrows through it from any side.
    commands.spawn((
        FieldPlaneDisc,
        Mesh3d(meshes.add(Circle::new(0.7))),
        MeshMaterial3d(materials.add(StandardMaterial {
            base_color: Color::srgba(0.3, 0.9, 1.0, 0.25),
            alpha_mode: AlphaMode::Blend,
            unlit: true,
            double_sided: true,
            cull_mode: None,
            ..default()
        })),
        Transform::default(),
    ));
    // ANCHOR_END: disc
}

// ANCHOR: retained_arrows
/// Builds the arrow lattice once into a `GizmoAsset`. The `Gizmo` component
/// then draws it every frame without re-submitting a single vertex.
fn spawn_field_arrows(
    mut commands: Commands,
    mut gizmo_assets: ResMut<Assets<GizmoAsset>>,
) {
    let mut arrows = GizmoAsset::new();
    let coords = |n: i32, spacing: f32| (-n..=n).map(move |i| i as f32 * spacing);
    for x in coords(3, 1.25) {
        for y in coords(2, 1.25) {
            for z in coords(3, 1.25) {
                let position = Vec3::new(x, y, z);
                if position.length() < 1.0 {
                    continue; // too close to the singularity at the origin
                }
                let field = dipole_field(position);
                // Fixed-length arrows show direction; color shows magnitude.
                let half = field.normalize() * 0.3;
                arrows
                    .arrow(
                        position - half,
                        position + half,
                        magnitude_color(field.length()),
                    )
                    .with_tip_length(0.15);
            }
        }
    }
    commands.spawn((
        StaticLayer::Arrows,
        Gizmo {
            handle: gizmo_assets.add(arrows),
            line_config: GizmoLineConfig {
                width: 2.0,
                ..default()
            },
            ..default()
        },
    ));
}
// ANCHOR_END: retained_arrows

// ANCHOR: field_lines
/// Traces field lines by integrating dr/ds = B/|B| (unit speed along the line)
/// with classic RK4, starting near the north pole in six meridian planes.
fn spawn_field_lines(
    mut commands: Commands,
    mut gizmo_assets: ResMut<Assets<GizmoAsset>>,
) {
    let direction = |p: Vec3| dipole_field(p).normalize();
    let mut lines = GizmoAsset::new();
    for meridian in 0..6 {
        let azimuth = meridian as f32 * TAU / 6.0;
        for polar in [0.25_f32, 0.42, 0.62] {
            let mut p = 0.6
                * Vec3::new(
                    polar.sin() * azimuth.cos(),
                    polar.cos(),
                    polar.sin() * azimuth.sin(),
                );
            let mut points = vec![p];
            let h = 0.04;
            for _ in 0..1500 {
                let k1 = direction(p);
                let k2 = direction(p + 0.5 * h * k1);
                let k3 = direction(p + 0.5 * h * k2);
                let k4 = direction(p + h * k3);
                p += h / 6.0 * (k1 + 2.0 * k2 + 2.0 * k3 + k4);
                points.push(p);
                if p.length() < 0.6 || p.length() > 5.5 {
                    break;
                }
            }
            lines.linestrip(points, Color::srgba(0.75, 0.8, 0.9, 0.35));
        }
    }
    commands.spawn((
        StaticLayer::FieldLines,
        Gizmo {
            handle: gizmo_assets.add(lines),
            line_config: GizmoLineConfig {
                width: 1.5,
                ..default()
            },
            ..default()
        },
    ));
}
// ANCHOR_END: field_lines

fn probe_position(t: f32) -> Vec3 {
    let angle = 0.35 * t;
    Vec3::new(
        2.6 * angle.cos(),
        1.6 * (2.0 * angle).sin(),
        2.6 * angle.sin(),
    )
}

// ANCHOR: move_probe
fn move_probe(
    time: Res<Time>,
    mut probe: Single<&mut Transform, With<Probe>>,
    mut disc: Single<&mut Transform, (With<FieldPlaneDisc>, Without<Probe>)>,
) {
    let position = probe_position(time.elapsed_secs());
    probe.translation = position;
    // Rotate the disc so that its local +Z (the Circle's normal) points along B.
    let normal = dipole_field(position).normalize();
    disc.translation = position;
    disc.rotation = Quat::from_rotation_arc(Vec3::Z, normal);
}
// ANCHOR_END: move_probe

// ANCHOR: overlay
fn draw_probe_overlay(
    time: Res<Time>,
    camera: Single<&Transform, With<Camera3d>>,
    mut gizmos: Gizmos<ProbeGizmos>,
) {
    let t = time.elapsed_secs();
    let position = probe_position(t);
    let field = dipole_field(position);
    let normal = field.normalize();

    // The field vector itself (length on a log scale so it stays readable).
    let length = 0.6 + 0.25 * (field.length().log10() + 2.5);
    gizmos
        .arrow(
            position,
            position + normal * length,
            Color::srgb(1.0, 0.95, 0.4),
        )
        .with_tip_length(0.2);

    // The field plane, as an oriented disc rim (see `draw_oriented_plane`).
    draw_oriented_plane(
        &mut gizmos,
        position,
        normal,
        0.7,
        Color::srgb(0.3, 0.9, 1.0),
    );

    // A billboard label: text in the camera's XY plane always faces the viewer.
    gizmos.text(
        Isometry3d::new(position + Vec3::Y * 0.95, camera.rotation),
        &format!("|B| = {:.3}", field.length()),
        0.2,
        Vec2::ZERO,
        Color::WHITE,
    );
}
// ANCHOR_END: overlay

// ANCHOR: oriented_plane
/// Draws an oriented plane element (think: a bivector) centered at `center`:
/// a rim circle and an arc with an arrowhead showing its sense of rotation,
/// counterclockwise when seen from the tip of `normal`. Works on any gizmo
/// buffer: `Gizmos<G>` (immediate) and `GizmoAsset` (retained) both deref to it.
fn draw_oriented_plane<G: GizmoConfigGroup>(
    gizmos: &mut GizmoBuffer<G, ()>,
    center: Vec3,
    normal: Vec3,
    radius: f32,
    color: Color,
) {
    let normal = normal.normalize();
    // `circle` lies in its local XY plane (normal +Z)...
    let rim = Quat::from_rotation_arc(Vec3::Z, normal);
    gizmos
        .circle(Isometry3d::new(center, rim), radius, color)
        .resolution(48);
    // ...but `arc_3d` lies in its local XZ plane (normal +Y), so its rotation
    // must map +Y, not +Z, onto the normal. The arc turns counterclockwise.
    let arc = Quat::from_rotation_arc(Vec3::Y, normal);
    let (arc_radius, sweep) = (0.7 * radius, 0.75 * PI);
    gizmos
        .arc_3d(sweep, arc_radius, Isometry3d::new(center, arc), color)
        .resolution(24);
    // Arrowhead at the arc's end, pointing along the direction of travel.
    let end_direction = Quat::from_axis_angle(normal, sweep) * (arc * Vec3::X);
    let arc_end = center + end_direction * arc_radius;
    let travel = normal.cross(end_direction);
    gizmos
        .arrow(arc_end - travel * 0.25 * radius, arc_end, color)
        .with_tip_length(0.17 * radius);
}
// ANCHOR_END: oriented_plane

/// A reference grid below the field (immediate mode, rebuilt every frame).
fn draw_floor_grid(mut gizmos: Gizmos) {
    gizmos.grid(
        // `grid` lies in the XY plane; rotate it to lie flat in XZ.
        Isometry3d::new(Vec3::new(0.0, -3.2, 0.0), Quat::from_rotation_x(FRAC_PI_2)),
        UVec2::splat(12),
        Vec2::splat(1.0),
        Color::srgb(0.22, 0.24, 0.28),
    );
    gizmos.axes(Transform::from_xyz(-5.0, -3.2, 5.0), 1.5);
}

fn orbit_camera(time: Res<Time>, mut camera: Single<&mut Transform, With<Camera3d>>) {
    let angle = 0.6 + 0.08 * time.elapsed_secs();
    camera.translation = Vec3::new(12.0 * angle.sin(), 4.5, 12.0 * angle.cos());
    camera.look_at(Vec3::new(0.0, -0.3, 0.0), Vec3::Y);
}

// ANCHOR: toggle
/// Retained gizmos ignore `Visibility`, so we hide them by moving them to a
/// render layer no camera looks at.
fn toggle_layers(
    keys: Res<ButtonInput<KeyCode>>,
    mut commands: Commands,
    layers: Query<(Entity, &StaticLayer, Option<&RenderLayers>)>,
    mut config_store: ResMut<GizmoConfigStore>,
) {
    for (entity, layer, render_layers) in &layers {
        let key = match layer {
            StaticLayer::Arrows => KeyCode::KeyF,
            StaticLayer::FieldLines => KeyCode::KeyL,
        };
        if keys.just_pressed(key) {
            match render_layers {
                Some(_) => commands.entity(entity).remove::<RenderLayers>(),
                None => commands.entity(entity).insert(RenderLayers::none()),
            };
        }
    }
    if keys.just_pressed(KeyCode::KeyP) {
        let (config, _) = config_store.config_mut::<ProbeGizmos>();
        config.enabled = !config.enabled;
    }
}
// ANCHOR_END: toggle

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_close(actual: Vec3, expected: Vec3) {
        assert!(
            actual.abs_diff_eq(expected, 1e-5),
            "{actual} is not close to {expected}"
        );
    }

    #[test]
    fn dipole_field_on_the_axis_points_along_the_moment() {
        // On the axis, B = 2 m / r^3.
        assert_close(dipole_field(Vec3::new(0.0, 2.0, 0.0)), Vec3::Y * 0.25);
        assert_close(dipole_field(Vec3::new(0.0, -2.0, 0.0)), Vec3::Y * 0.25);
    }

    #[test]
    fn dipole_field_in_the_equatorial_plane_points_against_the_moment() {
        // In the plane y = 0, B = -m / r^3.
        assert_close(dipole_field(Vec3::new(2.0, 0.0, 0.0)), Vec3::NEG_Y / 8.0);
        assert_close(dipole_field(Vec3::new(0.0, 0.0, -2.0)), Vec3::NEG_Y / 8.0);
    }

    #[test]
    fn dipole_field_falls_off_with_the_cube_of_the_distance() {
        let near = dipole_field(Vec3::new(1.0, 1.0, 0.5));
        let far = dipole_field(Vec3::new(2.0, 2.0, 1.0));
        assert_close(far * 8.0, near);
    }

    fn assert_color_close(actual: Color, expected: Color) {
        let (a, e) = (LinearRgba::from(actual), LinearRgba::from(expected));
        let diff =
            Vec4::from_array(a.to_f32_array()) - Vec4::from_array(e.to_f32_array());
        assert!(
            diff.abs().max_element() < 1e-4,
            "{a:?} is not close to {e:?}"
        );
    }

    #[test]
    fn magnitude_color_clamps_to_the_end_stops() {
        let blue = Color::srgb(0.20, 0.25, 0.75);
        let yellow = Color::srgb(1.00, 0.85, 0.25);
        assert_color_close(magnitude_color(1e-3), blue); // log10 = -3
        assert_color_close(magnitude_color(1e-6), blue);
        assert_color_close(magnitude_color(1.0), yellow); // log10 = 0
        assert_color_close(magnitude_color(50.0), yellow);
    }

    #[test]
    fn magnitude_color_passes_through_magenta_in_the_middle() {
        let magenta = Color::srgb(0.80, 0.25, 0.60);
        assert_color_close(magnitude_color(10f32.powf(-1.25)), magenta);
    }
}
