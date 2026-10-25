// harness: headless timeout=300 args="versions"
//! The twin checked against Volume 1's twin and against itself (Volume 2,
//! Chapter 20).
//!
//! - `versions`: Chapter 2's comparison with Volume 1's twin, on the complete
//!   twin as `twin2-headless` runs it: the plant from its files, its rules and
//!   its signals. Volume 1's runs come from Chapter 2's CSV file, written by
//!   Volume 1's own binary (`ch02-randomness/scripts/volume1_runs.sh`), so
//!   nothing here links Volume 1's code. The pilot also checks that the
//!   complete twin gives, seed for seed, the hourly rows of `twin2-core`
//!   alone, the version 2 that Chapter 2 compared.
//! - `modes`: the discrete mode against the physical one (Chapters 7 to 11),
//!   with the same seeds in both, so the comparison is paired: a pilot sizes
//!   the experiment, and the physical runs go one after another.
//!
//! Both use the same key figures and margins, fixed before any run, Welch's
//! or the paired interval, and an equivalence test (Chapter 2).
//!
//! Run with: `cargo run -p twin2-app --bin twin2-compare -- versions`
//!           `cargo run -p twin2-app --bin twin2-compare -- modes`
//! Options:  `--plant P` (default `line1`); `versions`: `--volume-1 FILE`;
//!           `modes`: `--pilot N` pairs (default 8), `--max-pairs N`
//!           (default 30), `--hours H` measured after `--warmup-hours W`
//!           (default 8 after 1)

use std::ops::RangeInclusive;
use std::path::PathBuf;
use std::time::Instant;

use twin2_app::compare::{
    FIGURES, HourRow, Replication, Window, pairs_needed, read_volume_1, replicate,
    rounded, run_core, run_twin, short,
};
use twin2_app::stats::{Difference, Estimate, replications_needed};

const ALPHA: f64 = 0.05;
const POWER: f64 = 0.8;
/// Chapter 2's experiment: a shift after an hour of warm-up, and its pilot.
const VERSIONS: Window = Window {
    warmup_hours: 1,
    hours: 8,
};
const PILOT_SEEDS: RangeInclusive<u64> = 1001..=1020;

struct Options {
    command: String,
    plant: String,
    volume_1: PathBuf,
    pilot: u64,
    max_pairs: u64,
    window: Window,
}

fn options() -> Options {
    let mut args = std::env::args().skip(1);
    let mut options = Options {
        command: args.next().unwrap_or_default(),
        plant: "line1".into(),
        volume_1: PathBuf::from(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../ch02-randomness/assets/volume1_twin_runs.csv"
        )),
        pilot: 8,
        max_pairs: 30,
        window: VERSIONS,
    };
    while let Some(flag) = args.next() {
        let value = args
            .next()
            .unwrap_or_else(|| panic!("{flag} needs a value"));
        let number = || value.parse().unwrap_or_else(|_| panic!("{flag}: a number"));
        match flag.as_str() {
            "--plant" => options.plant = value,
            "--volume-1" => options.volume_1 = PathBuf::from(value),
            "--pilot" => options.pilot = number(),
            "--max-pairs" => options.max_pairs = number(),
            "--hours" => options.window.hours = number() as usize,
            "--warmup-hours" => options.window.warmup_hours = number() as usize,
            _ => panic!("unknown option {flag}"),
        }
    }
    options
}

fn main() {
    let options = options();
    match options.command.as_str() {
        "versions" => versions(&options),
        "modes" => modes(&options),
        _ => {
            eprintln!("usage: twin2-compare versions|modes [options]");
            std::process::exit(2);
        }
    }
}

/// One `Estimate` per key figure.
fn estimates(replications: &[[f64; 3]]) -> [Estimate; 3] {
    std::array::from_fn(|figure| {
        let values: Vec<f64> = replications.iter().map(|r| r[figure]).collect();
        Estimate::of(&values)
    })
}

fn print_margins() {
    let margins: Vec<String> = FIGURES
        .iter()
        .map(|(name, margin)| format!("{} {:.0} %", short(name), margin * 100.0))
        .collect();
    println!("margins fixed in advance: {}\n", margins.join(", "));
}

fn versions(options: &Options) {
    let text = std::fs::read_to_string(&options.volume_1)
        .unwrap_or_else(|e| panic!("{}: {e}", options.volume_1.display()));
    let runs_1 = read_volume_1(&text);
    let window = VERSIONS;
    let hours = window.total_hours();
    let measured = |seeds: &[u64]| -> Vec<[f64; 3]> {
        seeds
            .iter()
            .map(|seed| window.measure(&runs_1[seed]))
            .collect()
    };
    // The complete twin, its rows rounded as Volume 1's CSV file rounds them.
    let twin = |seeds: &[u64]| -> Vec<Vec<HourRow>> {
        replicate(seeds, |seed| {
            run_twin(&options.plant, seed, hours, false).rows
        })
    };
    println!(
        "Version 2 of the twin against Volume 1's twin, plant {}",
        options.plant
    );
    println!(
        "each replication: {} h after a {} h warm-up",
        window.hours, window.warmup_hours
    );
    print_margins();

    // ANCHOR: identity
    let pilot: Vec<u64> = PILOT_SEEDS.collect();
    let pilot_twin = twin(&pilot);
    let pilot_core = replicate(&pilot, |seed| run_core(seed, hours));
    let same = pilot_twin
        .iter()
        .zip(&pilot_core)
        .filter(|(a, b)| a == b)
        .count();
    println!(
        "pilot seeds where the complete twin and twin2-core alone give the same \
         hourly rows: {same} of {}",
        pilot.len()
    );
    // ANCHOR_END: identity
    let pilot_1 = estimates(&measured(&pilot));
    let measure_2 = |runs: &[Vec<HourRow>]| -> Vec<[f64; 3]> {
        runs.iter()
            .map(|rows| window.measure(&rounded(rows)))
            .collect()
    };
    let pilot_2 = estimates(&measure_2(&pilot_twin));
    let needed: Vec<usize> = (0..3)
        .map(|f| {
            let sd = pilot_1[f].sd.max(pilot_2[f].sd);
            replications_needed(sd, FIGURES[f].1 * pilot_1[f].mean, ALPHA, POWER)
        })
        .collect();
    let n = *needed.iter().max().unwrap() as u64;
    let per_figure: Vec<String> = FIGURES
        .iter()
        .zip(&needed)
        .map(|((name, _), n)| format!("{} {n}", short(name)))
        .collect();
    println!(
        "pilot, {} replications each; replications needed for {:.0} % power:",
        pilot.len(),
        POWER * 100.0
    );
    println!("  {} -> {n} per model\n", per_figure.join(", "));

    let available = (1..=n).take_while(|seed| runs_1.contains_key(seed)).count();
    if (available as u64) < n {
        println!("note: the file holds {available} runs; regenerate it for {n}\n");
    }
    let seeds: Vec<u64> = (1..=n.min(available as u64)).collect();
    let started = Instant::now();
    let volume_1 = estimates(&measured(&seeds));
    let version_2 = estimates(&measure_2(&twin(&seeds)));
    let mut all = true;
    for (f, (name, margin)) in FIGURES.iter().enumerate() {
        println!(
            "{name:<20}  Volume 1 {:.2} +/- {:.2}   version 2 {:.2} +/- {:.2}",
            volume_1[f].mean,
            volume_1[f].half_width(0.95),
            version_2[f].mean,
            version_2[f].half_width(0.95),
        );
        let difference = Difference::welch(&volume_1[f], &version_2[f]);
        all &= report(difference, margin * volume_1[f].mean);
    }
    let verdict = if all { "yes" } else { "no" };
    println!(
        "\n{} replications each, version 2's in {:.1} s on worker threads; \
         equivalent on every figure: {verdict}",
        seeds.len(),
        started.elapsed().as_secs_f64()
    );
}

/// Prints one figure's difference and whether it is inside the margin.
fn report(difference: Difference, margin: f64) -> bool {
    let (low, high) = difference.interval(1.0 - 2.0 * ALPHA);
    let equivalent = difference.equivalent(margin, ALPHA);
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
    equivalent
}

fn modes(options: &Options) {
    let window = options.window;
    let hours = window.total_hours();
    let plant = options.plant.as_str();
    println!("The discrete mode against the physical mode, plant {plant}");
    println!(
        "each replication: {} h after a {} h warm-up, the same seed in both modes",
        window.hours, window.warmup_hours
    );
    print_margins();

    // ANCHOR: run_pairs
    // Discrete runs side by side; physical ones in turn (Chapter 11).
    let run_pairs = |seeds: &[u64]| -> Vec<(Replication, Replication)> {
        let discrete = replicate(seeds, |seed| run_twin(plant, seed, hours, false));
        let physical = seeds.iter().map(|&seed| {
            let run = run_twin(plant, seed, hours, true);
            eprintln!("physical, seed {seed}: {:.0} s", run.wall_s);
            run
        });
        discrete.into_iter().zip(physical).collect()
    };
    // ANCHOR_END: run_pairs
    let mut pairs = run_pairs(&(1..=options.pilot).collect::<Vec<_>>());
    // ANCHOR: differences
    let differences = |pairs: &[(Replication, Replication)]| -> Vec<[f64; 3]> {
        pairs
            .iter()
            .map(|(d, p)| {
                let (d, p) = (window.measure(&d.rows), window.measure(&p.rows));
                std::array::from_fn(|f| p[f] - d[f])
            })
            .collect()
    };
    // ANCHOR_END: differences
    let discrete_means = |pairs: &[(Replication, Replication)]| -> [f64; 3] {
        let figures: Vec<[f64; 3]> =
            pairs.iter().map(|(d, _)| window.measure(&d.rows)).collect();
        estimates(&figures).map(|e| e.mean)
    };
    let pilot = estimates(&differences(&pairs));
    let means = discrete_means(&pairs);
    let needed: Vec<usize> = (0..3)
        .map(|f| pairs_needed(pilot[f].sd, FIGURES[f].1 * means[f], ALPHA, POWER))
        .collect();
    let n =
        (*needed.iter().max().unwrap() as u64).clamp(options.pilot, options.max_pairs);
    let per_figure: Vec<String> = FIGURES
        .iter()
        .zip(&needed)
        .map(|((name, _), n)| format!("{} {n}", short(name)))
        .collect();
    println!(
        "pilot, {} pairs; pairs needed for {:.0} % power:",
        options.pilot,
        POWER * 100.0
    );
    println!("  {} -> {n} pairs\n", per_figure.join(", "));
    if n > options.pilot {
        pairs.extend(run_pairs(&(options.pilot + 1..=n).collect::<Vec<_>>()));
    }

    let differences = estimates(&differences(&pairs));
    let means = discrete_means(&pairs);
    let mut all = true;
    for (f, (name, margin)) in FIGURES.iter().enumerate() {
        println!(
            "{name:<20}  discrete {:.2}   physical {:.2}",
            means[f],
            means[f] + differences[f].mean
        );
        all &= report(Difference::paired(&differences[f]), margin * means[f]);
    }
    let mean = |values: Vec<f64>| values.iter().sum::<f64>() / values.len() as f64;
    let little = |pick: fn(&(Replication, Replication)) -> &Replication| {
        let runs: Vec<&Replication> = pairs.iter().map(pick).collect();
        (
            mean(runs.iter().map(|r| r.little.0).collect()),
            mean(runs.iter().map(|r| r.little.1).collect()),
            mean(runs.iter().map(|r| r.wall_s).collect()),
        )
    };
    let (discrete, physical) = (little(|p| &p.0), little(|p| &p.1));
    println!(
        "\nLittle's law, mean of {} runs: discrete L = {:.2}, lambda * W = {:.2}; \
         physical L = {:.2}, lambda * W = {:.2}",
        pairs.len(),
        discrete.0,
        discrete.1,
        physical.0,
        physical.1
    );
    // ANCHOR: same_rows
    // To the two decimals of the hourly CSV file that `twin2-headless` writes.
    let same = pairs
        .iter()
        .filter(|(d, p)| rounded(&d.rows) == rounded(&p.rows))
        .count();
    println!(
        "pairs whose hourly rows are the same in both modes: {same} of {}",
        pairs.len()
    );
    // ANCHOR_END: same_rows
    let verdict = if all { "yes" } else { "no" };
    println!(
        "wall time per replication: discrete {:.1} s (side by side), physical {:.0} s \
         (one at a time)\n{} pairs; equivalent on every figure: {verdict}",
        discrete.2,
        physical.2,
        pairs.len()
    );
}
