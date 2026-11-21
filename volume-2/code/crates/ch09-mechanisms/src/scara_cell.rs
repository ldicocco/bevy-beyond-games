//! The chapter's robot cell: an infeed belt brings housings to the pick
//! spot, the pick-and-place cell of `twin2-physics` sets them on a packing
//! belt, and a packer takes them off its end.
//!
//! The arm stands at the origin. The infeed runs toward it from the west
//! and ends at the pick spot; the packing belt starts at the place spot,
//! south of the arm, and runs away from it. An arm without a wrist axis
//! turns a part by the angle it swings through, here a quarter turn: both
//! belts point at the arm, so a part leaves the one and lands on the other
//! the same way round.

use std::f32::consts::{FRAC_PI_2, PI};

use avian3d::prelude::*;
use bevy::prelude::*;
use bevy_rand::prelude::ChaCha8Rng;
use rand_distr::{Distribution, Exp};
use twin2_physics::cell::{CellSpec, PickPlacePlugin, cell_arm, spawn_cell};
use twin2_physics::flow::{Barrier, barrier};
use twin2_signals::prelude::*;
use twin2_signals::seeds::stream_rng;

use crate::{BELT_TOP, Look, PART_SIZE, Slab, fixture, part, straight_belt};

/// Every stream of the cell is keyed on this run seed (Chapter 2).
pub const RUN_SEED: u64 = 9;
/// The pick and place spots are this far from the arm's axis.
pub const REACH: f32 = 0.55;
const INFEED_START: f32 = -2.2;
const BELT_SPEED: f32 = 0.3;
const PACKING_LENGTH: f32 = 1.8;
/// Mean time between parts at the feeder, and how long the packer lets a
/// part rest at the end of the packing belt.
const MEAN_RELEASE_S: f64 = 4.0;
const PACK_AFTER_S: f64 = 1.0;

/// Which barrier is which.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Spot {
    /// Over the infeed's entry: the feeder waits while it is covered.
    Entry,
    /// The pick spot, in front of the infeed's stop.
    Pick,
    /// The place spot, at the start of the packing belt.
    Place,
    /// The end of the packing belt, where the packer takes parts.
    PackingEnd,
}

/// The cell's entity.
#[derive(Resource, Clone, Copy, Debug)]
pub struct ScaraCell(pub Entity);

/// What the scene counted. Parts are conserved: released = on the belts +
/// in the cup + packed + fallen.
#[derive(Resource, Default, Debug)]
pub struct SceneStats {
    pub released: u32,
    pub packed: u32,
    pub fallen: u32,
}

/// Parts at the end of the packing belt, and since when.
#[derive(Component)]
struct Waiting(f64);

#[derive(Resource)]
struct Feeder {
    rng: ChaCha8Rng,
    next_s: f64,
}

/// Whether the feeder releases parts (Space).
#[derive(Resource, Debug)]
pub struct Feeding(pub bool);

/// The robot cell between its belts, with a feeder and a packer. Needs
/// `headless_app`'s plugins (or the same in a window), `SignalsPlugin` and
/// `SimulationSourcePlugin`.
pub struct ScaraCellPlugin;

impl Plugin for ScaraCellPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(PickPlacePlugin)
            .init_resource::<SceneStats>()
            .insert_resource(Feeding(true))
            .insert_resource(Feeder {
                rng: stream_rng(RUN_SEED, "feeder", "releases"),
                next_s: 0.0,
            })
            // Signal time is the time of the physics state (Chapter 8).
            .insert_resource(SignalClock {
                now_s: 0.0,
                follow_time: false,
            })
            .add_systems(Startup, spawn_scene)
            .add_systems(
                FixedUpdate,
                (
                    follow_physics_clock.before(SignalSystems::Acquire),
                    (feed_parts, pack_parts).after(SignalSystems::Dispatch),
                ),
            );
    }
}

/// The arm's frame: the shoulder angle is zero halfway between the pick
/// spot (west) and the place spot (south).
pub fn facing() -> f32 {
    // West is a half turn from `x`, south three quarters (a turn about `y`
    // from `x` toward `-z` is counterclockwise seen from above).
    -0.75 * PI
}

fn spawn_scene(mut commands: Commands) {
    let top = BELT_TOP;
    let pick_x = -REACH;
    // The infeed ends where a part waiting at its stop is centered on the
    // pick spot.
    let infeed_length = pick_x + PART_SIZE.x / 2.0 - INFEED_START;
    let start = Vec3::new(INFEED_START, top, 0.0);
    straight_belt(
        &mut commands,
        "infeed",
        start,
        0.0,
        infeed_length,
        BELT_SPEED,
        true,
    );
    // The packing belt runs south (+z), from just before the place spot.
    let south = -FRAC_PI_2;
    let start = Vec3::new(0.0, top, REACH - PART_SIZE.x / 2.0 - 0.03);
    straight_belt(
        &mut commands,
        "packing",
        start,
        south,
        PACKING_LENGTH,
        BELT_SPEED,
        true,
    );

    let mid = top + PART_SIZE.y / 2.0;
    let entry_x = INFEED_START + PART_SIZE.x / 2.0 + 0.02;
    let pack_end = start.z + PACKING_LENGTH - PART_SIZE.x / 2.0;
    let spots = [
        (
            Spot::Entry,
            Vec3::new(0.14, 0.01, 0.12),
            Vec3::new(entry_x, mid, 0.0),
            0.0,
        ),
        (
            Spot::Pick,
            Vec3::new(0.06, 0.01, 0.12),
            Vec3::new(pick_x, mid, 0.0),
            0.0,
        ),
        (
            Spot::Place,
            Vec3::new(0.14, 0.01, 0.12),
            Vec3::new(0.0, mid, REACH),
            south,
        ),
        (
            Spot::PackingEnd,
            Vec3::new(0.06, 0.01, 0.12),
            Vec3::new(0.0, mid, pack_end),
            south,
        ),
    ];
    let [_, pick_barrier, place_barrier, _] = spots.map(|(spot, size, center, yaw)| {
        commands
            .spawn((
                Name::new(format!("{spot:?}")),
                spot,
                Slab {
                    size,
                    look: Look::Barrier,
                },
                barrier(size, center, Quat::from_rotation_y(yaw)),
            ))
            .id()
    });

    commands
        .spawn((
            fixture(
                "floor",
                Vec3::new(8.0, 0.1, 8.0),
                Vec3::new(0.0, -0.05, 0.0),
                Quat::IDENTITY,
                0.6,
                Look::Frame,
            ),
            CollisionEventsEnabled,
        ))
        .observe(part_fell);

    // ANCHOR: spawn_cell
    let source = commands
        .spawn((Name::new("simulation"), SimulationSource))
        .id();
    let part_top = top + PART_SIZE.y;
    let spec = CellSpec {
        prefix: "cell".to_string(),
        arm: cell_arm(Vec3::ZERO, facing(), part_top),
        pick: Vec3::new(pick_x, part_top, 0.0),
        place: Vec3::new(0.0, part_top, REACH),
        pick_barrier,
        place_barrier,
    };
    let (cell, _) = spawn_cell(&mut commands, &spec, source, RUN_SEED);
    commands.insert_resource(ScaraCell(cell));
    // ANCHOR_END: spawn_cell
}

/// A part on the floor fell off: counted and removed.
fn part_fell(
    hit: On<CollisionStart>,
    parts: Query<(), With<RigidBody>>,
    mut stats: ResMut<SceneStats>,
    mut commands: Commands,
) {
    if parts.contains(hit.collider2) {
        stats.fallen += 1;
        commands.entity(hit.collider2).despawn();
    }
}

/// Signal time is the time of the physics state (Chapter 8).
fn follow_physics_clock(physics: Res<Time<Physics>>, mut clock: ResMut<SignalClock>) {
    clock.now_s = physics.elapsed_secs_f64();
}

/// Releases a part onto the infeed's entry at random intervals, when the
/// entry is clear.
fn feed_parts(
    mut commands: Commands,
    physics: Res<Time<Physics>>,
    feeding: Res<Feeding>,
    mut feeder: ResMut<Feeder>,
    mut stats: ResMut<SceneStats>,
    barriers: Query<(&Spot, &Barrier)>,
) -> Result {
    let now = physics.elapsed_secs_f64();
    let covered = barriers
        .iter()
        .any(|(spot, barrier)| *spot == Spot::Entry && barrier.interrupted);
    if !feeding.0 || now < feeder.next_s || covered {
        return Ok(());
    }
    let gap = Exp::new(1.0 / MEAN_RELEASE_S)?.sample(&mut feeder.rng);
    feeder.next_s = now + gap.max(1.0);
    stats.released += 1;
    let x = INFEED_START + PART_SIZE.x / 2.0 + 0.02;
    let center = Vec3::new(x, BELT_TOP + PART_SIZE.y / 2.0, 0.0);
    let name = format!("part {}", stats.released);
    commands.spawn(part(name, center, Quat::IDENTITY));
    Ok(())
}

/// The packer takes a part that has rested at the packing belt's end for a
/// moment.
fn pack_parts(
    mut commands: Commands,
    physics: Res<Time<Physics>>,
    end: Query<(&Spot, &CollidingEntities)>,
    waiting: Query<&Waiting>,
    mut stats: ResMut<SceneStats>,
) {
    let now = physics.elapsed_secs_f64();
    for (spot, inside) in &end {
        if *spot != Spot::PackingEnd {
            continue;
        }
        for &part in inside.iter() {
            match waiting.get(part) {
                Err(_) => {
                    commands.entity(part).insert(Waiting(now));
                }
                Ok(since) if now - since.0 >= PACK_AFTER_S => {
                    stats.packed += 1;
                    commands.entity(part).despawn();
                }
                Ok(_) => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use bevy::time::TimeUpdateStrategy;
    use twin2_physics::cell::{Sequence, Step};

    use super::*;
    use crate::headless_app;

    #[test]
    fn the_cell_moves_parts_from_the_infeed_to_the_packer() {
        let mut app = headless_app();
        app.add_plugins((
            SignalsPlugin::default(),
            SimulationSourcePlugin,
            ScaraCellPlugin,
        ))
        .insert_resource(TimeUpdateStrategy::FixedTimesteps(64))
        .insert_resource(Time::<Virtual>::from_max_delta(Duration::from_secs(2)));
        app.finish();
        app.cleanup();
        for _ in 0..30 {
            app.update();
        }
        let cell = app.world().resource::<ScaraCell>().0;
        let sequence = app.world().get::<Sequence>(cell).unwrap();
        assert_ne!(sequence.step, Step::Fault, "{sequence:?}");
        assert!(sequence.placed > 0, "{sequence:?}");
        let stats = app.world().resource::<SceneStats>();
        assert!(stats.packed > 0 && stats.fallen == 0, "{stats:?}");
        assert!(stats.packed <= sequence.placed && sequence.placed <= stats.released);
    }
}
