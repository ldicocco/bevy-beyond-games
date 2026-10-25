//! The physical mode in the 3D view (Volume 2, Chapter 8): the belts as
//! the physics sees them, parts that glide between physics steps, and
//! Avian's debug rendering as a layer that `P` switches on and off. Since
//! Chapter 9, the robot cell after the line: its arm, and the finished
//! parts it packs. Since Chapter 10, stations are picked by their bodies'
//! colliders, the belts' entry lasers and jammed parts are drawn, and `J`
//! lays an obstacle across the first belt (and clears it again). Since
//! Chapter 12, the vehicles after the line, their track and their fields.
//! Since Chapter 20, a view of the whole plant to start from.
//!
//! Required: `TwinScenePlugin` and `TwinSelectionPlugin` (both in
//! `TwinVizPlugins`), and `twin2_physics::TwinPhysicsPlugin` and
//! `PhysicalTransportPlugin` in the app. It inserts `PartLook` with the
//! physical parts' size: add it before `TwinScenePlugin`, so the view draws
//! parts at the size of their bodies.

use avian3d::prelude::*;
use bevy::camera_controller::pan_orbit_camera::prelude::*;
use bevy::color::palettes::tailwind;
use bevy::picking::pointer::PointerButton;
use bevy::prelude::*;
use twin2_core::prelude::{LineConfig, Station};
use twin2_physics::mechanisms::{ArmPart, ArmShape};
use twin2_physics::robot_cell::{Finished, RobotCell};
use twin2_physics::sensing::DistanceSensor;
use twin2_physics::transport::{Fixture, FixtureKind, OnBelt, PhysicalBelt};
use twin2_physics::vehicles::body::world_at;
use twin2_physics::vehicles::track::TrackNode;
use twin2_physics::watch::{
    BodyOf, Jammed, Obstacle, QueueLaser, StationBody, drop_obstacle, first_belt,
};

use crate::scene3d::PartLook;
use crate::selection::SelectedStation;

/// Where the physical mode's view starts.
#[derive(Resource, Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum PhysicalViewStart {
    /// Next to the line's first belt (Chapter 8).
    #[default]
    FirstBelt,
    /// Next to the robot cell after the line (Chapter 9).
    RobotCell,
    /// The whole hall, where the discrete mode's view starts (Chapter 20).
    Hall,
}

/// The physical mode's view.
pub struct TwinPhysicsViewPlugin;

impl Plugin for TwinPhysicsViewPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<PhysicalViewStart>()
            .insert_resource(PartLook {
                size: twin2_physics::transport::PART_SIZE,
            })
            // Colliders, contacts and joints as gizmos, off until `P`;
            // picking against colliders (Chapter 10).
            .add_plugins((PhysicsDebugPlugin, PhysicsPickingPlugin))
            .insert_gizmo_config(
                PhysicsGizmos::default().without_axes(),
                GizmoConfig {
                    enabled: false,
                    ..default()
                },
            )
            .add_systems(
                Update,
                (
                    decorate_fixtures,
                    decorate_arms,
                    interpolate_parts,
                    toggle_debug_layer,
                    look_at_first_belt,
                    look_at_robot_cell,
                    look_at_hall,
                    pick_station_bodies,
                    draw_watch,
                    toggle_obstacle,
                    crate::vehicles::decorate_vehicles,
                    crate::vehicles::show_totes,
                    crate::vehicles::draw_vehicles,
                ),
            );
    }
}

// ANCHOR: decorate_fixtures
/// Every new fixture of a belt gets a box mesh of its collider's size.
/// The floor needs none: the scene has one.
fn decorate_fixtures(
    mut commands: Commands,
    fixtures: Query<(Entity, &Fixture), Added<Fixture>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    for (entity, fixture) in &fixtures {
        let (color, unlit) = match fixture.kind {
            FixtureKind::Belt => (tailwind::SLATE_600, false),
            FixtureKind::Guide | FixtureKind::Stop => (tailwind::ZINC_400, false),
            // A barrier's beam, drawn as a thin red line across the belt.
            FixtureKind::Barrier => (tailwind::RED_500, true),
            FixtureKind::Obstacle => (tailwind::AMBER_600, false),
            FixtureKind::Floor => continue,
        };
        commands.entity(entity).insert((
            Mesh3d(meshes.add(Cuboid::from_size(fixture.size))),
            MeshMaterial3d(materials.add(StandardMaterial {
                base_color: color.into(),
                unlit,
                perceptual_roughness: 0.6,
                ..default()
            })),
            Pickable::IGNORE,
        ));
    }
}
// ANCHOR_END: decorate_fixtures

/// The robot cell's arm (Chapter 9): boxes for its column, links and
/// quill, a cylinder for its cup; and finished parts, drawn as the model's
/// parts are.
fn decorate_arms(
    mut commands: Commands,
    arms: Query<(Entity, &ArmShape), Added<ArmShape>>,
    finished: Query<Entity, Added<Finished>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut part_look: Local<Option<(Handle<Mesh>, Handle<StandardMaterial>)>>,
) {
    for (entity, shape) in &arms {
        let (mesh, color): (Mesh, Color) = match shape.part {
            ArmPart::Column => (
                Cuboid::from_size(shape.size).into(),
                tailwind::SLATE_400.into(),
            ),
            ArmPart::Upper | ArmPart::Fore => (
                Cuboid::from_size(shape.size).into(),
                tailwind::AMBER_400.into(),
            ),
            ArmPart::Quill => (
                Cuboid::from_size(shape.size).into(),
                tailwind::ZINC_300.into(),
            ),
            ArmPart::Cup => (
                Cylinder::new(shape.size.x / 2.0, shape.size.y).into(),
                tailwind::SKY_600.into(),
            ),
        };
        let mut entity = commands.entity(entity);
        entity.insert((
            Mesh3d(meshes.add(mesh)),
            MeshMaterial3d(materials.add(StandardMaterial {
                base_color: color,
                perceptual_roughness: 0.5,
                ..default()
            })),
            Pickable::IGNORE,
        ));
        if matches!(shape.part, ArmPart::Upper | ArmPart::Fore | ArmPart::Quill) {
            entity.insert(TransformInterpolation);
        }
    }
    for part in &finished {
        let (mesh, material) = part_look.get_or_insert_with(|| {
            let size = twin2_physics::transport::PART_SIZE;
            let mesh = meshes.add(Cuboid::from_size(size));
            let material = materials.add(StandardMaterial {
                base_color: tailwind::EMERALD_500.into(),
                perceptual_roughness: 0.6,
                ..default()
            });
            (mesh, material)
        });
        commands.entity(part).insert((
            Mesh3d(mesh.clone()),
            MeshMaterial3d(material.clone()),
            TransformInterpolation,
            Pickable::IGNORE,
        ));
    }
}

/// Parts on belts move with the physics step; interpolation smooths them
/// between steps (Volume 2, Chapter 7).
fn interpolate_parts(mut commands: Commands, parts: Query<Entity, Added<OnBelt>>) {
    for part in &parts {
        commands.entity(part).insert(TransformInterpolation);
    }
}

/// `P`: Avian's debug rendering on or off.
fn toggle_debug_layer(
    input: Res<ButtonInput<KeyCode>>,
    mut store: ResMut<GizmoConfigStore>,
) {
    if input.just_pressed(KeyCode::KeyP) {
        let (config, _) = store.config_mut::<PhysicsGizmos>();
        config.enabled = !config.enabled;
    }
}

/// Parts ten centimeters long are lost in a view of the whole hall. The
/// physical mode starts next to the line's first belt; the wheel zooms out.
fn look_at_first_belt(
    start: Res<PhysicalViewStart>,
    belts: Query<&PhysicalBelt>,
    mut camera: Single<(&mut Transform, &mut PanOrbitCamera)>,
    mut done: Local<bool>,
) {
    if *start != PhysicalViewStart::FirstBelt {
        return;
    }
    let first = belts
        .iter()
        .min_by(|a, b| a.path.start.x.total_cmp(&b.path.start.x));
    let Some(belt) = first.filter(|_| !*done) else {
        return;
    };
    *done = true;
    let target = belt.path.at(belt.path.length() * 0.5);
    let eye = target + Vec3::new(0.0, 3.4, 2.6);
    let (transform, controller) = &mut *camera;
    **transform = Transform::from_translation(eye).looking_at(target, Vec3::Y);
    controller.last_anchor_depth = -f64::from(eye.distance(target));
}

/// With `PhysicalViewStart::RobotCell`, the view starts next to the robot
/// cell after the line, looking at the arm from between its two belts.
fn look_at_robot_cell(
    start: Res<PhysicalViewStart>,
    cells: Query<(), With<RobotCell>>,
    columns: Query<(&ArmShape, &GlobalTransform)>,
    mut camera: Single<(&mut Transform, &mut PanOrbitCamera)>,
    mut done: Local<bool>,
) {
    if *start != PhysicalViewStart::RobotCell || *done || cells.is_empty() {
        return;
    }
    let Some((_, column)) = columns
        .iter()
        .find(|(shape, _)| shape.part == ArmPart::Column)
    else {
        return;
    };
    *done = true;
    let foot = column.translation() * Vec3::new(1.0, 0.0, 1.0);
    let target = foot + Vec3::new(-0.35, 0.8, 0.35);
    let eye = foot + Vec3::new(-1.9, 2.0, 2.0);
    let (transform, controller) = &mut *camera;
    **transform = Transform::from_translation(eye).looking_at(target, Vec3::Y);
    controller.last_anchor_depth = -f64::from(eye.distance(target));
}

/// With `PhysicalViewStart::Hall`, the view starts above the whole plant:
/// the stations, the robot cell after them and, on a line with vehicles,
/// their track (Chapter 20). It waits for the cell, which the track follows.
fn look_at_hall(
    start: Res<PhysicalViewStart>,
    config: Option<Res<LineConfig>>,
    stations: Query<&GlobalTransform, With<Station>>,
    columns: Query<(&ArmShape, &GlobalTransform)>,
    nodes: Query<&TrackNode>,
    mut camera: Single<(&mut Transform, &mut PanOrbitCamera)>,
    mut done: Local<bool>,
) {
    let column = columns
        .iter()
        .find(|(shape, _)| shape.part == ArmPart::Column);
    // No configuration yet while the plant loads: wait for it, too.
    let waiting_for_track =
        config.is_none_or(|config| config.vehicles.is_some() && nodes.is_empty());
    if *start != PhysicalViewStart::Hall
        || *done
        || column.is_none()
        || waiting_for_track
    {
        return;
    }
    *done = true;
    let points: Vec<Vec3> = stations
        .iter()
        .map(GlobalTransform::translation)
        .chain(column.map(|(_, at)| at.translation()))
        .chain(nodes.iter().map(|node| world_at(node.at, 0.0)))
        .collect();
    let (min, max) = points.iter().fold(
        (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN)),
        |(min, max), p| (min.min(*p), max.max(*p)),
    );
    let target = (min + max) / 2.0 * Vec3::new(1.0, 0.0, 1.0);
    let extent = (max - min).max_element();
    let eye = target + Vec3::new(0.0, 0.9, 0.44) * (1.6 * extent + 6.0);
    let (transform, controller) = &mut *camera;
    **transform = Transform::from_translation(eye).looking_at(target, Vec3::Y);
    controller.last_anchor_depth = -f64::from(eye.distance(target));
}

// ANCHOR: pick_station_bodies
/// In the physical mode, stations are picked by their bodies' colliders
/// (Chapter 10): a click on a body selects its station, and the station's
/// mesh no longer takes part in mesh picking.
fn pick_station_bodies(
    mut commands: Commands,
    bodies: Query<Entity, Added<BodyOf>>,
    stations: Query<Entity, Added<StationBody>>,
) {
    for body in &bodies {
        commands.entity(body).observe(
            |click: On<PointerClick>,
             bodies: Query<&BodyOf>,
             mut selected: ResMut<SelectedStation>| {
                if click.button == PointerButton::Primary
                    && let Ok(body) = bodies.get(click.entity)
                {
                    selected.0 = Some(body.0);
                }
            },
        );
    }
    for station in &stations {
        commands.entity(station).insert(Pickable::IGNORE);
    }
}
// ANCHOR_END: pick_station_bodies

/// The belts' entry lasers, as far as they reach, and jammed parts.
fn draw_watch(
    lasers: Query<&QueueLaser>,
    sensors: Query<(&DistanceSensor, &RayCaster)>,
    jammed: Query<&Transform, With<Jammed>>,
    part_look: Res<PartLook>,
    mut gizmos: Gizmos,
) {
    for laser in &lasers {
        let Ok((sensor, caster)) = sensors.get(laser.sensor) else {
            continue;
        };
        let origin = caster.global_origin();
        let reach = sensor.distance_m.unwrap_or(sensor.range_m);
        let end = origin + caster.global_direction() * reach;
        gizmos.line(origin, end, tailwind::RED_400.with_alpha(0.7));
    }
    for transform in &jammed {
        let outline = Transform::from_translation(transform.translation)
            .with_rotation(transform.rotation)
            .with_scale(part_look.size + Vec3::splat(0.02));
        gizmos.cube(outline, tailwind::RED_500);
    }
}

/// `J`: an obstacle across the first belt, 1.6 m before its stop; `J`
/// again clears every obstacle.
fn toggle_obstacle(
    mut commands: Commands,
    input: Res<ButtonInput<KeyCode>>,
    belts: Query<(Entity, &PhysicalBelt)>,
    obstacles: Query<Entity, With<Obstacle>>,
) {
    if !input.just_pressed(KeyCode::KeyJ) {
        return;
    }
    if !obstacles.is_empty() {
        for obstacle in &obstacles {
            commands.entity(obstacle).despawn();
        }
        return;
    }
    if let Some((conveyor, belt)) = first_belt(belts.iter()) {
        drop_obstacle(&mut commands, conveyor, &belt, 1.6);
    }
}
