//! Integration tests: the whole simulation plugin inside a headless `App`.
//!
//! Each test builds the same kind of app the `twin2-headless` binary uses
//! (`MinimalPlugins` + `StatesPlugin` + `TwinCorePlugin`) and drives it with
//! a manual clock, so the tests are fast and fully deterministic.

use std::time::Duration;

use bevy::prelude::*;
use bevy::state::app::StatesPlugin;
use bevy::time::TimeUpdateStrategy;
use twin2_core::prelude::*;

// ANCHOR: test_app
/// Fixed steps per `app.update()`: 600 x 0.5 s = 5 simulated minutes.
const STEPS_PER_UPDATE: u32 = 600;

fn test_app(config: LineConfig) -> App {
    let mut app = App::new();
    // With a configuration, the twin is `Ready` from the first frame.
    let core = TwinCorePlugin {
        config: Some(config),
    };
    app.add_plugins((MinimalPlugins, StatesPlugin, core))
        .insert_resource(TimeUpdateStrategy::FixedTimesteps(STEPS_PER_UPDATE));
    let step = app.world().resource::<Time<Fixed>>().timestep();
    app.world_mut()
        .resource_mut::<Time<Virtual>>()
        .set_max_delta(step * STEPS_PER_UPDATE);
    app.finish();
    app.cleanup();
    app
}

/// Advances the app until at least `hours` of simulated time have passed.
fn run_hours(app: &mut App, hours: f64) {
    let target = app.world().resource::<LineKpis>().sim_seconds + hours * 3600.0;
    // The first update only initializes the clocks, so loop on the result.
    while app.world().resource::<LineKpis>().sim_seconds < target - 1e-6 {
        app.update();
    }
}

fn kpis(app: &App) -> LineKpis {
    app.world().resource::<LineKpis>().clone()
}
// ANCHOR_END: test_app

// ANCHOR: determinism_test
#[test]
fn same_seed_gives_identical_results() {
    let run = |seed| {
        let mut app = test_app(LineConfig { seed, ..default() });
        run_hours(&mut app, 8.0);
        kpis(&app)
    };
    let (a, b, c) = (run(7), run(7), run(8));
    assert_eq!(a.completed, b.completed);
    assert_eq!(a.scrapped, b.scrapped);
    // Bit-for-bit identical floating-point results, not just "close".
    assert_eq!(a.lead_time_sum_s.to_bits(), b.lead_time_sum_s.to_bits());
    assert_ne!(
        (a.completed, a.lead_time_sum_s.to_bits()),
        (c.completed, c.lead_time_sum_s.to_bits()),
        "a different seed should give a different history"
    );
}
// ANCHOR_END: determinism_test

#[test]
fn parts_are_conserved() {
    let mut app = test_app(LineConfig::default());
    run_hours(&mut app, 10.0);
    let k = kpis(&app);
    let released = app.world().resource::<PartSerials>().released;
    assert!(k.completed > 0);
    assert_eq!(released, k.completed + k.scrapped + k.wip as u64);
    // The WIP counter agrees with the number of Part entities.
    let mut parts = app.world_mut().query_filtered::<(), With<Part>>();
    assert_eq!(parts.iter(app.world()).count(), k.wip);
}

// ANCHOR: littles_law_test
#[test]
fn littles_law_holds_in_the_long_run() {
    let mut app = test_app(LineConfig::default());
    run_hours(&mut app, 200.0);
    let k = kpis(&app);
    // L = lambda * W: average WIP = departure rate x average time in line.
    let lambda_w = k.departed_time_sum_s / k.sim_seconds;
    let relative_error = (k.avg_wip - lambda_w).abs() / k.avg_wip;
    assert!(
        relative_error < 0.01,
        "L = {}, lambda*W = {lambda_w}",
        k.avg_wip
    );
}
// ANCHOR_END: littles_law_test

#[test]
fn throughput_is_limited_by_the_bottleneck() {
    let config = LineConfig::default();
    let slowest = config
        .stations
        .iter()
        .map(|s| s.params.mean_cycle_s)
        .fold(0.0, f32::max);
    let mut app = test_app(config);
    // A bound on a mean needs a run long enough for the mean to settle. Over
    // 24 hours, throughput varied from about 46 to 59 parts per hour between
    // seeds (Volume 2, Chapter 2), so the lower bound is checked over three
    // days.
    run_hours(&mut app, 72.0);
    let k = kpis(&app);
    let capacity = 3600.0 / slowest as f64;
    assert!(
        k.throughput_per_hour < capacity,
        "{} >= {capacity}",
        k.throughput_per_hour
    );
    assert!(k.throughput_per_hour > 0.75 * capacity);
}

/// The line entity, which holds the run state.
fn line(app: &mut App) -> Entity {
    let mut lines = app
        .world_mut()
        .query_filtered::<Entity, With<ProductionLine>>();
    lines.single(app.world()).unwrap()
}

// ANCHOR: pause_test
#[test]
fn a_paused_line_does_not_advance() {
    let mut app = test_app(LineConfig::default());
    run_hours(&mut app, 1.0);
    // Pausing is data on the line entity, as a button or a remote client
    // would write it; `SimState` follows within the same update.
    let line = line(&mut app);
    app.world_mut().entity_mut(line).insert(RunState::Paused);
    app.update();
    assert_eq!(
        *app.world().resource::<State<SimState>>().get(),
        SimState::Paused
    );
    let before = kpis(&app);
    for _ in 0..10 {
        app.update();
    }
    let after = kpis(&app);
    assert_eq!(before.sim_seconds, after.sim_seconds);
    assert_eq!(before.completed, after.completed);
}
// ANCHOR_END: pause_test

// ANCHOR: pause_resume_test
/// Per station: index, good parts, failures, busy and down time as bits.
type StationMeasurements = Vec<(u32, u32, u32, u64, u64)>;

/// Everything a run measures, with its floating-point sums as bits.
fn measurements(app: &mut App) -> (Vec<u64>, StationMeasurements) {
    let k = kpis(app);
    let line = vec![
        k.sim_seconds.to_bits(),
        k.completed,
        k.scrapped,
        k.wip_area.to_bits(),
        k.lead_time_sum_s.to_bits(),
    ];
    let mut query = app.world_mut().query::<(&Station, &StationStats)>();
    let mut stations: Vec<_> = query
        .iter(app.world())
        .map(|(station, s)| {
            let busy = (s.working_s + s.blocked_s).to_bits();
            (
                station.index as u32,
                s.good,
                s.failures,
                busy,
                s.down_s.to_bits(),
            )
        })
        .collect();
    stations.sort();
    (line, stations)
}

/// Pausing changes when the twin runs, never what it computes. The update
/// in which a pause takes effect still runs its fixed steps, with the
/// simulation switched off; the model's clock (`SimClock`) skips them, so
/// the run ends exactly as one that was never paused.
#[test]
fn pausing_and_resuming_do_not_change_the_run() {
    let mut straight = test_app(LineConfig::default());
    run_hours(&mut straight, 3.0);

    let mut paused = test_app(LineConfig::default());
    run_hours(&mut paused, 1.0);
    let line = line(&mut paused);
    paused.world_mut().entity_mut(line).insert(RunState::Paused);
    for _ in 0..5 {
        paused.update();
    }
    paused
        .world_mut()
        .entity_mut(line)
        .insert(RunState::Running);
    run_hours(&mut paused, 2.0);

    assert_eq!(measurements(&mut paused), measurements(&mut straight));
}
// ANCHOR_END: pause_resume_test

// ANCHOR: observer_test
/// Counts failures seen by an observer added by the test itself.
#[derive(Resource, Default)]
struct SeenFailures(u32);

#[test]
fn failures_reach_observers_and_statistics() {
    let mut app = test_app(LineConfig::default());
    app.init_resource::<SeenFailures>().add_observer(
        |_failed: On<StationFailed>, mut seen: ResMut<SeenFailures>| {
            seen.0 += 1;
        },
    );
    run_hours(&mut app, 24.0);

    let seen = app.world().resource::<SeenFailures>().0;
    let logged = app.world().resource::<AlarmLog>().failures;
    let mut stats = app.world_mut().query::<&StationStats>();
    let counted: u32 = stats.iter(app.world()).map(|s| s.failures).sum();
    assert!(seen > 5, "expected several failures in 24 h, saw {seen}");
    assert_eq!(seen, logged);
    assert_eq!(seen, counted);
}
// ANCHOR_END: observer_test

#[test]
fn fast_forward_matches_the_frame_driven_clock() {
    // Driver 1: the normal App loop with a manual clock.
    let mut framed = test_app(LineConfig::default());
    run_hours(&mut framed, 3.0);

    // Driver 2: `fast_forward` straight after startup.
    let mut forwarded = test_app(LineConfig::default());
    forwarded.update(); // runs Startup: spawns the line
    fast_forward(forwarded.world_mut(), Duration::from_secs(3 * 3600));

    let (a, b) = (kpis(&framed), kpis(&forwarded));
    assert_eq!(a.sim_seconds, b.sim_seconds);
    assert_eq!(a.completed, b.completed);
    assert_eq!(a.lead_time_sum_s.to_bits(), b.lead_time_sum_s.to_bits());
}

#[test]
fn history_has_one_row_per_hour() {
    let mut app = test_app(LineConfig::default());
    run_hours(&mut app, 5.0);
    let history = app.world().resource::<KpiHistory>();
    let hours: Vec<u32> = history.hours.iter().map(|row| row.hour).collect();
    assert_eq!(hours, [1, 2, 3, 4, 5]);
    let good: u64 = history.hours.iter().map(|row| row.good_in_hour).sum();
    assert_eq!(good, kpis(&app).completed);
}

// ANCHOR: reconfigure_tests
/// The station entities of the line, in process order.
fn stations(app: &mut App) -> Vec<(Entity, String, StationParams)> {
    let mut query = app
        .world_mut()
        .query::<(Entity, &Station, &Name, &StationParams)>();
    let mut rows: Vec<_> = query
        .iter(app.world())
        .map(|(entity, station, name, params)| {
            (station.index, entity, name.to_string(), params.clone())
        })
        .collect();
    rows.sort_by_key(|row| row.0);
    rows.into_iter().map(|(_, e, n, p)| (e, n, p)).collect()
}

fn run(app: &mut App) -> LineRun {
    let line = line(app);
    *app.world().get::<LineRun>(line).unwrap()
}

#[test]
fn a_new_cycle_time_is_patched_into_the_running_line() {
    let mut app = test_app(LineConfig::default());
    run_hours(&mut app, 1.0);
    let before = stations(&mut app);
    let completed = kpis(&app).completed;

    app.world_mut().resource_mut::<LineConfig>().stations[1]
        .params
        .mean_cycle_s = 50.0;
    app.update();

    let after = stations(&mut app);
    // The same entities, with the new value, in the same run.
    assert_eq!(
        before.iter().map(|s| s.0).collect::<Vec<_>>(),
        after.iter().map(|s| s.0).collect::<Vec<_>>()
    );
    assert_eq!(after[1].2.mean_cycle_s, 50.0);
    assert_eq!(run(&mut app).number, 1);
    assert!(kpis(&app).completed > completed, "the run went on");
}

#[test]
fn a_new_station_rebuilds_the_line_as_a_new_run() {
    let mut app = test_app(LineConfig::default());
    run_hours(&mut app, 1.0);
    let line_before = line(&mut app);
    app.world_mut()
        .entity_mut(line_before)
        .insert(RunState::Paused);
    app.update();

    // Split milling over two stations.
    {
        let mut config = app.world_mut().resource_mut::<LineConfig>();
        config.stations[1].params.mean_cycle_s = 28.0;
        let mut mill_2 = config.stations[1].clone();
        mill_2.name = "Mill 2".to_string();
        mill_2.position.x = -3.5;
        config.stations.insert(2, mill_2);
        let belt = config.conveyors[0];
        config.conveyors.push(belt);
    }
    app.update();

    let names: Vec<String> = stations(&mut app).into_iter().map(|s| s.1).collect();
    assert_eq!(names, ["Saw", "Mill", "Mill 2", "Drill", "Wash", "Inspect"]);
    assert_ne!(line(&mut app), line_before, "a new line entity");
    assert_eq!(run(&mut app).number, 2);
    // The new run starts where the old one was: paused, with fresh KPIs,
    // and only its own parts in the line.
    let new_line = line(&mut app);
    assert_eq!(
        app.world().get::<RunState>(new_line),
        Some(&RunState::Paused)
    );
    assert_eq!(kpis(&app).completed, 0);
    let mut parts = app.world_mut().query_filtered::<(), With<Part>>();
    assert_eq!(parts.iter(app.world()).count(), 5 * 2, "initial WIP only");

    // Resumed, the new run measures its own time from zero.
    app.world_mut()
        .entity_mut(new_line)
        .insert(RunState::Running);
    run_hours(&mut app, 2.0);
    let k = kpis(&app);
    assert!(k.sim_seconds >= 2.0 * 3600.0 && k.sim_seconds < 2.1 * 3600.0);
    assert_eq!(app.world().resource::<KpiHistory>().hours.len(), 2);
}
// ANCHOR_END: reconfigure_tests

// ANCHOR: cell_test
#[test]
fn a_slow_cell_after_the_line_blocks_the_last_station() {
    let run = |cell: Option<CellConfig>| {
        let mut app = test_app(LineConfig {
            seed: 7,
            cell,
            ..default()
        });
        run_hours(&mut app, 4.0);
        let world = app.world_mut();
        let mut stations = world.query::<(&Station, &StationStats)>();
        let last_blocked_s = stations
            .iter(world)
            .find(|(station, _)| station.index == 4)
            .map(|(_, stats)| stats.blocked_s)
            .unwrap();
        (kpis(&app), last_blocked_s)
    };
    let (free, free_blocked) = run(None);
    // A cell that needs two minutes a part, behind a belt of 5 s and a
    // buffer of three: it decides the throughput, 30 parts an hour.
    let slow = CellConfig {
        transit_s: 5.0,
        cycle_s: 120.0,
        cycle_cv: 0.0,
        buffer: 3,
    };
    let (held, held_blocked) = run(Some(slow));
    assert_eq!(free_blocked, 0.0);
    assert!(held_blocked > 2.0 * 3600.0, "{held_blocked}");
    let rate = held.completed as f64 / 4.0;
    assert!((29.0..=31.5).contains(&rate), "{rate} parts an hour");
    assert!(free.completed > held.completed + 50);
}
// ANCHOR_END: cell_test
