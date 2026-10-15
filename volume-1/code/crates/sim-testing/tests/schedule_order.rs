//! Property-style tests with schedule randomization.
//!
//! `ScheduleBuildSettings::shuffle_seed` exists only when Bevy's `debug`
//! feature is enabled (the course workspace enables it through `dev`).

use std::time::Duration;

use bevy::ecs::schedule::{ScheduleBuildSettings, SingleThreadedExecutor};
use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use chacha20::ChaCha8Rng;
use rand::{RngExt, SeedableRng};
use sim_testing::*;

// ANCHOR: run_line
/// What we compare between runs.
#[derive(Debug, Clone, PartialEq)]
struct Outcome {
    line: LineStats,
    stations: Vec<StationStats>,
}

/// Runs a line for `seconds`; `install` adds the systems under test.
fn run_line(
    stations: &[(&str, f32)],
    capacity: usize,
    shuffle_seed: Option<u64>,
    seconds: u32,
    install: impl FnOnce(&mut App),
) -> Outcome {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins)
        .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
            250,
        )))
        .edit_schedule(FixedUpdate, |schedule| {
            schedule
                .set_build_settings(ScheduleBuildSettings {
                    shuffle_seed,
                    ..default()
                })
                // One thread: the shuffled order is exactly the order of execution.
                .set_executor(SingleThreadedExecutor::new());
        });
    install(&mut app);
    let line = spawn_serial_line(app.world_mut(), stations, capacity);

    for _ in 0..=seconds * 4 {
        app.update();
    }

    let world = app.world();
    Outcome {
        line: world.resource::<LineStats>().clone(),
        stations: line
            .stations
            .iter()
            .map(|&station| world.get::<StationStats>(station).unwrap().clone())
            .collect(),
    }
}
// ANCHOR_END: run_line

// ANCHOR: order_independent
#[test]
fn line_plugin_does_not_depend_on_hidden_system_order() {
    let stations = [("cut", 1.5), ("press", 2.0), ("oven", 2.5)];
    let reference = run_line(&stations, 2, None, 120, |app| {
        app.add_plugins(LinePlugin);
    });

    for seed in 0..32 {
        let shuffled = run_line(&stations, 2, Some(seed), 120, |app| {
            app.add_plugins(LinePlugin);
        });
        assert_eq!(shuffled, reference, "shuffle_seed = {seed}");
    }
}
// ANCHOR_END: order_independent

// ANCHOR: missing_order
/// The same three systems *without* `LineSystems` ordering: the scheduler
/// may run them in any order, and the results silently depend on it.
fn unordered_line(app: &mut App) {
    app.init_resource::<LineStats>()
        .add_message::<Stoppage>()
        .add_message::<PartCompleted>()
        .add_systems(FixedUpdate, (load_parts, process_parts, unload_parts));
}

#[test]
fn shuffling_exposes_a_missing_ordering_constraint() {
    // Short cycles: one lost timestep per cycle becomes visible in throughput.
    let stations = [("press", 0.5), ("oven", 0.75)];
    let mut completed: Vec<u64> = (0..32)
        .map(|seed| run_line(&stations, 2, Some(seed), 120, unordered_line))
        .map(|outcome| outcome.line.completed)
        .collect();
    completed.sort();
    completed.dedup();
    assert!(
        completed.len() > 1,
        "expected order-dependent throughput, got {completed:?}"
    );
}
// ANCHOR_END: missing_order

// ANCHOR: random_lines
#[test]
fn random_lines_keep_their_invariants_in_any_order() {
    for seed in 0..24 {
        // Random inputs *and* a random system order, both from one seed.
        let mut rng = ChaCha8Rng::seed_from_u64(seed);
        let count = rng.random_range(1..=5);
        let names = ["cut", "drill", "press", "paint", "pack"];
        let stations: Vec<(&str, f32)> = (0..count)
            .map(|i| (names[i], rng.random_range(2..=12) as f32 * 0.25))
            .collect();
        let capacity = rng.random_range(1..=4);

        let outcome = run_line(&stations, capacity, Some(seed), 300, |app| {
            app.add_plugins(LinePlugin);
        });

        let bottleneck = stations.iter().map(|&(_, cycle)| cycle).fold(0.0, f32::max);
        let best_case = 300.0 / bottleneck;
        let context = format!("seed {seed}: {stations:?}, capacity {capacity}");
        assert!(outcome.line.completed as f32 <= best_case, "{context}");
        assert!(
            outcome.line.completed as f32 >= 0.8 * best_case - 1.0,
            "{context}"
        );
        for (stats, &(_, cycle)) in outcome.stations.iter().zip(&stations) {
            let accounted = stats.busy + stats.blocked + stats.starved + stats.down;
            assert!((accounted - 300.0).abs() < 0.01, "{context}: {stats:?}");
            assert!(
                stats.busy <= stats.processed as f32 * cycle + cycle,
                "{context}"
            );
        }
    }
}
// ANCHOR_END: random_lines
