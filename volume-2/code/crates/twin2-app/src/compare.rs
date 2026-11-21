//! The twin's own validation (Volume 2, Chapter 20): replications of the
//! complete twin, measured the way Volume 2, Chapter 2 measures them, for
//! `twin2-compare`. A replication is the plant loaded from its files, as
//! `twin2-headless` loads it, run with one seed in the discrete or the
//! physical mode; what counts is its hourly history after a warm-up.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicUsize, Ordering};

use bevy::prelude::*;
use bevy::state::app::StatesPlugin;
use bevy::time::TimeUpdateStrategy;
use twin2_control::prelude::*;
use twin2_core::prelude::*;
use twin2_scenarios::prelude::*;

use crate::stats::normal_quantile;
use crate::{add_physics, load_plant};

/// Fixed steps per `app.update()`, as in `twin2-headless`: an hour of the
/// discrete mode's half-second ticks.
const STEPS_PER_UPDATE: u32 = 7200;

// ANCHOR: figures
/// The key figures and their margins, fixed before any run: the same for
/// both comparisons. Relative to the reference's mean (Volume 1's twin, or
/// the discrete mode).
pub const FIGURES: [(&str, f64); 3] = [
    ("throughput, parts/h", 0.02),
    ("lead time, min", 0.05),
    ("WIP, parts", 0.05),
];
// ANCHOR_END: figures

/// One hour of a run, as both versions of the twin write their history.
#[derive(Clone, Debug, PartialEq)]
pub struct HourRow {
    pub good: u64,
    pub wip: f64,
    pub avg_lead_time_min: f64,
}

/// What a replication is: how long it warms up and how long it is measured.
#[derive(Clone, Copy, Debug)]
pub struct Window {
    pub warmup_hours: usize,
    pub hours: usize,
}

impl Window {
    pub fn total_hours(&self) -> f64 {
        (self.warmup_hours + self.hours) as f64
    }

    /// The key figures of one replication, measured over the hours after the
    /// warm-up: throughput, the average lead time of the parts completed in
    /// those hours, and the average of the hourly WIP snapshots. Chapter 2's
    /// `measure`, with the window as a parameter.
    pub fn measure(&self, rows: &[HourRow]) -> [f64; 3] {
        let (start, end) = (self.warmup_hours, self.warmup_hours + self.hours);
        assert!(
            rows.len() >= end,
            "{} hourly rows, {end} needed",
            rows.len()
        );
        let window = &rows[start..end];
        let completed =
            |hours: usize| rows[..hours].iter().map(|r| r.good).sum::<u64>();
        // The history holds the average lead time since the start of the run;
        // the average times the number of parts gives the sum of lead times.
        let lead_time_sum = |hours: usize| match hours {
            0 => 0.0,
            _ => rows[hours - 1].avg_lead_time_min * completed(hours) as f64,
        };
        let parts = (completed(end) - completed(start)) as f64;
        [
            parts / self.hours as f64,
            (lead_time_sum(end) - lead_time_sum(start)) / parts,
            window.iter().map(|r| r.wip).sum::<f64>() / self.hours as f64,
        ]
    }
}

/// What one replication returns: its hourly rows, Little's law's two sides
/// at its end, and how long it took.
#[derive(Clone, Debug)]
pub struct Replication {
    pub rows: Vec<HourRow>,
    /// The average WIP, L, and the departure rate times the average time in
    /// the line, lambda * W, over the whole run (Volume 1, Chapter 27).
    pub little: (f64, f64),
    pub wall_s: f64,
}

// ANCHOR: run_twin
/// One replication of the complete twin: the plant from its files with
/// `seed`, the stations' rules, and the physical mode if asked for, built as
/// `twin2-headless` builds its batch runs, without the dashboard.
pub fn run_twin(plant: &str, seed: u64, hours: f64, physical: bool) -> Replication {
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        AssetPlugin {
            watch_for_changes_override: Some(false),
            ..default()
        },
        StatesPlugin,
        TwinCorePlugin::default(),
        TwinScenariosPlugin {
            plant: plant.to_string(),
            seed: Some(seed),
        },
        TwinControlPlugin,
    ));
    add_physics(&mut app, physical).expect("a build with the physical mode");
    app.insert_resource(TimeUpdateStrategy::FixedTimesteps(STEPS_PER_UPDATE));
    app.finish();
    app.cleanup();
    if let Err(errors) = load_plant(&mut app) {
        panic!("plant {plant}: {}", errors.join("; "));
    }
    // The step is the line file's (the physical mode's is 1/64 s).
    let step = app.world().resource::<Time<Fixed>>().timestep();
    app.world_mut()
        .resource_mut::<Time<Virtual>>()
        .set_max_delta(step * STEPS_PER_UPDATE);
    let started = std::time::Instant::now();
    while run_time_s(app.world()) < hours * 3600.0 {
        app.update();
    }
    let wall_s = started.elapsed().as_secs_f64();
    let world = app.world();
    let kpis = line_state::<LineKpis>(world);
    let little = (kpis.avg_wip, kpis.departed_time_sum_s / kpis.sim_seconds);
    let rows = hour_rows(line_state::<KpiHistory>(world));
    Replication {
        rows,
        little,
        wall_s,
    }
}
// ANCHOR_END: run_twin

/// Chapter 2's version 2: `twin2-core` alone, with the demo line built in
/// code (`LineConfig::default()`), and no files, rules or signals of the
/// plant. The complete twin must give the same rows for the same seed.
pub fn run_core(seed: u64, hours: f64) -> Vec<HourRow> {
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        StatesPlugin,
        TwinCorePlugin {
            config: Some(LineConfig { seed, ..default() }),
            ..default()
        },
    ));
    app.insert_resource(TimeUpdateStrategy::FixedTimesteps(STEPS_PER_UPDATE));
    let step = app.world().resource::<Time<Fixed>>().timestep();
    app.world_mut()
        .resource_mut::<Time<Virtual>>()
        .set_max_delta(step * STEPS_PER_UPDATE);
    app.finish();
    app.cleanup();
    while run_time_s(app.world()) < hours * 3600.0 {
        app.update();
    }
    hour_rows(line_state::<KpiHistory>(app.world()))
}

/// The hourly history of a run as the rows both versions write.
fn hour_rows(history: &KpiHistory) -> Vec<HourRow> {
    history
        .hours
        .iter()
        .map(|row| HourRow {
            good: row.good_in_hour,
            wip: row.wip as f64,
            avg_lead_time_min: row.avg_lead_time_min,
        })
        .collect()
}

/// Volume 1's runs: `seed,hour,good_in_hour,scrapped_in_hour,wip,
/// avg_lead_time_min`, the rows of each seed in hour order, as Chapter 2's
/// script collects them from Volume 1's `twin-headless`.
pub fn read_volume_1(text: &str) -> BTreeMap<u64, Vec<HourRow>> {
    let mut runs: BTreeMap<u64, Vec<HourRow>> = default();
    for line in text.lines().skip(1) {
        let fields: Vec<&str> = line.split(',').collect();
        let seed = fields[0].parse().expect("a seed");
        runs.entry(seed).or_default().push(HourRow {
            good: fields[2].parse().expect("good parts"),
            wip: fields[4].parse().expect("WIP"),
            avg_lead_time_min: fields[5].parse().expect("lead time"),
        });
    }
    runs
}

/// The same two decimals as the CSV file of Volume 1's binary, so that both
/// versions are measured from rows of the same precision.
pub fn rounded(rows: &[HourRow]) -> Vec<HourRow> {
    let round = |value: f64| format!("{value:.2}").parse::<f64>().unwrap();
    rows.iter()
        .map(|row| HourRow {
            avg_lead_time_min: round(row.avg_lead_time_min),
            ..row.clone()
        })
        .collect()
}

/// Runs `job` for every seed on worker threads; results in seed order.
/// For the discrete mode only: physical runs share Avian's compute pool, and
/// run one after another (Volume 2, Chapter 11).
pub fn replicate<T: Send>(seeds: &[u64], job: impl Fn(u64) -> T + Sync) -> Vec<T> {
    let workers = std::thread::available_parallelism().map_or(4, |n| n.get());
    let next = AtomicUsize::new(0);
    let mut results: Vec<(usize, T)> = std::thread::scope(|scope| {
        let handles: Vec<_> = (0..workers)
            .map(|_| {
                scope.spawn(|| {
                    let mut done = Vec::new();
                    loop {
                        let index = next.fetch_add(1, Ordering::Relaxed);
                        let Some(&seed) = seeds.get(index) else {
                            break done;
                        };
                        done.push((index, job(seed)));
                    }
                })
            })
            .collect();
        handles
            .into_iter()
            .flat_map(|handle| handle.join().expect("a worker panicked"))
            .collect()
    });
    results.sort_by_key(|(index, _)| *index);
    results.into_iter().map(|(_, result)| result).collect()
}

// ANCHOR: pairs_needed
/// Pairs for an equivalence test on paired replications (the same seeds in
/// both models), when the true difference is zero and the differences have
/// standard deviation `sd`: Chapter 2's `replications_needed` without its
/// factor 2, because one sample of differences replaces two samples.
pub fn pairs_needed(sd: f64, margin: f64, alpha: f64, power: f64) -> usize {
    let z = normal_quantile(1.0 - alpha) + normal_quantile(0.5 + power / 2.0);
    ((z * sd / margin).powi(2)).ceil() as usize
}
// ANCHOR_END: pairs_needed

/// The name of a figure without its unit.
pub fn short(name: &str) -> &str {
    name.split(',').next().unwrap_or(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_are_rounded_to_the_csv_files_two_decimals() {
        let rows = [HourRow {
            good: 52,
            wip: 11.0,
            avg_lead_time_min: 13.456,
        }];
        let rounded = rounded(&rows);
        assert_eq!(rounded[0].avg_lead_time_min, 13.46);
        assert_eq!((rounded[0].good, rounded[0].wip), (52, 11.0));
    }

    #[test]
    fn replications_come_back_in_seed_order() {
        let seeds: Vec<u64> = (1..=50).rev().collect();
        let results = replicate(&seeds, |seed| seed * 10);
        assert_eq!(results, seeds.iter().map(|s| s * 10).collect::<Vec<_>>());
    }

    #[test]
    fn a_figure_is_named_without_its_unit() {
        let names: Vec<&str> = FIGURES.iter().map(|(name, _)| short(name)).collect();
        assert_eq!(names, ["throughput", "lead time", "WIP"]);
        assert_eq!(short("no unit"), "no unit");
    }

    #[test]
    fn the_history_becomes_rows_of_good_parts_wip_and_lead_time() {
        let history = KpiHistory {
            hours: vec![HourlyKpis {
                hour: 1,
                good_in_hour: 50,
                scrapped_in_hour: 1,
                wip: 12,
                throughput_per_hour: 50.0,
                avg_lead_time_min: 14.25,
                line_oee: 0.6,
            }],
        };
        let expected = HourRow {
            good: 50,
            wip: 12.0,
            avg_lead_time_min: 14.25,
        };
        assert_eq!(hour_rows(&history), [expected]);
    }
}
