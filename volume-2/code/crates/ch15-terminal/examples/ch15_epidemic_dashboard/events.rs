//! Log lines while the terminal belongs to the dashboard: the formatted
//! output goes to a file, and the messages go to the dashboard's events pane.

use std::collections::VecDeque;
use std::fs::File;
use std::sync::Mutex;

use bevy::log::tracing::{self, Subscriber};
use bevy::log::tracing_subscriber::{self, Layer};
use bevy::log::{BoxedFmtLayer, BoxedLayer, Level};
use bevy::prelude::*;
use ch15_terminal::epidemic::{SimParams, TimeSeries};
use crossbeam_channel::{Receiver, Sender};

/// How many messages the events pane keeps.
const KEPT_LINES: usize = 50;

// ANCHOR: log_file_layer
/// Replaces `LogPlugin`'s formatter, which writes to standard error, with
/// one that writes to a file in the temporary directory.
pub fn log_file_layer(_app: &mut App) -> Option<BoxedFmtLayer> {
    let path = std::env::temp_dir().join("ch15_epidemic_dashboard.log");
    let file = File::create(path).ok()?;
    Some(Box::new(
        tracing_subscriber::fmt::Layer::default()
            .with_ansi(false)
            .with_writer(Mutex::new(file)),
    ))
}
// ANCHOR_END: log_file_layer

/// The most recent log messages, newest last.
#[derive(Resource, Default)]
pub struct LogLines(pub VecDeque<(Level, String)>);

/// Receives messages from the tracing layer, which runs on whatever thread
/// logged them.
#[derive(Resource)]
pub struct LogInbox(Receiver<(Level, String)>);

// ANCHOR: capture_struct
/// A tracing layer that sends every log message into a channel.
struct CaptureLayer(Sender<(Level, String)>);

impl<S: Subscriber> Layer<S> for CaptureLayer {
    fn on_event(
        &self,
        event: &tracing::Event<'_>,
        _context: tracing_subscriber::layer::Context<'_, S>,
    ) {
        let mut message = None;
        event.record(&mut MessageVisitor(&mut message));
        if let Some(message) = message {
            // The receiver lives as long as the app; after that, drop lines.
            let _ = self.0.send((*event.metadata().level(), message));
        }
    }
}
// ANCHOR_END: capture_struct

/// Extracts the `message` field of a log event (the formatted text).
struct MessageVisitor<'a>(&'a mut Option<String>);

impl tracing::field::Visit for MessageVisitor<'_> {
    fn record_debug(
        &mut self,
        field: &tracing::field::Field,
        value: &dyn std::fmt::Debug,
    ) {
        if field.name() == "message" {
            *self.0 = Some(format!("{value:?}"));
        }
    }
}

// ANCHOR: capture_layer
/// `LogPlugin` calls this once, while it is built: it may add resources and
/// systems to the app it is given.
pub fn capture_layer(app: &mut App) -> Option<BoxedLayer> {
    let (sender, receiver) = crossbeam_channel::unbounded();
    app.insert_resource(LogInbox(receiver))
        .init_resource::<LogLines>()
        .add_systems(PostUpdate, collect_log_lines);
    Some(CaptureLayer(sender).boxed())
}

/// Moves the messages logged so far into `LogLines`.
pub fn collect_log_lines(inbox: Res<LogInbox>, mut lines: ResMut<LogLines>) {
    for line in inbox.0.try_iter() {
        lines.0.push_back(line);
        if lines.0.len() > KEPT_LINES {
            lines.0.pop_front();
        }
    }
}
// ANCHOR_END: capture_layer

// ANCHOR: milestones
/// Logs the moments worth knowing about: the peak has passed, the run is over.
pub fn log_milestones(
    series: Res<TimeSeries>,
    params: Res<SimParams>,
    mut past_peak: Local<bool>,
    mut reported_end: Local<bool>,
) {
    let today = series.today();
    let summary = series.summary();
    let initial = params.initial_infected;
    // "Past the peak": well below the highest count so far, after real growth.
    if !*past_peak
        && summary.peak_infected > 2 * initial
        && f64::from(today.infected) < 0.8 * f64::from(summary.peak_infected)
    {
        *past_peak = true;
        info!(
            "day {}: past the peak of {} infected (day {})",
            today.day, summary.peak_infected, summary.peak_day
        );
    }
    if !*reported_end && series.is_over(params.max_days) {
        *reported_end = true;
        info!("day {}: the epidemic is over", today.day);
    }
}
// ANCHOR_END: milestones

#[cfg(test)]
mod tests {
    use bevy::ecs::system::RunSystemOnce;

    use super::*;

    #[test]
    fn the_events_pane_keeps_the_latest_lines() {
        let (sender, receiver) = crossbeam_channel::unbounded();
        let mut world = World::new();
        world.insert_resource(LogInbox(receiver));
        world.init_resource::<LogLines>();
        for n in 0..60 {
            sender.send((Level::INFO, format!("line {n}"))).unwrap();
        }
        world.run_system_once(collect_log_lines).unwrap();
        let lines = &world.resource::<LogLines>().0;
        assert_eq!(lines.len(), KEPT_LINES);
        assert_eq!(lines.front().unwrap().1, "line 10");
        assert_eq!(lines.back().unwrap().1, "line 59");
    }
}
