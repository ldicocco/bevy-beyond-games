//! The cell's script, run headless: what the workbench shows in its first
//! seconds, in device time.

use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use ch02_workbench::cell::{
    AlarmKind, Alarms, CellPlugin, DAY_S, DeviceClock, History, START_S, Sensor,
    Station, StationState,
};
use ch02_workbench::views::clock_text;

/// The cell after `steps` fixed steps of 1/64 s.
fn run(steps: u32) -> App {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, CellPlugin))
        .insert_resource(TimeUpdateStrategy::FixedTimesteps(1));
    app.finish();
    app.cleanup();
    // The first update only starts the clock.
    for _ in 0..=steps {
        app.update();
    }
    app
}

#[test]
fn the_script_raises_the_vibration_alarm_then_stops_the_station() {
    let mut app = run(5 * 64);
    let now = app.world().resource::<DeviceClock>().now_s;
    assert_eq!(now, START_S + 5.0);

    let alarms = &app.world().resource::<Alarms>().0;
    let summary: Vec<(f64, &str, bool)> = alarms
        .iter()
        .map(|a| (a.at_s - START_S, a.source.as_str(), a.active))
        .collect();
    // Over 4.5 mm/s at 2 s; stopped at 3 s, when its vibration drops and
    // the high alarm clears.
    assert_eq!(summary, [(2.0, "VT-130", false), (3.0, "ST30", true)]);
    assert!(matches!(
        alarms[0].kind,
        AlarmKind::High { value, limit: 4.5 } if value > 4.5
    ));
    assert!(matches!(alarms[1].kind, AlarmKind::Down));

    let mut states: Vec<(&str, StationState)> = app
        .world_mut()
        .query::<(&Station, &StationState)>()
        .iter(app.world())
        .map(|(station, state)| (station.code, *state))
        .collect();
    states.sort_by_key(|(code, _)| *code);
    assert_eq!(
        states,
        [
            ("ST10", StationState::Running),
            ("ST20", StationState::Blocked),
            ("ST30", StationState::Down),
            ("ST40", StationState::Starved),
        ]
    );
}

#[test]
fn every_sensor_starts_with_a_day_of_history() {
    let mut app = run(3 * 64);
    let mut sensors = app.world_mut().query::<(&Sensor, &History)>();
    assert_eq!(sensors.iter(app.world()).count(), 8);
    for (sensor, history) in sensors.iter(app.world()) {
        // One sample per second for the day before the start, then one per
        // second of running.
        assert_eq!(history.0.len(), 86_400 + 3, "{}", sensor.tag);
        assert_eq!(
            history.0.span(),
            Some((START_S - DAY_S + 1.0, START_S + 3.0))
        );
    }
}

#[test]
fn device_time_reads_as_a_time_of_day() {
    assert_eq!(clock_text(START_S, true), "06:00:00");
    assert_eq!(clock_text(START_S + 3725.9, true), "07:02:05");
    assert_eq!(clock_text(START_S + 3725.9, false), "07:02");
    // The day before the start, and midnight.
    assert_eq!(clock_text(-60.0, true), "23:59:00");
    assert_eq!(clock_text(2.0 * DAY_S, false), "00:00");
}
