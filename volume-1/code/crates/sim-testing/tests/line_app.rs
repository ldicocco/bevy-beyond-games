//! App-level tests: the real plugin, the real schedules, a manual clock.

use std::time::Duration;

use bevy::diagnostic::DiagnosticsStore;
use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use sim_testing::*;

// ANCHOR: harness
/// A headless app whose clock advances by exactly 250 ms per `update()`,
/// which is 16 fixed steps of 1/64 s each.
fn test_app(stations: &[(&str, f32)], capacity: usize) -> (App, LineEntities) {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, LinePlugin))
        .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
            250,
        )));
    let line = spawn_serial_line(app.world_mut(), stations, capacity);
    (app, line)
}

/// Advances simulated time by `seconds`.
fn run_for(app: &mut App, seconds: u32) {
    // The very first update only starts the clock (its delta is zero).
    if app
        .world()
        .resource::<Time<Real>>()
        .first_update()
        .is_none()
    {
        app.update();
    }
    for _ in 0..seconds * 4 {
        app.update();
    }
}
// ANCHOR_END: harness

// ANCHOR: time_test
#[test]
fn single_station_completes_one_part_per_cycle() {
    let (mut app, _) = test_app(&[("press", 2.0)], 1);

    run_for(&mut app, 10);

    assert_eq!(app.world().resource::<Time<Fixed>>().elapsed_secs(), 10.0);
    assert_eq!(app.world().resource::<LineStats>().completed, 5);
}
// ANCHOR_END: time_test

// ANCHOR: bottleneck_test
#[test]
fn throughput_is_limited_by_the_bottleneck() {
    // The oven (3 s) is slower than the press (2 s): at most 1200 parts/hour.
    let (mut app, line) = test_app(&[("press", 2.0), ("oven", 3.0)], 3);

    run_for(&mut app, 600);

    let throughput = app
        .world()
        .resource::<LineStats>()
        .throughput_per_hour(600.0);
    assert!(
        (1150.0..=1200.0).contains(&throughput),
        "throughput {throughput}"
    );
    // The faster press must have spent time blocked by the full conveyor.
    let press = app.world().get::<StationStats>(line.stations[0]).unwrap();
    assert!(press.blocked > 0.0, "{press:?}");
}
// ANCHOR_END: bottleneck_test

// ANCHOR: message_test
#[test]
fn every_finished_part_is_announced_once_in_order() {
    let (mut app, _) = test_app(&[("press", 2.0), ("oven", 3.0)], 3);
    // A cursor remembers which messages this reader has already seen.
    let mut cursor = app
        .world()
        .resource::<Messages<PartCompleted>>()
        .get_cursor();
    let mut finished = Vec::new();

    for _ in 0..240 {
        app.update();
        let messages = app.world().resource::<Messages<PartCompleted>>();
        finished.extend(cursor.read(messages).map(|done| done.part.id));
    }

    let completed = app.world().resource::<LineStats>().completed;
    assert_eq!(finished.len() as u64, completed);
    assert!(finished.is_sorted(), "a serial line is first-in, first-out");
}
// ANCHOR_END: message_test

// ANCHOR: input_message_test
#[test]
fn stoppage_message_takes_a_station_down() {
    let (mut app, line) = test_app(&[("press", 2.0)], 1);
    run_for(&mut app, 10);
    assert_eq!(app.world().resource::<LineStats>().completed, 5);

    // Inject an input exactly as another system (or a network bridge) would.
    app.world_mut().write_message(Stoppage {
        station: line.stations[0],
        duration: 4.0,
    });
    run_for(&mut app, 10);

    // 6 productive seconds out of 10: three more parts.
    assert_eq!(app.world().resource::<LineStats>().completed, 8);
    let press = app.world().get::<StationStats>(line.stations[0]).unwrap();
    assert_eq!(press.down, 4.0);
}
// ANCHOR_END: input_message_test

// ANCHOR: observer_test
#[derive(Resource, Default)]
struct FullConveyors(Vec<Entity>);

#[test]
fn observer_is_told_when_the_conveyor_fills_up() {
    let (mut app, line) = test_app(&[("press", 1.0), ("oven", 4.0)], 2);
    app.init_resource::<FullConveyors>().add_observer(
        |full: On<ConveyorFull>, mut log: ResMut<FullConveyors>| {
            log.0.push(full.entity);
        },
    );

    run_for(&mut app, 30);

    let log = &app.world().resource::<FullConveyors>().0;
    assert!(!log.is_empty(), "the conveyor never filled up");
    assert!(log.iter().all(|&conveyor| conveyor == line.conveyors[0]));
}
// ANCHOR_END: observer_test

// ANCHOR: invariant_test
#[test]
fn parts_are_conserved() {
    let (mut app, _) = test_app(&[("cut", 1.5), ("press", 2.0), ("oven", 2.5)], 2);

    for _ in 0..20 {
        run_for(&mut app, 15);
        let stats = app.world().resource::<LineStats>().clone();
        let wip = work_in_progress(app.world_mut());
        assert_eq!(stats.started, stats.completed + wip, "{stats:?}, wip {wip}");
    }
}
// ANCHOR_END: invariant_test

// ANCHOR: diagnostics_test
#[test]
fn wip_diagnostic_matches_the_world() {
    let (mut app, _) = test_app(&[("press", 2.0), ("oven", 3.0)], 3);
    app.add_plugins(LineDiagnosticsPlugin);

    run_for(&mut app, 60);

    let store = app.world().resource::<DiagnosticsStore>();
    let measured = store
        .get_measurement(&LineDiagnosticsPlugin::WIP)
        .unwrap()
        .value;
    assert_eq!(measured as u64, work_in_progress(app.world_mut()));
}
// ANCHOR_END: diagnostics_test

// ANCHOR: should_panic_test
#[test]
#[should_panic(expected = "station `press`: input")]
fn misconfigured_line_fails_at_startup() {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, LinePlugin));
    let not_a_conveyor = app.world_mut().spawn_empty().id();
    app.world_mut().spawn((
        Name::new("press"),
        Station {
            cycle_time: 2.0,
            input: Some(not_a_conveyor),
            ..default()
        },
    ));

    // `Startup` runs on the first update; the default error handler panics.
    app.update();
}
// ANCHOR_END: should_panic_test

#[test]
fn downstream_station_starves_until_the_first_part_arrives() {
    let (mut app, line) = test_app(&[("press", 2.0), ("oven", 3.0)], 3);

    run_for(&mut app, 60);

    // The oven waits for the press's first 2 s cycle, then never runs dry.
    let oven = app.world().get::<StationStats>(line.stations[1]).unwrap();
    assert_eq!((oven.starved, oven.busy, oven.blocked), (2.0, 58.0, 0.0));
    assert_eq!(oven.utilization(), 58.0 / 60.0);
}

#[test]
fn mean_lead_time_is_unknown_until_a_part_finishes() {
    let (mut app, _) = test_app(&[("press", 2.0), ("oven", 3.0)], 3);
    run_for(&mut app, 4);
    assert_eq!(app.world().resource::<LineStats>().mean_lead_time(), None);

    run_for(&mut app, 2);

    // The first part needs both cycle times, measured to within one fixed step.
    let line = app.world().resource::<LineStats>();
    assert_eq!(line.completed, 1);
    let lead_time = line.mean_lead_time().unwrap();
    assert!(
        (lead_time - 5.0).abs() <= 1.0 / 64.0,
        "lead time {lead_time}"
    );
}

#[test]
#[should_panic(expected = "stoppage for an entity that is not a station")]
fn stoppage_for_a_conveyor_is_an_error() {
    let (mut app, line) = test_app(&[("press", 2.0), ("oven", 3.0)], 3);
    run_for(&mut app, 1);

    app.world_mut().write_message(Stoppage {
        station: line.conveyors[0],
        duration: 4.0,
    });
    run_for(&mut app, 1);
}
