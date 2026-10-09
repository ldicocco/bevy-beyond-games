// harness: headless
//! Watching a running simulation: log configuration, spans and diagnostics.
//!
//! Runs the `sim-testing` line 20x faster than real time for three seconds of
//! wall-clock time, logging built-in and custom diagnostics once per second.
//!
//! Run with: `cargo run -p sim-testing --example line_diagnostics`

use std::time::Duration;

use bevy::app::ScheduleRunnerPlugin;
use bevy::diagnostic::{
    EntityCountDiagnosticsPlugin, FrameTimeDiagnosticsPlugin, LogDiagnosticsPlugin,
};
use bevy::log::{BoxedFmtLayer, LogPlugin, tracing_subscriber};
use bevy::prelude::*;
use bevy::time::common_conditions::on_timer;
use sim_testing::{LineDiagnosticsPlugin, LinePlugin, LineStats, spawn_serial_line};

// ANCHOR: main
fn main() {
    App::new()
        .add_plugins((
            MinimalPlugins
                .set(ScheduleRunnerPlugin::run_loop(Duration::from_millis(10))),
            LogPlugin {
                // Directives in `RUST_LOG` are added on top of this filter.
                filter: "info,line_diagnostics=debug".into(),
                fmt_layer: compact_log_format,
                ..default()
            },
            LinePlugin,
        ))
        .add_plugins((
            // Built-in measurements...
            FrameTimeDiagnosticsPlugin::default(),
            EntityCountDiagnosticsPlugin::default(),
            // ...our own...
            LineDiagnosticsPlugin,
            // ...and a consumer that prints everything once per second.
            LogDiagnosticsPlugin::default(),
        ))
        .add_systems(Startup, (spawn_line, speed_up_time))
        .add_systems(
            Update,
            (
                shift_report.run_if(on_timer(Duration::from_secs(20))),
                stop_after_three_seconds,
            ),
        )
        .run();
}
// ANCHOR_END: main

// ANCHOR: fmt_layer
/// Drop timestamps and colors so the output is easy to read in a book.
fn compact_log_format(_app: &mut App) -> Option<BoxedFmtLayer> {
    Some(Box::new(
        tracing_subscriber::fmt::layer()
            .without_time()
            .with_ansi(false),
    ))
}
// ANCHOR_END: fmt_layer

fn spawn_line(world: &mut World) {
    spawn_serial_line(world, &[("press", 2.0), ("oven", 3.0), ("pack", 1.0)], 3);
}

fn speed_up_time(mut time: ResMut<Time<Virtual>>) {
    time.set_relative_speed(20.0);
    // `max_delta` caps virtual time per frame *after* the speed-up (Chapter 9).
    time.set_max_delta(Duration::from_secs(1));
}

// ANCHOR: span
/// Every 20 simulated seconds, log a short report inside a tracing span.
fn shift_report(time: Res<Time>, line: Res<LineStats>, mut report: Local<u32>) {
    *report += 1;
    // Every event logged while the guard is alive carries the span's fields.
    let _span = info_span!("report", n = *report).entered();
    info!(
        "t = {:.0} s, completed = {}",
        time.elapsed_secs(),
        line.completed
    );
    if let Some(lead_time) = line.mean_lead_time() {
        debug!("mean lead time {lead_time:.2} s");
    }
}
// ANCHOR_END: span

fn stop_after_three_seconds(time: Res<Time<Real>>, mut exit: MessageWriter<AppExit>) {
    if time.elapsed_secs() >= 3.0 {
        exit.write(AppExit::Success);
    }
}
