// harness: headless timeout=120
//! What a script call per decision costs: the same rules built in, in Lua and
//! in Rhai, first one decision at a time, then in a year-long batch run.
//!
//! The numbers depend on the machine; the program prints what it measured.
//!
//! Demonstrates: the cost of crossing the boundary, and where it goes.
//!
//! Run with: `cargo run -p ch04-scripting --example ch04_rule_cost`

use std::time::Instant;

use bevy::prelude::*;
use ch04_scripting::batch::batch_app;
use ch04_scripting::control::{
    Controller, Dispatch, Service, ServiceDecision, WaitingPart, ask,
    earliest_due_date, first_in_first_out, run_to_failure,
};
use ch04_scripting::fleet::{FleetSetup, run_fleet};
use ch04_scripting::host::{Rule, register_rule, wait_for_rules};

/// The built-in version of `rules/every_150h.lua` and `.rhai`.
fn every_150h(In(machine): In<Service>) -> ServiceDecision {
    if machine.hours_since_service >= 150.0 {
        ServiceDecision::Service
    } else {
        ServiceDecision::Continue
    }
}

const CALLS: u32 = 100_000;

// ANCHOR: time_calls
/// Mean time of one call to `controller`, in microseconds.
fn time_calls<Q: ch04_scripting::control::Question>(
    world: &mut World,
    controller: Controller<Q>,
    question: &Q,
) -> f64 {
    for _ in 0..1000 {
        ask(world, controller, question.clone());
    }
    let start = Instant::now();
    for _ in 0..CALLS {
        ask(world, controller, question.clone());
    }
    start.elapsed().as_secs_f64() * 1e6 / f64::from(CALLS)
}
// ANCHOR_END: time_calls

fn dispatch_question(parts: u64) -> Dispatch {
    Dispatch {
        station: "CMM".to_string(),
        now_s: 7200.0,
        waiting: (0..parts)
            .map(|i| WaitingPart {
                serial: 1000 + i,
                kind: if i % 2 == 0 { "cover" } else { "housing" },
                arrived_s: 60.0 * i as f64,
                due_s: 9000.0 - 100.0 * i as f64,
                work_s: if i % 2 == 0 { 180.0 } else { 600.0 },
            })
            .collect(),
    }
}

fn main() {
    let mut app = batch_app(1.0, 1);
    app.finish();
    app.cleanup();
    let world = app.world_mut();
    let edd: Vec<Controller<Dispatch>> = [
        Rule::Builtin("edd", earliest_due_date),
        Rule::Script("rules/edd.lua".to_string()),
        Rule::Script("rules/edd.rhai".to_string()),
    ]
    .iter()
    .map(|rule| register_rule(world, rule, first_in_first_out))
    .collect();
    let service: Vec<Controller<Service>> = [
        Rule::Builtin("every 150 h", every_150h),
        Rule::Script("rules/every_150h.lua".to_string()),
        Rule::Script("rules/every_150h.rhai".to_string()),
    ]
    .iter()
    .map(|rule| register_rule(world, rule, run_to_failure))
    .collect();
    wait_for_rules(&mut app);
    let world = app.world_mut();

    // ANCHOR: report
    println!("One decision, microseconds per call (mean of {CALLS} calls)");
    println!(
        "{:<28} {:>9} {:>7} {:>7}",
        "question", "built in", "Lua", "Rhai"
    );
    for parts in [1, 4, 16] {
        let question = dispatch_question(parts);
        let times: Vec<f64> = edd
            .iter()
            .map(|&controller| time_calls(world, controller, &question))
            .collect();
        println!(
            "{:<28} {:>9.2} {:>7.2} {:>7.2}",
            format!("dispatch, {parts} waiting"),
            times[0],
            times[1],
            times[2]
        );
    }
    let question = Service {
        machine: "CNC 01".to_string(),
        now_s: 7200.0,
        hours_since_service: 42.0,
        vibration_mm_s: 2.3,
    };
    let times: Vec<f64> = service
        .iter()
        .map(|&controller| time_calls(world, controller, &question))
        .collect();
    println!(
        "{:<28} {:>9.2} {:>7.2} {:>7.2}",
        "service", times[0], times[1], times[2]
    );
    // ANCHOR_END: report

    // ANCHOR: year
    println!();
    println!("A year of 20 machines, one service question per operating hour");
    for rule in [
        Rule::Builtin("built in", every_150h),
        Rule::Script("rules/every_150h.lua".to_string()),
        Rule::Script("rules/every_150h.rhai".to_string()),
    ] {
        let start = Instant::now();
        let result = run_fleet(&FleetSetup {
            run_seed: 1,
            machines: 20,
            rule: rule.clone(),
            days: 365,
        });
        println!(
            "{:<22} {:>7} questions {:>6.2} s  availability {:.2}%",
            rule.name().trim_start_matches("rules/"),
            result.questions,
            start.elapsed().as_secs_f64(),
            100.0 * result.availability,
        );
    }
    // ANCHOR_END: year
}
