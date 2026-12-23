// harness: headless
//! Heavy statistics jobs run on Bevy's task pools while the main loop keeps ticking.
//!
//! Four stations of a production line each have a long history of cycle times.
//! Computing their statistics (mean, standard deviation, percentiles) takes far
//! longer than one frame, so every station gets its own background task. When all
//! statistics are in, a second job estimates the line's throughput and returns a
//! `CommandQueue` that applies its findings to the world. A deliberately slow
//! "deep re-analysis" job is canceled when it exceeds its time budget, and a
//! detached I/O task archives the final report as CSV.
//!
//! Files: `main.rs` (the ECS side) and `stats.rs` (plain statistics functions).
//!
//! Demonstrates: `AsyncComputeTaskPool`, `IoTaskPool`, `Task<T>` stored in a
//! component, polling with `check_ready`, returning a `CommandQueue` from a task,
//! cancellation by dropping a `Task` (and why it is cooperative), `Task::detach`
//! with a channel for the result.
//!
//! Run with: `cargo run --example ch13_async_jobs`
//! (The frame numbers in the output depend on your machine.)

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::Duration;

use bevy::app::ScheduleRunnerPlugin;
use bevy::diagnostic::FrameCount;
use bevy::ecs::world::CommandQueue;
use bevy::prelude::*;
use bevy::tasks::futures::check_ready;
use bevy::tasks::futures_lite::future;
use bevy::tasks::{AsyncComputeTaskPool, IoTaskPool, Task};
use chacha20::ChaCha8Rng;
use crossbeam_channel::{Receiver, Sender};
use rand::{RngExt, SeedableRng};

mod stats;
use stats::{compute_stats, generate_history, monte_carlo_line_cycle};

/// The main loop aims for 100 frames per second.
const FRAME_TIME: Duration = Duration::from_millis(10);
/// How long the deep re-analysis may run before we give up on it.
const REANALYSIS_BUDGET: Duration = Duration::from_millis(300);

// ANCHOR: components
/// Describes how a station behaves; also tells the job how to rebuild its history.
#[derive(Component, Clone)]
struct Station {
    nominal_s: f32,
    jitter_s: f32,
    stall_probability: f32,
    stall_s: f32,
    history_len: usize,
    seed: u64,
}

/// The result of a statistics job, stored on the station once it is ready.
#[derive(Component, Clone, Debug)]
struct CycleStats {
    samples: usize,
    mean: f64,
    std_dev: f64,
    p50: f32,
    p95: f32,
    p99: f32,
}

/// A statistics job that is still running. Dropping this component cancels it.
#[derive(Component)]
struct StatsJob(Task<CycleStats>);

/// A job whose result is not data but a list of changes to apply to the world.
#[derive(Component)]
struct ReportJob(Task<CommandQueue>);
// ANCHOR_END: components

/// Inserted by the report job's command queue on the slowest station.
#[derive(Component)]
struct Bottleneck;

/// Spawned by the report job's command queue.
#[derive(Component)]
struct ShiftReport {
    line_cycle_s: f64,
    parts_per_hour: f64,
}

/// The long-running job we will cancel, plus probes to watch it from outside.
#[derive(Component)]
struct Reanalysis(Task<f64>);

#[derive(Component)]
struct JobProbe {
    chunks_done: Arc<AtomicU32>,
    future_dropped: Arc<AtomicBool>,
    cancelled_after: Option<u32>,
}

/// Channel through which detached archive tasks report back.
#[derive(Resource)]
struct ArchiveChannel {
    sender: Sender<Result<(String, usize), String>>,
    receiver: Receiver<Result<(String, usize), String>>,
}

/// Bookkeeping for the final summary.
#[derive(Resource, Default)]
struct Progress {
    report_started: bool,
    archived: bool,
    reanalysis_settled: bool,
    longest_frame: Duration,
}

// ANCHOR: main
fn main() {
    App::new()
        .add_plugins(MinimalPlugins.set(ScheduleRunnerPlugin::run_loop(FRAME_TIME)))
        .init_resource::<Progress>()
        .insert_resource(archive_channel())
        .add_systems(Startup, (spawn_stations, start_reanalysis))
        .add_systems(
            Update,
            (
                collect_station_stats,
                start_line_report,
                collect_line_report,
                archive_new_reports,
                receive_archive_results,
                enforce_time_budget,
                confirm_cancellation,
                track_frame_times,
                finish_when_done,
            )
                .chain(),
        )
        .run();
}
// ANCHOR_END: main

fn archive_channel() -> ArchiveChannel {
    let (sender, receiver) = crossbeam_channel::unbounded();
    ArchiveChannel { sender, receiver }
}

// ANCHOR: spawn_jobs
fn spawn_stations(mut commands: Commands) {
    let stations = [
        ("Saw", 40.0, 4.0, 0.010, 30.0, 1_000_000, 1),
        ("Drill", 42.0, 6.0, 0.020, 25.0, 2_000_000, 2),
        ("Press", 38.0, 2.0, 0.005, 60.0, 4_000_000, 3),
        ("Paint", 44.0, 3.0, 0.010, 20.0, 8_000_000, 4),
    ];
    let pool = AsyncComputeTaskPool::get();
    for (name, nominal_s, jitter_s, stall_probability, stall_s, history_len, seed) in
        stations
    {
        let station = Station {
            nominal_s,
            jitter_s,
            stall_probability,
            stall_s,
            history_len,
            seed,
        };
        // The future owns everything it needs: a clone of the station profile.
        let profile = station.clone();
        let task = pool.spawn(async move {
            let history = generate_history(&profile, profile.history_len);
            compute_stats(history)
        });
        commands.spawn((Name::new(name), station, StatsJob(task)));
    }
    println!("[frame   0] spawned 4 statistics jobs on the AsyncComputeTaskPool");
}
// ANCHOR_END: spawn_jobs

// ANCHOR: collect_stats
fn collect_station_stats(
    mut commands: Commands,
    mut jobs: Query<(Entity, &Name, &mut StatsJob)>,
    frame: Res<FrameCount>,
) {
    for (entity, name, mut job) in &mut jobs {
        // Poll the task once, without blocking. `None` means "not finished yet".
        let Some(stats) = check_ready(&mut job.0) else {
            continue;
        };
        println!(
            "[frame {:>3}] {name:<5} statistics ready ({} samples)",
            frame.0, stats.samples
        );
        // A finished Task must not be polled again: remove it with the result.
        commands.entity(entity).insert(stats).remove::<StatsJob>();
    }
}
// ANCHOR_END: collect_stats

// ANCHOR: report_job
/// Once every station has statistics, estimate the throughput of the whole line.
fn start_line_report(
    mut commands: Commands,
    mut progress: ResMut<Progress>,
    pending: Query<(), With<StatsJob>>,
    stations: Query<(Entity, &Station, &CycleStats)>,
) {
    if progress.report_started || !pending.is_empty() || stations.is_empty() {
        return;
    }
    progress.report_started = true;

    // Copy what the task needs out of the world: tasks cannot borrow from it.
    let inputs: Vec<(Entity, Station, f64)> = stations
        .iter()
        .map(|(entity, station, stats)| (entity, station.clone(), stats.mean))
        .collect();

    let task = AsyncComputeTaskPool::get().spawn(async move {
        let (line_cycle_s, parts_per_hour) = monte_carlo_line_cycle(&inputs);
        let bottleneck = inputs
            .iter()
            .max_by(|a, b| a.2.total_cmp(&b.2))
            .map(|(entity, _, _)| *entity)
            .expect("at least one station");

        // Instead of returning data, return the *changes* to make.
        let mut queue = CommandQueue::default();
        queue.push(move |world: &mut World| {
            // The entity may have been despawned while we were computing.
            if let Ok(mut station) = world.get_entity_mut(bottleneck) {
                station.insert(Bottleneck);
            }
            world.spawn(ShiftReport {
                line_cycle_s,
                parts_per_hour,
            });
        });
        queue
    });
    commands.spawn((Name::new("line report"), ReportJob(task)));
}

fn collect_line_report(
    mut commands: Commands,
    mut jobs: Query<(Entity, &mut ReportJob)>,
    frame: Res<FrameCount>,
) {
    for (entity, mut job) in &mut jobs {
        if let Some(mut queue) = check_ready(&mut job.0) {
            println!(
                "[frame {:>3}] line report ready, applying its commands",
                frame.0
            );
            // Move the task's commands into this system's command buffer.
            commands.append(&mut queue);
            commands.entity(entity).despawn();
        }
    }
}
// ANCHOR_END: report_job

// ANCHOR: detached
fn archive_new_reports(
    reports: Query<&ShiftReport, Added<ShiftReport>>,
    stations: Query<(&Name, &Station, &CycleStats)>,
    channel: Res<ArchiveChannel>,
) {
    for report in &reports {
        let mut rows: Vec<_> = stations.iter().collect();
        rows.sort_by_key(|(_, station, _)| station.seed);
        let mut csv = String::from("station,samples,mean_s,p95_s\n");
        for (name, _, stats) in rows {
            csv += &format!(
                "{name},{},{:.2},{:.2}\n",
                stats.samples, stats.mean, stats.p95
            );
        }
        csv += &format!("line,,{:.2},\n", report.line_cycle_s);

        let sender = channel.sender.clone();
        // Fire and forget: nobody keeps the Task, so we must detach it, or
        // dropping it right here would cancel it before it ever ran.
        IoTaskPool::get()
            .spawn(async move {
                let file = "ch13_shift_report.csv";
                let path = std::env::temp_dir().join(file);
                let result = std::fs::write(&path, &csv)
                    .map(|()| (file.to_string(), csv.len()))
                    .map_err(|error| error.to_string());
                // The receiver may be gone if the app already exited; ignore that.
                let _ = sender.send(result);
            })
            .detach();
    }
}

fn receive_archive_results(
    channel: Res<ArchiveChannel>,
    mut progress: ResMut<Progress>,
    frame: Res<FrameCount>,
) {
    for result in channel.receiver.try_iter() {
        match result {
            Ok((file, bytes)) => {
                println!("[frame {:>3}] archived {file} ({bytes} bytes)", frame.0);
            }
            Err(error) => println!("[frame {:>3}] archiving failed: {error}", frame.0),
        }
        progress.archived = true;
    }
}
// ANCHOR_END: detached

// ANCHOR: cancellable
/// Sets a flag when it is dropped, so we can observe the future being destroyed.
struct DropFlag(Arc<AtomicBool>);

impl Drop for DropFlag {
    fn drop(&mut self) {
        self.0.store(true, Ordering::SeqCst);
    }
}

fn start_reanalysis(mut commands: Commands) {
    let chunks_done = Arc::new(AtomicU32::new(0));
    let future_dropped = Arc::new(AtomicBool::new(false));
    let (chunks, dropped) = (chunks_done.clone(), future_dropped.clone());

    let task = AsyncComputeTaskPool::get().spawn(async move {
        let _flag = DropFlag(dropped);
        let mut rng = ChaCha8Rng::seed_from_u64(99);
        let mut total = 0.0;
        for chunk in 1..=10_000 {
            for _ in 0..100_000 {
                total += rng.random::<f64>();
            }
            chunks.store(chunk, Ordering::SeqCst);
            // An await point: the only place where this task can be canceled.
            future::yield_now().await;
        }
        total
    });
    commands.spawn((
        Name::new("deep re-analysis"),
        Reanalysis(task),
        JobProbe {
            chunks_done,
            future_dropped,
            cancelled_after: None,
        },
    ));
}

fn enforce_time_budget(
    mut commands: Commands,
    mut jobs: Query<(Entity, &mut Reanalysis, &mut JobProbe)>,
    mut progress: ResMut<Progress>,
    time: Res<Time<Real>>,
    frame: Res<FrameCount>,
) {
    for (entity, mut job, mut probe) in &mut jobs {
        if let Some(total) = check_ready(&mut job.0) {
            println!("[frame {:>3}] re-analysis finished: {total:.1}", frame.0);
            commands.entity(entity).despawn();
            progress.reanalysis_settled = true;
            continue;
        }
        if time.elapsed() < REANALYSIS_BUDGET {
            continue;
        }
        let chunks = probe.chunks_done.load(Ordering::SeqCst);
        probe.cancelled_after = Some(chunks);
        println!(
            "[frame {:>3}] re-analysis over budget after {chunks} of 10000 chunks: \
             dropping its Task",
            frame.0
        );
        // Removing the component drops the Task, which cancels the task.
        commands.entity(entity).remove::<Reanalysis>();
    }
}
// ANCHOR_END: cancellable

fn confirm_cancellation(
    probes: Query<&JobProbe, Without<Reanalysis>>,
    mut progress: ResMut<Progress>,
    frame: Res<FrameCount>,
) {
    if progress.reanalysis_settled {
        return;
    }
    for probe in &probes {
        if !probe.future_dropped.load(Ordering::SeqCst) {
            continue;
        }
        let at_cancel = probe.cancelled_after.unwrap_or_default();
        let finished = probe.chunks_done.load(Ordering::SeqCst);
        println!(
            "[frame {:>3}] the executor dropped the future; chunks finished after \
             the cancel: {}",
            frame.0,
            finished - at_cancel
        );
        progress.reanalysis_settled = true;
    }
}

fn track_frame_times(time: Res<Time<Real>>, mut progress: ResMut<Progress>) {
    progress.longest_frame = progress.longest_frame.max(time.delta());
}

fn finish_when_done(
    progress: Res<Progress>,
    stations: Query<(&Name, &Station, &CycleStats, Has<Bottleneck>)>,
    reports: Query<&ShiftReport>,
    frame: Res<FrameCount>,
    mut exit: MessageWriter<AppExit>,
) {
    if !(progress.archived && progress.reanalysis_settled) {
        return;
    }
    // Query order follows archetype layout, so sort for a stable printout.
    let mut rows: Vec<_> = stations.iter().collect();
    rows.sort_by_key(|(_, station, _, _)| station.seed);
    println!();
    println!(
        "{:<6} {:>9} {:>7} {:>5} {:>6} {:>6} {:>6}",
        "", "samples", "mean", "sd", "p50", "p95", "p99"
    );
    for (name, _, s, bottleneck) in rows {
        println!(
            "{:<6} {:>9} {:>7.2} {:>5.2} {:>6.1} {:>6.1} {:>6.1}{}",
            name.as_str(),
            s.samples,
            s.mean,
            s.std_dev,
            s.p50,
            s.p95,
            s.p99,
            if bottleneck { "  <- bottleneck" } else { "" }
        );
    }
    for report in &reports {
        println!(
            "line cycle time {:.2} s -> {:.1} parts/hour",
            report.line_cycle_s, report.parts_per_hour
        );
    }
    println!(
        "main loop: {} frames, longest frame {} ms",
        frame.0,
        progress.longest_frame.as_millis()
    );
    exit.write(AppExit::Success);
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::*;

    fn station_with_stats(app: &mut App, seed: u64, nominal_s: f32) -> Entity {
        let station = Station {
            nominal_s,
            jitter_s: 0.0,
            stall_probability: 0.0,
            stall_s: 0.0,
            history_len: 0,
            seed,
        };
        let stats = CycleStats {
            samples: 1,
            mean: f64::from(nominal_s),
            std_dev: 0.0,
            p50: nominal_s,
            p95: nominal_s,
            p99: nominal_s,
        };
        app.world_mut().spawn((station, stats)).id()
    }

    fn reports(app: &mut App) -> usize {
        let world = app.world_mut();
        world.query::<&ShiftReport>().iter(world).count()
    }

    #[test]
    fn the_report_job_waits_for_every_station_then_applies_its_commands() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<Progress>()
            .add_systems(Update, (start_line_report, collect_line_report).chain());
        let fast = station_with_stats(&mut app, 1, 40.0);
        let slow = station_with_stats(&mut app, 2, 45.0);
        // A third station whose statistics never arrive.
        let never = AsyncComputeTaskPool::get().spawn(future::pending());
        let pending = app.world_mut().spawn(StatsJob(never)).id();
        app.update();
        assert!(!app.world().resource::<Progress>().report_started);

        app.world_mut().despawn(pending);
        let deadline = Instant::now() + Duration::from_secs(30);
        while reports(&mut app) == 0 {
            assert!(Instant::now() < deadline, "the report job never finished");
            std::thread::sleep(Duration::from_millis(1));
            app.update();
        }

        let world = app.world_mut();
        let report = world.query::<&ShiftReport>().single(world).unwrap();
        // No jitter and no stalls: every cycle waits exactly 45 s.
        assert_eq!((report.line_cycle_s, report.parts_per_hour), (45.0, 80.0));
        assert!(world.get::<Bottleneck>(slow).is_some());
        assert!(world.get::<Bottleneck>(fast).is_none());
        let jobs = world.query::<&ReportJob>().iter(world).count();
        assert_eq!(jobs, 0, "the finished job's entity is despawned");
    }
}
