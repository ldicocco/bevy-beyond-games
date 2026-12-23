//! Tests of the terminal dashboard of the headless twin (Volume 2, Chapter 15),
//! without a terminal: the dashboard's state and pacing, its actions, and its
//! frames rendered into memory.

use bevy::prelude::*;
use bevy::state::app::StatesPlugin;
use bevy::time::TimeUpdateStrategy;
use bevy_ratatui::CrosstermContext;
use bevy_ratatui::event::KeyMessage;
use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use twin2_app::dashboard::{
    DashboardAction, DashboardRun, Pane, TwinDashboardPlugin, line_paused,
    release_terminal, render_frame,
};
use twin2_core::prelude::*;

const HOUR: f64 = 3600.0;

/// A batch app as `twin2-headless` builds it, with the demo line and the
/// dashboard's pacing (five simulated minutes per update) but no terminal.
fn batch_app(target_h: f64) -> App {
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        StatesPlugin,
        TwinCorePlugin {
            config: Some(LineConfig::default()),
            ..default()
        },
        TwinDashboardPlugin {
            target_s: Some(target_h * HOUR),
            chunk_s: Some(300.0),
            terminal: false,
        },
    ))
    .insert_resource(TimeUpdateStrategy::FixedTimesteps(0));
    app.finish();
    app.cleanup();
    app.update();
    let step = app.world().resource::<Time<Fixed>>().timestep();
    app.world_mut()
        .resource_mut::<Time<Virtual>>()
        .set_max_delta(step * 7200);
    app
}

fn sim_s(app: &App) -> f64 {
    run_time_s(app.world())
}

fn run_state(app: &mut App) -> RunState {
    let mut lines = app
        .world_mut()
        .query_filtered::<&RunState, With<ProductionLine>>();
    *lines.single(app.world()).unwrap()
}

/// Updates until the line is paused (by a step's end or the target).
fn run_until_paused(app: &mut App) {
    for _ in 0..10_000 {
        app.update();
        if run_state(app) == RunState::Paused {
            return;
        }
    }
    panic!("the line never paused");
}

fn act(app: &mut App, action: DashboardAction) {
    app.world_mut().write_message(action);
    app.update();
}

#[test]
fn the_run_pauses_at_its_target() {
    let mut app = batch_app(2.0);
    run_until_paused(&mut app);
    assert_eq!(sim_s(&app), 2.0 * HOUR);
    assert!(app.world().resource::<DashboardRun>().reached_at.is_some());
    // A finished run stays where it is.
    for _ in 0..5 {
        app.update();
    }
    assert_eq!(sim_s(&app), 2.0 * HOUR);
}

// ANCHOR: pause_test
/// Pausing, stepping and resuming change when the twin runs, never what it
/// computes: the run ends exactly as a run that was never interrupted.
#[test]
fn pausing_and_stepping_do_not_change_the_run() {
    let mut straight = batch_app(3.0);
    run_until_paused(&mut straight);

    let mut interrupted = batch_app(3.0);
    while sim_s(&interrupted) < 0.5 * HOUR {
        interrupted.update();
    }
    act(&mut interrupted, DashboardAction::TogglePause);
    let paused_at = sim_s(&interrupted);
    for _ in 0..10 {
        interrupted.update();
    }
    assert_eq!(sim_s(&interrupted), paused_at, "a paused line stands still");

    // N runs to the next full hour, then pauses again.
    act(&mut interrupted, DashboardAction::NextHour);
    run_until_paused(&mut interrupted);
    assert_eq!(sim_s(&interrupted), HOUR);

    act(&mut interrupted, DashboardAction::TogglePause);
    run_until_paused(&mut interrupted);

    let a = line_state::<LineKpis>(straight.world());
    let b = line_state::<LineKpis>(interrupted.world());
    assert_eq!(
        (a.sim_seconds, a.completed, a.scrapped),
        (b.sim_seconds, b.completed, b.scrapped)
    );
    assert_eq!(a.wip_area.to_bits(), b.wip_area.to_bits());
}
// ANCHOR_END: pause_test

#[test]
fn the_frame_shows_progress_and_the_bottleneck() {
    let mut app = batch_app(2.0);
    run_until_paused(&mut app);
    let frame = render_frame(app.world_mut(), 88, 24);
    assert!(frame.contains("2.0 of 2 h"), "{frame}");
    assert!(frame.contains("finished"), "{frame}");

    // The station marked as the bottleneck is the most utilized one.
    let mut stations = app.world_mut().query::<(&Name, &StationStats)>();
    let busiest = stations
        .iter(app.world())
        .max_by(|a, b| a.1.utilization().total_cmp(&b.1.utilization()))
        .map(|(name, _)| name.to_string())
        .unwrap();
    let marked = frame
        .lines()
        .find(|line| line.contains("bottleneck"))
        .expect("one row is marked");
    assert!(marked.contains(&busiest), "{marked}");
}

#[test]
fn stop_writes_app_exit() {
    let mut app = batch_app(2.0);
    act(&mut app, DashboardAction::Stop);
    assert_eq!(app.should_exit(), Some(AppExit::Success));
}

#[test]
fn tab_switches_the_lower_pane() {
    let mut app = batch_app(2.0);
    let frame = render_frame(app.world_mut(), 88, 24);
    assert!(frame.contains("Good parts per hour"), "{frame}");
    assert!(frame.contains("Tab failures"), "{frame}");
    act(&mut app, DashboardAction::TogglePane);
    assert_eq!(*app.world().resource::<Pane>(), Pane::Failures);
    let frame = render_frame(app.world_mut(), 88, 24);
    assert!(frame.contains("Recent failures and repairs"), "{frame}");
    assert!(frame.contains("Tab throughput"), "{frame}");
}

#[test]
fn a_batch_update_gets_a_chunk_of_fixed_steps() {
    let mut app = batch_app(2.0);
    app.update();
    // Five minutes of half-second steps.
    let strategy = app.world().resource::<TimeUpdateStrategy>();
    assert!(matches!(strategy, TimeUpdateStrategy::FixedTimesteps(600)));
}

/// A live twin's dashboard does not pace the clock: here, ten steps per
/// update, and no key for the next hour.
#[test]
fn a_live_twin_has_no_next_hour() {
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        StatesPlugin,
        TwinCorePlugin {
            config: Some(LineConfig::default()),
            ..default()
        },
        TwinDashboardPlugin {
            target_s: None,
            chunk_s: None,
            terminal: false,
        },
    ))
    .insert_resource(TimeUpdateStrategy::FixedTimesteps(10));
    app.finish();
    app.cleanup();
    app.update();
    act(&mut app, DashboardAction::TogglePause);
    assert!(line_paused(app.world_mut()));
    let paused_at = sim_s(&app);
    act(&mut app, DashboardAction::NextHour);
    for _ in 0..5 {
        app.update();
    }
    assert!(line_paused(app.world_mut()));
    assert_eq!(sim_s(&app), paused_at);
    let frame = render_frame(app.world_mut(), 88, 24);
    assert!(frame.contains("h simulated"), "{frame}");
    assert!(frame.contains("PAUSED"), "{frame}");
}

/// The dashboard with its terminal half, as `twin2-headless` adds it in a
/// terminal, but with a suspended context supplied: `bevy_ratatui` keeps it
/// instead of taking the terminal, draws nothing into it, and the keys come
/// from the test.
#[test]
fn keys_become_actions() {
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        StatesPlugin,
        TwinCorePlugin {
            config: Some(LineConfig::default()),
            ..default()
        },
        TwinDashboardPlugin {
            target_s: None,
            chunk_s: None,
            terminal: true,
        },
    ))
    .insert_resource(TimeUpdateStrategy::FixedTimesteps(10))
    .insert_resource(CrosstermContext::default());
    app.finish();
    app.cleanup();
    app.update();
    // With the kitty protocol, a release follows every press.
    let tap = |app: &mut App, code| {
        for kind in [KeyEventKind::Press, KeyEventKind::Release] {
            let key = KeyEvent::new_with_kind(code, KeyModifiers::NONE, kind);
            app.world_mut().write_message(KeyMessage(key));
        }
        app.update();
    };
    tap(&mut app, KeyCode::Char(' '));
    assert!(line_paused(app.world_mut()), "one press, one toggle");
    tap(&mut app, KeyCode::Tab);
    assert_eq!(*app.world().resource::<Pane>(), Pane::Failures);
    tap(&mut app, KeyCode::Char('q'));
    assert_eq!(app.should_exit(), Some(AppExit::Success));
    // The context stays installed; releasing it again is harmless.
    release_terminal(app.world_mut());
    let context = app.world().get_resource::<CrosstermContext>();
    assert!(context.is_some_and(|context| !context.is_active()));
}
