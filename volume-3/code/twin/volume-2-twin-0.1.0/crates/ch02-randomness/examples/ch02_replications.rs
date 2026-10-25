// harness: headless
//! Comparing stochastic models that cannot agree run for run.
//!
//! Two versions of the chapter's line differ only in how their streams are
//! seeded, so seed 1 means different random inputs in each. The program fixes
//! an equivalence margin, sizes the experiment from a pilot, and tests whether
//! the two versions produce the same throughput within the margin. It then
//! shows that the same test rejects a line that really is different, and how
//! common random numbers sharpen the comparison of two configurations.
//!
//! Run with: `cargo run -p ch02-randomness --example ch02_replications`

use ch02_randomness::line::*;
use ch02_randomness::stats::{Difference, Estimate, replications_needed};

// ANCHOR: plan
/// Decided before any run: two versions within 2 % of throughput lead to the
/// same decisions about this line.
const MARGIN: f64 = 0.02;
/// Level of each one-sided test: the equivalence test uses a 90 % interval.
const ALPHA: f64 = 0.05;
/// Chance of declaring equivalence when the versions really are equivalent.
const POWER: f64 = 0.8;
const PILOT: u64 = 20;
// ANCHOR_END: plan

fn main() {
    let options = RunOptions::default();
    println!(
        "Throughput of 8 h shifts after a 1 h warm-up; margin fixed in advance: \
         +/- {:.0} %\n",
        MARGIN * 100.0
    );

    // ANCHOR: pilot
    let a = |seeds| replicate(Seeding::ForkInLineOrder, demo_line(), seeds, &options);
    let b = |seeds| replicate(Seeding::KeyedOnNames, demo_line(), seeds, &options);
    let (pilot_a, pilot_b) = (a(1001..=1000 + PILOT), b(1001..=1000 + PILOT));
    let sd = pilot_a.sd.max(pilot_b.sd);
    let margin = MARGIN * pilot_a.mean;
    let n = replications_needed(sd, margin, ALPHA, POWER) as u64;
    println!(
        "pilot, {PILOT} replications each: sd {:.2} (A), {:.2} (B) parts/h",
        pilot_a.sd, pilot_b.sd
    );
    println!(
        "replications needed for {:.0} % power: {n} per version\n",
        POWER * 100.0
    );
    // ANCHOR_END: pilot

    // ANCHOR: compare
    let version_a = a(1..=n);
    let version_b = b(1..=n);
    println!("version                  runs  throughput, 95 % CI");
    print_estimate("A  forked in line order", &version_a);
    print_estimate("B  keyed on names", &version_b);
    report(&Difference::welch(&version_a, &version_b), version_a.mean);
    // ANCHOR_END: compare

    let mut worn = demo_line();
    worn[0].params.mean_cycle_s = 55.0;
    let worn_blade = replicate(Seeding::KeyedOnNames, worn, 1..=n, &options);
    print_estimate("\nB  saw cycle 50 -> 55 s", &worn_blade);
    report(&Difference::welch(&version_a, &worn_blade), version_a.mean);

    common_random_numbers(&options, n);
}

/// Runs one replication per seed and estimates the mean throughput.
fn replicate(
    seeding: Seeding,
    stations: Vec<StationSpec>,
    seeds: std::ops::RangeInclusive<u64>,
    options: &RunOptions,
) -> Estimate {
    Estimate::of(&throughputs(seeding, &stations, seeds, options))
}

fn throughputs(
    seeding: Seeding,
    stations: &[StationSpec],
    seeds: std::ops::RangeInclusive<u64>,
    options: &RunOptions,
) -> Vec<f64> {
    let setups: Vec<LineSetup> = seeds
        .map(|run_seed| LineSetup {
            run_seed,
            seeding,
            stations: stations.to_vec(),
        })
        .collect();
    run_replications(&setups, options)
        .iter()
        .map(|result| result.throughput_per_hour)
        .collect()
}

fn print_estimate(label: &str, estimate: &Estimate) {
    println!(
        "{label:<24} {:>4}  {:.2} +/- {:.2}",
        estimate.n,
        estimate.mean,
        estimate.half_width(0.95)
    );
}

// ANCHOR: report
fn report(difference: &Difference, reference: f64) {
    let margin = MARGIN * reference;
    let (low, high) = difference.interval(1.0 - 2.0 * ALPHA);
    println!(
        "difference {:+.2}, 90 % CI ({low:+.2}, {high:+.2}), margin +/- {margin:.2}",
        difference.mean
    );
    let verdict = if difference.equivalent(margin, ALPHA) {
        "yes"
    } else {
        "no"
    };
    println!("equivalent within {:.0} %: {verdict}", MARGIN * 100.0);
}
// ANCHOR_END: report

// ANCHOR: crn
/// A what-if within one version: faster saw repairs (10 -> 6 min). With the
/// same seeds, both configurations see the same cycle times, quality checks
/// and failures; only the repairs differ.
fn common_random_numbers(options: &RunOptions, n: u64) {
    let base = demo_line();
    let mut faster = demo_line();
    faster[0].params.mttr_s = 6.0 * 60.0;

    let before = throughputs(Seeding::KeyedOnNames, &base, 1..=n, options);
    let same_seeds = throughputs(Seeding::KeyedOnNames, &faster, 1..=n, options);
    let new_seeds = throughputs(Seeding::KeyedOnNames, &faster, n + 1..=2 * n, options);

    let gains: Vec<f64> = same_seeds.iter().zip(&before).map(|(f, b)| f - b).collect();
    let paired = Difference::paired(&Estimate::of(&gains));
    let independent =
        Difference::welch(&Estimate::of(&before), &Estimate::of(&new_seeds));

    println!("\nWhat if saw repairs took 6 min instead of 10? ({n} runs each)");
    println!("                   gain, 95 % CI    standard error");
    for (label, difference) in
        [("same seeds", paired), ("independent seeds", independent)]
    {
        let (low, high) = difference.interval(0.95);
        println!(
            "{label:<18} {:+.2} +/- {:.2}   {:.3}",
            difference.mean,
            (high - low) / 2.0,
            difference.se
        );
    }
}
// ANCHOR_END: crn
