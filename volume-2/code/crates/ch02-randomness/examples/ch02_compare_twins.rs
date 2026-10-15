// harness: headless
//! Version 2 of the twin against Volume 1's twin, compared statistically.
//!
//! The two twins model the same line but draw their random numbers
//! differently, so they cannot agree run for run. This program runs
//! replications of version 2 (`twin2-core`) and reads replications of Volume
//! 1's `twin-headless` from a CSV file that Volume 1's binary wrote
//! (`scripts/volume1_runs.sh`), so nothing here links Volume 1's code. Both are
//! measured by the same code, from the same hourly rows, and compared with
//! Welch's interval and an equivalence test against margins fixed in advance.
//!
//! Run with: `cargo run -p ch02-randomness --example ch02_compare_twins`

use std::collections::BTreeMap;
use std::ops::RangeInclusive;
use std::sync::atomic::{AtomicUsize, Ordering};

use bevy::ecs::schedule::{ScheduleLabel, SingleThreadedExecutor};
use bevy::prelude::*;
use bevy::state::app::StatesPlugin;
use bevy::time::TimeUpdateStrategy;
use ch02_randomness::stats::{Difference, Estimate, replications_needed};
use twin2_core::prelude::*;

// ANCHOR: plan
/// Each replication: a warm-up that is discarded, then one shift.
const WARMUP_HOURS: usize = 1;
const HOURS: usize = 8;
/// Seeds of the pilot; the main experiment uses seeds 1, 2, 3, ...
const PILOT: RangeInclusive<u64> = 1001..=1020;
const ALPHA: f64 = 0.05;
const POWER: f64 = 0.8;

/// The key figures and their margins, fixed before any run.
const FIGURES: [(&str, f64); 3] = [
    ("throughput, parts/h", 0.02),
    ("lead time, min", 0.05),
    ("WIP, parts", 0.05),
];
// ANCHOR_END: plan

/// One hour of a run, as both twins write their history.
struct HourRow {
    good: u64,
    wip: f64,
    avg_lead_time_min: f64,
}

// ANCHOR: measure
/// The key figures of one replication, measured over the hours after the
/// warm-up: throughput, the average lead time of the parts completed in
/// those hours, and the average of the hourly WIP snapshots.
fn measure(rows: &[HourRow]) -> [f64; 3] {
    let (start, end) = (WARMUP_HOURS, WARMUP_HOURS + HOURS);
    let window = &rows[start..end];
    let completed = |hours: usize| rows[..hours].iter().map(|r| r.good).sum::<u64>();
    // The history holds the average lead time since the start of the run;
    // the average times the number of parts gives the sum of lead times.
    let lead_time_sum = |hours: usize| match hours {
        0 => 0.0,
        _ => rows[hours - 1].avg_lead_time_min * completed(hours) as f64,
    };
    let parts = (completed(end) - completed(start)) as f64;
    [
        parts / HOURS as f64,
        (lead_time_sum(end) - lead_time_sum(start)) / parts,
        window.iter().map(|r| r.wip).sum::<f64>() / HOURS as f64,
    ]
}
// ANCHOR_END: measure

// ANCHOR: version2
/// One replication of version 2: the demo line with the given run seed,
/// driven like the headless binary, one simulated hour per update.
fn run_version_2(seed: u64) -> Vec<HourRow> {
    let mut app = App::new();
    let config = LineConfig { seed, ..default() };
    app.add_plugins((
        MinimalPlugins,
        StatesPlugin,
        TwinCorePlugin {
            config: Some(config),
        },
    ));
    let steps_per_update = 7200;
    app.insert_resource(TimeUpdateStrategy::FixedTimesteps(steps_per_update));
    let step = app.world().resource::<Time<Fixed>>().timestep();
    app.world_mut()
        .resource_mut::<Time<Virtual>>()
        .set_max_delta(step * steps_per_update);
    // One thread for each of the five fixed schedules: replications run on
    // worker threads already.
    for label in [
        FixedFirst.intern(),
        FixedPreUpdate.intern(),
        FixedUpdate.intern(),
        FixedPostUpdate.intern(),
        FixedLast.intern(),
    ] {
        app.edit_schedule(label, |schedule| {
            schedule.set_executor(SingleThreadedExecutor::new());
        });
    }
    app.finish();
    app.cleanup();
    let target_s = ((WARMUP_HOURS + HOURS) * 3600) as f64;
    while app.world().resource::<LineKpis>().sim_seconds < target_s {
        app.update();
    }
    // The same two decimals as the CSV file of Volume 1's binary.
    let rounded = |value: f64| format!("{value:.2}").parse::<f64>().unwrap();
    app.world()
        .resource::<KpiHistory>()
        .hours
        .iter()
        .map(|row| HourRow {
            good: row.good_in_hour,
            wip: row.wip as f64,
            avg_lead_time_min: rounded(row.avg_lead_time_min),
        })
        .collect()
}
// ANCHOR_END: version2

/// Volume 1's runs: `seed,hour,good_in_hour,scrapped_in_hour,wip,
/// avg_lead_time_min`, the rows of each seed in hour order.
fn read_volume_1(text: &str) -> BTreeMap<u64, Vec<HourRow>> {
    let mut runs: BTreeMap<u64, Vec<HourRow>> = BTreeMap::new();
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

/// Runs `job` for every seed on worker threads; results in seed order.
fn replicate(seeds: Vec<u64>, job: fn(u64) -> Vec<HourRow>) -> Vec<[f64; 3]> {
    let workers = std::thread::available_parallelism().map_or(4, |n| n.get());
    let next = AtomicUsize::new(0);
    let mut results = vec![[0.0; 3]; seeds.len()];
    std::thread::scope(|scope| {
        let handles: Vec<_> = (0..workers)
            .map(|_| {
                scope.spawn(|| {
                    let mut done = Vec::new();
                    while let Some(&seed) =
                        seeds.get(next.fetch_add(1, Ordering::Relaxed))
                    {
                        done.push((seed, measure(&job(seed))));
                    }
                    done
                })
            })
            .collect();
        for handle in handles {
            for (seed, figures) in handle.join().expect("a worker panicked") {
                let index = seeds.iter().position(|&s| s == seed).unwrap();
                results[index] = figures;
            }
        }
    });
    results
}

/// One `Estimate` per key figure.
fn estimates(replications: &[[f64; 3]]) -> [Estimate; 3] {
    std::array::from_fn(|figure| {
        let values: Vec<f64> = replications.iter().map(|r| r[figure]).collect();
        Estimate::of(&values)
    })
}

fn main() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/assets/volume1_twin_runs.csv");
    let text = std::fs::read_to_string(path).expect("Volume 1's runs (see scripts/)");
    let runs_1 = read_volume_1(&text);
    let measured = |seeds: RangeInclusive<u64>| -> Vec<[f64; 3]> {
        seeds.map(|seed| measure(&runs_1[&seed])).collect()
    };
    println!("Version 2 of the twin against Volume 1's twin, demo line");
    println!("each replication: {HOURS} h after a {WARMUP_HOURS} h warm-up");
    let margins: Vec<String> = FIGURES
        .iter()
        .map(|(name, margin)| format!("{} {:.0} %", short(name), margin * 100.0))
        .collect();
    println!("margins fixed in advance: {}\n", margins.join(", "));

    // ANCHOR: pilot
    let pilot_1 = estimates(&measured(PILOT));
    let pilot_2 = estimates(&replicate(PILOT.collect(), run_version_2));
    let needed: Vec<usize> = (0..3)
        .map(|f| {
            let sd = pilot_1[f].sd.max(pilot_2[f].sd);
            replications_needed(sd, FIGURES[f].1 * pilot_1[f].mean, ALPHA, POWER)
        })
        .collect();
    let n = *needed.iter().max().unwrap() as u64;
    println!(
        "pilot, {} replications each; replications needed for {:.0} % power:",
        PILOT.count(),
        POWER * 100.0
    );
    let per_figure: Vec<String> = FIGURES
        .iter()
        .zip(&needed)
        .map(|((name, _), n)| format!("{} {n}", short(name)))
        .collect();
    println!("  {} -> {n} per model\n", per_figure.join(", "));
    // ANCHOR_END: pilot

    // ANCHOR: compare
    let available = (1..=n).take_while(|seed| runs_1.contains_key(seed)).count();
    if (available as u64) < n {
        println!("note: the file holds {available} runs; regenerate it for {n}\n");
    }
    let n = n.min(available as u64);
    let volume_1 = estimates(&measured(1..=n));
    let version_2 = estimates(&replicate((1..=n).collect(), run_version_2));
    let mut all = true;
    for (f, (name, margin)) in FIGURES.iter().enumerate() {
        let difference = Difference::welch(&volume_1[f], &version_2[f]);
        let margin = margin * volume_1[f].mean;
        let (low, high) = difference.interval(1.0 - 2.0 * ALPHA);
        let equivalent = difference.equivalent(margin, ALPHA);
        all &= equivalent;
        println!(
            "{name:<20}  Volume 1 {:.2} +/- {:.2}   version 2 {:.2} +/- {:.2}",
            volume_1[f].mean,
            volume_1[f].half_width(0.95),
            version_2[f].mean,
            version_2[f].half_width(0.95),
        );
        let verdict = if equivalent {
            "equivalent"
        } else {
            "not shown"
        };
        println!(
            "  difference {:+.2}, 90 % CI ({low:+.2}, {high:+.2}), margin +/- {margin:.2}: \
             {verdict}",
            difference.mean
        );
    }
    let verdict = if all { "yes" } else { "no" };
    println!("\n{n} replications each; equivalent on every figure: {verdict}");
    // ANCHOR_END: compare
}

/// The name of a figure without its unit.
fn short(name: &str) -> &str {
    name.split(',').next().unwrap_or(name)
}
