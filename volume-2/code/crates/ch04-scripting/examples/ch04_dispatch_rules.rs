// harness: headless timeout=120
//! Dispatching rules in Lua: three mills feed one shared measuring machine
//! (a CMM), and a rule decides which waiting part it measures next.
//!
//! Every rule runs on the same seeds (common random numbers, Chapter 2): the
//! same parts arrive at the same times in every run, and only the order of
//! measuring differs. The built-in first-in-first-out rule runs too, as the
//! reference that the Lua version must match exactly.
//!
//! Demonstrates: rules as Lua scripts loaded as assets, a script as a
//! controller, paired comparisons of rules.
//!
//! Run with: `cargo run -p ch04-scripting --example ch04_dispatch_rules`

use ch02_randomness::stats::{Difference, Estimate};
use ch04_scripting::batch::parallel_map;
use ch04_scripting::control::{Dispatch, first_in_first_out};
use ch04_scripting::host::Rule;
use ch04_scripting::shop::{ShopResult, ShopSetup, run_shop};

// ANCHOR: plan
/// Eight-hour shifts after a one-hour warm-up, on seeds 1 to 40.
const SHIFTS: u64 = 40;

fn rules() -> Vec<Rule<Dispatch>> {
    vec![
        Rule::Builtin("FIFO, built in", first_in_first_out),
        Rule::Script("rules/fifo.lua".to_string()),
        Rule::Script("rules/spt.lua".to_string()),
        Rule::Script("rules/edd.lua".to_string()),
        Rule::Script("rules/mdd.lua".to_string()),
    ]
}
// ANCHOR_END: plan

fn main() {
    // ANCHOR: runs
    let rules = rules();
    let setups: Vec<ShopSetup> = rules
        .iter()
        .flat_map(|rule| {
            (1..=SHIFTS).map(|run_seed| ShopSetup {
                run_seed,
                rule: rule.clone(),
                warmup_h: 1.0,
                shift_h: 8.0,
            })
        })
        .collect();
    let results = parallel_map(&setups, run_shop);
    let by_rule: Vec<&[ShopResult]> = results.chunks(SHIFTS as usize).collect();
    // ANCHOR_END: runs

    // ANCHOR: report
    println!("Three mills, one CMM, {SHIFTS} shifts of 8 h on the same seeds per rule");
    println!();
    println!(
        "{:<16} {:>8} {:>10} {:>9} {:>10} {:>6} {:>9}",
        "rule", "parts/h", "lead, min", "p95, min", "late, min", "late", "failures"
    );
    for (rule, runs) in rules.iter().zip(&by_rule) {
        let mut leads: Vec<f64> =
            runs.iter().flat_map(|r| r.lead_min.clone()).collect();
        leads.sort_by(f64::total_cmp);
        let p95 = leads[(0.95 * leads.len() as f64) as usize];
        let per_run = |f: fn(&ShopResult) -> f64| {
            runs.iter().map(f).sum::<f64>() / runs.len() as f64
        };
        println!(
            "{:<16} {:>8.2} {:>10.1} {:>9.1} {:>10.1} {:>5.0}% {:>9}",
            rule.name().trim_start_matches("rules/"),
            per_run(|r| r.throughput_per_h),
            per_run(ShopResult::mean_lead_min),
            p95,
            per_run(ShopResult::mean_tardiness_min),
            100.0 * per_run(ShopResult::late_share),
            runs.iter().map(|r| r.rule_failures).sum::<u64>(),
        );
    }
    let questions: u64 = by_rule[1].iter().map(|r| r.questions).sum();
    println!("questions asked per rule: {questions}");
    println!(
        "fifo.lua identical to the built-in rule in every shift: {}",
        by_rule[0] == by_rule[1]
    );
    // ANCHOR_END: report

    // ANCHOR: paired
    println!();
    println!("difference to FIFO, paired by seed, 95 % CI");
    println!(
        "{:<16} {:>20} {:>20}",
        "rule", "lead time, min", "lateness, min"
    );
    for (rule, runs) in rules.iter().zip(&by_rule).skip(2) {
        let paired = |f: fn(&ShopResult) -> f64| {
            let differences: Vec<f64> = runs
                .iter()
                .zip(by_rule[0])
                .map(|(r, fifo)| f(r) - f(fifo))
                .collect();
            let difference = Difference::paired(&Estimate::of(&differences));
            let (low, high) = difference.interval(0.95);
            format!("{:+.1} ({:+.1}, {:+.1})", difference.mean, low, high)
        };
        println!(
            "{:<16} {:>20} {:>20}",
            rule.name().trim_start_matches("rules/"),
            paired(ShopResult::mean_lead_min),
            paired(ShopResult::mean_tardiness_min),
        );
    }
    // ANCHOR_END: paired
}
