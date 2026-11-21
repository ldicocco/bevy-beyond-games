// harness: headless
//! A headless production line organized as plugins. The app runs on
//! `MinimalPlugins` plus `LogPlugin` and exits by itself after a fixed number of
//! ticks, returning an `AppExit` that becomes the process exit code.
//!
//! Demonstrates: `App` as the composition root, `MinimalPlugins`, a configured
//! `LogPlugin`, the `Plugin` trait (`build` and `finish`), configurable plugins, a
//! function plugin, a `PluginGroup` and `.set(...)`, the `Startup`, `Update` and
//! `PostUpdate` schedules, `AppExit` and the `info!`/`warn!` logging macros.
//!
//! Run with: `cargo run --example ch04_plugin_architecture`
//! More log output: `RUST_LOG=debug cargo run --example ch04_plugin_architecture`

use bevy::app::PluginGroupBuilder;
use bevy::diagnostic::FrameCount;
use bevy::log::{BoxedFmtLayer, LogPlugin, tracing_subscriber};
use bevy::prelude::*;

// ANCHOR: main
fn main() -> AppExit {
    App::new()
        .add_plugins((
            MinimalPlugins,
            LogPlugin {
                fmt_layer: log_without_timestamps,
                ..default()
            },
            // Our own group, with one plugin replaced by a configured instance.
            ProductionLinePlugins.set(LayoutPlugin {
                stations: vec![("Saw", 3), ("Drill", 4), ("Paint", 6), ("Pack", 2)],
                release_every: 4,
            }),
            StopAfter {
                ticks: 60,
                min_shipped: 6,
            },
        ))
        .run()
}
// ANCHOR_END: main

// ANCHOR: fmt_layer
/// Log lines without timestamps and module paths: short, stable output for the book.
fn log_without_timestamps(_app: &mut App) -> Option<BoxedFmtLayer> {
    Some(Box::new(
        tracing_subscriber::fmt::Layer::default()
            .without_time()
            .with_target(false)
            .with_writer(std::io::stderr),
    ))
}
// ANCHOR_END: fmt_layer

// ---------------------------------------------------------------------------
// Shared data types
// ---------------------------------------------------------------------------

// ANCHOR: data
/// A machine on the line. `index` is its position, starting at 0.
#[derive(Component)]
struct Station {
    index: usize,
    cycle_ticks: u32,
}

/// Parts waiting in front of a station.
#[derive(Component, Default)]
struct Queue(u32);

/// Remaining ticks of the part being processed, if any.
#[derive(Component, Default)]
struct Busy(Option<u32>);

/// The line layout, made available to every plugin as a resource.
#[derive(Resource, Clone)]
struct LineLayout {
    stations: Vec<(&'static str, u32)>,
    release_every: u32,
}

/// Parts that left the last station.
#[derive(Resource, Default)]
struct Shipped(u32);
// ANCHOR_END: data

// ---------------------------------------------------------------------------
// The plugin group
// ---------------------------------------------------------------------------

// ANCHOR: plugin_group
/// Everything that makes up the simulated line, as one unit.
struct ProductionLinePlugins;

impl PluginGroup for ProductionLinePlugins {
    fn build(self) -> PluginGroupBuilder {
        PluginGroupBuilder::start::<Self>()
            .add(MetricsPlugin { report_every: 20 })
            .add(LayoutPlugin::default())
            .add(flow_plugin)
    }
}
// ANCHOR_END: plugin_group

// ---------------------------------------------------------------------------
// Layout: a configurable plugin
// ---------------------------------------------------------------------------

// ANCHOR: layout_plugin
/// Spawns the stations. Its fields are the plugin's configuration.
struct LayoutPlugin {
    stations: Vec<(&'static str, u32)>,
    release_every: u32,
}

impl Default for LayoutPlugin {
    fn default() -> Self {
        Self {
            stations: vec![("Press", 3), ("Assembly", 5)],
            release_every: 5,
        }
    }
}

impl Plugin for LayoutPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(LineLayout {
            stations: self.stations.clone(),
            release_every: self.release_every,
        })
        .add_systems(Startup, spawn_stations);
    }
}

fn spawn_stations(mut commands: Commands, layout: Res<LineLayout>) {
    for (index, &(name, cycle_ticks)) in layout.stations.iter().enumerate() {
        // Commands queue the spawn; Chapter 5 explains when it is applied.
        commands.spawn((
            Name::new(name),
            Station { index, cycle_ticks },
            Queue::default(),
            Busy::default(),
        ));
    }
    info!("line ready: {} stations", layout.stations.len());
}
// ANCHOR_END: layout_plugin

// ---------------------------------------------------------------------------
// Flow: a plugin that is just a function
// ---------------------------------------------------------------------------

// ANCHOR: flow_plugin
/// Moves parts through the line. A plugin without configuration can be a function.
fn flow_plugin(app: &mut App) {
    app.init_resource::<Shipped>()
        .add_systems(Update, (release_parts, process_stations).chain());
}

/// Feeds a new part into the first station every `release_every` ticks.
fn release_parts(
    frame: Res<FrameCount>,
    layout: Res<LineLayout>,
    mut stations: Query<(&Station, &mut Queue)>,
) {
    if !frame.0.is_multiple_of(layout.release_every) {
        return;
    }
    for (station, mut queue) in &mut stations {
        if station.index == 0 {
            queue.0 += 1;
        }
    }
}

/// Advances every station by one tick and hands finished parts downstream.
fn process_stations(
    mut stations: Query<(&Name, &Station, &mut Queue, &mut Busy)>,
    mut shipped: ResMut<Shipped>,
) {
    let mut finished_at = Vec::new();
    for (name, station, mut queue, mut busy) in &mut stations {
        busy.0 = match busy.0 {
            Some(1) => {
                finished_at.push(station.index);
                None
            }
            Some(remaining) => Some(remaining - 1),
            None => None,
        };
        if busy.0.is_none() && queue.0 > 0 {
            queue.0 -= 1;
            busy.0 = Some(station.cycle_ticks);
            debug!("{name} starts a part");
        }
    }
    // Second pass: deliver finished parts to the next station's queue.
    for (_, station, mut queue, _) in &mut stations {
        if station.index > 0 {
            queue.0 += finished_at
                .iter()
                .filter(|&&i| i + 1 == station.index)
                .count() as u32;
        }
    }
    let last = stations
        .iter()
        .map(|(_, s, _, _)| s.index)
        .max()
        .unwrap_or(0);
    shipped.0 += finished_at.iter().filter(|&&i| i == last).count() as u32;
}
// ANCHOR_END: flow_plugin

// ---------------------------------------------------------------------------
// Metrics: a plugin that uses `finish`
// ---------------------------------------------------------------------------

// ANCHOR: metrics_plugin
/// Tracks station utilization and logs a report every `report_every` ticks.
struct MetricsPlugin {
    report_every: u32,
}

/// Ticks each station spent busy, indexed by `Station::index`.
#[derive(Resource)]
struct Utilization {
    busy_ticks: Vec<u32>,
    report_every: u32,
}

impl Plugin for MetricsPlugin {
    fn build(&self, app: &mut App) {
        // `.after` orders two systems (Chapter 6); `PostUpdate` runs after `Update`.
        app.add_systems(Update, track_utilization.after(process_stations))
            .add_systems(PostUpdate, report_metrics);
    }

    // `finish` runs after *every* plugin has been built, so the layout resource
    // exists here even though `LayoutPlugin` is added after this plugin.
    fn finish(&self, app: &mut App) {
        let station_count = app.world().resource::<LineLayout>().stations.len();
        app.insert_resource(Utilization {
            busy_ticks: vec![0; station_count],
            report_every: self.report_every,
        });
    }
}

fn track_utilization(
    stations: Query<(&Station, &Busy)>,
    mut stats: ResMut<Utilization>,
) {
    for (station, busy) in &stations {
        if busy.0.is_some() {
            stats.busy_ticks[station.index] += 1;
        }
    }
}

fn report_metrics(
    frame: Res<FrameCount>,
    stats: Res<Utilization>,
    shipped: Res<Shipped>,
    stations: Query<(&Name, &Station, &Queue)>,
) {
    let ticks = frame.0 + 1; // `FrameCount` is only incremented in `Last`
    if !ticks.is_multiple_of(stats.report_every) {
        return;
    }
    let mut rows: Vec<_> = stations.iter().collect();
    rows.sort_by_key(|(_, station, _)| station.index);
    let summary: Vec<String> = rows
        .iter()
        .map(|(name, station, queue)| {
            let busy = 100 * stats.busy_ticks[station.index] / ticks;
            format!("{name} {busy}% (q {})", queue.0)
        })
        .collect();
    info!(
        "t={ticks:>3}s shipped {:>2} | {}",
        shipped.0,
        summary.join(", ")
    );
    for (name, _, queue) in &rows {
        if queue.0 >= 3 {
            warn!("{name} is a bottleneck: {} parts waiting", queue.0);
        }
    }
}
// ANCHOR_END: metrics_plugin

// ---------------------------------------------------------------------------
// Stopping the app
// ---------------------------------------------------------------------------

// ANCHOR: stop_after
/// Ends the run after `ticks` updates. The exit code reports whether the line
/// met its throughput target.
struct StopAfter {
    ticks: u32,
    min_shipped: u32,
}

#[derive(Resource)]
struct RunLimit {
    ticks: u32,
    min_shipped: u32,
}

impl Plugin for StopAfter {
    fn build(&self, app: &mut App) {
        app.insert_resource(RunLimit {
            ticks: self.ticks,
            min_shipped: self.min_shipped,
        })
        .add_systems(PostUpdate, stop_when_done.after(report_metrics));
    }
}

fn stop_when_done(
    frame: Res<FrameCount>,
    limit: Res<RunLimit>,
    shipped: Res<Shipped>,
    mut exit: MessageWriter<AppExit>,
) {
    // `FrameCount` counts completed updates: it is 0 during the first one.
    if frame.0 + 1 < limit.ticks {
        return;
    }
    if shipped.0 >= limit.min_shipped {
        info!(
            "target met ({} >= {}), exiting",
            shipped.0, limit.min_shipped
        );
        exit.write(AppExit::Success);
    } else {
        error!("target missed ({} < {})", shipped.0, limit.min_shipped);
        exit.write(AppExit::error()); // exit code 1
    }
}
// ANCHOR_END: stop_after

#[cfg(test)]
mod tests {
    use super::*;

    /// `MinimalPlugins` plus `plugins`, built and ready for `app.update()`.
    fn line_app<M>(plugins: impl bevy::app::Plugins<M>) -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, plugins));
        app.finish();
        app.cleanup();
        app
    }

    #[test]
    fn a_part_ships_after_passing_every_station() {
        let mut app = line_app(ProductionLinePlugins.set(LayoutPlugin {
            stations: vec![("A", 2), ("B", 3)],
            release_every: 100, // a single part, released in the first update
        }));
        // A works on it in updates 0-2; B picks it up in update 3 and
        // finishes it in update 6.
        for _ in 0..6 {
            app.update();
        }
        assert_eq!(app.world().resource::<Shipped>().0, 0);
        app.update();
        assert_eq!(app.world().resource::<Shipped>().0, 1);
        assert_eq!(app.world().resource::<Utilization>().busy_ticks, [2, 3]);
    }

    #[test]
    fn missing_the_target_exits_with_an_error() {
        let mut app = line_app((
            ProductionLinePlugins,
            StopAfter {
                ticks: 10,
                min_shipped: 100,
            },
        ));
        for _ in 0..9 {
            app.update();
            assert_eq!(app.should_exit(), None);
        }
        app.update();
        assert_eq!(app.should_exit(), Some(AppExit::error()));
    }
}
