//! A small production line whose stations draw from one random stream per
//! purpose: cycle times, quality checks, failures and repairs.
//!
//! The model is a reduced version of the twin of Volume 1, Chapter 27: the
//! first station always has raw material, the buffers between stations have
//! no capacity limit, and a breakdown can happen at the end of any cycle. It
//! is small enough to read in one sitting and to run hundreds of times.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use bevy::ecs::schedule::{
    ScheduleBuildSettings, ScheduleLabel, SingleThreadedExecutor,
};
use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use bevy_rand::prelude::*;
use rand::RngExt;
use rand_distr::{Distribution, Exp, LogNormal};

use crate::seeds::{global_seed, stream_rng};

/// Engineering data of one station, in seconds of simulated time.
#[derive(Component, Reflect, Clone, Debug)]
#[reflect(Component)]
pub struct StationParams {
    pub mean_cycle_s: f64,
    pub cycle_cv: f64,
    /// Mean operating time between failures.
    pub mtbf_s: f64,
    /// Mean time to repair.
    pub mttr_s: f64,
    pub scrap_rate: f64,
}

/// A station of the configuration: its name and its parameters.
#[derive(Clone, Debug)]
pub struct StationSpec {
    pub name: String,
    pub params: StationParams,
}

impl StationSpec {
    /// Cycle in seconds, MTBF in hours, MTTR in minutes.
    pub fn new(name: &str, cycle_s: f64, cv: f64, mtbf_h: f64, mttr_min: f64) -> Self {
        Self {
            name: name.to_string(),
            params: StationParams {
                mean_cycle_s: cycle_s,
                cycle_cv: cv,
                mtbf_s: mtbf_h * 3600.0,
                mttr_s: mttr_min * 60.0,
                scrap_rate: 0.01,
            },
        }
    }
}

/// The three-station line of the chapter. The saw paces the line; the
/// stations after it are faster, so their buffers stay short.
pub fn demo_line() -> Vec<StationSpec> {
    vec![
        //               name   cycle s  cv   MTBF h  MTTR min
        StationSpec::new("Saw", 50.0, 0.15, 1.5, 10.0),
        StationSpec::new("Mill", 46.0, 0.20, 2.0, 8.0),
        StationSpec::new("Drill", 42.0, 0.20, 3.0, 5.0),
    ]
}

/// A station to insert into the demo line.
pub fn deburr_station() -> StationSpec {
    StationSpec::new("Deburr", 40.0, 0.15, 4.0, 5.0)
}

// ANCHOR: purpose_streams
/// One generator per source of randomness. An entity holds at most one
/// component of each type, so every purpose gets a type of its own.
#[derive(Component, Reflect, Clone, Debug, Deref, DerefMut)]
#[reflect(Component)]
pub struct CycleTimeRng(pub ChaCha8Rng);

#[derive(Component, Reflect, Clone, Debug, Deref, DerefMut)]
#[reflect(Component)]
pub struct QualityRng(pub ChaCha8Rng);

#[derive(Component, Reflect, Clone, Debug, Deref, DerefMut)]
#[reflect(Component)]
pub struct FailureRng(pub ChaCha8Rng);

#[derive(Component, Reflect, Clone, Debug, Deref, DerefMut)]
#[reflect(Component)]
pub struct RepairRng(pub ChaCha8Rng);
// ANCHOR_END: purpose_streams

/// Where each station's streams come from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Seeding {
    /// Fork the four generators of each station from the global generator,
    /// station by station in line order.
    ForkInLineOrder,
    /// Derive each generator's seed from the run seed, the station's name and
    /// the purpose of the stream.
    KeyedOnNames,
}

// ANCHOR: seeding
/// The four streams of one station under the chosen seeding scheme.
fn station_streams(
    seeding: Seeding,
    run_seed: u64,
    name: &str,
    global: &mut ChaCha8Rng,
) -> (CycleTimeRng, QualityRng, FailureRng, RepairRng) {
    match seeding {
        // Each fork draws a seed from the global generator: the streams a
        // station gets depend on how many forks happened before.
        Seeding::ForkInLineOrder => (
            CycleTimeRng(global.fork_rng()),
            QualityRng(global.fork_rng()),
            FailureRng(global.fork_rng()),
            RepairRng(global.fork_rng()),
        ),
        // Nothing is drawn from anywhere: the seed is a function of names.
        Seeding::KeyedOnNames => (
            CycleTimeRng(stream_rng(run_seed, name, "cycle_time")),
            QualityRng(stream_rng(run_seed, name, "quality")),
            FailureRng(stream_rng(run_seed, name, "failure")),
            RepairRng(stream_rng(run_seed, name, "repair")),
        ),
    }
}
// ANCHOR_END: seeding

/// A station's place in the line, starting at 0.
#[derive(Component, Reflect, Clone, Copy, Debug)]
#[reflect(Component)]
#[require(Machine, Reliability, Quality)]
pub struct Station {
    pub index: usize,
}

/// The station that receives this station's good parts.
#[derive(Component, Reflect, Clone, Copy, Debug)]
#[reflect(Component)]
pub struct Downstream(pub Entity);

/// Parts waiting in front of a station. The first station has no buffer:
/// raw material is always available.
#[derive(Component, Reflect, Clone, Debug, Default)]
#[reflect(Component)]
pub struct Buffer {
    pub waiting: u32,
}

/// Processing state and counters.
#[derive(Component, Reflect, Clone, Debug, Default)]
#[reflect(Component)]
pub struct Machine {
    pub busy: bool,
    pub remaining_s: f64,
    /// True during the tick in which a cycle ended.
    pub finished: bool,
    pub cycles: u32,
    pub busy_s: f64,
}

/// Breakdown state and counters.
#[derive(Component, Reflect, Clone, Debug, Default)]
#[reflect(Component)]
pub struct Reliability {
    pub down: bool,
    pub repair_left_s: f64,
    pub failures: u32,
    pub down_s: f64,
}

/// Results of the quality check.
#[derive(Component, Reflect, Clone, Debug, Default)]
#[reflect(Component)]
pub struct Quality {
    pub good: u32,
    pub scrapped: u32,
}

/// Line-wide counters.
#[derive(Resource, Clone, Debug, Default)]
pub struct LineOutput {
    pub completed: u32,
    /// Integral of the parts in the line over time, for the average WIP.
    pub wip_area: f64,
    pub elapsed_s: f64,
}

/// The configuration a line is built from.
#[derive(Resource, Clone, Debug)]
pub struct LineSetup {
    pub run_seed: u64,
    pub seeding: Seeding,
    pub stations: Vec<StationSpec>,
}

/// The phases of one tick, in order.
#[derive(SystemSet, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LineSystems {
    Advance,
    Outcome,
    Measure,
}

// ANCHOR: plugin
/// The line model. Requires `MinimalPlugins` and an
/// `EntropyPlugin::<ChaCha8Rng>` (the global generator).
pub struct LinePlugin(pub LineSetup);

impl Plugin for LinePlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(Time::<Fixed>::from_seconds(1.0))
            .insert_resource(self.0.clone())
            .init_resource::<LineOutput>()
            .add_systems(Startup, spawn_line)
            .configure_sets(
                FixedUpdate,
                (
                    LineSystems::Advance,
                    LineSystems::Outcome,
                    LineSystems::Measure,
                )
                    .chain(),
            )
            .add_systems(
                FixedUpdate,
                (
                    advance.in_set(LineSystems::Advance),
                    // No order between these two: they touch different
                    // components and different streams.
                    (inspect, wear).in_set(LineSystems::Outcome),
                    measure.in_set(LineSystems::Measure),
                ),
            );
    }
}
// ANCHOR_END: plugin

// ANCHOR: spawn_line
/// Spawns the stations in line order, each with its four streams.
fn spawn_line(
    mut commands: Commands,
    setup: Res<LineSetup>,
    mut global: Single<&mut ChaCha8Rng, With<GlobalRng>>,
) {
    let mut previous: Option<Entity> = None;
    for (index, spec) in setup.stations.iter().enumerate() {
        let streams =
            station_streams(setup.seeding, setup.run_seed, &spec.name, &mut global);
        let station = commands
            .spawn((
                Name::new(spec.name.clone()),
                Station { index },
                spec.params.clone(),
                streams,
            ))
            .id();
        if let Some(previous) = previous {
            commands.entity(previous).insert(Downstream(station));
            commands.entity(station).insert(Buffer::default());
        }
        previous = Some(station);
    }
}
// ANCHOR_END: spawn_line

// ANCHOR: sample_cycle
/// A log-normal cycle time with the station's mean and coefficient of variation.
pub fn sample_cycle(rng: &mut ChaCha8Rng, params: &StationParams) -> f64 {
    LogNormal::from_mean_cv(params.mean_cycle_s, params.cycle_cv)
        .expect("valid cycle parameters")
        .sample(rng)
}
// ANCHOR_END: sample_cycle

// ANCHOR: advance
/// Repairs, processing and the start of the next cycle. Every station only
/// touches its own components and its own stream, so the order in which the
/// query visits the stations does not matter, and `par_iter_mut` would give
/// the same result (for three stations, threads cost more than they save).
fn advance(
    time: Res<Time>,
    mut stations: Query<(
        &StationParams,
        &mut Machine,
        &mut Reliability,
        Option<&mut Buffer>,
        &mut CycleTimeRng,
    )>,
) {
    let dt = time.delta_secs_f64();
    for (params, mut machine, mut reliability, buffer, mut rng) in &mut stations {
        machine.finished = false;
        if reliability.down {
            reliability.down_s += dt;
            reliability.repair_left_s -= dt;
            reliability.down = reliability.repair_left_s > 0.0;
            continue;
        }
        if machine.busy {
            machine.busy_s += dt;
            machine.remaining_s -= dt;
            if machine.remaining_s <= 0.0 {
                machine.busy = false;
                machine.finished = true;
                machine.cycles += 1;
            }
        }
        if !machine.busy {
            let has_part = match buffer {
                None => true,
                Some(mut buffer) if buffer.waiting > 0 => {
                    buffer.waiting -= 1;
                    true
                }
                Some(_) => false,
            };
            if has_part {
                machine.busy = true;
                machine.remaining_s = sample_cycle(&mut rng, params);
            }
        }
    }
}
// ANCHOR_END: advance

// ANCHOR: outcome
/// The quality check of every part that was finished in this tick.
fn inspect(
    mut stations: Query<(
        &StationParams,
        &Machine,
        &mut Quality,
        &mut QualityRng,
        Option<&Downstream>,
    )>,
    mut buffers: Query<&mut Buffer>,
    mut output: ResMut<LineOutput>,
) -> Result {
    for (params, machine, mut quality, mut rng, downstream) in &mut stations {
        if !machine.finished {
            continue;
        }
        if rng.random_bool(params.scrap_rate) {
            quality.scrapped += 1;
            continue;
        }
        quality.good += 1;
        match downstream {
            Some(next) => buffers.get_mut(next.0)?.waiting += 1,
            None => output.completed += 1,
        }
    }
    Ok(())
}

/// Wear: a cycle of mean length `c` ends in a breakdown with probability
/// `c / MTBF`, which gives one failure per MTBF of operating time on average.
fn wear(
    mut stations: Query<(
        &StationParams,
        &Machine,
        &mut Reliability,
        &mut FailureRng,
        &mut RepairRng,
    )>,
) {
    for (params, machine, mut reliability, mut failure_rng, mut repair_rng) in
        &mut stations
    {
        if !machine.finished {
            continue;
        }
        if failure_rng.random_bool(params.mean_cycle_s / params.mtbf_s) {
            let repair = Exp::new(1.0 / params.mttr_s).expect("positive MTTR");
            reliability.down = true;
            reliability.repair_left_s = repair.sample(&mut repair_rng.0);
            reliability.failures += 1;
        }
    }
}
// ANCHOR_END: outcome

/// Work in progress: parts waiting plus parts being processed.
fn measure(
    time: Res<Time>,
    stations: Query<(&Machine, Option<&Buffer>)>,
    mut output: ResMut<LineOutput>,
) {
    let wip: u32 = stations
        .iter()
        .map(|(machine, buffer)| {
            u32::from(machine.busy) + buffer.map_or(0, |b| b.waiting)
        })
        .sum();
    let dt = time.delta_secs_f64();
    output.wip_area += f64::from(wip) * dt;
    output.elapsed_s += dt;
}

/// How to run a line.
#[derive(Clone, Copy, Debug)]
pub struct RunOptions {
    pub warmup_hours: u32,
    pub hours: u32,
    /// `true`: Bevy's multithreaded executor for `FixedUpdate`, where the
    /// line's systems run; `false`: one thread.
    pub multithreaded: bool,
    /// Shuffles the order of systems that are not ordered explicitly.
    pub shuffle_seed: Option<u64>,
}

impl Default for RunOptions {
    fn default() -> Self {
        Self {
            warmup_hours: 1,
            hours: 8,
            multithreaded: false,
            shuffle_seed: None,
        }
    }
}

/// The counters of one station over the measured period.
#[derive(Clone, Debug, PartialEq)]
pub struct StationResult {
    pub name: String,
    pub cycles: u32,
    pub scrapped: u32,
    pub failures: u32,
    pub busy_s: f64,
    pub down_s: f64,
}

/// What a run produced after its warm-up.
#[derive(Clone, Debug, PartialEq)]
pub struct RunResult {
    pub hours: f64,
    pub completed: u32,
    pub throughput_per_hour: f64,
    pub average_wip: f64,
    pub stations: Vec<StationResult>,
}

// ANCHOR: build_app
/// One app per run: the global generator is seeded from the run seed.
pub fn build_app(setup: LineSetup, options: &RunOptions) -> App {
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        EntropyPlugin::<ChaCha8Rng>::with_seed(global_seed(setup.run_seed)),
        LinePlugin(setup),
    ));
    // Every update runs one simulated hour of one-second steps.
    app.insert_resource(TimeUpdateStrategy::FixedTimesteps(3600));
    let step = app.world().resource::<Time<Fixed>>().timestep();
    app.world_mut()
        .resource_mut::<Time<Virtual>>()
        .set_max_delta(step * 3600);
    app.edit_schedule(FixedUpdate, |schedule| {
        schedule.set_build_settings(ScheduleBuildSettings {
            shuffle_seed: options.shuffle_seed,
            ..default()
        });
    });
    // The five fixed schedules run 3600 times per update, and four of them
    // hold none of the line's systems, only one of Bevy's in
    // `FixedPostUpdate`. Coordinating threads for so little work costs more
    // than the work, so they get the single-threaded executor; `FixedUpdate`,
    // where the line's systems run, too, unless the options ask for threads.
    let mut single_threaded = vec![
        FixedFirst.intern(),
        FixedPreUpdate.intern(),
        FixedPostUpdate.intern(),
        FixedLast.intern(),
    ];
    if !options.multithreaded {
        single_threaded.push(FixedUpdate.intern());
    }
    for label in single_threaded {
        app.edit_schedule(label, |schedule| {
            schedule.set_executor(SingleThreadedExecutor::new());
        });
    }
    app
}
// ANCHOR_END: build_app

/// Builds a line, runs the warm-up and the measured hours, and returns what
/// happened during the measured hours.
pub fn run_line(setup: LineSetup, options: &RunOptions) -> RunResult {
    let mut app = build_app(setup, options);
    app.finish();
    app.cleanup();
    run_until(&mut app, options.warmup_hours);
    let before = Counters::read(app.world_mut());
    run_until(&mut app, options.warmup_hours + options.hours);
    Counters::read(app.world_mut()).since(&before)
}

// ANCHOR: run_until
/// Updates the app until the fixed clock has reached `hours` of simulated
/// time. Count simulated time, not updates: the first update only starts
/// the clock (and runs `Startup`), it does not run a single fixed step.
pub fn run_until(app: &mut App, hours: u32) {
    let target = Duration::from_secs(u64::from(hours) * 3600);
    while app.world().resource::<Time<Fixed>>().elapsed() < target {
        app.update();
    }
}
// ANCHOR_END: run_until

/// Cumulative counters at one moment of a run.
struct Counters {
    output: LineOutput,
    stations: Vec<StationResult>,
}

impl Counters {
    fn read(world: &mut World) -> Self {
        let mut query =
            world.query::<(&Name, &Station, &Machine, &Reliability, &Quality)>();
        let mut stations: Vec<_> = query.iter(world).collect();
        stations.sort_by_key(|(_, station, ..)| station.index);
        let stations = stations
            .into_iter()
            .map(|(name, _, machine, reliability, quality)| StationResult {
                name: name.to_string(),
                cycles: machine.cycles,
                scrapped: quality.scrapped,
                failures: reliability.failures,
                busy_s: machine.busy_s,
                down_s: reliability.down_s,
            })
            .collect();
        Self {
            output: world.resource::<LineOutput>().clone(),
            stations,
        }
    }

    /// What happened between `before` and this moment.
    fn since(&self, before: &Counters) -> RunResult {
        let elapsed_s = self.output.elapsed_s - before.output.elapsed_s;
        let completed = self.output.completed - before.output.completed;
        RunResult {
            hours: elapsed_s / 3600.0,
            completed,
            throughput_per_hour: f64::from(completed) * 3600.0 / elapsed_s,
            average_wip: (self.output.wip_area - before.output.wip_area) / elapsed_s,
            stations: before
                .stations
                .iter()
                .zip(&self.stations)
                .map(|(b, a)| StationResult {
                    name: a.name.clone(),
                    cycles: a.cycles - b.cycles,
                    scrapped: a.scrapped - b.scrapped,
                    failures: a.failures - b.failures,
                    busy_s: a.busy_s - b.busy_s,
                    down_s: a.down_s - b.down_s,
                })
                .collect(),
        }
    }
}

// ANCHOR: replications
/// Runs one line per setup on worker threads and returns the results in the
/// order of `setups`. Every run is an app of its own (Volume 1, Chapter 11).
pub fn run_replications(setups: &[LineSetup], options: &RunOptions) -> Vec<RunResult> {
    let workers = std::thread::available_parallelism().map_or(4, |n| n.get());
    let next = AtomicUsize::new(0);
    let mut results: Vec<Option<RunResult>> = vec![None; setups.len()];
    std::thread::scope(|scope| {
        let handles: Vec<_> = (0..workers)
            .map(|_| {
                scope.spawn(|| {
                    let mut done = Vec::new();
                    loop {
                        let job = next.fetch_add(1, Ordering::Relaxed);
                        let Some(setup) = setups.get(job) else { break };
                        done.push((job, run_line(setup.clone(), options)));
                    }
                    done
                })
            })
            .collect();
        for handle in handles {
            for (job, result) in handle.join().expect("a worker panicked") {
                results[job] = Some(result);
            }
        }
    });
    results.into_iter().map(Option::unwrap).collect()
}
// ANCHOR_END: replications
