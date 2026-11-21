//! The controllers: with Volume 1's rules the line behaves exactly as the
//! core alone; rule files match their built-in versions; failures fall back;
//! external stations wait; wear makes preventive service pay.

use std::path::Path;

use bevy::asset::AssetPlugin;
use bevy::prelude::*;
use bevy::state::app::StatesPlugin;
use bevy::time::TimeUpdateStrategy;
use twin2_control::prelude::*;
use twin2_core::prelude::*;

const STEPS_PER_UPDATE: u32 = 600;

/// A twin built in code, with or without the controllers. Rule files come
/// from `tests/assets`.
fn twin(config: LineConfig, control: bool) -> App {
    let mut app = App::new();
    let assets = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/assets");
    app.add_plugins((
        MinimalPlugins,
        StatesPlugin,
        AssetPlugin {
            file_path: assets.to_string_lossy().into_owned(),
            watch_for_changes_override: Some(false),
            ..default()
        },
        TwinCorePlugin {
            config: Some(config),
            ..default()
        },
    ));
    if control {
        app.add_plugins(TwinControlPlugin);
    }
    app.insert_resource(TimeUpdateStrategy::FixedTimesteps(STEPS_PER_UPDATE));
    let step = app.world().resource::<Time<Fixed>>().timestep();
    app.world_mut()
        .resource_mut::<Time<Virtual>>()
        .set_max_delta(step * STEPS_PER_UPDATE);
    app.finish();
    app.cleanup();
    settle_rules(&mut app);
    app
}

fn run_hours(app: &mut App, hours: f64) {
    let target = run_time_s(app.world()) + hours * 3600.0;
    while run_time_s(app.world()) < target - 1e-6 {
        app.update();
    }
}

/// What a run produced, compared bit for bit.
fn outcome(app: &mut App) -> (u64, u64, u64, u64, u32, u32) {
    let kpis = line_state::<LineKpis>(app.world()).clone();
    let mut stations = app.world_mut().query::<&StationStats>();
    let (failures, services) =
        stations.iter(app.world()).fold((0, 0), |(f, s), stats| {
            (f + stats.failures, s + stats.services)
        });
    (
        kpis.completed,
        kpis.scrapped,
        kpis.lead_time_sum_s.to_bits(),
        kpis.wip_area.to_bits(),
        failures,
        services,
    )
}

fn run(
    config: LineConfig,
    control: bool,
    hours: f64,
) -> (u64, u64, u64, u64, u32, u32) {
    let mut app = twin(config, control);
    run_hours(&mut app, hours);
    outcome(&mut app)
}

/// Volume 1's line with every station on the same rules.
fn ruled(dispatch: &str, service: &str) -> LineConfig {
    let mut config = LineConfig::default();
    for station in &mut config.stations {
        station.rules = StationRules {
            dispatch: dispatch.to_string(),
            service: service.to_string(),
        };
    }
    config
}

// ANCHOR: volume_1_test
#[test]
fn the_built_in_controller_keeps_volume_1s_behavior() {
    for seed in [7, 42] {
        let config = LineConfig { seed, ..default() };
        let alone = run(config.clone(), false, 8.0);
        let controlled = run(config, true, 8.0);
        assert_eq!(alone, controlled, "seed {seed}");
    }
}
// ANCHOR_END: volume_1_test

#[test]
fn volume_1s_properties_hold_with_the_controllers() {
    let mut app = twin(LineConfig::default(), true);
    run_hours(&mut app, 50.0);
    let kpis = line_state::<LineKpis>(app.world()).clone();
    let released = line_state::<PartSerials>(app.world()).released;
    assert_eq!(released, kpis.completed + kpis.scrapped + kpis.wip as u64);
    let lambda_w = kpis.departed_time_sum_s / kpis.sim_seconds;
    assert!((kpis.avg_wip - lambda_w).abs() / kpis.avg_wip < 0.02);
}

#[test]
fn rule_files_match_their_built_in_rules() {
    // FIFO in Rune, against Volume 1's rule.
    let builtin = run(LineConfig::default(), true, 8.0);
    assert_eq!(
        run(ruled("rules/fifo.rn", "run_to_failure"), true, 8.0),
        builtin
    );
    // EDD in Lua, with due dates, against the built-in EDD.
    let with_dates = |dispatch| LineConfig {
        due_window_min: Some([30.0, 120.0]),
        ..ruled(dispatch, "run_to_failure")
    };
    assert_eq!(
        run(with_dates("rules/edd.lua"), true, 8.0),
        run(with_dates("edd"), true, 8.0)
    );
    // A service rule in Rune, against the built-in rule, on wearing stations.
    let wearing = |service| {
        let mut config = ruled("fifo", service);
        for station in &mut config.stations {
            station.params.wear_shape = 3.0;
        }
        config
    };
    let scripted = run(wearing("rules/every_2h.rn"), true, 100.0);
    assert_eq!(scripted, run(wearing("every_hours(2)"), true, 100.0));
    assert!(scripted.5 > 0, "the rule serviced the stations");
}

#[test]
fn due_dates_change_nothing_else() {
    // The orders stream is a stream of its own: with due dates, FIFO gives
    // exactly the run without them.
    let with_dates = LineConfig {
        due_window_min: Some([30.0, 120.0]),
        ..default()
    };
    assert_eq!(
        run(with_dates, true, 8.0),
        run(LineConfig::default(), true, 8.0)
    );
}

// ANCHOR: failure_test
#[test]
fn a_failing_rule_falls_back_and_raises_one_alarm() {
    let mut config = LineConfig::default();
    config.stations[1].rules.dispatch = "rules/broken.rn".to_string();
    let mut app = twin(config, true);
    run_hours(&mut app, 0.5);
    let alarms = line_state::<AlarmLog>(app.world());
    let alarm = alarms
        .recent
        .iter()
        .find(|a| a.text.starts_with("rule"))
        .unwrap();
    assert_eq!(alarm.station, "Mill");
    println!("{}: {}", alarm.station, alarm.text);
    run_hours(&mut app, 7.5);
    // Every decision at the mill fell back to FIFO: the run is Volume 1's.
    assert_eq!(outcome(&mut app), run(LineConfig::default(), true, 8.0));
    let log = app.world().resource::<RuleLog>();
    let rule = log.get("rules/broken.rn").unwrap();
    assert!(rule.calls > 0);
    assert_eq!(rule.failures, rule.calls);
    // One alarm for the rule's version, not one per call.
    assert_eq!(line_state::<AlarmLog>(app.world()).notices, 1);
}
// ANCHOR_END: failure_test

#[test]
fn an_external_station_waits_for_its_controller() {
    let mut config = LineConfig::default();
    config.stations[2].rules.dispatch = "external".to_string();
    let mut app = twin(config, true);
    run_hours(&mut app, 2.0);
    // Nobody tells the drill what to take: nothing gets past it.
    let drill = |app: &mut App| {
        let mut stations = app.world_mut().query::<(&Name, &StationStats)>();
        stations
            .iter(app.world())
            .find(|(name, _)| name.as_str() == "Drill")
            .map(|(_, stats)| stats.good)
            .unwrap()
    };
    assert_eq!(drill(&mut app), 0);
    // An external controller that takes the first part, registered later.
    let controller = app
        .world_mut()
        .register_system(
            |In(question): In<Dispatch>| match question.waiting.first() {
                Some(part) => DispatchDecision::Take(part.serial),
                None => DispatchDecision::Wait,
            },
        );
    app.world_mut()
        .resource_mut::<ExternalControllers>()
        .dispatch = Some(controller);
    run_hours(&mut app, 2.0);
    assert!(drill(&mut app) > 0);
}

#[test]
fn preventive_service_pays_when_stations_wear() {
    let wearing = |service: &str| {
        let mut config = ruled("fifo", service);
        for station in &mut config.stations {
            station.params.wear_shape = 3.0;
        }
        config
    };
    let (_, _, _, _, failures_rtf, services_rtf) =
        run(wearing("run_to_failure"), true, 100.0);
    let (_, _, _, _, failures_pm, services_pm) =
        run(wearing("every_hours(1)"), true, 100.0);
    assert_eq!(services_rtf, 0);
    assert!(services_pm > 0);
    assert!(
        failures_pm * 2 < failures_rtf,
        "{failures_pm} failures with service, {failures_rtf} without"
    );
}

#[test]
fn the_line_records_its_rule_versions() {
    let mut config = LineConfig::default();
    config.stations[1].rules.dispatch = "rules/edd.lua".to_string();
    let mut app = twin(config, true);
    run_hours(&mut app, 0.5);
    let mut lines = app.world_mut().query::<&RuleVersions>();
    let versions = lines.single(app.world()).unwrap();
    assert_eq!(versions.entries.len(), 1);
    assert_eq!(versions.entries[0].path, "rules/edd.lua");
    assert_ne!(versions.entries[0].hash, 0);
    assert!(versions.entries[0].refused.is_none());
}

/// The mill's rule log after a quarter of an hour on the rule file `path`.
fn mill_on(path: &str) -> (RuleFile, (u64, u64, u64, u64, u32, u32)) {
    let mut config = LineConfig::default();
    config.stations[1].rules.dispatch = path.to_string();
    let mut app = twin(config, true);
    run_hours(&mut app, 0.25);
    let rule = app.world().resource::<RuleLog>().get(path).unwrap().clone();
    (rule, outcome(&mut app))
}

#[test]
fn rules_get_neither_the_clock_nor_dice_nor_endless_time() {
    let fifo = run(LineConfig::default(), true, 0.25);
    for (path, failure) in [
        (
            "rules/forever.lua",
            "the rule used up its budget of a million instructions",
        ),
        (
            "rules/forever.rn",
            "the rule used up its budget of a million instructions",
        ),
        (
            "rules/escape.lua",
            "line 3: attempt to index a nil value (global 'os')",
        ),
        (
            "rules/dice.lua",
            "line 3: attempt to call a nil value (field 'random')",
        ),
    ] {
        let (rule, outcome) = mill_on(path);
        assert!(rule.calls > 0, "{path}");
        assert_eq!(rule.failures, rule.calls, "{path}");
        assert_eq!(rule.first_failure.as_deref(), Some(failure), "{path}");
        // Every decision fell back to FIFO.
        assert_eq!(outcome, fifo, "{path}");
    }
}

#[test]
fn answers_that_are_no_decision_fall_back() {
    for (path, failure) in [
        (
            "rules/stranger.lua",
            "returned Integer(-1), expected the serial number of a waiting part",
        ),
        (
            "rules/silent.rn",
            "returned nothing, expected the serial number of a waiting part",
        ),
        // The message of Chapter 4's alarm.
        (
            "rules/broken.rn",
            "line 3: Missing index by static string slot `0` (`parts[0].priority`)",
        ),
    ] {
        let (rule, _) = mill_on(path);
        assert!(rule.calls > 0, "{path}");
        assert_eq!(rule.failures, rule.calls, "{path}");
        assert_eq!(rule.first_failure.as_deref(), Some(failure), "{path}");
    }
}
