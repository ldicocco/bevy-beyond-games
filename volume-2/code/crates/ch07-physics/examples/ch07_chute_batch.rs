// harness: headless timeout=120
//! The chute of `ch07_chute`, headless, for ten simulated minutes at several
//! fixed steps and substep counts.
//!
//! Every setting runs twice: once alone, to measure its cost, and once on a
//! pool of worker threads that run all settings side by side, as Volume 1,
//! Chapter 11's parameter sweep does. The table shows the cost per step and
//! in real time, what the parts did (their mean time on the chute and where
//! they came to rest), how deep contacts overlapped, how many parts fell off
//! the line, and whether the two runs agreed exactly.
//!
//! Demonstrates: physics with `MinimalPlugins`, `TimeUpdateStrategy::
//! FixedTimesteps` with a raised `max_delta`, `Time<Fixed>` and
//! `SubstepCount` as the two knobs of accuracy, single-threaded apps with a
//! one-thread compute pool, one `App` per run.
//!
//! Run with: `cargo run -p ch07-physics --example ch07_chute_batch`

use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use avian3d::prelude::*;
use bevy::ecs::schedule::SingleThreadedExecutor;
use bevy::prelude::*;
use bevy::tasks::{ComputeTaskPool, TaskPoolBuilder};
use bevy::time::TimeUpdateStrategy;
use ch07_physics::chute::{ChutePlugin, ChuteStats};
use ch07_physics::headless_physics_app;

/// Simulated time per run.
const RUN: Duration = Duration::from_secs(600);
/// Fixed steps per `app.update()`.
const STEPS_PER_UPDATE: u32 = 64;

// ANCHOR: settings
/// The settings to compare: the fixed step in Hz, and the substep count.
const SETTINGS: [(f64, u32); 6] = [
    (16.0, 6),
    (32.0, 6),
    (64.0, 1),
    (64.0, 6),
    (64.0, 12),
    (128.0, 6),
];
// ANCHOR_END: settings

// ANCHOR: run
/// One run: a fresh app, stepped as fast as possible, read back at the end.
fn run((step_hz, substeps): (f64, u32)) -> (ChuteStats, Duration) {
    let step = Duration::from_secs_f64(1.0 / step_hz);
    let mut app = headless_physics_app();
    app.add_plugins(ChutePlugin)
        .insert_resource(Time::<Fixed>::from_duration(step))
        .insert_resource(SubstepCount(substeps))
        .insert_resource(TimeUpdateStrategy::FixedTimesteps(STEPS_PER_UPDATE))
        // Let one update carry all of its fixed steps (Volume 1, Chapter 9).
        .insert_resource(Time::<Virtual>::from_max_delta(step * STEPS_PER_UPDATE));
    app.finish();
    app.cleanup();
    // Every schedule, Avian's included, runs its systems one after another.
    for (_label, schedule) in app.world_mut().resource_mut::<Schedules>().iter_mut() {
        schedule.set_executor(SingleThreadedExecutor::new());
    }

    let started = Instant::now();
    while app.world().resource::<Time<Fixed>>().elapsed() < RUN {
        app.update();
    }
    let wall = started.elapsed();
    (app.world().resource::<ChuteStats>().clone(), wall)
}
// ANCHOR_END: run

/// Runs every setting on worker threads that take the next job as they
/// finish one (Volume 1, Chapter 11).
fn run_parallel(threads: usize) -> Vec<ChuteStats> {
    let next_job = AtomicUsize::new(0);
    let mut results = vec![ChuteStats::default(); SETTINGS.len()];
    thread::scope(|scope| {
        let workers: Vec<_> = (0..threads)
            .map(|_| {
                scope.spawn(|| {
                    let mut finished = Vec::new();
                    loop {
                        let index = next_job.fetch_add(1, Ordering::Relaxed);
                        let Some(&setting) = SETTINGS.get(index) else {
                            break;
                        };
                        finished.push((index, run(setting).0));
                    }
                    finished
                })
            })
            .collect();
        for worker in workers {
            for (index, stats) in worker.join().expect("a run panicked") {
                results[index] = stats;
            }
        }
    });
    results
}

fn main() {
    // ANCHOR: pool
    // All parallelism comes from the worker threads: a compute pool of one
    // thread, created before any app, makes Avian's parallel loops run
    // inline (Volume 1, Chapter 11).
    ComputeTaskPool::get_or_init(|| TaskPoolBuilder::new().num_threads(1).build());
    // ANCHOR_END: pool

    let started = Instant::now();
    let alone: Vec<_> = SETTINGS.iter().map(|&setting| run(setting)).collect();
    let sequential = started.elapsed();

    let threads = thread::available_parallelism().map_or(4, |n| n.get());
    let started = Instant::now();
    let side_by_side = run_parallel(threads);
    let parallel = started.elapsed();

    // ANCHOR: report
    println!(
        "step  sub   us per  real-time  chute   rest x  penetration [mm]  lost  same"
    );
    println!("[Hz]        step    factor     [s]     [m]     mean    max");
    for ((&(step_hz, substeps), (stats, wall)), other) in
        SETTINGS.iter().zip(&alone).zip(&side_by_side)
    {
        println!(
            "{:>4}  {:>3}  {:>6.1}  {:>8.0}x  {:>6.3}  {:>6.3}  {:>6.3}  {:>6.3}  {:>4}  {}",
            step_hz,
            substeps,
            wall.as_secs_f64() * 1e6 / stats.steps as f64,
            RUN.as_secs_f64() / wall.as_secs_f64(),
            stats.mean_chute_time_s(),
            stats.mean_rest_x(),
            stats.mean_step_penetration() * 1e3,
            stats.max_penetration * 1e3,
            stats.lost,
            if stats == other { "yes" } else { "NO" },
        );
    }
    let parts = alone[0].0.released;
    println!(
        "{parts} parts per run, {:.0} simulated minutes",
        RUN.as_secs_f64() / 60.0
    );
    println!("one run at a time:  {:5.2} s", sequential.as_secs_f64());
    println!(
        "{threads} worker threads:  {:5.2} s",
        parallel.as_secs_f64()
    );
    // ANCHOR_END: report
}
