//! Integration tests: the whole simulation plugin inside a headless `App`.
//!
//! Each test builds the same kind of app the `twin-headless` binary uses
//! (`MinimalPlugins` + `StatesPlugin` + `TwinCorePlugin`) and drives it with
//! a manual clock, so the tests are fast and fully deterministic.

use std::time::Duration;

use bevy::prelude::*;
use bevy::state::app::StatesPlugin;
use bevy::time::TimeUpdateStrategy;
use twin_core::prelude::*;

// ANCHOR: test_app
/// Fixed steps per `app.update()`: 600 x 0.5 s = 5 simulated minutes.
const STEPS_PER_UPDATE: u32 = 600;

fn test_app(config: LineConfig) -> App {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, StatesPlugin, TwinCorePlugin { config }))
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
    run_hours(&mut app, 24.0);
    let k = kpis(&app);
    let capacity = 3600.0 / f64::from(slowest);
    assert!(
        k.throughput_per_hour < capacity,
        "{} >= {capacity}",
        k.throughput_per_hour
    );
    assert!(k.throughput_per_hour > 0.75 * capacity);
}

// ANCHOR: pause_test
#[test]
fn a_paused_line_does_not_advance() {
    let mut app = test_app(LineConfig::default());
    run_hours(&mut app, 1.0);
    app.world_mut()
        .resource_mut::<NextState<SimState>>()
        .set(SimState::Paused);
    app.update(); // the state transition happens during this update
    let before = kpis(&app);
    for _ in 0..10 {
        app.update();
    }
    let after = kpis(&app);
    assert_eq!(before.sim_seconds, after.sim_seconds);
    assert_eq!(before.completed, after.completed);
}
// ANCHOR_END: pause_test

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

#[test]
fn startup_builds_the_configured_line() {
    let config = LineConfig::default();
    let (station_count, initial_wip) =
        (config.stations.len(), config.initial_parts_per_conveyor);
    let mut app = test_app(config);
    app.update(); // runs Startup: spawns the line
    let world = app.world_mut();

    let mut lines = world.query::<&LineStations>();
    let stations: Vec<Entity> = lines.single(world).unwrap().iter().collect();
    assert_eq!(stations.len(), station_count);
    for (index, &entity) in stations.iter().enumerate() {
        assert_eq!(world.get::<Station>(entity).unwrap().index, index);
        // Raw material feeds the first station; the last one feeds nothing.
        assert_eq!(world.get::<Infeed>(entity).is_some(), index > 0);
        assert_eq!(
            world.get::<Outfeed>(entity).is_some(),
            index + 1 < station_count
        );
    }

    let mut conveyors = world.query::<&Conveyor>();
    let loads: Vec<usize> = conveyors.iter(world).map(|c| c.load.len()).collect();
    assert_eq!(loads, vec![initial_wip; station_count - 1]);
    let released = world.resource::<PartSerials>().released;
    assert_eq!(released, (initial_wip * (station_count - 1)) as u64);
}
