// harness: headless
//! A sensor-data pipeline organized with system sets, ordering and run conditions.
//!
//! Three temperature sensors on a production line deliver a sample every tick.
//! The pipeline ingests the samples, validates them (rejecting corrupt frames),
//! aggregates them into smoothed means, watches for sensor drift and prints a
//! report once per simulated second. A one-shot `recalibrate` system runs only
//! when drift is detected.
//!
//! Before the live run, the example
//! 1. lets Bevy's ambiguity detector find a wiring mistake, and
//! 2. runs the pipeline under several shuffled system orders, with and without
//!    the mistake, to show that only correct ordering gives stable results.
//!
//! Demonstrates: `SystemSet`, `configure_sets`, `chain`, `before`/`after`,
//! `run_if` (`on_timer`, `resource_changed`, `not`, `and_then`),
//! `ScheduleBuildSettings` (`ambiguity_detection`, `shuffle_seed`),
//! `SingleThreadedExecutor`, `register_system`/`run_system`, `pipe`.
//!
//! Run with: `cargo run --example ch06_data_pipeline`

use std::time::Duration;

use bevy::{
    ecs::{
        schedule::{LogLevel, ScheduleBuildSettings, SingleThreadedExecutor},
        system::SystemId,
    },
    prelude::*,
    time::{TimeUpdateStrategy, common_conditions::on_timer},
};
use chacha20::ChaCha8Rng;
use rand::{RngExt, SeedableRng};

/// Every update advances the virtual clock by one tick.
const TICK: Duration = Duration::from_millis(100);
const STATIONS: [&str; 3] = ["press", "welder", "oven"];
/// The true process temperature at each station, in degrees Celsius.
const NOMINAL: [f32; 3] = [45.0, 60.0, 180.0];
/// The welder's thermocouple drifts upwards by this much per tick.
const WELDER_DRIFT_PER_TICK: f32 = 0.03;
/// Recalibrate when a smoothed mean is this far from nominal.
const DRIFT_LIMIT: f32 = 0.8;

// ANCHOR: sets
/// The stages of the pipeline. Each stage may contain several systems.
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Pipeline {
    Ingest,
    Validate,
    Aggregate,
    Report,
}
// ANCHOR_END: sets

// ANCHOR: data
/// One raw sample from one sensor.
#[derive(Clone, Copy)]
struct Frame {
    station: usize,
    celsius: f32,
}

#[derive(Resource, Default)]
struct RawFrames(Vec<Frame>);

#[derive(Resource, Default)]
struct CleanFrames(Vec<Frame>);

/// Accumulated (physical) drift of each thermocouple.
#[derive(Resource, Default)]
struct SensorDrift([f32; 3]);

/// Correction applied during validation; changed by `recalibrate`.
#[derive(Resource, Default)]
struct Calibration([f32; 3]);

/// Exponentially smoothed temperature per station.
#[derive(Resource)]
struct Aggregates {
    mean: [f32; 3],
}

impl Default for Aggregates {
    fn default() -> Self {
        Self { mean: NOMINAL }
    }
}

#[derive(Resource, Default)]
struct QualityStats {
    accepted: u32,
    rejected: u32,
}

#[derive(Resource)]
struct SensorRng(ChaCha8Rng);

/// Handle to the registered one-shot system.
#[derive(Resource)]
struct RecalibrateSystem(SystemId);

/// Where the pipeline prints. Disabled for the shuffled test runs.
#[derive(Resource)]
struct Console {
    enabled: bool,
}

impl Console {
    fn print(&self, line: String) {
        if self.enabled {
            println!("{line}");
        }
    }
}
// ANCHOR_END: data

// ANCHOR: plugin
/// How `update_means` is registered: in its set (correct), or without a set,
/// a realistic slip that leaves it unordered relative to validation.
#[derive(Clone, Copy, PartialEq)]
enum Wiring {
    Correct,
    MissingSet,
}

struct PipelinePlugin {
    wiring: Wiring,
    verbose: bool,
}

impl Plugin for PipelinePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<RawFrames>()
            .init_resource::<CleanFrames>()
            .init_resource::<SensorDrift>()
            .init_resource::<Calibration>()
            .init_resource::<Aggregates>()
            .init_resource::<QualityStats>()
            .insert_resource(SensorRng(ChaCha8Rng::seed_from_u64(7)))
            .insert_resource(Console {
                enabled: self.verbose,
            });

        // The stages run strictly one after another.
        app.configure_sets(
            Update,
            (
                Pipeline::Ingest,
                Pipeline::Validate,
                Pipeline::Aggregate,
                Pipeline::Report,
            )
                .chain(),
        );

        app.add_systems(
            Update,
            (
                // Inside a set, systems are unordered unless we say otherwise.
                advance_drift.before(read_sensors),
                read_sensors,
            )
                .in_set(Pipeline::Ingest),
        )
        .add_systems(
            Update,
            validate_frames
                .pipe(log_rejections)
                .in_set(Pipeline::Validate),
        )
        .add_systems(
            Update,
            detect_drift
                .after(update_means)
                .run_if(resource_changed::<Aggregates>)
                .in_set(Pipeline::Aggregate),
        )
        .add_systems(
            Update,
            print_report
                .run_if(on_timer(Duration::from_secs(1)))
                .in_set(Pipeline::Report),
        );

        match self.wiring {
            Wiring::Correct => {
                app.add_systems(Update, update_means.in_set(Pipeline::Aggregate));
            }
            Wiring::MissingSet => {
                app.add_systems(Update, update_means);
            }
        }

        // A one-shot system: not part of any schedule, run on demand.
        let id = app.register_system(recalibrate);
        app.insert_resource(RecalibrateSystem(id));
    }
}
// ANCHOR_END: plugin

// ANCHOR: ingest
fn advance_drift(mut drift: ResMut<SensorDrift>) {
    drift.0[1] += WELDER_DRIFT_PER_TICK;
}

fn read_sensors(
    mut rng: ResMut<SensorRng>,
    drift: Res<SensorDrift>,
    mut raw: ResMut<RawFrames>,
    mut tick: Local<u32>,
) {
    *tick += 1;
    raw.0.clear();
    for station in 0..STATIONS.len() {
        let noise = rng.0.random_range(-0.3..0.3);
        let mut celsius = NOMINAL[station] + drift.0[station] + noise;
        // Every 17th frame of the oven sensor is garbage (a wiring fault).
        if station == 2 && tick.is_multiple_of(17) {
            celsius = -273.0;
        }
        raw.0.push(Frame { station, celsius });
    }
}
// ANCHOR_END: ingest

// ANCHOR: validate
/// Applies the calibration and returns the frames it rejected.
fn validate_frames(
    raw: Res<RawFrames>,
    calibration: Res<Calibration>,
    mut clean: ResMut<CleanFrames>,
) -> Vec<Frame> {
    clean.0.clear();
    let mut rejected = Vec::new();
    for frame in &raw.0 {
        if (-40.0..=400.0).contains(&frame.celsius) {
            let celsius = frame.celsius + calibration.0[frame.station];
            clean.0.push(Frame { celsius, ..*frame });
        } else {
            rejected.push(*frame);
        }
    }
    rejected
}

/// Receives the output of `validate_frames` through `pipe`.
fn log_rejections(
    In(rejected): In<Vec<Frame>>,
    time: Res<Time>,
    console: Res<Console>,
    mut stats: ResMut<QualityStats>,
    clean: Res<CleanFrames>,
) {
    stats.accepted += clean.0.len() as u32;
    stats.rejected += rejected.len() as u32;
    for frame in rejected {
        console.print(format!(
            "[t={:4.1}s] rejected {} frame: {:.1} C",
            time.elapsed_secs(),
            STATIONS[frame.station],
            frame.celsius
        ));
    }
}
// ANCHOR_END: validate

// ANCHOR: aggregate
fn update_means(clean: Res<CleanFrames>, mut aggregates: ResMut<Aggregates>) {
    const ALPHA: f32 = 0.2;
    for frame in &clean.0 {
        let mean = &mut aggregates.mean[frame.station];
        *mean += ALPHA * (frame.celsius - *mean);
    }
}

/// Requests the one-shot recalibration when a sensor drifts too far.
fn detect_drift(
    aggregates: Res<Aggregates>,
    recalibrate: Res<RecalibrateSystem>,
    mut commands: Commands,
) {
    let drifting = aggregates
        .mean
        .iter()
        .zip(NOMINAL)
        .any(|(mean, nominal)| (mean - nominal).abs() > DRIFT_LIMIT);
    if drifting {
        // Runs at the next sync point, with exclusive access to the World.
        commands.run_system(recalibrate.0);
    }
}
// ANCHOR_END: aggregate

// ANCHOR: recalibrate
/// One-shot system: compares each sensor against the reference value and
/// stores a correction. Runs only when `detect_drift` asks for it.
fn recalibrate(
    time: Res<Time>,
    console: Res<Console>,
    mut calibration: ResMut<Calibration>,
    mut aggregates: ResMut<Aggregates>,
) {
    for station in 0..STATIONS.len() {
        let error = aggregates.mean[station] - NOMINAL[station];
        if error.abs() > DRIFT_LIMIT {
            calibration.0[station] -= error;
            aggregates.mean[station] = NOMINAL[station];
            console.print(format!(
                "[t={:4.1}s] recalibrated {}: correction {:+.2} C",
                time.elapsed_secs(),
                STATIONS[station],
                calibration.0[station]
            ));
        }
    }
}
// ANCHOR_END: recalibrate

// ANCHOR: report
fn print_report(
    time: Res<Time>,
    console: Res<Console>,
    aggregates: Res<Aggregates>,
    stats: Res<QualityStats>,
) {
    let mut line = format!("[t={:4.1}s]", time.elapsed_secs());
    for (station, name) in STATIONS.iter().enumerate() {
        line += &format!(" {name} {:6.2} C |", aggregates.mean[station]);
    }
    line += &format!(" ok {} / rejected {}", stats.accepted, stats.rejected);
    console.print(line);
}
// ANCHOR_END: report

// ANCHOR: lint
/// Builds the `Update` schedule with ambiguity detection turned into an error
/// and returns the detector's report, if any.
fn ambiguity_report(wiring: Wiring) -> Option<String> {
    let mut app = App::new();
    app.edit_schedule(Update, |schedule| {
        schedule.set_build_settings(ScheduleBuildSettings {
            ambiguity_detection: LogLevel::Error,
            ..default()
        });
    });
    app.add_plugins(PipelinePlugin {
        wiring,
        verbose: false,
    });
    app.world_mut().schedule_scope(Update, |world, schedule| {
        match schedule.initialize(world) {
            Ok(_) => None,
            Err(error) => Some(error.to_string(schedule.graph(), world)),
        }
    })
}
// ANCHOR_END: lint

// ANCHOR: shuffle
/// Runs the pipeline for 50 ticks on one thread, in an order shuffled by
/// `seed`, and returns a fingerprint of the result.
fn shuffled_run(wiring: Wiring, seed: u64) -> f32 {
    let mut app = App::new();
    app.edit_schedule(Update, |schedule| {
        schedule.set_executor(SingleThreadedExecutor::new());
        schedule.set_build_settings(ScheduleBuildSettings {
            shuffle_seed: Some(seed),
            ..default()
        });
    });
    app.add_plugins((
        bevy::time::TimePlugin,
        PipelinePlugin {
            wiring,
            verbose: false,
        },
    ))
    .insert_resource(TimeUpdateStrategy::ManualDuration(TICK));
    for _ in 0..50 {
        app.update();
    }
    app.world().resource::<Aggregates>().mean.iter().sum()
}
// ANCHOR_END: shuffle

// ANCHOR: main
fn main() {
    println!("== 1. ambiguity detection ==");
    for wiring in [Wiring::MissingSet, Wiring::Correct] {
        match ambiguity_report(wiring) {
            Some(report) => print!("{report}"),
            None => println!("no ambiguities"),
        }
    }

    println!("== 2. results with shuffled system order (seeds 1 to 10) ==");
    for (label, wiring) in [
        ("missing set", Wiring::MissingSet),
        ("correct", Wiring::Correct),
    ] {
        let fingerprints: Vec<String> = (1..=10)
            .map(|seed| format!("{:.2}", shuffled_run(wiring, seed)))
            .collect();
        println!("{label:>11}: {}", fingerprints.join(" "));
    }

    println!("== 3. live run ==");
    App::new()
        .add_plugins((
            MinimalPlugins,
            PipelinePlugin {
                wiring: Wiring::Correct,
                verbose: true,
            },
        ))
        .insert_resource(TimeUpdateStrategy::ManualDuration(TICK))
        .add_systems(
            Last,
            stop.run_if(
                not(resource_exists::<KeepRunning>)
                    .and_then(on_timer(Duration::from_secs(5))),
            ),
        )
        .run();
}

/// An operator could insert this resource to suspend the automatic stop.
#[derive(Resource)]
struct KeepRunning;

fn stop(mut exit: MessageWriter<AppExit>) {
    exit.write(AppExit::Success);
}
// ANCHOR_END: main

#[cfg(test)]
mod tests {
    use bevy::ecs::system::RunSystemOnce;

    use super::*;

    #[test]
    fn the_detector_finds_the_missing_set_and_nothing_else() {
        let report = ambiguity_report(Wiring::MissingSet).unwrap();
        assert!(report.contains("update_means"));
        assert_eq!(ambiguity_report(Wiring::Correct), None);
    }

    #[test]
    fn correct_wiring_gives_the_same_result_in_any_order() {
        let reference = shuffled_run(Wiring::Correct, 1);
        for seed in 2..=6 {
            assert_eq!(shuffled_run(Wiring::Correct, seed), reference);
        }
    }

    #[test]
    fn validation_rejects_impossible_values_and_applies_the_calibration() {
        let mut world = World::new();
        world.init_resource::<CleanFrames>();
        world.insert_resource(Calibration([0.0, -1.5, 0.0]));
        world.insert_resource(RawFrames(vec![
            Frame {
                station: 1,
                celsius: 61.5,
            },
            Frame {
                station: 2,
                celsius: -273.0,
            },
        ]));
        let rejected = world.run_system_once(validate_frames).unwrap();
        assert_eq!(rejected.len(), 1);
        assert_eq!(rejected[0].celsius, -273.0);
        let clean = &world.resource::<CleanFrames>().0;
        assert_eq!(clean.len(), 1);
        assert_eq!((clean[0].station, clean[0].celsius), (1, 60.0));
    }

    #[test]
    fn drift_recalibrates_the_drifting_sensor_only() {
        let mut world = World::new();
        world.init_resource::<Time>();
        world.insert_resource(Console { enabled: false });
        world.init_resource::<Calibration>();
        // Only the welder is more than `DRIFT_LIMIT` away from its nominal 60 C.
        world.insert_resource(Aggregates {
            mean: [45.5, 61.0, 180.0],
        });
        let recalibrate = world.register_system(recalibrate);
        world.insert_resource(RecalibrateSystem(recalibrate));

        world.run_system_once(detect_drift).unwrap();
        assert_eq!(world.resource::<Calibration>().0, [0.0, -1.0, 0.0]);
        assert_eq!(world.resource::<Aggregates>().mean, [45.5, 60.0, 180.0]);

        // Back within the limit: the next check leaves the calibration alone.
        world.run_system_once(detect_drift).unwrap();
        assert_eq!(world.resource::<Calibration>().0, [0.0, -1.0, 0.0]);
    }
}
