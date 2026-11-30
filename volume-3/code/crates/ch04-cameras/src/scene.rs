//! The object on view: a pillow block bearing with its shaft, on a table.
//! Its parts are separate meshes with names, so a tap can tell them apart.

use bevy::camera_controller::pan_orbit_camera::prelude::*;
use bevy::prelude::*;

use crate::input::CameraTap;
use crate::limits::{DistanceLimits, PitchLimits};
use crate::views::{ViewAngles, transform_around};

/// The middle of the bearing, around which the camera turns with a fixed
/// pivot.
pub const PIVOT: Vec3 = Vec3::new(0.0, 0.08, 0.0);

/// The view at start, and the Home button's.
pub const HOME: ViewAngles = ViewAngles {
    yaw: 0.6,
    pitch: 0.45,
    radius: 0.4,
};

/// A named part of the bearing.
#[derive(Component)]
pub struct Part(pub &'static str);

/// The part the user tapped last.
#[derive(Resource, Default)]
pub struct Selected(pub Option<Entity>);

/// The camera that views the bench.
#[derive(Component)]
pub struct BenchCamera;

pub struct BenchPlugin;

impl Plugin for BenchPlugin {
    fn build(&self, app: &mut App) {
        // The input plugin writes the taps; registered here too, so that the
        // bench also works without it, as under the turntable crate.
        app.init_resource::<Selected>()
            .add_message::<CameraTap>()
            .add_systems(Startup, spawn_bench)
            .add_systems(Update, (select_on_tap, highlight_selected).chain());
    }
}

// ANCHOR: camera
/// The bench camera: the built-in controller with limits for a small part.
pub fn bench_camera() -> impl Bundle {
    let controller = PanOrbitCamera {
        // Over empty space, anchor gestures at the bearing's depth.
        last_anchor_depth: -f64::from(HOME.radius),
        ..default()
    };
    (
        BenchCamera,
        Camera3d::default(),
        transform_around(PIVOT, HOME),
        controller,
        // The turntable's limits, as distances (the controller's are pixel
        // sizes) and as a lowest view, just above the table.
        DistanceLimits {
            near: 0.12,
            far: 2.0,
        },
        PitchLimits {
            min: 5f32.to_radians(),
            max: 90f32.to_radians(),
        },
    )
}
// ANCHOR_END: camera

fn spawn_bench(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let mut material = |color: Color, metallic: f32, roughness: f32| {
        materials.add(StandardMaterial {
            base_color: color,
            metallic,
            perceptual_roughness: roughness,
            ..default()
        })
    };
    let cast_iron = material(Color::srgb(0.20, 0.33, 0.52), 0.1, 0.6);
    let steel = material(Color::srgb(0.75, 0.76, 0.78), 0.9, 0.3);
    let dark = material(Color::srgb(0.08, 0.08, 0.09), 0.5, 0.5);
    let wood = material(Color::srgb(0.55, 0.42, 0.30), 0.0, 0.8);
    commands.insert_resource(Highlight(materials.add(StandardMaterial {
        base_color: Color::srgb(0.95, 0.55, 0.10),
        emissive: LinearRgba::rgb(0.6, 0.25, 0.0),
        ..default()
    })));

    // The table top, its surface at y = 0.
    commands.spawn((
        Part("Table"),
        Mesh3d(meshes.add(Cuboid::new(1.2, 0.04, 0.8))),
        MeshMaterial3d(wood),
        Transform::from_xyz(0.0, -0.02, 0.0),
    ));
    // The bearing's axis runs along X; Bevy's cylinders stand along Y.
    let along_x = Quat::from_rotation_z(std::f32::consts::FRAC_PI_2);
    let axis = Vec3::new(0.0, 0.09, 0.0);
    let parts = [
        (
            "Base plate",
            meshes.add(Cuboid::new(0.24, 0.03, 0.10)),
            cast_iron.clone(),
            Transform::from_xyz(0.0, 0.015, 0.0),
        ),
        (
            "Pedestal",
            meshes.add(Cuboid::new(0.12, 0.05, 0.08)),
            cast_iron.clone(),
            Transform::from_xyz(0.0, 0.055, 0.0),
        ),
        (
            "Housing",
            meshes.add(Cylinder::new(0.06, 0.08)),
            cast_iron,
            Transform::from_translation(axis).with_rotation(along_x),
        ),
        (
            "Bore seal",
            meshes.add(Cylinder::new(0.04, 0.084)),
            dark.clone(),
            Transform::from_translation(axis).with_rotation(along_x),
        ),
        (
            "Shaft",
            meshes.add(Cylinder::new(0.025, 0.36)),
            steel.clone(),
            Transform::from_translation(axis).with_rotation(along_x),
        ),
        (
            "Bolt, left",
            meshes.add(Cylinder::new(0.009, 0.02)),
            steel.clone(),
            Transform::from_xyz(-0.095, 0.04, 0.0),
        ),
        (
            "Bolt, right",
            meshes.add(Cylinder::new(0.009, 0.02)),
            steel,
            Transform::from_xyz(0.095, 0.04, 0.0),
        ),
        (
            "Grease nipple",
            meshes.add(Cylinder::new(0.006, 0.02)),
            dark,
            Transform::from_xyz(0.0, 0.155, 0.0),
        ),
    ];
    for (name, mesh, material, transform) in parts {
        commands.spawn((
            Part(name),
            Mesh3d(mesh),
            MeshMaterial3d(material),
            transform,
        ));
    }

    commands.spawn((
        DirectionalLight {
            illuminance: 8_000.0,
            shadow_maps_enabled: true,
            ..default()
        },
        Transform::from_xyz(0.6, 1.2, 0.8).looking_at(Vec3::ZERO, Vec3::Y),
    ));
    commands.insert_resource(GlobalAmbientLight {
        brightness: 600.0,
        ..default()
    });
}

// ANCHOR: select
/// A tap selects the part under it; a tap on nothing clears the selection.
fn select_on_tap(
    mut taps: MessageReader<CameraTap>,
    parts: Query<(), With<Part>>,
    mut selected: ResMut<Selected>,
) {
    for tap in taps.read() {
        selected.0 = tap
            .hit
            .map(|(entity, _)| entity)
            .filter(|e| parts.contains(*e));
    }
}
// ANCHOR_END: select

/// The material that marks the selected part.
#[derive(Resource)]
struct Highlight(Handle<StandardMaterial>);

/// The material a part had before it was selected.
#[derive(Component)]
struct Unselected(Handle<StandardMaterial>);

/// A part's material, and the one it had before it was selected.
type PartMaterial = (
    Entity,
    &'static mut MeshMaterial3d<StandardMaterial>,
    Option<&'static Unselected>,
);

/// The selected part wears the highlight; the others their own material.
fn highlight_selected(
    selected: Res<Selected>,
    highlight: Res<Highlight>,
    mut parts: Query<PartMaterial, With<Part>>,
    mut commands: Commands,
) {
    if !selected.is_changed() {
        return;
    }
    for (entity, mut material, unselected) in &mut parts {
        match (selected.0 == Some(entity), unselected) {
            (true, None) => {
                commands
                    .entity(entity)
                    .insert(Unselected(material.0.clone()));
                material.0 = highlight.0.clone();
            }
            (false, Some(Unselected(original))) => {
                material.0 = original.clone();
                commands.entity(entity).remove::<Unselected>();
            }
            _ => {}
        }
    }
}
