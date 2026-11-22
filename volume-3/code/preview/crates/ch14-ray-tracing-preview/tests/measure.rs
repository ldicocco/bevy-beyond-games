use std::time::Duration;

use bevy::prelude::*;
use ch14_ray_tracing_preview::measure::{FrameStats, FrameTimer, FrameTimerPlugin};

#[test]
fn stats_of_a_steady_run_with_one_hitch() {
    let mut times = vec![10.0; 99];
    times.push(40.0);
    let stats = FrameStats::from_times(&times).unwrap();
    assert_eq!(stats.frames, 100);
    assert!((stats.mean_ms - 10.3).abs() < 1e-9);
    assert_eq!(stats.median_ms, 10.0);
    assert_eq!(stats.p10_ms, 10.0);
    assert_eq!(stats.p90_ms, 10.0);
}

#[test]
fn stats_of_nothing_are_none() {
    assert_eq!(FrameStats::from_times(&[]), None);
}

#[test]
fn percentiles_of_unsorted_times() {
    let times = [7.0, 3.0, 11.0, 1.0, 9.0, 5.0, 2.0, 10.0, 4.0, 8.0, 6.0];
    let stats = FrameStats::from_times(&times).unwrap();
    assert_eq!(stats.frames, 11);
    assert_eq!(stats.mean_ms, 6.0);
    assert_eq!(stats.median_ms, 6.0);
    assert_eq!(stats.p10_ms, 2.0);
    assert_eq!(stats.p90_ms, 10.0);
}

fn timed_app(warmup: Duration, frames: usize) -> App {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, FrameTimerPlugin))
        .insert_resource(FrameTimer::new(warmup, frames));
    app
}

#[test]
fn the_timer_records_after_the_warmup_and_stops_when_done() {
    let mut app = timed_app(Duration::ZERO, 3);
    app.update();
    let timer = app.world().resource::<FrameTimer>();
    assert!(timer.started_at().is_some());
    assert_eq!(timer.stats(), None);
    for _ in 0..5 {
        app.update();
    }
    let timer = app.world().resource::<FrameTimer>();
    assert!(timer.is_done());
    assert_eq!(timer.stats().unwrap().frames, 3);
}

#[test]
fn nothing_is_recorded_during_the_warmup() {
    let mut app = timed_app(Duration::from_secs(3600), 3);
    for _ in 0..5 {
        app.update();
    }
    let timer = app.world().resource::<FrameTimer>();
    assert_eq!(timer.started_at(), None);
    assert!(!timer.is_done());
    assert_eq!(timer.stats(), None);
}

#[test]
fn without_a_timer_the_plugin_does_nothing() {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, FrameTimerPlugin));
    app.update();
    assert!(!app.world().contains_resource::<FrameTimer>());
}
