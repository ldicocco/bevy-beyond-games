//! Tests of the shared library: the copied model still produces Volume 1's
//! numbers, and the clock facts Chapter 15 relies on.

use std::time::Duration;

use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use ch15_terminal::epidemic::{EpidemicPlugin, Mobility, OneDayPerUpdate, TimeSeries};
use ch15_terminal::{epidemic::volume_1_params, wall_clock_interval};

/// Volume 1, Chapter 11 printed these numbers for seed 42; moving the day
/// into `SimDay` must not change a single one of them.
#[test]
fn the_copied_model_reproduces_volume_1() {
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        EpidemicPlugin {
            params: volume_1_params(Mobility::RandomWalk, 0.25, 42),
        },
        OneDayPerUpdate,
    ));
    app.finish();
    app.cleanup();
    while app.should_exit().is_none() {
        app.update();
    }
    let summary = app.world().resource::<TimeSeries>().summary();
    assert_eq!(summary.days, 368);
    assert_eq!(summary.peak_infected, 457);
    assert_eq!(summary.peak_day, 84);
    assert_eq!(format!("{:.1}", 100.0 * summary.attack_rate), "59.9");
}

/// With `FixedTimesteps`, even `Time<Real>` advances by simulated time: one
/// update of 7200 steps of 0.5 s moves it by an hour, in microseconds of wall
/// time. Run conditions such as `on_real_timer` see that hour.
#[test]
fn fixed_timesteps_drive_real_time_too() {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins)
        .insert_resource(Time::<Fixed>::from_seconds(0.5))
        .insert_resource(TimeUpdateStrategy::FixedTimesteps(7200));
    app.update();
    app.update();
    let real = app.world().resource::<Time<Real>>();
    assert_eq!(real.delta(), Duration::from_secs(3600));
}

#[test]
fn wall_clock_interval_fires_first_and_then_waits() {
    let mut due = wall_clock_interval(Duration::from_secs(60));
    assert!(due());
    assert!(!due());
}
