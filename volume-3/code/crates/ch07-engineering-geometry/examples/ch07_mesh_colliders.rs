// harness: window frame=200
//! The shaft fixture three times, with the V-blocks' colliders derived from
//! their meshes in three ways: a convex hull, a convex decomposition and a
//! triangle mesh. A shaft dropped onto each shows the difference: the hull
//! fills the groove, and the shaft rests on top of it. Avian's debug
//! rendering draws the colliders. The terminal reports in which frame the
//! colliders were built, what that frame cost, what each V-block's
//! collider is made of, and where the shafts came to rest.
//!
//! Controls: left drag orbit, right drag pan, wheel zoom; [P] colliders on
//! and off; [R] drops the shafts again.
//!
//! Run with: `cargo run -p ch07-engineering-geometry --example ch07_mesh_colliders`

use std::f32::consts::FRAC_PI_2;
use std::time::Instant;

use avian3d::prelude::*;
use bevy::camera_controller::pan_orbit_camera::prelude::*;
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use ch04_cameras::input::CameraInputPlugin;
use ch07_engineering_geometry::collider::describe;
use ch07_engineering_geometry::{
    CadModelRoot, CadModelSpawned, CadPlugin, ColliderShape,
};

/// Avian's tolerances suit bodies about this size, in meters (Volume 2,
/// Chapter 7): the shafts are 30 mm across and 200 mm long.
const LENGTH_UNIT: f32 = 0.1;

fn main() {
    App::new()
        .add_plugins((
            DefaultPlugins.set(WindowPlugin {
                primary_window: Some(Window {
                    title: "Colliders from meshes".into(),
                    resolution: (1280, 720).into(),
                    ..default()
                }),
                ..default()
            }),
            MeshPickingPlugin,
            DefaultPanOrbitCameraPlugins,
            CameraInputPlugin,
            CadPlugin,
            // `PhysicsPlugins` includes `ColliderCachePlugin`: a mesh is
            // turned into a given kind of collider once.
            PhysicsPlugins::default().with_length_unit(LENGTH_UNIT),
            PhysicsDebugPlugin,
        ))
        .insert_gizmo_config(
            PhysicsGizmos::default().without_axes(),
            GizmoConfig::default(),
        )
        .init_resource::<Frames>()
        .add_systems(Startup, spawn_view)
        .add_systems(First, count_frames)
        .add_systems(
            Update,
            (spawn_fixtures, drop_shafts, report_rest, keys, place_labels),
        )
        .add_observer(add_colliders)
        .add_observer(colliders_ready)
        .run();
}

// ANCHOR: fixtures
/// Which collider a fixture's V-blocks get.
#[derive(Component, Clone, Copy)]
struct VBlockCollider(&'static str, ColliderShape);

/// One second in, when the window and the GPU have settled, so that the
/// frame that builds the colliders can be timed on its own.
fn spawn_fixtures(
    mut commands: Commands,
    asset_server: Res<AssetServer>,
    time: Res<Time>,
    mut done: Local<bool>,
) {
    if *done || time.elapsed_secs() < 1.0 {
        return;
    }
    *done = true;
    // Millimeters and Z up, says fixture.obj.meta; the loader converts.
    let fixture = asset_server.load("models/fixture.obj");
    let kinds = [
        ("convex hull", ColliderShape::ConvexHull),
        ("convex decomposition", ColliderShape::DECOMPOSITION),
        ("triangle mesh", ColliderShape::Trimesh),
    ];
    for (i, (name, shape)) in kinds.into_iter().enumerate() {
        commands.spawn((
            VBlockCollider(name, shape),
            CadModelRoot {
                model: fixture.clone(),
                material: None,
            },
            Transform::from_xyz(0.0, 0.0, -0.35 + 0.35 * i as f32),
        ));
    }
}

/// Once a fixture's parts exist, its body and the recipe for its
/// colliders: hulls for every part, except the two V-blocks.
fn add_colliders(
    spawned: On<CadModelSpawned>,
    fixtures: Query<&VBlockCollider>,
    mut commands: Commands,
) {
    let Ok(VBlockCollider(_, shape)) = fixtures.get(spawned.entity) else {
        return;
    };
    let hierarchy =
        ColliderConstructorHierarchy::new(ColliderConstructor::ConvexHullFromMesh)
            .with_constructor_for_name("vblock_1", shape.constructor())
            .with_constructor_for_name("vblock_2", shape.constructor());
    commands
        .entity(spawned.entity)
        .insert((RigidBody::Static, hierarchy));
}
// ANCHOR_END: fixtures

// ANCHOR: ready
/// Avian builds the colliders in `Update`, inside the frame, in one go:
/// the frame in which it does is as long as the decomposition takes.
fn colliders_ready(
    ready: On<ColliderConstructorHierarchyReady>,
    fixtures: Query<(&VBlockCollider, &Children)>,
    parts: Query<(&Name, &Collider)>,
    mut frames: ResMut<Frames>,
) {
    let Ok((VBlockCollider(name, _), children)) = fixtures.get(ready.entity) else {
        return;
    };
    let vblock = children
        .iter()
        .filter_map(|child| parts.get(child).ok())
        .find(|(part, _)| part.as_str() == "vblock_1");
    let made_of = vblock.map_or("no collider".into(), |(_, c)| describe(c));
    println!(
        "{name}: colliders built in frame {}; V-block: {made_of}",
        frames.count
    );
    frames.watch = Some(frames.count);
}
// ANCHOR_END: ready

/// The frame count, and the wall-clock time of frames (with `Instant`:
/// the screenshot tool fixes the frame time that `Time` reports).
#[derive(Resource, Default)]
struct Frames {
    count: u32,
    last: Option<Instant>,
    /// A frame whose duration to report once it is over.
    watch: Option<u32>,
    /// The frames before the colliders, for comparison.
    typical: Vec<f64>,
}

fn count_frames(mut frames: ResMut<Frames>) {
    let now = Instant::now();
    if let Some(last) = frames.last {
        let ms = (now - last).as_secs_f64() * 1e3;
        if frames.watch.is_none() && frames.count > 30 {
            frames.typical.push(ms);
        }
        if frames.watch == Some(frames.count) {
            let mut typical = frames.typical.clone();
            typical.sort_by(f64::total_cmp);
            let median = typical.get(typical.len() / 2).copied().unwrap_or_default();
            println!(
                "that frame took {ms:.1} ms; the frames before, {median:.1} ms (median)"
            );
            frames.watch = None;
        }
    }
    frames.last = Some(now);
    frames.count += 1;
}

/// A shaft, 30 mm across and 200 mm long, lying across the grooves.
#[derive(Component)]
struct Shaft(Entity);

fn shaft(fixture: Entity, at: Vec3) -> impl Bundle {
    (
        Shaft(fixture),
        RigidBody::Dynamic,
        Collider::cylinder(0.015, 0.2),
        Transform::from_translation(at + Vec3::Y * 0.2)
            .with_rotation(Quat::from_rotation_z(FRAC_PI_2)),
        TransformInterpolation,
    )
}

/// A V-block whose collider is built, on a rigid body.
type BuiltFixture = (With<VBlockCollider>, With<RigidBody>);

/// The asset stores the shafts' mesh and material go into.
#[derive(SystemParam)]
struct ShaftAssets<'w> {
    meshes: ResMut<'w, Assets<Mesh>>,
    materials: ResMut<'w, Assets<StandardMaterial>>,
}

/// Half a second after the fixtures have bodies, a shaft falls onto each;
/// [R] drops them again.
fn drop_shafts(
    mut commands: Commands,
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    fixtures: Query<(Entity, &GlobalTransform), BuiltFixture>,
    shafts: Query<Entity, With<Shaft>>,
    assets: ShaftAssets,
    mut drop_at: Local<Option<f32>>,
) {
    let ShaftAssets {
        mut meshes,
        mut materials,
    } = assets;
    if fixtures.iter().count() < 3 {
        return;
    }
    let now = time.elapsed_secs();
    let first = *drop_at.get_or_insert(now + 0.5);
    let again = keys.just_pressed(KeyCode::KeyR);
    if !again && !(shafts.is_empty() && now >= first) {
        return;
    }
    for entity in &shafts {
        commands.entity(entity).despawn();
    }
    let mesh = meshes.add(Cylinder::new(0.015, 0.2));
    let material = materials.add(StandardMaterial {
        base_color: Color::srgb(0.85, 0.6, 0.2),
        metallic: 0.8,
        perceptual_roughness: 0.35,
        ..default()
    });
    for (fixture, at) in &fixtures {
        commands.spawn((
            shaft(fixture, at.translation()),
            Mesh3d(mesh.clone()),
            MeshMaterial3d(material.clone()),
        ));
    }
}

/// Three seconds after the drop, where each shaft lies, in millimeters
/// above the base plate's underside.
fn report_rest(
    shafts: Query<(&Shaft, &Position, &LinearVelocity)>,
    fixtures: Query<&VBlockCollider>,
    frames: Res<Frames>,
    mut since: Local<Option<u32>>,
) {
    if shafts.is_empty() {
        return;
    }
    let first = *since.get_or_insert(frames.count);
    if frames.count != first + 180 {
        return;
    }
    for (shaft, position, velocity) in &shafts {
        let Ok(VBlockCollider(name, _)) = fixtures.get(shaft.0) else {
            continue;
        };
        println!(
            "{name}: the shaft rests at {:.1} mm ({:.3} m/s)",
            position.y * 1000.0,
            velocity.length()
        );
    }
}

fn keys(keys: Res<ButtonInput<KeyCode>>, mut store: ResMut<GizmoConfigStore>) {
    if keys.just_pressed(KeyCode::KeyP) {
        let (config, _) = store.config_mut::<PhysicsGizmos>();
        config.enabled = !config.enabled;
    }
}

/// A label above each fixture.
#[derive(Component)]
struct Label(Entity);

fn spawn_view(mut commands: Commands) {
    let eye = Vec3::new(-0.72, 0.3, 0.0);
    commands.spawn((
        Camera3d::default(),
        Transform::from_translation(eye).looking_at(Vec3::new(0.0, 0.06, 0.0), Vec3::Y),
        PanOrbitCamera::default().with_initial_anchor_depth(f64::from(eye.length())),
    ));
    commands.spawn((
        DirectionalLight {
            illuminance: 8_000.0,
            shadow_maps_enabled: true,
            ..default()
        },
        Transform::from_xyz(-1.0, 2.0, 0.6).looking_at(Vec3::ZERO, Vec3::Y),
    ));
    commands.spawn((
        Text::new(
            "[P] colliders on and off, [R] drop again; left drag orbit, wheel zoom",
        ),
        TextFont {
            font_size: FontSize::Px(15.0),
            ..default()
        },
        Node {
            position_type: PositionType::Absolute,
            bottom: px(10),
            left: px(12),
            ..default()
        },
    ));
}

fn place_labels(
    mut commands: Commands,
    fixtures: Query<(Entity, &VBlockCollider, &GlobalTransform)>,
    mut labels: Query<(&Label, &mut Node)>,
    camera: Single<(&Camera, &GlobalTransform)>,
) {
    let (camera, view) = *camera;
    let position = |at: &GlobalTransform| {
        camera.world_to_viewport(view, at.translation() + Vec3::new(0.0, 0.2, 0.0))
    };
    if labels.is_empty() {
        for (entity, VBlockCollider(name, _), _) in &fixtures {
            commands.spawn((
                Label(entity),
                Text::new(*name),
                TextFont {
                    font_size: FontSize::Px(18.0),
                    ..default()
                },
                Node {
                    position_type: PositionType::Absolute,
                    ..default()
                },
            ));
        }
        return;
    }
    for (label, mut node) in &mut labels {
        if let Ok((_, _, at)) = fixtures.get(label.0)
            && let Ok(screen) = position(at)
        {
            node.left = px(screen.x - 70.0);
            node.top = px(screen.y);
        }
    }
}
