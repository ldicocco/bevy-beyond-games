//! The physical part of the cell: the packer's outfeed. A pusher shoves
//! each packed box off the packer's table, through a light barrier.
//!
//! Its systems sit around Avian's step the way Volume 2, Chapters 7 to 9
//! placed theirs: control in `FixedUpdate`, the drive just before the step
//! (`PhysicsSystems::First`), the barrier after it (after `Writeback`).

use avian3d::prelude::*;
use bevy::prelude::*;

/// Avian's tolerances suit moving bodies about one length unit in size;
/// the boxes are 30 cm (Volume 2, Chapter 7).
pub const LENGTH_UNIT: f32 = 0.3;

const BOX_SIZE: f32 = 0.3;
/// The pusher's stroke, its speed, and how often a box comes.
const STROKE_M: f32 = 1.6;
const PUSH_SPEED: f32 = 1.0;
const BOX_EVERY_S: f32 = 4.0;

// ANCHOR: sets
/// The outfeed's systems, by when they must run.
#[derive(SystemSet, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum OutfeedSystems {
    /// `FixedUpdate`: decide what the pusher should do.
    Control,
    /// `FixedPostUpdate`, just before the step: move the pusher.
    Drive,
    /// `FixedPostUpdate`, after the step: read the light barrier.
    Sense,
}

pub struct OutfeedPlugin;

impl Plugin for OutfeedPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Outfeed>()
            .configure_sets(
                FixedPostUpdate,
                (
                    OutfeedSystems::Drive.in_set(PhysicsSystems::First),
                    OutfeedSystems::Sense.after(PhysicsSystems::Writeback),
                ),
            )
            .add_systems(Startup, spawn_outfeed)
            .add_systems(
                FixedUpdate,
                (feed_boxes, control_pusher).in_set(OutfeedSystems::Control),
            )
            .add_systems(FixedPostUpdate, drive_pusher.in_set(OutfeedSystems::Drive))
            .add_systems(FixedPostUpdate, read_barrier.in_set(OutfeedSystems::Sense));
    }
}
// ANCHOR_END: sets

/// The pusher's command and what the barrier counted.
#[derive(Resource, Default, Debug)]
pub struct Outfeed {
    pub extend: bool,
    pub boxes_fed: u32,
    /// Simulated times at which a box first broke the beam.
    pub detections: Vec<f32>,
}

#[derive(Component)]
pub struct Pusher;

#[derive(Component)]
pub struct Barrier;

#[derive(Component)]
pub struct PackedBox;

fn spawn_outfeed(mut commands: Commands) {
    // The packer's table and the floor beyond it, one static slab.
    commands.spawn((
        RigidBody::Static,
        Collider::cuboid(4.0, 0.1, 1.0),
        Transform::from_xyz(1.0, -0.05, 0.0),
    ));
    // A kinematic pusher moves by its velocity and is not pushed back.
    commands.spawn((
        Pusher,
        RigidBody::Kinematic,
        Collider::cuboid(0.1, 0.4, 0.6),
        Transform::from_xyz(-0.25, 0.2, 0.0),
    ));
    // The light barrier: a sensor across the path, 1 m from the pusher.
    commands.spawn((
        Barrier,
        Sensor,
        Collider::cuboid(0.02, 0.2, 1.0),
        CollidingEntities::default(),
        Transform::from_xyz(1.0, 0.15, 0.0),
    ));
}

/// A new box lands in front of the pusher every few seconds.
fn feed_boxes(
    mut commands: Commands,
    time: Res<Time>,
    mut outfeed: ResMut<Outfeed>,
    mut since: Local<f32>,
) {
    *since += time.delta_secs();
    if outfeed.boxes_fed > 0 && *since < BOX_EVERY_S {
        return;
    }
    *since = 0.0;
    outfeed.boxes_fed += 1;
    commands.spawn((
        PackedBox,
        RigidBody::Dynamic,
        Collider::cuboid(BOX_SIZE, BOX_SIZE, BOX_SIZE),
        Mass(4.0),
        Transform::from_xyz(0.0, BOX_SIZE / 2.0 + 0.01, 0.0),
    ));
}

/// Extend while a box sits in front of the pusher, retract after.
fn control_pusher(
    mut outfeed: ResMut<Outfeed>,
    pusher: Single<&Position, With<Pusher>>,
    boxes: Query<&Position, With<PackedBox>>,
) {
    let x = pusher.x;
    if x >= -0.25 + STROKE_M {
        outfeed.extend = false;
    } else if x <= -0.25 && boxes.iter().any(|p| p.x < 0.3) {
        outfeed.extend = true;
    }
}

// ANCHOR: drive
/// Runs in `PhysicsSystems::First`: the step that follows in the same fixed
/// step integrates the velocity set here.
fn drive_pusher(
    outfeed: Res<Outfeed>,
    mut pusher: Single<(&Position, &mut LinearVelocity), With<Pusher>>,
) {
    let (position, velocity) = &mut *pusher;
    let speed = if outfeed.extend {
        PUSH_SPEED
    } else if position.x > -0.25 {
        -PUSH_SPEED
    } else {
        0.0
    };
    velocity.0 = Vec3::X * speed;
}
// ANCHOR_END: drive

// ANCHOR: sense
/// Runs after `PhysicsSystems::Writeback`: `CollidingEntities` holds what
/// the narrow phase of this step found inside the sensor. The pusher
/// passes through the beam too; only boxes count.
fn read_barrier(
    time: Res<Time<Fixed>>,
    barrier: Single<&CollidingEntities, With<Barrier>>,
    boxes: Query<(), With<PackedBox>>,
    mut outfeed: ResMut<Outfeed>,
    mut inside: Local<usize>,
) {
    let now_inside = barrier.iter().filter(|e| boxes.contains(**e)).count();
    if now_inside > *inside {
        outfeed.detections.push(time.elapsed_secs());
    }
    *inside = now_inside;
}
// ANCHOR_END: sense

/// The physics plugins as the outfeed uses them, without a window.
pub fn physics_plugins() -> PhysicsPlugins {
    PhysicsPlugins::default().with_length_unit(LENGTH_UNIT)
}
