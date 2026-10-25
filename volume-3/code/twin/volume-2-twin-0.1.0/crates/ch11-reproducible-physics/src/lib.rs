//! Reproducible physics (Chapter 11): what the chapter's programs share.
//!
//! - `headless_app`: Avian with moving belt surfaces, without a window.
//! - `BeltScene`: a feeder sets housings onto a belt at random intervals,
//!   each with a random offset across the belt, a random yaw and a mass
//!   within tolerance; at the belt's end a station takes the part at the
//!   stop when its cycle is over. Every source of variation draws from a
//!   stream of its own (Chapter 2). Options switch on the experiments of
//!   `ch11_twice`: a noisy sensor, two systems without an order.
//! - `state_hash`: the positions, rotations and velocities of every part,
//!   in the order of their serial numbers.

use std::time::Duration;

use avian3d::prelude::*;
use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use bevy_rand::prelude::ChaCha8Rng;
use rand::RngExt;
use rand_distr::{Distribution, Exp, LogNormal};
use twin2_physics::flow::{Belt, BeltHooks, FlowLayer, FlowPlugin};
use twin2_physics::sensing::spot_is_free;
use twin2_physics::{LENGTH_UNIT, PHYSICS_STEP_S, SUBSTEPS};
use twin2_signals::seeds::stream_rng;

pub mod snapshot;

/// Every stream of the scene is keyed on this run seed (Chapter 2).
pub const RUN_SEED: u64 = 11;

/// A pump housing, as a box: length, height, width in meters (Chapter 7).
pub const PART_SIZE: Vec3 = Vec3::new(0.12, 0.08, 0.10);
pub const PART_MASS: f32 = 1.2;
pub const BELT_TOP: f32 = 0.66;
const BELT_START: f32 = -0.2;
const BELT_END: f32 = 2.2;
const BELT_SPEED: f32 = 0.3;
/// The lane between the guides: room for a part to sit off center.
const LANE: f32 = 0.16;
const ENTRY_X: f32 = 0.0;
const MEAN_RELEASE_S: f64 = 1.6;
const FEEDER_CYCLE_S: f64 = 0.6;
/// Slower than the feeder: a queue builds up against the stop.
const MEAN_TAKE_S: f64 = 2.4;

// ANCHOR: headless_app
/// An app that steps physics without a window, at the twin's settings: 64
/// steps per second, six substeps, a length unit of 0.1 (Chapter 7).
pub fn headless_app() -> App {
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        TransformPlugin,
        AssetPlugin::default(),
        bevy::mesh::MeshPlugin,
        bevy::scene::ScenePlugin,
        PhysicsPlugins::default()
            .with_length_unit(LENGTH_UNIT)
            .with_collision_hooks::<BeltHooks>(),
        FlowPlugin,
    ))
    .insert_resource(SubstepCount(SUBSTEPS))
    .insert_resource(Time::<Fixed>::from_seconds(PHYSICS_STEP_S))
    // A long frame may run many steps; none is dropped.
    .insert_resource(Time::<Virtual>::from_max_delta(Duration::from_secs(10)));
    app
}
// ANCHOR_END: headless_app

// ANCHOR: run_for
/// Runs `app` until `seconds` of physics time have passed, at most
/// `steps_per_update` fixed steps per `app.update()`. The last update runs
/// only the steps that are left: runs compared with each other must stop at
/// the same step, whatever their slicing.
pub fn run_for(app: &mut App, seconds: f64, steps_per_update: u32) {
    loop {
        let now = app.world().resource::<Time<Physics>>().elapsed_secs_f64();
        let left = ((seconds - now) / PHYSICS_STEP_S).round() as u32;
        if left == 0 {
            return;
        }
        let steps = left.min(steps_per_update);
        app.insert_resource(TimeUpdateStrategy::FixedTimesteps(steps));
        app.update();
    }
}
// ANCHOR_END: run_for

/// A part of the scene and its serial number: a stable identity, unlike
/// its `Entity` (Volume 1, Chapter 11).
#[derive(Component, Reflect, Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
#[reflect(Component)]
pub struct Serial(pub u32);

/// Where the experiments of `ch11_twice` differ.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Variant {
    /// A noisy distance sensor over the belt, drawing its noise from a
    /// stream of its own, or from the feeder's.
    pub sensor: Option<SensorStream>,
    /// Two systems that change the parts' velocities, in one order, in the
    /// other, or without an order between them.
    pub pair: Option<Pair>,
    /// The static scene spawned in reverse order.
    pub reversed: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SensorStream {
    Own,
    Feeders,
}

/// How the two systems `nudge` and `cap_speed` are added.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pair {
    /// `nudge` before `cap_speed`.
    NudgeFirst,
    /// `cap_speed` before `nudge`.
    CapFirst,
    /// No order between them, written in the order `nudge`, `cap_speed`
    /// (`true`) or the other way round.
    Unordered(bool),
}

/// The scene's random streams and counters.
#[derive(Resource)]
pub struct Feeder {
    release: ChaCha8Rng,
    placement: ChaCha8Rng,
    next_s: f64,
    last_s: f64,
    pub released: u32,
}

#[derive(Resource)]
pub struct Station {
    cycle: ChaCha8Rng,
    ready_s: f64,
    pub taken: u32,
}

/// A noisy sensor's last reading and its stream, if it has one.
#[derive(Resource, Default)]
pub struct Sensor {
    rng: Option<ChaCha8Rng>,
    pub last: f32,
}

/// The chapter's belt scene.
pub struct BeltScene(pub Variant);

impl Plugin for BeltScene {
    fn build(&self, app: &mut App) {
        let variant = self.0;
        app.insert_resource(Feeder {
            release: stream_rng(RUN_SEED, "feeder", "release"),
            placement: stream_rng(RUN_SEED, "feeder", "placement"),
            next_s: 0.2,
            last_s: f64::NEG_INFINITY,
            released: 0,
        })
        .insert_resource(Station {
            cycle: stream_rng(RUN_SEED, "station", "cycle"),
            ready_s: 6.0,
            taken: 0,
        })
        .add_systems(Startup, move |commands: Commands| {
            spawn_scene(commands, variant.reversed)
        })
        .add_systems(FixedUpdate, (feed, take).chain());
        if let Some(stream) = variant.sensor {
            let rng = match stream {
                SensorStream::Own => Some(stream_rng(RUN_SEED, "sensor", "noise")),
                SensorStream::Feeders => None,
            };
            app.insert_resource(Sensor { rng, last: 0.0 })
                .add_systems(FixedUpdate, sense.before(feed));
        }
        match variant.pair {
            Some(Pair::NudgeFirst) => {
                app.add_systems(FixedUpdate, (nudge, cap_speed).chain())
            }
            Some(Pair::CapFirst) => {
                app.add_systems(FixedUpdate, (cap_speed, nudge).chain())
            }
            Some(Pair::Unordered(true)) => {
                app.add_systems(FixedUpdate, (nudge, cap_speed))
            }
            Some(Pair::Unordered(false)) => {
                app.add_systems(FixedUpdate, (cap_speed, nudge))
            }
            None => app,
        };
    }
}

/// The belt, its guides and its stop: static bodies.
fn spawn_scene(mut commands: Commands, reversed: bool) {
    let length = BELT_END - BELT_START;
    let middle = Vec3::new((BELT_START + BELT_END) / 2.0, BELT_TOP, 0.0);
    let mut pieces: Vec<(&str, Vec3, Vec3, f32, bool)> = vec![
        (
            "belt",
            Vec3::new(length, 0.04, LANE),
            middle - Vec3::Y * 0.02,
            0.6,
            true,
        ),
        (
            "stop",
            Vec3::new(0.02, 0.10, LANE),
            Vec3::new(BELT_END + 0.01, BELT_TOP + 0.05, 0.0),
            0.15,
            false,
        ),
    ];
    for side in [-1.0, 1.0] {
        let center = middle + Vec3::new(0.0, 0.0, side * (LANE + 0.01) / 2.0);
        pieces.push(("guide", Vec3::new(length, 0.08, 0.01), center, 0.15, false));
    }
    if reversed {
        pieces.reverse();
    }
    for (name, size, center, friction, belt) in pieces {
        let piece = (
            Name::new(name),
            RigidBody::Static,
            Collider::cuboid(size.x, size.y, size.z),
            Friction::new(friction),
            Transform::from_translation(center),
        );
        // A belt comes in one bundle with its collider (Chapter 8).
        if belt {
            commands.spawn((piece, Belt { speed: BELT_SPEED }));
        } else {
            commands.spawn(piece);
        }
    }
}

// ANCHOR: feed
/// Sets a housing onto the belt's entry when one is due and the entry spot
/// is free (Chapter 10). Its placement and its mass come from the feeder's
/// own placement stream, its time from the release stream.
fn feed(
    mut commands: Commands,
    physics: Res<Time<Physics>>,
    spatial: SpatialQuery,
    mut feeder: ResMut<Feeder>,
) {
    let now = physics.elapsed_secs_f64();
    if now < feeder.next_s || now - feeder.last_s < FEEDER_CYCLE_S {
        return;
    }
    let spot = Vec3::new(ENTRY_X, BELT_TOP + PART_SIZE.y / 2.0, 0.0);
    let room = PART_SIZE + Vec3::new(0.04, -0.02, 0.04);
    if !spot_is_free(
        &spatial,
        room,
        spot,
        Quat::IDENTITY,
        &FlowLayer::sees_parts(),
    ) {
        return;
    }
    feeder.released += 1;
    let offset: f32 = feeder.placement.random_range(-0.02..0.02);
    let yaw: f32 = feeder.placement.random_range(-0.08..0.08);
    let mass = PART_MASS * feeder.placement.random_range(0.98..1.02);
    let center = Vec3::new(ENTRY_X, BELT_TOP + PART_SIZE.y / 2.0, offset);
    commands.spawn((
        Name::new(format!("part {}", feeder.released)),
        Serial(feeder.released),
        RigidBody::Dynamic,
        Collider::cuboid(PART_SIZE.x, PART_SIZE.y, PART_SIZE.z),
        Mass(mass),
        Friction::new(0.5),
        FlowLayer::part(),
        Transform::from_translation(center).with_rotation(Quat::from_rotation_y(yaw)),
    ));
    feeder.last_s = now;
    let wait = Exp::new(1.0 / MEAN_RELEASE_S)
        .unwrap()
        .sample(&mut feeder.release);
    feeder.next_s = now + wait;
}
// ANCHOR_END: feed

/// The station at the stop takes the part nearest the stop when its cycle
/// is over, if one is there.
fn take(
    mut commands: Commands,
    physics: Res<Time<Physics>>,
    mut station: ResMut<Station>,
    parts: Query<(Entity, &Position), With<Serial>>,
) {
    let now = physics.elapsed_secs_f64();
    if now < station.ready_s {
        return;
    }
    let front = parts
        .iter()
        .filter(|(_, p)| p.x > BELT_END - PART_SIZE.x)
        .max_by(|a, b| a.1.x.total_cmp(&b.1.x));
    if let Some((entity, _)) = front {
        commands.entity(entity).despawn();
        station.taken += 1;
        let cycle = LogNormal::from_mean_cv(MEAN_TAKE_S, 0.2).unwrap();
        station.ready_s = now + cycle.sample(&mut station.cycle);
    }
}

// ANCHOR: sense
/// A noisy sensor over the belt, read every step. Its noise comes from its
/// own stream, or, the mistake, from the feeder's placement stream.
fn sense(mut sensor: ResMut<Sensor>, mut feeder: ResMut<Feeder>) {
    let noise: f32 = match sensor.rng.as_mut() {
        Some(own) => own.random_range(-0.001..0.001),
        None => feeder.placement.random_range(-0.001..0.001),
    };
    sensor.last = 0.4 + noise;
}
// ANCHOR_END: sense

// ANCHOR: unordered
/// Gives the parts in the middle of the belt a small push forward.
fn nudge(mut parts: Query<(&Position, &mut LinearVelocity), With<Serial>>) {
    for (position, mut velocity) in &mut parts {
        if (0.8..1.0).contains(&position.x) {
            velocity.x += 0.05;
        }
    }
}

/// Keeps every part below 0.32 m/s.
fn cap_speed(mut parts: Query<&mut LinearVelocity, With<Serial>>) {
    for mut velocity in &mut parts {
        velocity.0 = velocity.0.clamp_length_max(0.32);
    }
}
// ANCHOR_END: unordered

// ANCHOR: state_hash
/// A hash of every part's position, rotation and velocities, by serial
/// number: two runs that agree to the last bit have the same hash. FNV-1a
/// over the values' bytes, a hash with a fixed definition.
pub fn state_hash(world: &mut World) -> u64 {
    let mut parts = world.query::<(
        &Serial,
        &Position,
        &Rotation,
        &LinearVelocity,
        &AngularVelocity,
    )>();
    let mut rows: Vec<_> = parts.iter(world).collect();
    rows.sort_by_key(|(serial, ..)| **serial);
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    for (serial, position, rotation, linear, angular) in rows {
        let values = [
            position.x, position.y, position.z, rotation.x, rotation.y, rotation.z,
            rotation.w, linear.x, linear.y, linear.z, angular.x, angular.y, angular.z,
        ];
        let bytes = serial
            .0
            .to_le_bytes()
            .into_iter()
            .chain(values.into_iter().flat_map(f32::to_le_bytes));
        for byte in bytes {
            hash = (hash ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3);
        }
    }
    hash
}
// ANCHOR_END: state_hash
