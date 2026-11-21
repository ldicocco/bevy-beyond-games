// harness: headless timeout=180
//! One belt of the twin, 4.4 m long, for a simulated hour at three speeds
//! and three release rates.
//!
//! A feeder sets housings onto the belt's entry at random intervals, when
//! the entry is clear; a station at the end takes the part in front of the
//! stop and works on it for 20 s, so it takes at most 180 parts an hour. The
//! table shows how long parts travel (entry to the end of the queue or the
//! stop), how long they spend on the belt in all, how many are on it, how
//! often the feeder had to wait for a clear entry, and the force on the stop.
//! The runs go side by side on worker threads, single-threaded inside
//! (Chapter 7).
//!
//! Demonstrates: belts and barriers from `twin2_physics::flow`, capacity and
//! back pressure as results of the physics, contact impulses as forces.
//!
//! Run with: `cargo run -p ch08-material-flow --example ch08_transit_times`

use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use std::time::Duration;

use avian3d::prelude::*;
use bevy::ecs::schedule::SingleThreadedExecutor;
use bevy::prelude::*;
use bevy::tasks::{ComputeTaskPool, TaskPoolBuilder};
use bevy::time::TimeUpdateStrategy;
use bevy_rand::prelude::ChaCha8Rng;
use ch08_material_flow::{
    BELT_FRICTION, Look, PART_SIZE, STEEL_FRICTION, fixture, headless_flow_app, part,
};
use rand_distr::{Distribution, Exp};
use twin2_physics::flow::{Barrier, Belt, barrier};
use twin2_signals::seeds::stream_rng;

/// Simulated time per run.
const RUN: Duration = Duration::from_secs(3600);
const STEP: Duration = Duration::from_nanos(15_625_000);
const STEPS_PER_UPDATE: u32 = 640;

// ANCHOR: settings
/// The belt between two of the twin's stations, and the twin's housings.
const LENGTH: f32 = 4.4;
/// Between the guides: the housing's 10 cm and 2 cm on either side.
const LANE: f32 = 0.14;
const TOP: f32 = 0.66;
/// Where a part is set on: its center 8 cm from the start.
const ENTRY: f32 = 0.08;
/// From the entry to the stop, less a part: what a free part travels.
const TRAVEL: f32 = LENGTH - ENTRY - PART_SIZE.x;
/// Belt speeds that give a free part 40, 20 and 10 s from end to end.
const SPEEDS: [f32; 3] = [TRAVEL / 40.0, TRAVEL / 20.0, TRAVEL / 10.0];
/// Parts released per hour, on average; the station takes up to 180.
const RATES: [f64; 3] = [90.0, 150.0, 240.0];
const STATION_CYCLE_S: f64 = 20.0;
/// The feeder's own cycle: it cannot place parts faster than this. A part
/// it has just placed reaches the entry barrier two steps later; without a
/// cycle, a short random gap would place the next part on top of it.
const FEEDER_CYCLE_S: f64 = 1.0;
// ANCHOR_END: settings

#[derive(Component)]
struct EntrySpot;

#[derive(Component)]
struct EndSpot;

#[derive(Component)]
struct Stop;

/// A part on the belt: when it got on, and when it joined the queue.
#[derive(Component)]
struct OnBelt {
    entered_s: f64,
    stopped_s: Option<f64>,
}

/// What one run needs to know and what it measured.
#[derive(Resource)]
struct Run {
    speed: f32,
    mean_gap_s: f64,
    rng: ChaCha8Rng,
    next_release_s: f64,
    station_free_s: f64,
    stats: Stats,
}

#[derive(Default, Clone, Debug)]
struct Stats {
    taken: u32,
    /// Entry to the stop, for parts that met no queue.
    travel: Moments,
    /// Parts that came to rest behind another part.
    queued: u32,
    on_belt: Moments,
    max_on_belt_s: f64,
    parts_area: f64,
    max_parts: usize,
    held_s: f64,
    /// The force on the stop, integrated over the last minute of the run.
    last_minute_force: f64,
    max_penetration: f32,
}

/// Count, sum and sum of squares, for a mean and a standard deviation.
#[derive(Default, Clone, Debug)]
struct Moments {
    count: f64,
    sum: f64,
    sum_of_squares: f64,
}

impl Moments {
    fn add(&mut self, x: f64) {
        self.count += 1.0;
        self.sum += x;
        self.sum_of_squares += x * x;
    }
    fn mean(&self) -> f64 {
        self.sum / self.count.max(1.0)
    }
    fn sd(&self) -> f64 {
        let mean = self.mean();
        (self.sum_of_squares / self.count.max(1.0) - mean * mean)
            .max(0.0)
            .sqrt()
    }
}

// ANCHOR: spawn_belt
fn spawn_belt(mut commands: Commands, run: Res<Run>) {
    let size = Vec3::new(LENGTH, 0.04, LANE);
    let center = Vec3::new(LENGTH / 2.0, TOP - size.y / 2.0, 0.0);
    let flat = Quat::IDENTITY;
    commands.spawn((
        fixture("belt", size, center, flat, BELT_FRICTION, Look::Belt),
        Belt { speed: run.speed },
    ));
    for side in [-1.0, 1.0] {
        let guide = Vec3::new(LENGTH, 0.08, 0.01);
        let center = Vec3::new(LENGTH / 2.0, TOP, side * (LANE + 0.01) / 2.0);
        commands.spawn(fixture(
            "guide",
            guide,
            center,
            flat,
            STEEL_FRICTION,
            Look::Steel,
        ));
    }
    let stop = Vec3::new(0.02, 0.10, LANE);
    let center = Vec3::new(LENGTH + 0.01, TOP + 0.05, 0.0);
    commands.spawn((
        Stop,
        fixture("stop", stop, center, flat, STEEL_FRICTION, Look::Steel),
    ));
    // Barriers over the entry spot and in front of the stop.
    let mid = TOP + PART_SIZE.y / 2.0;
    let entry = Vec3::new(PART_SIZE.x + 0.02, 0.01, LANE - 0.02);
    let beam = Vec3::new(0.01, 0.01, LANE - 0.02);
    let at_stop = Vec3::new(LENGTH - PART_SIZE.x / 2.0, mid, 0.0);
    commands.spawn((EntrySpot, barrier(entry, Vec3::new(ENTRY, mid, 0.0), flat)));
    commands.spawn((EndSpot, barrier(beam, at_stop, flat)));
}
// ANCHOR_END: spawn_belt

// ANCHOR: feed_and_take
/// The feeder: a part at random intervals, when the entry is clear.
fn feed(
    mut commands: Commands,
    physics: Res<Time<Physics>>,
    entry: Single<&Barrier, With<EntrySpot>>,
    mut run: ResMut<Run>,
) {
    let now = physics.elapsed_secs_f64();
    if now < run.next_release_s {
        return;
    }
    if entry.interrupted {
        // Due, but the entry is covered: back pressure reached the feeder.
        run.stats.held_s += physics.delta_secs_f64();
        return;
    }
    let gap = Exp::new(1.0 / run.mean_gap_s)
        .expect("a rate")
        .sample(&mut run.rng);
    run.next_release_s = now + gap.max(FEEDER_CYCLE_S);
    let center = Vec3::new(ENTRY, TOP + PART_SIZE.y / 2.0, 0.0);
    commands.spawn((
        part("part".into(), center, Quat::IDENTITY),
        OnBelt {
            entered_s: now,
            stopped_s: None,
        },
    ));
}

/// The station: when it is free, it takes the part in front of the stop.
fn take(
    mut commands: Commands,
    physics: Res<Time<Physics>>,
    end: Single<&CollidingEntities, With<EndSpot>>,
    parts: Query<&OnBelt>,
    mut run: ResMut<Run>,
) {
    let now = physics.elapsed_secs_f64();
    if now < run.station_free_s {
        return;
    }
    let Some((entity, part)) = end.iter().find_map(|&e| Some((e, parts.get(e).ok()?)))
    else {
        return;
    };
    let on_belt = now - part.entered_s;
    run.stats.on_belt.add(on_belt);
    run.stats.max_on_belt_s = run.stats.max_on_belt_s.max(on_belt);
    run.stats.taken += 1;
    run.station_free_s = now + STATION_CYCLE_S;
    commands.entity(entity).despawn();
}
// ANCHOR_END: feed_and_take

// ANCHOR: measure
/// After every step: which parts came to a stop (behind another part or at
/// the stop), how many are on the belt, and the force on the stop: the
/// impulse of its contacts in this step, divided by the step.
fn measure(
    physics: Res<Time<Physics>>,
    mut parts: Query<(&mut OnBelt, &Position, &LinearVelocity)>,
    stop: Single<Entity, With<Stop>>,
    collisions: Collisions,
    substeps: Res<Time<Substeps>>,
    sensors: Query<(), With<Sensor>>,
    mut run: ResMut<Run>,
) {
    let now = physics.elapsed_secs_f64();
    let dt = physics.delta_secs_f64();
    let speed = run.speed;
    let mut count = 0;
    for (mut part, position, velocity) in &mut parts {
        count += 1;
        let moving = now - part.entered_s < 1.0 || velocity.x > 0.5 * speed;
        if part.stopped_s.is_none() && !moving {
            part.stopped_s = Some(now);
            // At the stop, or behind a part that is already waiting?
            if position.x > LENGTH - PART_SIZE.x {
                run.stats.travel.add(now - part.entered_s);
            } else {
                run.stats.queued += 1;
            }
        }
    }
    run.stats.parts_area += count as f64 * dt;
    run.stats.max_parts = run.stats.max_parts.max(count);
    // The force on the stop, averaged over the run's last minute: the
    // push of the queue, without the knocks of single arrivals.
    if now > RUN.as_secs_f64() - 60.0 {
        run.stats.last_minute_force +=
            f64::from(stop_force(&collisions, *stop, &substeps)) * dt;
    }
    // Bodies only: a part inside a barrier overlaps it by design.
    let deepest = collisions
        .iter()
        .filter(|pair| {
            !sensors.contains(pair.collider1) && !sensors.contains(pair.collider2)
        })
        .flat_map(|pair| pair.manifolds.iter())
        .flat_map(|manifold| manifold.points.iter())
        .map(|point| point.penetration)
        .fold(0.0_f32, f32::max);
    run.stats.max_penetration = run.stats.max_penetration.max(deepest);
}
// ANCHOR_END: measure

// ANCHOR: stop_force
/// The force of a body's contacts, in newtons. Each contact point keeps the
/// impulse of the step's last substep (`warm_start_normal_impulse`, the
/// solver's starting point for the next step); divided by the substep's
/// length, that is the force. `normal_impulse` sums the solver's passes and
/// is about twice as large.
fn stop_force(collisions: &Collisions, body: Entity, substeps: &Time<Substeps>) -> f32 {
    let impulse: f32 = collisions
        .collisions_with(body)
        .flat_map(|pair| pair.manifolds.iter())
        .flat_map(|manifold| manifold.points.iter())
        .map(|point| point.warm_start_normal_impulse)
        .sum();
    impulse / substeps.delta_secs()
}
// ANCHOR_END: stop_force

// ANCHOR: run
/// One run: a fresh app with one belt, stepped as fast as possible.
fn run(speed: f32, rate: f64) -> Stats {
    let mut app = headless_flow_app();
    // The same releases at every speed: the stream depends on the rate only.
    let owner = format!("feeder {rate}");
    app.insert_resource(Run {
        speed,
        mean_gap_s: 3600.0 / rate,
        rng: stream_rng(8, &owner, "releases"),
        next_release_s: 0.0,
        station_free_s: 0.0,
        stats: Stats::default(),
    })
    .insert_resource(Time::<Fixed>::from_duration(STEP))
    .insert_resource(TimeUpdateStrategy::FixedTimesteps(STEPS_PER_UPDATE))
    .insert_resource(Time::<Virtual>::from_max_delta(STEP * STEPS_PER_UPDATE))
    .add_systems(Startup, spawn_belt)
    .add_systems(FixedUpdate, (take, feed).chain())
    .add_systems(
        FixedPostUpdate,
        measure.after(PhysicsSystems::StepSimulation),
    );
    app.finish();
    app.cleanup();
    for (_, schedule) in app.world_mut().resource_mut::<Schedules>().iter_mut() {
        schedule.set_executor(SingleThreadedExecutor::new());
    }
    while app.world().resource::<Time<Fixed>>().elapsed() < RUN {
        app.update();
    }
    app.world().resource::<Run>().stats.clone()
}
// ANCHOR_END: run

fn main() {
    ComputeTaskPool::get_or_init(|| TaskPoolBuilder::new().num_threads(1).build());
    let jobs: Vec<(f32, f64)> = SPEEDS
        .iter()
        .flat_map(|&speed| RATES.iter().map(move |&rate| (speed, rate)))
        .collect();
    let next_job = AtomicUsize::new(0);
    let mut results = vec![Stats::default(); jobs.len()];
    let threads = thread::available_parallelism().map_or(4, |n| n.get());
    thread::scope(|scope| {
        let workers: Vec<_> = (0..threads)
            .map(|_| {
                scope.spawn(|| {
                    let mut done = Vec::new();
                    loop {
                        let index = next_job.fetch_add(1, Ordering::Relaxed);
                        let Some(&(speed, rate)) = jobs.get(index) else {
                            break;
                        };
                        done.push((index, run(speed, rate)));
                    }
                    done
                })
            })
            .collect();
        for worker in workers {
            for (index, stats) in worker.join().expect("a run panicked") {
                results[index] = stats;
            }
        }
    });

    // ANCHOR: report
    println!(
        "speed  rate  taken  free travel [s]  queued  on belt [s]  parts on belt  held  stop"
    );
    println!(
        "[m/s]  [/h]  [/h]   mean     sd      [%]     mean   max   mean    max    [%]  [N]"
    );
    let hours = RUN.as_secs_f64() / 3600.0;
    for (&(speed, rate), stats) in jobs.iter().zip(&results) {
        let stopped = stats.travel.count + f64::from(stats.queued);
        println!(
            "{:5.3}  {:4.0}  {:5.0}  {:6.2}  {:6.3}  {:6.0}  {:6.0}  {:4.0}  {:5.1}  {:4}  {:5.1}  {:4.0}",
            speed,
            rate,
            f64::from(stats.taken) / hours,
            stats.travel.mean(),
            stats.travel.sd(),
            100.0 * f64::from(stats.queued) / stopped.max(1.0),
            stats.on_belt.mean(),
            stats.max_on_belt_s,
            stats.parts_area / RUN.as_secs_f64(),
            stats.max_parts,
            100.0 * stats.held_s / RUN.as_secs_f64(),
            stats.last_minute_force / 60.0,
        );
    }
    let deepest = results
        .iter()
        .map(|s| s.max_penetration)
        .fold(0.0, f32::max);
    println!(
        "a free part travels {TRAVEL:.2} m; deepest contact overlap {:.2} mm",
        deepest * 1e3
    );
    // ANCHOR_END: report
}
