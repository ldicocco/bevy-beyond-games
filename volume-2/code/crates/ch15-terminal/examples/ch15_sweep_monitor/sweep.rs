//! The sweep of Volume 1, Chapter 11 (`ch11_parameter_sweep.rs`): forty runs
//! of the epidemic, each in an `App` of its own on a worker thread. New here:
//! every worker reports its progress through a channel, and can be stopped.

use std::fmt::Write as _;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::thread::{Scope, ScopedJoinHandle};
use std::time::Instant;

use bevy::ecs::schedule::SingleThreadedExecutor;
use bevy::prelude::*;
use ch15_terminal::epidemic::{
    EpidemicPlugin, Mobility, SimParams, Summary, TimeSeries, one_day, volume_1_params,
};
use crossbeam_channel::Sender;

pub const INFECTION_PROBABILITIES: [f64; 5] = [0.10, 0.15, 0.20, 0.25, 0.30];
pub const SEEDS: [u64; 4] = [1, 2, 3, 4];
/// A run "took off" if more than this fraction of the population got infected.
const MAJOR_OUTBREAK: f64 = 0.1;

/// Volume 1's forty experiments. `scale` multiplies both sides of the grid
/// by `scale`, and the population by `scale²`: the density stays the same,
/// and every simulated day costs about `scale²` times as much.
pub fn jobs(scale: u16) -> Vec<SimParams> {
    let (side, area) = (i32::from(scale), u32::from(scale).pow(2));
    let mut jobs = Vec::new();
    for mobility in [Mobility::RandomWalk, Mobility::WellMixed] {
        for p in INFECTION_PROBABILITIES {
            for seed in SEEDS {
                let mut params = volume_1_params(mobility, p, seed);
                params.grid_width *= side;
                params.grid_height *= side;
                params.population *= area;
                params.initial_infected *= area;
                jobs.push(params);
            }
        }
    }
    jobs
}

// ANCHOR: progress
/// What a worker reports while it runs: the dashboard's only input.
#[derive(Debug)]
pub enum Progress {
    Started { job: usize, worker: usize },
    Day { job: usize, day: u32, infected: u32 },
    Finished { job: usize, summary: Summary },
}

/// The sending end of the channel, as a resource of the worker's app.
#[derive(Resource)]
struct ProgressSender {
    job: usize,
    sender: Sender<Progress>,
}

/// Runs after each simulated day in the worker's app.
fn report_day(progress: Res<ProgressSender>, series: Res<TimeSeries>) {
    let today = series.today();
    // If the dashboard is gone, there is nobody to tell; keep simulating.
    let _ = progress.sender.send(Progress::Day {
        job: progress.job,
        day: today.day,
        infected: today.infected,
    });
}
// ANCHOR_END: progress

// ANCHOR: run_job
/// One experiment, one `App`, as in Volume 1, plus a progress report every
/// day and a cancellation check between days. Returns `None` if cancelled.
fn run_job(
    job: usize,
    params: SimParams,
    sender: &Sender<Progress>,
    cancel: &AtomicBool,
) -> Option<Summary> {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, EpidemicPlugin { params }))
        .insert_resource(ProgressSender {
            job,
            sender: sender.clone(),
        })
        .add_systems(Update, (one_day, report_day).chain());
    app.finish();
    app.cleanup();
    // All parallelism comes from the workers (Volume 1, Chapter 11).
    for (_label, schedule) in app.world_mut().resource_mut::<Schedules>().iter_mut() {
        schedule.set_executor(SingleThreadedExecutor::new());
    }
    loop {
        app.update();
        if app.should_exit().is_some() {
            break;
        }
        if cancel.load(Ordering::Relaxed) {
            return None;
        }
    }
    Some(app.world().resource::<TimeSeries>().summary())
}
// ANCHOR_END: run_job

// ANCHOR: spawn_workers
/// Starts `workers` threads that take jobs by index until none are left.
/// Each returns the `(index, summary)` pairs it finished.
pub fn spawn_workers<'scope>(
    scope: &'scope Scope<'scope, '_>,
    jobs: &'scope [SimParams],
    workers: usize,
    sender: Sender<Progress>,
    cancel: &'scope AtomicBool,
    next_job: &'scope AtomicUsize,
) -> Vec<ScopedJoinHandle<'scope, Vec<(usize, Summary)>>> {
    (0..workers)
        .map(|worker| {
            let sender = sender.clone();
            scope.spawn(move || {
                let mut finished = Vec::new();
                while !cancel.load(Ordering::Relaxed) {
                    let job = next_job.fetch_add(1, Ordering::Relaxed);
                    let Some(params) = jobs.get(job) else { break };
                    let _ = sender.send(Progress::Started { job, worker });
                    let Some(summary) = run_job(job, params.clone(), &sender, cancel)
                    else {
                        break;
                    };
                    let _ = sender.send(Progress::Finished { job, summary });
                    finished.push((job, summary));
                }
                finished
            })
        })
        .collect()
    // `sender` is dropped here: once every worker has finished and dropped
    // its clone, the channel is disconnected and the receiver knows.
}
// ANCHOR_END: spawn_workers

/// Waits for the workers and puts their results in job order.
pub fn join(
    workers: Vec<ScopedJoinHandle<'_, Vec<(usize, Summary)>>>,
    jobs: usize,
) -> Vec<Option<Summary>> {
    let mut results = vec![None; jobs];
    for worker in workers {
        for (job, summary) in worker.join().expect("a simulation panicked") {
            results[job] = Some(summary);
        }
    }
    results
}

// ANCHOR: report
/// Progress for pipes, files and CI logs: a line whenever a quarter of the
/// runs has finished. Returns when every worker has dropped its sender.
pub fn print_progress(inbox: crossbeam_channel::Receiver<Progress>, total: usize) {
    let started = Instant::now();
    let mut finished: usize = 0;
    for message in inbox {
        if let Progress::Finished { .. } = message {
            finished += 1;
            if finished.is_multiple_of((total / 4).max(1)) || finished == total {
                println!(
                    "{finished:>3} of {total} runs finished after {:.2} s",
                    started.elapsed().as_secs_f64()
                );
            }
        }
    }
}
// ANCHOR_END: report

/// Volume 1's two summary tables, as text no wider than 80 columns: the
/// dashboard shows the same lines that the program prints at the end.
pub fn summary_text(jobs: &[SimParams], results: &[Summary]) -> String {
    let mut out = String::new();
    let per_combination = SEEDS.len();
    let (local, mixed) =
        results.split_at(INFECTION_PROBABILITIES.len() * per_combination);
    let population = jobs[0].population;

    let _ = writeln!(
        out,
        "Local contacts (random walk), mean of {per_combination} seeds, {population} agents:"
    );
    let _ = writeln!(
        out,
        "     p   peak infected   peak day   duration   attack rate (min - max)"
    );
    for (p, runs) in INFECTION_PROBABILITIES
        .iter()
        .zip(local.chunks(per_combination))
    {
        let min = runs.iter().map(|r| r.attack_rate).fold(1.0, f64::min);
        let max = runs.iter().map(|r| r.attack_rate).fold(0.0, f64::max);
        let _ = writeln!(
            out,
            "  {p:.2}   {:>13.0}   {:>8.0}   {:>8.0}   {:>5.1} % ({:.1} - {:.1} %)",
            mean(runs, |r| f64::from(r.peak_infected)),
            mean(runs, |r| f64::from(r.peak_day)),
            mean(runs, |r| f64::from(r.days)),
            100.0 * mean(runs, |r| r.attack_rate),
            100.0 * min,
            100.0 * max,
        );
    }

    let _ = writeln!(out);
    let _ = writeln!(
        out,
        "Well-mixed agents vs. the SIR equations (agents: runs with a major outbreak):"
    );
    let _ = writeln!(
        out,
        "                          peak infected      peak day        attack rate"
    );
    let _ = writeln!(
        out,
        "     p   R0   outbreaks   agents      ODE   agents   ODE   agents      ODE"
    );
    let mixed_jobs = &jobs[INFECTION_PROBABILITIES.len() * per_combination..];
    for ((p, runs), params) in INFECTION_PROBABILITIES
        .iter()
        .zip(mixed.chunks(per_combination))
        .zip(mixed_jobs.iter().step_by(per_combination))
    {
        let ode = sir_ode(params);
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
        let _ = writeln!(
            out,
            "  {p:.2}  {r0:.1}   {:>4} of {}   {:>6}   {:>6}   {:>6}   {:>3}   {:>6}   {:>4.1} %",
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
    out
}

/// Mean of a statistic over the runs of one parameter combination.
fn mean(runs: &[Summary], stat: impl Fn(&Summary) -> f64) -> f64 {
    runs.iter().map(stat).sum::<f64>() / runs.len() as f64
}

/// The deterministic SIR model for a well-mixed population, integrated with
/// classic Runge-Kutta (RK4), 100 steps per day (Volume 1, Chapter 11).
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn forty_jobs_and_the_scale() {
        let jobs = jobs(2);
        assert_eq!(jobs.len(), 40);
        assert_eq!(jobs[0].mobility, Mobility::RandomWalk);
        assert_eq!(jobs[20].mobility, Mobility::WellMixed);
        assert_eq!((jobs[5].infection_probability, jobs[5].seed), (0.15, 2));
        // Twice as wide, four times as many agents: the same density.
        assert_eq!((jobs[0].grid_width, jobs[0].grid_height), (200, 200));
        assert_eq!((jobs[0].population, jobs[0].initial_infected), (40_000, 80));
    }

    /// The equations' columns of the summary table (Volume 1, Chapter 11).
    #[test]
    fn the_sir_equations_give_volume_1s_numbers() {
        let ode = |p| sir_ode(&volume_1_params(Mobility::WellMixed, p, 1));
        let below_threshold = ode(0.10);
        assert_eq!(
            (below_threshold.peak_infected, below_threshold.peak_day),
            (20, 0)
        );
        assert_eq!(format!("{:.1}", 100.0 * below_threshold.attack_rate), "1.0");
        let epidemic = ode(0.25);
        assert_eq!((epidemic.peak_infected, epidemic.peak_day), (1544, 48));
        assert_eq!(format!("{:.1}", 100.0 * epidemic.attack_rate), "79.7");
    }

    /// The tables fit the dashboard's 80 columns, and a combination whose
    /// runs all died out shows dashes where the means of the outbreaks go.
    #[test]
    fn the_summary_fits_80_columns_and_skips_runs_that_died_out() {
        let jobs = jobs(1);
        // At p = 0.10 every run dies out; at the others, half the agents
        // get infected.
        let attack_rate = |p: f64| if p < 0.15 { 0.01 } else { 0.5 };
        let results: Vec<Summary> = (jobs.iter())
            .map(|job| Summary {
                days: 120,
                peak_infected: 300,
                peak_day: 40,
                attack_rate: attack_rate(job.infection_probability),
            })
            .collect();
        let text = summary_text(&jobs, &results);
        assert_eq!(text.lines().count(), 16);
        let fits = text.lines().all(|line| line.chars().count() <= 80);
        assert!(fits, "{text}");
        // The equations' columns still have their numbers.
        let row = |p: &str| text.lines().find(|line| line.starts_with(p)).unwrap();
        assert_eq!(
            row("  0.10  0.8"),
            "  0.10  0.8      0 of 4        -       20        -     0        -    1.0 %"
        );
        assert_eq!(
            row("  0.25  2.0"),
            "  0.25  2.0      4 of 4      300     1544       40    48   50.0 %   79.7 %"
        );
    }
}
