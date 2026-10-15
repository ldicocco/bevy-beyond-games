// harness: headless timeout=120
//! Maintenance rules in Rhai: run to failure against preventive services, on
//! a fleet of machines whose failure rate grows with operating hours.
//!
//! Every rule runs on the same seeds: the n-th life of each machine, its n-th
//! repair and its n-th vibration reading are the same numbers under every
//! rule. The last rule has a typo in a field name, to show what the host does
//! when a rule fails on every call.
//!
//! Demonstrates: rules as Rhai scripts, a rule that reads a sensor value,
//! the fallback to the built-in rule.
//!
//! Run with: `cargo run -p ch04-scripting --example ch04_maintenance`

use ch04_scripting::batch::parallel_map;
use ch04_scripting::control::{Service, run_to_failure};
use ch04_scripting::fleet::{FleetResult, FleetSetup, run_fleet};
use ch04_scripting::host::Rule;

// ANCHOR: plan
/// Twenty machines for a year, five times with different seeds.
const MACHINES: usize = 20;
const DAYS: u32 = 365;
const SEEDS: u64 = 5;

fn rules() -> Vec<Rule<Service>> {
    vec![
        Rule::Builtin("run to failure", run_to_failure),
        Rule::Script("rules/every_100h.rhai".to_string()),
        Rule::Script("rules/every_150h.rhai".to_string()),
        Rule::Script("rules/vibration.rhai".to_string()),
        Rule::Script("rules/vibration_typo.rhai".to_string()),
    ]
}
// ANCHOR_END: plan

fn main() {
    let rules = rules();
    let setups: Vec<FleetSetup> = rules
        .iter()
        .flat_map(|rule| {
            (1..=SEEDS).map(|run_seed| FleetSetup {
                run_seed,
                machines: MACHINES,
                rule: rule.clone(),
                days: DAYS,
            })
        })
        .collect();
    let results = parallel_map(&setups, run_fleet);

    // ANCHOR: report
    println!(
        "{MACHINES} machines, {DAYS} days, {SEEDS} seeds; totals per machine and year"
    );
    println!();
    println!(
        "{:<22} {:>8} {:>8} {:>9} {:>10} {:>12}",
        "rule", "failures", "services", "repair h", "service h", "availability"
    );
    let machine_years = (MACHINES as u64 * SEEDS) as f64 * f64::from(DAYS) / 365.0;
    for (rule, runs) in rules.iter().zip(results.chunks(SEEDS as usize)) {
        let total = |f: fn(&FleetResult) -> f64| runs.iter().map(f).sum::<f64>();
        let availability = total(|r| r.availability) / runs.len() as f64;
        println!(
            "{:<22} {:>8.2} {:>8.2} {:>9.1} {:>10.1} {:>11.2}%",
            rule.name().trim_start_matches("rules/"),
            total(|r| f64::from(r.failures)) / machine_years,
            total(|r| f64::from(r.services)) / machine_years,
            total(|r| r.repair_h) / machine_years,
            total(|r| r.service_h) / machine_years,
            100.0 * availability,
        );
    }
    // ANCHOR_END: report

    // ANCHOR: failures
    println!();
    for (rule, runs) in rules.iter().zip(results.chunks(SEEDS as usize)) {
        let failed: u64 = runs.iter().map(|r| r.rule_failures).sum();
        if failed > 0 {
            let asked: u64 = runs.iter().map(|r| r.questions).sum();
            println!("{}: failed {failed} of {asked} calls", rule.name());
            if let Some(first) = &runs[0].first_failure {
                println!("  first failure: {first}");
            }
            println!("  every failed call was answered by the built-in rule");
        }
    }
    // ANCHOR_END: failures
}
