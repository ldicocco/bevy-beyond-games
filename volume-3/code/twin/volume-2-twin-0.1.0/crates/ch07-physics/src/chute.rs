//! A gravity chute between two levels of a line, without any rendering.
//!
//! Pump housings leave an upper belt at its speed, slide down an inclined
//! sheet-metal chute between two guards, and land on a run-out table with a
//! rubber mat, where they come to rest and are taken off. The plugin feeds
//! parts, takes off the ones at rest, and measures what the chapter
//! compares between settings: transit times, how far parts slide, and how
//! deep contacts overlap. A view adds meshes to the entities marked `Slab`.

use std::f32::consts::PI;

use avian3d::prelude::*;
use bevy::prelude::*;

/// Inclination of the chute.
pub const CHUTE_ANGLE: f32 = 25.0 * PI / 180.0;
/// The top edge of the chute, where parts leave the upper belt.
pub const CHUTE_TOP: Vec3 = Vec3::new(-0.75, 1.40, 0.0);
pub const CHUTE_LENGTH: f32 = 1.6;
pub const CHUTE_WIDTH: f32 = 0.30;
/// Sheet metal: one centimeter.
pub const SHEET: f32 = 0.01;
/// Height of the run-out table's top surface.
pub const TABLE_TOP: f32 = 0.70;
/// A pump housing, as a box: length, height, width in meters.
pub const PART_SIZE: Vec3 = Vec3::new(0.12, 0.08, 0.10);
/// The housing weighs 1.2 kg (data sheet).
pub const PART_MASS: f32 = 1.2;
/// Speed of the upper belt.
pub const BELT_SPEED: f32 = 0.4;
/// One part every two seconds.
pub const RELEASE_INTERVAL_S: f64 = 2.0;

/// What a box of the scene is made of. The view picks a material from it.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    Frame,
    Belt,
    Sheet,
    Rubber,
    Part,
}

/// A box-shaped entity: its full size, for the view's mesh. Its collider
/// has the same size.
#[derive(Component, Clone, Copy, Debug)]
pub struct Slab {
    pub size: Vec3,
    pub look: Look,
}

/// A part on its way down, with the simulated time it was released.
#[derive(Component, Debug)]
pub struct Part {
    pub released_s: f64,
    /// When it passed the bottom edge of the chute, once it has.
    pub left_chute_s: Option<f64>,
    /// How long it has been at rest, in simulated seconds.
    pub resting_s: f64,
}

/// What the chute measured during a run.
#[derive(Resource, Default, Debug, Clone, PartialEq)]
pub struct ChuteStats {
    pub released: u32,
    pub taken_off: u32,
    /// Parts that left the chute or the table and fell to the floor.
    pub lost: u32,
    /// Parts that passed the bottom edge of the chute, and the sum of their
    /// times on the chute, release to bottom edge, in seconds.
    pub left_chute: u32,
    pub chute_time_sum_s: f64,
    /// Sum of transit times, release to rest, in seconds.
    pub transit_sum_s: f64,
    /// Sum of the positions along the line where parts came to rest.
    pub rest_x_sum: f64,
    /// The deepest overlap of any contact, in meters.
    pub max_penetration: f32,
    /// The sum over all steps of the deepest overlap in that step.
    pub penetration_sum: f64,
    pub steps: u64,
}

impl ChuteStats {
    pub fn mean_chute_time_s(&self) -> f64 {
        self.chute_time_sum_s / self.left_chute.max(1) as f64
    }
    pub fn mean_transit_s(&self) -> f64 {
        self.transit_sum_s / self.taken_off.max(1) as f64
    }
    pub fn mean_rest_x(&self) -> f64 {
        self.rest_x_sum / self.taken_off.max(1) as f64
    }
    pub fn mean_step_penetration(&self) -> f64 {
        self.penetration_sum / self.steps.max(1) as f64
    }
}

// ANCHOR: systems_sets
/// The chute's systems, on either side of the physics step.
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ChuteSystems {
    /// `FixedUpdate`, before the step: read the state the last step left
    /// (sensors), then act (feed a part).
    Sense,
    Act,
    /// `FixedPostUpdate`, after the step: measure what it just did.
    Measure,
}
// ANCHOR_END: systems_sets

pub struct ChutePlugin;

// ANCHOR: plugin
impl Plugin for ChutePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<ChuteStats>()
            .configure_sets(
                FixedUpdate,
                (ChuteSystems::Sense, ChuteSystems::Act).chain(),
            )
            .configure_sets(
                FixedPostUpdate,
                ChuteSystems::Measure.after(PhysicsSystems::StepSimulation),
            )
            .add_systems(Startup, spawn_chute)
            .add_systems(
                FixedUpdate,
                (
                    (take_off_parts, count_lost_parts).in_set(ChuteSystems::Sense),
                    feed_parts.in_set(ChuteSystems::Act),
                ),
            )
            .add_systems(
                FixedPostUpdate,
                measure_contacts.in_set(ChuteSystems::Measure),
            );
    }
}
// ANCHOR_END: plugin

// ANCHOR: static_slab
/// A static box with friction, whose top face is centered on `top` and
/// which is turned by `rotation` about that point.
fn static_slab(
    name: &'static str,
    size: Vec3,
    top: Vec3,
    rotation: Quat,
    friction: f32,
    look: Look,
) -> impl Bundle {
    let center = top - rotation * Vec3::new(0.0, size.y / 2.0, 0.0);
    (
        Name::new(name),
        Slab { size, look },
        RigidBody::Static,
        Collider::cuboid(size.x, size.y, size.z),
        Friction::new(friction),
        Transform::from_translation(center).with_rotation(rotation),
    )
}
// ANCHOR_END: static_slab

/// The bottom edge of the chute's top surface.
pub fn chute_bottom() -> Vec3 {
    CHUTE_TOP + Quat::from_rotation_z(-CHUTE_ANGLE) * Vec3::X * CHUTE_LENGTH
}

// ANCHOR: spawn_chute
fn spawn_chute(mut commands: Commands) {
    let tilt = Quat::from_rotation_z(-CHUTE_ANGLE);
    let mid_chute = CHUTE_TOP + tilt * Vec3::X * (CHUTE_LENGTH / 2.0);
    let bottom = chute_bottom();

    // The end of the upper belt: scenery that parts leave behind them.
    let belt_size = Vec3::new(0.85, 0.08, CHUTE_WIDTH);
    let belt_top = CHUTE_TOP - Vec3::X * (belt_size.x / 2.0);
    commands.spawn(static_slab(
        "upper belt",
        belt_size,
        belt_top,
        Quat::IDENTITY,
        0.6,
        Look::Belt,
    ));

    // The chute: a sheet one centimeter thick, and two guards.
    let chute = Vec3::new(CHUTE_LENGTH, SHEET, CHUTE_WIDTH);
    commands.spawn(static_slab(
        "chute",
        chute,
        mid_chute,
        tilt,
        0.25,
        Look::Sheet,
    ));
    for side in [-1.0, 1.0] {
        let guard = Vec3::new(CHUTE_LENGTH, 0.08, SHEET);
        let offset = tilt * Vec3::new(0.0, 0.08, side * (CHUTE_WIDTH + SHEET) / 2.0);
        commands.spawn(static_slab(
            "chute guard",
            guard,
            mid_chute + offset,
            tilt,
            0.25,
            Look::Sheet,
        ));
    }

    // The run-out table, with a rubber mat, low rails and an end stop.
    let table = Vec3::new(1.5, 0.04, 0.40);
    let table_top = Vec3::new(bottom.x + table.x / 2.0, TABLE_TOP, 0.0);
    commands.spawn(static_slab(
        "run-out table",
        table,
        table_top,
        Quat::IDENTITY,
        0.6,
        Look::Rubber,
    ));
    for side in [-1.0, 1.0] {
        let rail = Vec3::new(table.x, 0.05, SHEET);
        let top = table_top + Vec3::new(0.0, 0.05, side * (table.z + SHEET) / 2.0);
        commands.spawn(static_slab(
            "table rail",
            rail,
            top,
            Quat::IDENTITY,
            0.25,
            Look::Frame,
        ));
    }
    let stop = Vec3::new(0.02, 0.10, table.z);
    let stop_top = table_top + Vec3::new(table.x / 2.0 + stop.x / 2.0, stop.y, 0.0);
    commands.spawn(static_slab(
        "end stop",
        stop,
        stop_top,
        Quat::IDENTITY,
        0.25,
        Look::Frame,
    ));

    // The floor catches what falls off.
    let floor = Vec3::new(8.0, 0.1, 4.0);
    commands.spawn(static_slab(
        "floor",
        floor,
        Vec3::ZERO,
        Quat::IDENTITY,
        0.6,
        Look::Frame,
    ));
}
// ANCHOR_END: spawn_chute

// ANCHOR: feed_parts
/// Releases a part onto the chute every `RELEASE_INTERVAL_S` seconds, with
/// the speed of the upper belt.
fn feed_parts(
    mut commands: Commands,
    time: Res<Time>,
    mut stats: ResMut<ChuteStats>,
    mut next_release_s: Local<f64>,
) {
    let now = time.elapsed_secs_f64();
    if now < *next_release_s {
        return;
    }
    *next_release_s += RELEASE_INTERVAL_S;
    stats.released += 1;

    let tilt = Quat::from_rotation_z(-CHUTE_ANGLE);
    let start = CHUTE_TOP + tilt * Vec3::new(0.08, PART_SIZE.y / 2.0, 0.0);
    commands.spawn((
        Name::new("part"),
        Part {
            released_s: now,
            left_chute_s: None,
            resting_s: 0.0,
        },
        Slab {
            size: PART_SIZE,
            look: Look::Part,
        },
        RigidBody::Dynamic,
        Collider::cuboid(PART_SIZE.x, PART_SIZE.y, PART_SIZE.z),
        // The mass from the data sheet; Avian scales the inertia it computes
        // from the shape to match. Without it, the collider's density of 1
        // would make the housing weigh less than a gram.
        Mass(PART_MASS),
        Friction::new(0.5),
        LinearVelocity(tilt * Vec3::X * BELT_SPEED),
        Transform::from_translation(start).with_rotation(tilt),
    ));
}
// ANCHOR_END: feed_parts

// ANCHOR: take_off_parts
/// Notes when a part passes the bottom edge of the chute, and takes a part
/// off the table once it has rested for a quarter of a second. Reads the
/// positions and velocities the last physics step left.
fn take_off_parts(
    mut commands: Commands,
    time: Res<Time>,
    mut parts: Query<(
        Entity,
        &mut Part,
        &Position,
        &LinearVelocity,
        &AngularVelocity,
    )>,
    mut stats: ResMut<ChuteStats>,
) {
    let now = time.elapsed_secs_f64();
    for (entity, mut part, position, linear, angular) in &mut parts {
        let past_edge = position.x - chute_bottom().x;
        if part.left_chute_s.is_none() && past_edge > 0.0 {
            // The step overshot the edge: back up by the distance past it.
            let crossed_s = now - (past_edge / linear.x) as f64;
            part.left_chute_s = Some(crossed_s);
            stats.left_chute += 1;
            stats.chute_time_sum_s += crossed_s - part.released_s;
        }
        let at_rest = linear.length() < 0.01 && angular.length() < 0.05;
        part.resting_s = if at_rest {
            part.resting_s + time.delta_secs_f64()
        } else {
            0.0
        };
        if part.resting_s >= 0.25 && position.y > TABLE_TOP {
            let rested_since = now - part.resting_s;
            stats.taken_off += 1;
            stats.transit_sum_s += rested_since - part.released_s;
            stats.rest_x_sum += position.x as f64;
            commands.entity(entity).despawn();
        }
    }
}
// ANCHOR_END: take_off_parts

/// Parts below the table have fallen off the line.
fn count_lost_parts(
    mut commands: Commands,
    parts: Query<(Entity, &Position), With<Part>>,
    mut stats: ResMut<ChuteStats>,
) {
    for (entity, position) in &parts {
        if position.y < 0.3 {
            stats.lost += 1;
            commands.entity(entity).despawn();
        }
    }
}

// ANCHOR: measure_contacts
/// The deepest overlap among all touching contacts of this step.
fn measure_contacts(collisions: Collisions, mut stats: ResMut<ChuteStats>) {
    let deepest = collisions
        .iter()
        .flat_map(|pair| pair.manifolds.iter())
        .flat_map(|manifold| manifold.points.iter())
        .map(|point| point.penetration)
        .fold(0.0_f32, f32::max);
    stats.max_penetration = stats.max_penetration.max(deepest);
    stats.penetration_sum += deepest as f64;
    stats.steps += 1;
}
// ANCHOR_END: measure_contacts
