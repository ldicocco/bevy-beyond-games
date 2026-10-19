//! Saving and restoring physics state (Chapter 11), with `moonshine-save`
//! (Chapter 3).
//!
//! The scene: housings ride a belt into a queue against a stop, and a
//! turntable, a kinematic beam turning about its middle at a constant speed
//! beside the belt, holds one more housing at its tip with a fixed joint. The joint is an
//! entity of its own, linked to the part it holds (Chapter 9's `GripOf`).
//!
//! A snapshot saves the dynamic entities, with the components `Keep` names,
//! between two physics steps. A restored app builds the static scene from
//! code, loads the snapshot, and gives the loaded entities back what was not
//! saved: their colliders, which are rebuilt from a description, as the
//! twin rebuilds belts from its configuration.

use std::path::Path;

use avian3d::prelude::*;
use bevy::prelude::*;
use bevy::world_serialization::WorldFilter;
use moonshine_save::load::DefaultUnloadFilter;
use moonshine_save::prelude::*;
use twin2_physics::flow::{Belt, FlowLayer};

use crate::{BELT_TOP, PART_MASS, PART_SIZE, Serial, headless_app};

const BELT_END: f32 = 2.2;
const LANE: f32 = 0.16;
/// The turntable's axis, the length of its arm and its speed.
const PIVOT: Vec3 = Vec3::new(1.0, 0.9, 0.9);
const ARM: Vec3 = Vec3::new(0.6, 0.04, 0.06);
const TURN_RAD_S: f32 = 1.2;

/// The turntable's arm.
#[derive(Component, Reflect, Debug, Default, Clone, Copy)]
#[reflect(Component)]
pub struct Arm;

/// A box collider to rebuild after loading: colliders are not saved.
#[derive(Component, Reflect, Debug, Default, Clone, Copy)]
#[reflect(Component)]
pub struct BoxShape(pub Vec3);

// ANCHOR: grip_of
/// On a joint's entity: the part it holds. Despawning the part despawns the
/// joint (Chapter 9); saving them keeps the link, mapped to the new
/// entities like every relationship.
#[derive(Component, Reflect, Debug)]
#[reflect(Component)]
#[relationship(relationship_target = Grips)]
pub struct GripOf(pub Entity);

#[derive(Component, Reflect, Debug)]
#[reflect(Component)]
#[relationship_target(relationship = GripOf, linked_spawn)]
pub struct Grips(Vec<Entity>);

/// On a grip's entity: the body that holds the part, and where. Saved in
/// place of Avian's joint, which a loaded world does not map (see
/// `save_state`); the joint is made again from it after a load.
#[derive(Component, Reflect, Debug, Clone, Copy)]
#[reflect(Component)]
pub struct Grip {
    #[entities]
    pub holder: Entity,
    pub anchor: Vec3,
}
// ANCHOR_END: grip_of

/// What a snapshot keeps.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Keep {
    /// Where every body is: positions and rotations, and the grip.
    Poses,
    /// And how fast it moves.
    PosesAndVelocities,
    /// And how long it has been nearly at rest: its sleep timer.
    SleepTimers,
    /// Poses and velocities, but not the grip's joint.
    NoJoint,
}

/// The snapshot scene's app: the static belt, and, unless it will be
/// loaded, the dynamic bodies.
pub fn snapshot_app(with_bodies: bool) -> App {
    let mut app = headless_app();
    app.insert_resource(Gravity(Vec3::NEG_Y * 9.81))
        // moonshine-save's observers, which perform the saves and loads
        // that `trigger_save` and `trigger_load` request.
        .add_observer(save_on_default_event)
        .add_observer(load_on_default_event)
        .add_systems(Startup, spawn_static);
    if with_bodies {
        app.add_systems(Startup, spawn_bodies);
    }
    // Colliders and joints, for a new scene and for a loaded snapshot.
    app.add_systems(PostStartup, rebuild);
    app.finish();
    app.cleanup();
    app
}

fn spawn_static(mut commands: Commands) {
    let length = BELT_END + 0.2;
    let middle = Vec3::new(BELT_END / 2.0 - 0.1, BELT_TOP, 0.0);
    commands.spawn((
        RigidBody::Static,
        Collider::cuboid(length, 0.04, LANE),
        Friction::new(0.6),
        Transform::from_translation(middle - Vec3::Y * 0.02),
        Belt { speed: 0.3 },
    ));
    for side in [-1.0, 1.0] {
        commands.spawn((
            RigidBody::Static,
            Collider::cuboid(length, 0.08, 0.01),
            Friction::new(0.15),
            Transform::from_translation(middle + Vec3::Z * side * (LANE + 0.01) / 2.0),
        ));
    }
    commands.spawn((
        RigidBody::Static,
        Collider::cuboid(0.02, 0.10, LANE),
        Friction::new(0.15),
        Transform::from_xyz(BELT_END + 0.01, BELT_TOP + 0.05, 0.0),
    ));
}

/// A dynamic housing that a snapshot saves.
fn housing(serial: u32, center: Vec3) -> impl Bundle {
    (
        Name::new(format!("part {serial}")),
        Serial(serial),
        Save,
        BoxShape(PART_SIZE),
        RigidBody::Dynamic,
        Mass(PART_MASS),
        Friction::new(0.5),
        FlowLayer::part(),
        Transform::from_translation(center),
    )
}

fn spawn_bodies(mut commands: Commands) {
    // Eight housings 25 cm apart on the belt: by three seconds the first
    // ones queue against the stop while the others still ride.
    for k in 0..8u32 {
        let center =
            Vec3::new(1.95 - 0.25 * k as f32, BELT_TOP + PART_SIZE.y / 2.0, 0.0);
        commands.spawn(housing(k + 1, center));
    }
    // The turntable: a kinematic arm turning about `y`, and a housing held
    // at its tip by a fixed joint in the frame of its pose (Chapter 9).
    let arm = commands
        .spawn((
            Name::new("arm"),
            Arm,
            Save,
            BoxShape(ARM),
            RigidBody::Kinematic,
            AngularVelocity(Vec3::Y * TURN_RAD_S),
            Transform::from_translation(PIVOT),
        ))
        .id();
    let tip = Vec3::new(ARM.x / 2.0, -(ARM.y + PART_SIZE.y) / 2.0, 0.0);
    let held = commands.spawn(housing(9, PIVOT + tip)).id();
    commands.spawn((
        Name::new("grip"),
        Save,
        GripOf(held),
        Grip {
            holder: arm,
            anchor: tip,
        },
    ));
}

// ANCHOR: rebuild
/// What a snapshot does not keep, made again from what it does: a collider
/// for every body with a shape, a joint for every grip.
fn rebuild(
    mut commands: Commands,
    shapes: Query<(Entity, &BoxShape), Without<Collider>>,
    grips: Query<(Entity, &Grip, &GripOf), Without<FixedJoint>>,
) {
    for (entity, shape) in &shapes {
        let size = shape.0;
        commands
            .entity(entity)
            .insert(Collider::cuboid(size.x, size.y, size.z));
    }
    for (entity, grip, part) in &grips {
        let joint =
            FixedJoint::new(grip.holder, part.0).with_local_anchor1(grip.anchor);
        commands.entity(entity).insert(joint);
    }
}
// ANCHOR_END: rebuild

// ANCHOR: save_state
/// Saves the scene's dynamic entities into `path`, with the components
/// `keep` names. Call it between two updates: between two physics steps.
pub fn save_state(world: &mut World, path: &Path, keep: Keep) {
    let mut components = WorldFilter::deny_all()
        .allow::<Name>()
        .allow::<Serial>()
        .allow::<Arm>()
        .allow::<BoxShape>()
        // What a body is: its kind, mass, friction and layers. The
        // collider is rebuilt from the shape.
        .allow::<RigidBody>()
        .allow::<Mass>()
        .allow::<Friction>()
        .allow::<CollisionLayers>()
        // Where it is: Avian's position and rotation, and the transform
        // that its writeback keeps equal to them. Without the transform, a
        // loaded body gets the default one that `RigidBody` requires, at
        // the origin, and the next step copies it over the position.
        .allow::<Position>()
        .allow::<Rotation>()
        .allow::<Transform>();
    if keep != Keep::Poses {
        // How fast it moves.
        components = components
            .allow::<LinearVelocity>()
            .allow::<AngularVelocity>();
    }
    if keep == Keep::SleepTimers {
        components = components.allow::<SleepTimer>();
    }
    if keep != Keep::NoJoint {
        // The grip: which body holds which part, and where. Not Avian's
        // `FixedJoint`: a loaded world maps entities through the
        // `Component` trait's `map_entities`, which the joints of the commit
        // this volume builds leave empty, so a loaded joint would name the
        // bodies of the process that saved it.
        components = components.allow::<Grip>().allow::<GripOf>();
    }
    let mut save = SaveWorld::default_into_file(path);
    save.components = components;
    world.trigger_save(save);
    world.flush();
}
// ANCHOR_END: save_state

// ANCHOR: restore
/// A new app with the static scene, and the snapshot in `path` loaded into
/// it; its physics clock starts again at zero.
pub fn restore(path: &Path) -> App {
    let mut app = snapshot_app(false);
    // Startup: the static scene.
    app.update();
    let world = app.world_mut();
    world.trigger_load(LoadWorld::<DefaultUnloadFilter>::default_from_file(path));
    world.flush();
    // Colliders and joints before the first step.
    world.run_system_cached(rebuild).unwrap();
    world.flush();
    app
}
// ANCHOR_END: restore

/// Every housing's position, by serial number.
pub fn positions(world: &mut World) -> Vec<(u32, Vec3)> {
    let mut parts = world.query::<(&Serial, &Position)>();
    let mut rows: Vec<_> = parts.iter(world).map(|(s, p)| (s.0, p.0)).collect();
    rows.sort_by_key(|(serial, _)| *serial);
    rows
}

/// Whether the turntable still holds the ninth housing: a joint exists, and
/// the housing is near the arm's tip.
pub fn still_held(world: &mut World) -> bool {
    let joints = world.query::<&FixedJoint>().iter(world).count();
    let arm = world
        .query_filtered::<(&Position, &Rotation), With<Arm>>()
        .single(world)
        .map(|(p, r)| p.0 + r.0 * Vec3::new(ARM.x / 2.0, 0.0, 0.0));
    let part = world
        .query::<(&Serial, &Position)>()
        .iter(world)
        .find(|(s, _)| s.0 == 9)
        .map(|(_, p)| p.0);
    match (arm, part) {
        (Ok(tip), Some(part)) => joints == 1 && tip.distance(part) < 0.1,
        _ => false,
    }
}
