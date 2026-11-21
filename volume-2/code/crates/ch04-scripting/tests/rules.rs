//! The rule host: rules match their built-in versions, cannot reach the
//! world, the clock or randomness, fail into the fallback, and reload the way
//! the chapter describes.

use bevy::prelude::*;
use bevy_mod_scripting::asset::ScriptAsset;
use ch04_scripting::batch::batch_app;
use ch04_scripting::control::{
    Controller, Dispatch, DispatchDecision, WaitingPart, ask, earliest_due_date,
    first_in_first_out, run_to_failure,
};
use ch04_scripting::fleet::{FleetResult, FleetSetup, run_fleet};
use ch04_scripting::host::{Rule, RuleLog, register_rule, wait_for_rules};
use ch04_scripting::shop::{ShopSetup, run_shop};

/// An app with the rule host and one dispatching controller.
fn host_with(rule: Rule<Dispatch>) -> (App, Controller<Dispatch>) {
    let mut app = batch_app(1.0, 1);
    app.finish();
    app.cleanup();
    let controller = register_rule(app.world_mut(), &rule, first_in_first_out);
    wait_for_rules(&mut app);
    (app, controller)
}

/// Three parts: the first arrived first, the third is due first.
fn question() -> Dispatch {
    Dispatch {
        station: "CMM".to_string(),
        now_s: 600.0,
        waiting: (1..=3)
            .map(|serial| WaitingPart {
                serial,
                kind: "cover",
                arrived_s: 100.0 * serial as f64,
                due_s: 5000.0 - 1000.0 * serial as f64,
                work_s: 180.0,
            })
            .collect(),
    }
}

const FIFO: DispatchDecision = DispatchDecision::Take(1);
const EDD: DispatchDecision = DispatchDecision::Take(3);

fn failures(app: &App) -> (u64, u64, Option<String>) {
    let rule = &app.world().resource::<RuleLog>().rules[0];
    (rule.calls, rule.failures, rule.first_failure.clone())
}

#[test]
fn the_lua_rules_answer_like_the_built_in_rules() {
    let (mut app, lua) = host_with(Rule::Script("rules/edd.lua".to_string()));
    assert_eq!(ask(app.world_mut(), lua, question()), EDD);
    let (mut app, rune) = host_with(Rule::Script("rules/edd.rn".to_string()));
    assert_eq!(ask(app.world_mut(), rune, question()), EDD);
    let (mut app, builtin) = host_with(Rule::Builtin("edd", earliest_due_date));
    assert_eq!(ask(app.world_mut(), builtin, question()), EDD);
}

#[test]
fn a_shop_run_with_the_lua_fifo_rule_matches_the_built_in_rule() {
    for run_seed in 1..=3 {
        let setup = |rule| ShopSetup {
            run_seed,
            rule,
            warmup_h: 1.0,
            shift_h: 8.0,
        };
        let builtin = run_shop(&setup(Rule::Builtin("fifo", first_in_first_out)));
        let lua = run_shop(&setup(Rule::Script("rules/fifo.lua".to_string())));
        assert_eq!(builtin, lua);
        assert_eq!(lua.rule_failures, 0);
    }
}

#[test]
fn rules_cannot_read_the_clock_or_draw_random_numbers() {
    for path in ["tests/clock.lua", "tests/random.lua"] {
        let (mut app, rule) = host_with(Rule::Script(path.to_string()));
        assert_eq!(ask(app.world_mut(), rule, question()), FIFO, "{path}");
        let (calls, failed, message) = failures(&app);
        assert_eq!((calls, failed), (1, 1), "{path}");
        assert!(message.unwrap().contains("attempt to"), "{path}");
    }
}

#[test]
fn an_answer_that_is_not_a_decision_is_a_failure() {
    let (mut app, rule) = host_with(Rule::Script("tests/stranger.lua".to_string()));
    assert_eq!(ask(app.world_mut(), rule, question()), FIFO);
    let (_, failed, message) = failures(&app);
    assert_eq!(failed, 1);
    assert!(message.unwrap().contains("Integer(42)"));
}

#[test]
fn an_endless_rule_runs_out_of_budget() {
    for path in ["tests/endless.lua", "tests/endless.rn"] {
        let (mut app, rule) = host_with(Rule::Script(path.to_string()));
        assert_eq!(ask(app.world_mut(), rule, question()), FIFO, "{path}");
        let (_, failed, message) = failures(&app);
        assert_eq!(failed, 1, "{path}");
        let message = message.unwrap();
        println!("{path}: {message}");
        assert!(message.contains("budget"), "{message}");
    }
}

#[test]
fn a_missing_rule_file_falls_back() {
    let (mut app, rule) = host_with(Rule::Script("rules/missing.lua".to_string()));
    assert_eq!(ask(app.world_mut(), rule, question()), FIFO);
    let log = app.world().resource::<RuleLog>();
    assert!(log.rules[0].versions[0].rejected.is_some());
}

#[test]
fn a_rule_that_does_not_compile_falls_back() {
    for (path, expected) in [
        ("tests/broken.lua", "'end' expected"),
        ("tests/broken.rn", "line 3"),
    ] {
        let (mut app, rule) = host_with(Rule::Script(path.to_string()));
        assert_eq!(ask(app.world_mut(), rule, question()), FIFO);
        let log = app.world().resource::<RuleLog>();
        let refused = log.rules[0].versions[0].rejected.clone().expect("refused");
        println!("{path}: {refused}");
        assert!(refused.contains(expected), "{refused}");
        assert_eq!(log.rules[0].failures, 1);
    }
}

/// Replaces the content of the rule's asset, as a saved file would, and lets
/// the scripting pipeline reload it.
fn edit(app: &mut App, source: &str) {
    let handle: Handle<ScriptAsset> =
        app.world().resource::<RuleLog>().rules[0].handle.clone();
    app.world_mut()
        .resource_mut::<Assets<ScriptAsset>>()
        .get_mut(&handle)
        .expect("loaded")
        .content = source.as_bytes().into();
    for _ in 0..4 {
        app.update();
    }
}

// ANCHOR: reload_test
#[test]
fn a_broken_save_keeps_the_last_good_version_running() {
    let (mut app, rule) = host_with(Rule::Script("rules/edd.lua".to_string()));
    assert_eq!(ask(app.world_mut(), rule, question()), EDD);

    // A save with a syntax error: refused, and the EDD rule keeps answering.
    edit(
        &mut app,
        "function dispatch(now, parts)\n  return parts[1].serial\n",
    );
    assert_eq!(ask(app.world_mut(), rule, question()), EDD);

    // The fixed save: first in, first out from now on.
    edit(
        &mut app,
        "function dispatch(now, parts)\n  return parts[1].serial\nend\n",
    );
    assert_eq!(ask(app.world_mut(), rule, question()), FIFO);

    let log = app.world().resource::<RuleLog>();
    let versions = &log.rules[0].versions;
    assert_eq!(versions.len(), 3);
    assert!(versions[0].rejected.is_none());
    assert!(versions[2].rejected.is_none());
    let refused = versions[1].rejected.as_ref().expect("refused");
    println!("version 2 refused: {refused}");
    assert_eq!(log.rules[0].failures, 0);
}
// ANCHOR_END: reload_test

#[test]
fn a_lua_reload_keeps_the_functions_it_no_longer_defines() {
    let (mut app, rule) = host_with(Rule::Script("rules/edd.lua".to_string()));
    edit(
        &mut app,
        "function dispatch_v2(now, parts)\n  return parts[1].serial\nend\n",
    );
    // The new content defines no `dispatch`, but the old one is still there.
    assert_eq!(ask(app.world_mut(), rule, question()), EDD);
    assert_eq!(failures(&app).1, 0);
}

#[test]
fn a_rune_reload_replaces_the_functions() {
    let (mut app, rule) = host_with(Rule::Script("rules/edd.rn".to_string()));
    edit(
        &mut app,
        "pub fn dispatch_v2(now, parts) {\n  parts[0].serial\n}\n",
    );
    // The new script has no `dispatch`: the call returns nothing, a failure.
    assert_eq!(ask(app.world_mut(), rule, question()), FIFO);
    let (_, failed, message) = failures(&app);
    assert_eq!(failed, 1);
    assert!(message.unwrap().contains("returned nothing"));
}

#[test]
fn a_rule_that_fails_on_every_call_runs_like_its_fallback() {
    let setup = |rule| FleetSetup {
        run_seed: 1,
        machines: 3,
        rule,
        days: 60,
    };
    let builtin = run_fleet(&setup(Rule::Builtin("run to failure", run_to_failure)));
    let typo = run_fleet(&setup(Rule::Script("rules/vibration_typo.rn".to_string())));
    assert_eq!(builtin.rule_failures, 0);
    assert_eq!(typo.rule_failures, typo.questions);
    let first = typo.first_failure.clone().expect("a failure");
    assert!(first.contains("vibraton_mm_s"), "{first}");
    // Every call was answered by the fallback: the same fleet, the same year.
    assert_eq!(
        FleetResult {
            rule_failures: 0,
            first_failure: None,
            ..typo
        },
        builtin
    );
}

#[test]
fn a_rule_that_reads_the_sensor_services_before_failures() {
    let setup = |rule| FleetSetup {
        run_seed: 2,
        machines: 3,
        rule,
        days: 120,
    };
    let builtin = run_fleet(&setup(Rule::Builtin("run to failure", run_to_failure)));
    let vibration = run_fleet(&setup(Rule::Script("rules/vibration.rn".to_string())));
    assert_eq!(builtin.services, 0);
    assert!(vibration.services > 0);
    assert!(vibration.failures < builtin.failures);
    assert_eq!(vibration.rule_failures, 0);
}
