// harness: window frame=120
//! Monthly output of four production lines as a lit 3D bar chart.
//!
//! Demonstrates: Camera3d with a perspective projection, a second (orthographic)
//! camera rendering into a viewport, meshes from shape primitives, StandardMaterial,
//! DirectionalLight + GlobalAmbientLight, parent/child hierarchies with Visibility,
//! and UI labels pinned to 3D points with `Camera::world_to_viewport`.
//!
//! Controls: keys 1-4 show/hide a production line. The main camera sways slowly.
//!
//! Run with: `cargo run --example ch18_bar_chart_3d`

use bevy::camera::{CameraUpdateSystems, ScalingMode, Viewport};
use bevy::prelude::*;
use bevy::window::PrimaryWindow;

// ANCHOR: data
/// Units produced per month (Jan..Dec) by each production line.
#[rustfmt::skip]
const OUTPUT: [[f32; 12]; 4] = [
    [820., 860., 910., 880., 940., 990., 1020., 760., 980., 1050., 1080., 1010.],
    [640., 650., 700., 720., 710., 760.,  790., 800., 830.,  820.,  860.,  900.],
    [900., 870., 850., 820., 800., 780.,  750., 400., 760.,  790.,  810.,  830.],
    [300., 380., 450., 520., 600., 660.,  720., 780., 830.,  880.,  920.,  960.],
];
const LINE_NAMES: [&str; 4] = ["Line A", "Line B", "Line C", "Line D"];
const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];
/// One categorical color per line (Tableau 10 palette).
const LINE_COLORS: [Color; 4] = [
    Color::srgb(0.30, 0.47, 0.66),
    Color::srgb(0.96, 0.52, 0.09),
    Color::srgb(0.33, 0.64, 0.29),
    Color::srgb(0.89, 0.34, 0.34),
];

/// Chart geometry, in world units (think "meters").
const UNITS_PER_METER: f32 = 250.0; // a bar of 1000 units is 4 m tall
const MONTH_SPACING: f32 = 1.0; // along +X
const LINE_SPACING: f32 = 1.5; // along +Z
const BAR_WIDTH: f32 = 0.6;
const CHART_CENTER: Vec3 = Vec3::new(1.2, 1.4, 0.0);
// ANCHOR_END: data

/// Marks the camera that UI labels are projected through.
#[derive(Component)]
struct MainCamera;

/// Marks the small orthographic "front view" camera.
#[derive(Component)]
struct InsetCamera;

/// The parent entity of all bars of one production line.
#[derive(Component)]
struct ProductionLine(usize);

/// A UI label that follows a point in the 3D world.
#[derive(Component)]
struct WorldLabel {
    anchor: Vec3,
    /// If set, the label is hidden whenever this entity is hidden.
    follows: Option<Entity>,
}

fn main() {
    App::new()
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: "ch18 - 3D bar chart".into(),
                ..default()
            }),
            ..default()
        }))
        .insert_resource(ClearColor(Color::srgb(0.08, 0.09, 0.11)))
        // ANCHOR: ambient
        .insert_resource(GlobalAmbientLight {
            brightness: 400.0,
            ..default()
        })
        // ANCHOR_END: ambient
        .add_systems(Startup, (spawn_scene, spawn_cameras, spawn_labels).chain())
        .add_systems(Update, (sway_camera, toggle_lines, fit_inset_viewport))
        // ANCHOR: label_schedule
        .add_systems(
            PostUpdate,
            place_labels
                .after(TransformSystems::Propagate)
                .after(CameraUpdateSystems)
                .before(bevy::ui::UiSystems::Layout),
        )
        // ANCHOR_END: label_schedule
        .run();
}

// ANCHOR: spawn_scene
fn spawn_scene(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    // One mesh for all 48 bars: a box 1 m tall, stretched per bar with Transform.
    let bar_mesh = meshes.add(Cuboid::new(BAR_WIDTH, 1.0, BAR_WIDTH));

    for (line_index, values) in OUTPUT.iter().enumerate() {
        // One material per line, shared by its 12 bars.
        let material = materials.add(StandardMaterial {
            base_color: LINE_COLORS[line_index],
            perceptual_roughness: 0.6,
            ..default()
        });
        // The parent carries the line's Z offset; the bars only know their month.
        let z = line_z(line_index);
        commands
            .spawn((
                Name::new(LINE_NAMES[line_index]),
                ProductionLine(line_index),
                Transform::from_xyz(0.0, 0.0, z),
                Visibility::default(),
            ))
            .with_children(|line| {
                for (month, value) in values.iter().enumerate() {
                    let height = value / UNITS_PER_METER;
                    line.spawn((
                        Mesh3d(bar_mesh.clone()),
                        MeshMaterial3d(material.clone()),
                        Transform::from_xyz(month_x(month), height / 2.0, 0.0)
                            .with_scale(Vec3::new(1.0, height, 1.0)),
                    ));
                }
            });
    }
    // ANCHOR_END: spawn_scene

    // ANCHOR: floor_and_grid
    // The floor: a 2D plane primitive turned into a mesh (normal +Y).
    let floor_size = Vec2::new(14.0, 7.8);
    commands.spawn((
        Mesh3d(meshes.add(Plane3d::new(Vec3::Y, floor_size / 2.0))),
        MeshMaterial3d(materials.add(StandardMaterial {
            base_color: Color::srgb(0.17, 0.18, 0.21),
            perceptual_roughness: 0.95,
            ..default()
        })),
        Transform::from_xyz(0.3, 0.0, 0.0),
    ));

    // A back wall with horizontal grid lines every 250 units. The lines are thin
    // boxes placed slightly in front of the wall so the two never z-fight.
    let back_z = line_z(0) - 1.0;
    commands.spawn((
        Mesh3d(meshes.add(Cuboid::new(floor_size.x, 4.6, 0.05))),
        MeshMaterial3d(materials.add(StandardMaterial {
            base_color: Color::srgb(0.16, 0.17, 0.20),
            perceptual_roughness: 1.0,
            ..default()
        })),
        Transform::from_xyz(0.3, 2.3, back_z - 0.05),
    ));
    let grid_mesh = meshes.add(Cuboid::new(floor_size.x, 0.02, 0.02));
    let grid_material = materials.add(StandardMaterial {
        base_color: Color::srgb(0.45, 0.47, 0.52),
        unlit: true, // grid lines should not be shaded by the lights
        ..default()
    });
    for step in 1..=4 {
        let y = step as f32 * 250.0 / UNITS_PER_METER;
        commands.spawn((
            Mesh3d(grid_mesh.clone()),
            MeshMaterial3d(grid_material.clone()),
            Transform::from_xyz(0.3, y, back_z),
        ));
    }
    // ANCHOR_END: floor_and_grid

    // ANCHOR: light
    // A "sun" shining from the upper left front, casting shadows.
    commands.spawn((
        DirectionalLight {
            illuminance: 6_000.0,
            shadow_maps_enabled: true,
            ..default()
        },
        Transform::from_xyz(-4.0, 10.0, 6.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));
    // ANCHOR_END: light
}

// ANCHOR: cameras
fn spawn_cameras(mut commands: Commands) {
    // The main view: a perspective camera with a narrow field of view (30
    // degrees instead of the default 45), like a telephoto lens: less distortion.
    commands.spawn((
        Camera3d::default(),
        MainCamera,
        // UI goes to the highest-order camera unless we say otherwise.
        IsDefaultUiCamera,
        Projection::Perspective(PerspectiveProjection {
            fov: 30f32.to_radians(),
            ..default()
        }),
        Transform::from_xyz(6.0, 17.0, 20.0).looking_at(CHART_CENTER, Vec3::Y),
    ));

    // An inset in the top right corner: the same scene through an orthographic
    // camera from the front left, i.e. an isometric-style engineering view.
    commands.spawn((
        Camera3d::default(),
        InsetCamera,
        Camera {
            order: 1, // rendered after (on top of) the main camera
            clear_color: ClearColorConfig::Custom(Color::srgb(0.13, 0.14, 0.17)),
            ..default()
        },
        Projection::Orthographic(OrthographicProjection {
            // Show 12 m vertically, whatever the inset's size in pixels.
            scaling_mode: ScalingMode::FixedVertical {
                viewport_height: 12.0,
            },
            ..OrthographicProjection::default_3d()
        }),
        Transform::from_xyz(-14.0, 13.0, 16.0).looking_at(CHART_CENTER, Vec3::Y),
    ));
}
// ANCHOR_END: cameras

// ANCHOR: viewport
/// Keeps the inset in the top-right corner. Viewports are in *physical* pixels,
/// so we recompute them from the window size (which also covers HiDPI screens).
fn fit_inset_viewport(
    window: Single<&Window, With<PrimaryWindow>>,
    mut inset: Single<&mut Camera, With<InsetCamera>>,
) {
    let size = window.physical_size();
    let inset_size = UVec2::new(size.x / 4, size.y / 4);
    let margin = size.y / 40;
    let viewport = Viewport {
        physical_position: UVec2::new(size.x - inset_size.x - margin, margin),
        physical_size: inset_size,
        ..default()
    };
    // Only write when something changed, so change detection stays meaningful.
    if inset
        .viewport
        .as_ref()
        .map(|v| (v.physical_position, v.physical_size))
        != Some((viewport.physical_position, viewport.physical_size))
    {
        inset.viewport = Some(viewport);
    }
}
// ANCHOR_END: viewport

fn spawn_labels(mut commands: Commands, lines: Query<(Entity, &ProductionLine)>) {
    let label_font = TextFont::from_font_size(FontSize::Px(14.0));
    let mut spawn_label =
        |text: String, anchor: Vec3, color: Color, follows: Option<Entity>| {
            commands.spawn((
                WorldLabel { anchor, follows },
                Text::new(text),
                label_font.clone(),
                TextColor(color),
                TextLayout::justify(Justify::Center),
                Node {
                    position_type: PositionType::Absolute,
                    width: px(LABEL_WIDTH),
                    ..default()
                },
            ));
        };

    let front_z = line_z(OUTPUT.len() - 1) + 1.0;
    for (month, name) in MONTHS.iter().enumerate() {
        let anchor = Vec3::new(month_x(month), 0.0, front_z);
        spawn_label(name.to_string(), anchor, Color::srgb(0.85, 0.86, 0.9), None);
    }
    let back_z = line_z(0) - 1.0;
    for step in 0..=4 {
        let units = step * 250;
        let anchor =
            Vec3::new(month_x(0) - 2.5, units as f32 / UNITS_PER_METER, back_z);
        spawn_label(
            units.to_string(),
            anchor,
            Color::srgb(0.7, 0.72, 0.78),
            None,
        );
    }
    for (entity, line) in &lines {
        let anchor = Vec3::new(month_x(11) + 1.3, 0.0, line_z(line.0));
        let name = LINE_NAMES[line.0].to_string();
        spawn_label(name, anchor, LINE_COLORS[line.0], Some(entity));
    }

    // Two fixed captions: a title and the inset's caption.
    commands.spawn((
        Text::new("Monthly output per production line (units)   [1-4] toggle a line"),
        TextFont::from_font_size(FontSize::Px(18.0)),
        Node {
            position_type: PositionType::Absolute,
            left: px(16),
            top: px(12),
            ..default()
        },
    ));
    commands.spawn((
        Text::new("Isometric view (orthographic camera, order 1)"),
        TextFont::from_font_size(FontSize::Px(13.0)),
        TextColor(Color::srgb(0.7, 0.72, 0.78)),
        Node {
            position_type: PositionType::Absolute,
            right: percent(2.5),
            top: percent(28.0),
            ..default()
        },
    ));
}

const LABEL_WIDTH: f32 = 80.0;

// ANCHOR: place_labels
/// Projects each label's 3D anchor into the main camera's viewport and moves
/// the UI node there. Runs after transforms are propagated, before UI layout.
fn place_labels(
    camera: Single<(&Camera, &GlobalTransform), With<MainCamera>>,
    mut labels: Query<(&WorldLabel, &mut Node, &mut Visibility)>,
    followed: Query<&InheritedVisibility>,
) {
    let (camera, camera_transform) = *camera;
    for (label, mut node, mut visibility) in &mut labels {
        let owner_visible = label
            .follows
            .is_none_or(|owner| followed.get(owner).is_ok_and(|v| v.get()));
        match camera.world_to_viewport(camera_transform, label.anchor) {
            // Viewport coordinates are logical pixels, origin top-left: exactly
            // what absolute UI positioning expects.
            Ok(position) if owner_visible => {
                node.left = px(position.x - LABEL_WIDTH / 2.0);
                node.top = px(position.y - 8.0);
                visibility.set_if_neq(Visibility::Inherited);
            }
            // Behind the camera, outside the frustum, or owner hidden.
            _ => {
                visibility.set_if_neq(Visibility::Hidden);
            }
        }
    }
}
// ANCHOR_END: place_labels

// ANCHOR: toggle
/// Hiding the parent hides all twelve bars: `Visibility::Inherited` on the
/// children makes them follow the parent's `InheritedVisibility`.
fn toggle_lines(
    keys: Res<ButtonInput<KeyCode>>,
    mut lines: Query<(&ProductionLine, &mut Visibility)>,
) {
    const KEYS: [KeyCode; 4] = [
        KeyCode::Digit1,
        KeyCode::Digit2,
        KeyCode::Digit3,
        KeyCode::Digit4,
    ];
    for (line, mut visibility) in &mut lines {
        if keys.just_pressed(KEYS[line.0]) {
            visibility.toggle_inherited_hidden();
        }
    }
}
// ANCHOR_END: toggle

/// Swings the main camera back and forth around the chart.
fn sway_camera(time: Res<Time>, mut camera: Single<&mut Transform, With<MainCamera>>) {
    let angle = 0.3 + 0.25 * (0.25 * time.elapsed_secs()).sin();
    let (radius, height) = (21.0, 17.0);
    camera.translation = Vec3::new(radius * angle.sin(), height, radius * angle.cos());
    camera.look_at(CHART_CENTER, Vec3::Y);
}

fn month_x(month: usize) -> f32 {
    (month as f32 - 5.5) * MONTH_SPACING
}

fn line_z(line: usize) -> f32 {
    (line as f32 - 1.5) * LINE_SPACING
}

#[cfg(test)]
mod tests {
    use bevy::ecs::system::RunSystemOnce;

    use super::*;

    #[test]
    fn the_bars_are_centered_on_the_origin() {
        assert_eq!(month_x(0), -month_x(MONTHS.len() - 1));
        assert_eq!(line_z(0), -line_z(OUTPUT.len() - 1));
        assert_eq!(month_x(1) - month_x(0), MONTH_SPACING);
        assert_eq!(line_z(1) - line_z(0), LINE_SPACING);
    }

    #[test]
    fn digit_keys_toggle_their_production_line() {
        let mut world = World::new();
        let mut keys = ButtonInput::<KeyCode>::default();
        keys.press(KeyCode::Digit2);
        world.insert_resource(keys);
        let lines: Vec<Entity> = (0..OUTPUT.len())
            .map(|line| {
                world
                    .spawn((ProductionLine(line), Visibility::default()))
                    .id()
            })
            .collect();
        let hidden = |world: &World| -> Vec<bool> {
            lines
                .iter()
                .map(|&line| world.get::<Visibility>(line) == Some(&Visibility::Hidden))
                .collect()
        };

        world.run_system_once(toggle_lines).unwrap();
        assert_eq!(hidden(&world), [false, true, false, false]);
        // The key is still "just pressed" (no input update ran): it toggles back.
        world.run_system_once(toggle_lines).unwrap();
        assert_eq!(hidden(&world), [false; 4]);
    }

    #[test]
    fn the_inset_takes_a_quarter_of_the_window_in_the_top_right_corner() {
        let mut world = World::new();
        world.spawn((
            Window {
                resolution: (1280, 720).into(),
                ..default()
            },
            PrimaryWindow,
        ));
        let inset = world.spawn((Camera::default(), InsetCamera)).id();

        world.run_system_once(fit_inset_viewport).unwrap();
        let camera = world.get::<Camera>(inset).unwrap();
        let viewport = camera.viewport.as_ref().unwrap();
        assert_eq!(viewport.physical_size, UVec2::new(320, 180));
        // Right margin and top margin are both 720 / 40 = 18 pixels.
        assert_eq!(viewport.physical_position, UVec2::new(1280 - 320 - 18, 18));

        // Same window size: the camera is not written, so it is not "changed".
        let changed_at = |world: &World| {
            world
                .entity(inset)
                .get_ref::<Camera>()
                .unwrap()
                .last_changed()
        };
        let before = changed_at(&world);
        world.run_system_once(fit_inset_viewport).unwrap();
        assert_eq!(changed_at(&world), before);
    }
}
