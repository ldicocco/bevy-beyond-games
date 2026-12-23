//! Tests of the shared library: the copied model still produces Volume 1's
//! numbers, and the clock and `bevy_ratatui` facts Chapter 15 relies on.

use std::time::Duration;

use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use bevy_ratatui::{
    CrosstermContext, RatatuiContext, TerminalKeysPlugin, TerminalPlugins,
};
use ch15_terminal::epidemic::model::{Position, SpatialGrid};
use ch15_terminal::epidemic::{
    DailyCounts, EpidemicPlugin, Mobility, OneDayPerUpdate, TimeSeries,
};
use ch15_terminal::{buffer_to_text, epidemic::volume_1_params, wall_clock_interval};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;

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

/// The app of the dashboards' terminal mode, with a context supplied before
/// the first update: `bevy_ratatui` keeps a context it finds instead of
/// starting a session, and this one is suspended, so the test touches no
/// terminal. The forwarding of keys to Bevy's input is off, as in the
/// chapter's programs, unless `forward_keys`.
fn terminal_app(forward_keys: bool) -> App {
    let mut group = TerminalPlugins.build();
    if !forward_keys {
        group = group.disable::<TerminalKeysPlugin>();
    }
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, group))
        .insert_resource(CrosstermContext::default());
    app.finish();
    app.cleanup();
    app
}

/// A suspended session draws nothing (the closure is not called) and is no
/// error; after `AppExit`, the context stays installed, its session ended.
#[test]
fn the_context_outlives_its_session() {
    let mut app = terminal_app(false);
    app.add_systems(Update, |mut context: RatatuiContext| -> Result {
        let frame = context.draw(|_| panic!("drew while suspended"))?;
        assert!(frame.is_none());
        Ok(())
    });
    app.update();
    app.world_mut().write_message(AppExit::Success);
    app.update();
    assert_eq!(app.should_exit(), Some(AppExit::Success));
    let context = app.world().get_resource::<CrosstermContext>();
    assert!(context.is_some_and(|context| !context.is_active()));
}

/// `TerminalPlugins` forwards keys to Bevy's input types and brings Bevy's
/// `InputPlugin` along, which `MinimalPlugins` lacks; without
/// `TerminalKeysPlugin`, an app has neither.
#[test]
fn forwarding_brings_bevy_input_along() {
    let has_keyboard_input =
        |app: App| app.world().contains_resource::<ButtonInput<KeyCode>>();
    assert!(has_keyboard_input(terminal_app(true)));
    assert!(!has_keyboard_input(terminal_app(false)));
}

#[test]
fn wall_clock_interval_fires_first_and_then_waits() {
    let mut due = wall_clock_interval(Duration::from_secs(60));
    assert!(due());
    assert!(!due());
}

#[test]
fn buffer_text_skips_the_cells_wide_characters_cover() {
    let mut buffer = Buffer::empty(Rect::new(0, 0, 8, 2));
    buffer.set_string(0, 0, "day 7", ratatui::style::Style::new());
    buffer.set_string(0, 1, "日本 ok", ratatui::style::Style::new());
    assert_eq!(buffer_to_text(&buffer), "day 7\n日本 ok\n");
}

fn day(day: u32, susceptible: u32, infected: u32) -> DailyCounts {
    DailyCounts {
        day,
        susceptible,
        infected,
        recovered: 100 - susceptible - infected,
    }
}

#[test]
fn the_summary_names_the_first_day_of_the_peak() {
    let series = TimeSeries(vec![
        day(0, 98, 2),
        day(1, 90, 9),
        day(2, 80, 9),
        day(3, 75, 4),
    ]);
    let summary = series.summary();
    assert_eq!(
        (summary.days, summary.peak_infected, summary.peak_day),
        (3, 9, 1)
    );
    assert!((summary.attack_rate - 0.25).abs() < 1e-12);
    assert!(!series.is_over(730));
    assert!(series.is_over(3), "the day limit");
    assert!(
        TimeSeries(vec![day(4, 75, 0)]).is_over(730),
        "nobody infected"
    );
}

#[test]
fn the_grid_is_a_torus() {
    let mut grid = SpatialGrid::new(100, 50);
    assert_eq!(grid.wrap(-1, 50), Position { x: 99, y: 0 });
    assert_eq!(grid.wrap(205, -101), Position { x: 5, y: 49 });
    grid.add_infectious(Position { x: 99, y: 0 });
    grid.add_infectious(grid.wrap(-1, 50));
    assert_eq!(grid.infectious_at(Position { x: 99, y: 0 }), 2);
    grid.clear();
    assert_eq!(grid.infectious_at(Position { x: 99, y: 0 }), 0);
}
