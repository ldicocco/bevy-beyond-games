// harness: headless timeout=120
//! Parameter sweep over the epidemic model of `ch11_epidemic`: one `App` per
//! run, runs executed on parallel threads, results extracted from each World
//! and validated against the deterministic SIR equations.
//!
//! Demonstrates: reusing simulation plugins in a second program, a
//! `build_app(params) -> App` factory, driving an app to completion with
//! `app.update()`, reading results with `app.world()`, Bevy's process-global
//! task pools, reproducibility checks.
//!
//! Run with: `cargo run --example ch11_parameter_sweep`
//! (add `-- --bevy-defaults` to run every app with Bevy's default threading)

// The model plugins are shared with the `ch11_epidemic` example. In a real
// project they would live in a library crate (see the Chapter 27 capstone).
#[path = "ch11_epidemic/dynamics.rs"]
mod dynamics;
#[path = "ch11_epidemic/metrics.rs"]
mod metrics;
#[path = "ch11_epidemic/model.rs"]
mod model;

use std::{
    sync::atomic::{AtomicUsize, Ordering},
    thread,
    time::Instant,
};

use bevy::{
    ecs::schedule::SingleThreadedExecutor,
    prelude::*,
    tasks::{ComputeTaskPool, TaskPoolBuilder},
};

use dynamics::DynamicsPlugin;
use metrics::{MetricsPlugin, Summary, TimeSeries};
use model::{Mobility, ModelPlugin, SimParams};

const INFECTION_PROBABILITIES: [f64; 5] = [0.10, 0.15, 0.20, 0.25, 0.30];
const SEEDS: [u64; 4] = [1, 2, 3, 4];
/// A run "took off" if more than this fraction of the population got infected.
const MAJOR_OUTBREAK: f64 = 0.1;

// ANCHOR: build_app
/// One experiment = one `App`. Everything the run needs is in `params`;
/// nothing is shared with other runs except Bevy's global task pools.
fn build_app(params: SimParams) -> App {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins).add_plugins((
        ModelPlugin { params },
        DynamicsPlugin,
        MetricsPlugin,
        // No CsvOutputPlugin: a sweep only keeps the summary of each run.
    ));
    app
}
// ANCHOR_END: build_app

// ANCHOR: threading
/// Where the parallelism of a sweep comes from.
#[derive(Clone, Copy, PartialEq)]
enum AppThreading {
    /// Bevy's default: every schedule uses the multithreaded executor.
    MultiThreaded,
    /// Every schedule runs its systems one after another on the calling
    /// thread. (`par_iter_mut` still splits its loops across the global
    /// compute pool, if that pool has more than one thread.)
    SingleThreaded,
}

fn use_single_threaded_executors(app: &mut App) {
    let mut schedules = app.world_mut().resource_mut::<Schedules>();
    for (_label, schedule) in schedules.iter_mut() {
        schedule.set_executor(SingleThreadedExecutor::new());
    }
}
// ANCHOR_END: threading

// ANCHOR: run_to_completion
/// Steps the app until a system requests an exit, then reads the result
/// straight out of the World. We drive the loop ourselves instead of calling
/// `app.run()`, because `run()` consumes the app (and its World).
fn run_to_completion(params: SimParams, threading: AppThreading) -> Summary {
    let mut app = build_app(params);
    // What a runner does before the first update (Chapter 4).
    app.finish();
    app.cleanup();
    if threading == AppThreading::SingleThreaded {
        use_single_threaded_executors(&mut app);
    }
    loop {
        app.update();
        if app.should_exit().is_some() {
            break;
        }
    }
    app.world().resource::<TimeSeries>().summary()
}
// ANCHOR_END: run_to_completion

// ANCHOR: run_parallel
/// Runs every job on a fixed number of worker threads. Results are stored by
/// job index, so their order never depends on which thread finished first.
fn run_parallel(
    jobs: &[SimParams],
    threads: usize,
    threading: AppThreading,
) -> Vec<Summary> {
    let next_job = AtomicUsize::new(0);
    let mut results: Vec<Option<Summary>> = vec![None; jobs.len()];
    thread::scope(|scope| {
        let workers: Vec<_> = (0..threads)
            .map(|_| {
                scope.spawn(|| {
                    let mut finished = Vec::new();
                    loop {
                        let index = next_job.fetch_add(1, Ordering::Relaxed);
                        let Some(params) = jobs.get(index) else { break };
                        let summary = run_to_completion(params.clone(), threading);
                        finished.push((index, summary));
                    }
                    finished
                })
            })
            .collect();
        for worker in workers {
            for (index, summary) in worker.join().expect("a simulation panicked") {
                results[index] = Some(summary);
            }
        }
    });
    results
        .into_iter()
        .map(|r| r.expect("every job ran"))
        .collect()
}
// ANCHOR_END: run_parallel

fn experiment(mobility: Mobility, infection_probability: f64, seed: u64) -> SimParams {
    SimParams {
        seed,
        grid_width: 100,
        grid_height: 100,
        population: 10_000,
        initial_infected: 20,
        infection_probability,
        mean_infectious_days: 8.0,
        mobility,
        max_days: 730,
    }
}

// ANCHOR: ode
/// The deterministic SIR model for a well-mixed population,
///   dS/dt = -beta S I / N,   dI/dt = beta S I / N - gamma I,
/// integrated with classic Runge-Kutta (RK4), 100 steps per day.
/// For the agent model, beta = p N / cells and gamma = 1 / mean period.
fn sir_ode(params: &SimParams) -> Summary {
    let n = f64::from(params.population);
    let cells = f64::from(params.grid_width * params.grid_height);
    let beta = params.infection_probability * n / cells;
    let gamma = 1.0 / params.mean_infectious_days;
    let derivative = |s: f64, i: f64| {
        let infections = beta * s * i / n;
        (-infections, infections - gamma * i)
    };
    let (mut s, mut i) = (
        n - f64::from(params.initial_infected),
        f64::from(params.initial_infected),
    );
    let (mut peak_infected, mut peak_day) = (i, 0);
    let dt = 0.01;
    let mut day = 0;
    while day < params.max_days && i >= 0.5 {
        for _ in 0..100 {
            let (ds1, di1) = derivative(s, i);
            let (ds2, di2) = derivative(s + 0.5 * dt * ds1, i + 0.5 * dt * di1);
            let (ds3, di3) = derivative(s + 0.5 * dt * ds2, i + 0.5 * dt * di2);
            let (ds4, di4) = derivative(s + dt * ds3, i + dt * di3);
            s += dt / 6.0 * (ds1 + 2.0 * ds2 + 2.0 * ds3 + ds4);
            i += dt / 6.0 * (di1 + 2.0 * di2 + 2.0 * di3 + di4);
        }
        day += 1;
        if i > peak_infected {
            (peak_infected, peak_day) = (i, day);
        }
    }
    Summary {
        days: day,
        peak_infected: peak_infected.round() as u32,
        peak_day,
        attack_rate: (n - s) / n,
    }
}
// ANCHOR_END: ode

/// Mean of a statistic over the runs of one parameter combination.
fn mean(runs: &[Summary], stat: impl Fn(&Summary) -> f64) -> f64 {
    runs.iter().map(stat).sum::<f64>() / runs.len() as f64
}

// ANCHOR: main
fn main() {
    // ANCHOR: init_pool
    let cores = thread::available_parallelism().map_or(4, |n| n.get());
    let threading = if std::env::args().any(|arg| arg == "--bevy-defaults") {
        // Every app multithreaded; the first app's `TaskPoolPlugin` creates
        // the process-wide task pools with their default sizes.
        AppThreading::MultiThreaded
    } else {
        // All parallelism comes from our worker threads. Every app runs
        // single-threaded, and we create the process-wide compute pool before
        // any app does, with a single thread, so `par_iter_mut` runs inline.
        ComputeTaskPool::get_or_init(|| TaskPoolBuilder::new().num_threads(1).build());
        AppThreading::SingleThreaded
    };
    // ANCHOR_END: init_pool

    let mut jobs = Vec::new();
    for mobility in [Mobility::RandomWalk, Mobility::WellMixed] {
        for p in INFECTION_PROBABILITIES {
            for seed in SEEDS {
                jobs.push(experiment(mobility, p, seed));
            }
        }
    }
    println!(
        "Sweep: {} infection probabilities x {} seeds x 2 mobility models = {} runs",
        INFECTION_PROBABILITIES.len(),
        SEEDS.len(),
        jobs.len()
    );

    // ANCHOR: timing
    // The same 40 runs, twice. Every run is deterministic, so both passes
    // must produce exactly the same summaries.
    let start = Instant::now();
    let sequential: Vec<Summary> = jobs
        .iter()
        .map(|params| run_to_completion(params.clone(), threading))
        .collect();
    let sequential_time = start.elapsed().as_secs_f64();

    let start = Instant::now();
    let parallel = run_parallel(&jobs, cores, threading);
    let parallel_time = start.elapsed().as_secs_f64();
    // ANCHOR_END: timing

    let apps = match threading {
        AppThreading::MultiThreaded => "multithreaded apps",
        AppThreading::SingleThreaded => "single-threaded apps",
    };
    println!(
        "  {apps}, compute pool of {} thread(s)",
        ComputeTaskPool::get().thread_num()
    );
    println!("  one run at a time:  {sequential_time:6.2} s");
    println!(
        "  {cores} worker threads:  {parallel_time:6.2} s ({:.1}x faster)",
        sequential_time / parallel_time
    );
    println!(
        "  identical results: {}",
        if sequential == parallel { "yes" } else { "NO" }
    );

    let per_combination = SEEDS.len();
    let (local, mixed) =
        parallel.split_at(INFECTION_PROBABILITIES.len() * per_combination);

    println!();
    println!("Local contacts (random walk), mean of {per_combination} seeds:");
    println!("     p   peak infected   peak day   duration   attack rate (min - max)");
    for (p, runs) in INFECTION_PROBABILITIES
        .iter()
        .zip(local.chunks(per_combination))
    {
        let min = runs.iter().map(|r| r.attack_rate).fold(1.0, f64::min);
        let max = runs.iter().map(|r| r.attack_rate).fold(0.0, f64::max);
        println!(
            "  {p:.2}   {:>13.0}   {:>8.0}   {:>8.0}   {:>5.1} % ({:.1} - {:.1} %)",
            mean(runs, |r| f64::from(r.peak_infected)),
            mean(runs, |r| f64::from(r.peak_day)),
            mean(runs, |r| f64::from(r.days)),
            100.0 * mean(runs, |r| r.attack_rate),
            100.0 * min,
            100.0 * max,
        );
    }

    // ANCHOR: validation
    println!();
    println!(
        "Well-mixed agents vs. the SIR equations (agents: runs with a major outbreak):"
    );
    println!(
        "     p   R0   outbreaks   peak agents / ODE   peak day agents / ODE   \
         attack agents / ODE"
    );
    for (p, runs) in INFECTION_PROBABILITIES
        .iter()
        .zip(mixed.chunks(per_combination))
    {
        let params = experiment(Mobility::WellMixed, *p, 0);
        let ode = sir_ode(&params);
        // Basic reproduction number: infections per day caused by one
        // infectious agent in a fully susceptible population, times the
        // mean number of days it stays infectious.
        let density = f64::from(params.population)
            / f64::from(params.grid_width * params.grid_height);
        let r0 = p * density * params.mean_infectious_days;
        // Stochastic runs can die out early by chance; the equations cannot.
        // Compare the equations with the runs that took off.
        let major: Vec<Summary> = runs
            .iter()
            .copied()
            .filter(|r| r.attack_rate > MAJOR_OUTBREAK)
            .collect();
        let agents = |stat: fn(&Summary) -> f64, decimals: usize, unit: &str| {
            if major.is_empty() {
                "-".to_string()
            } else {
                format!("{:.*}{unit}", decimals, mean(&major, stat))
            }
        };
        println!(
            "  {p:.2}  {r0:.1}   {:>4} of {}   {:>9} / {:<7} {:>9} / {:<11} \
             {:>9} / {:.1} %",
            major.len(),
            runs.len(),
            agents(|r| f64::from(r.peak_infected), 0, ""),
            ode.peak_infected,
            agents(|r| f64::from(r.peak_day), 0, ""),
            ode.peak_day,
            agents(|r| 100.0 * r.attack_rate, 1, " %"),
            100.0 * ode.attack_rate,
        );
    }
    // ANCHOR_END: validation
}
// ANCHOR_END: main

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ode_epidemic_dies_out_below_the_threshold() {
        // R0 = 0.10 * 1 agent per cell * 8 days = 0.8 < 1.
        let ode = sir_ode(&experiment(Mobility::WellMixed, 0.10, 0));
        assert_eq!((ode.peak_infected, ode.peak_day), (20, 0));
        assert!(ode.attack_rate < 0.02, "{ode:?}");
    }

    #[test]
    fn ode_attack_rate_matches_the_final_size_equation() {
        // R0 = 0.25 * 1 * 8 = 2. With a tiny initial outbreak, the attack rate z
        // solves z = 1 - exp(-R0 z) (Kermack and McKendrick).
        let r0 = 2.0;
        let mut z = 0.5;
        for _ in 0..100 {
            z = 1.0 - f64::exp(-r0 * z);
        }
        let ode = sir_ode(&experiment(Mobility::WellMixed, 0.25, 0));
        assert!((ode.attack_rate - z).abs() < 0.01, "{ode:?}, z = {z}");
    }

    #[test]
    fn parallel_results_keep_the_job_order() {
        let jobs: Vec<SimParams> = (1..=6)
            .map(|seed| SimParams {
                grid_width: 20,
                grid_height: 20,
                population: 400,
                max_days: 100,
                ..experiment(Mobility::WellMixed, 0.25, seed)
            })
            .collect();
        let sequential: Vec<Summary> = jobs
            .iter()
            .map(|params| {
                run_to_completion(params.clone(), AppThreading::MultiThreaded)
            })
            .collect();
        let parallel = run_parallel(&jobs, 3, AppThreading::MultiThreaded);
        assert_eq!(parallel, sequential);
    }
}
