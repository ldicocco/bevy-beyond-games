// harness: headless
//! A CSV sensor log as a custom asset type, with summary statistics.
//!
//! Demonstrates: `#[derive(Asset)]`, a custom `AssetLoader` with settings and
//! a typed error, labeled sub-assets (`log.csv#oven`), `AssetServer::load` and
//! `load_builder().with_settings(..)`, load states, `AssetEvent` and
//! `AssetLoadFailedEvent` messages, an embedded asset, assets in a headless app.
//!
//! Run with: `cargo run --example ch16_csv_dataset`

use std::path::{Path, PathBuf};

use bevy::asset::io::Reader;
use bevy::asset::io::embedded::EmbeddedAssetRegistry;
use bevy::asset::{
    AssetLoadError, AssetLoadFailedEvent, AssetLoader, LoadContext, ReflectAsset,
};
use bevy::prelude::*;
use serde::{Deserialize, Serialize};

// ANCHOR: asset_types
/// One row of a sensor log.
#[derive(Debug, Clone, Deserialize, Reflect)]
struct Sample {
    time_s: f32,
    station: String,
    temperature_c: f32,
    vibration_mm_s: f32,
}

/// A whole sensor log file, loaded as one asset.
#[derive(Asset, Reflect, Debug)]
#[reflect(Asset)]
struct SensorLog {
    samples: Vec<Sample>,
    stations: Vec<String>,
    /// One labeled sub-asset per station, in the order of `stations`.
    series: Vec<Handle<StationSeries>>,
    skipped_rows: usize,
}

/// The temperature series of one station, stored as a labeled sub-asset:
/// `press_line_log.csv#oven`.
#[derive(Asset, Reflect, Debug)]
#[reflect(Asset)]
struct StationSeries {
    time_s: Vec<f32>,
    temperature_c: Vec<f32>,
}
// ANCHOR_END: asset_types

// ANCHOR: loader
#[derive(Default, TypePath)]
struct SensorLogLoader;

/// Per-load options. They can also come from a `.meta` file next to the asset.
#[derive(Debug, Default, Clone, Serialize, Deserialize)]
struct SensorLogSettings {
    skip_malformed_rows: bool,
}

#[derive(Debug, thiserror::Error)]
enum SensorLogError {
    #[error("could not read the file: {0}")]
    Io(#[from] std::io::Error),
    #[error("malformed row: {0}")]
    Row(#[from] csv::Error),
    #[error("the log contains no samples")]
    Empty,
}

impl AssetLoader for SensorLogLoader {
    type Asset = SensorLog;
    type Settings = SensorLogSettings;
    type Error = SensorLogError;

    async fn load(
        &self,
        reader: &mut dyn Reader,
        settings: &SensorLogSettings,
        load_context: &mut LoadContext<'_>,
    ) -> Result<SensorLog, SensorLogError> {
        // Runs on the IO task pool, never on the thread that runs your systems.
        let mut bytes = Vec::new();
        reader.read_to_end(&mut bytes).await?;

        let mut samples = Vec::new();
        let mut skipped_rows = 0;
        for row in csv::Reader::from_reader(bytes.as_slice()).deserialize::<Sample>() {
            match row {
                Ok(sample) => samples.push(sample),
                Err(_) if settings.skip_malformed_rows => skipped_rows += 1,
                Err(error) => return Err(error.into()),
            }
        }
        if samples.is_empty() {
            return Err(SensorLogError::Empty);
        }

        let mut stations: Vec<String> = Vec::new();
        for sample in &samples {
            if !stations.contains(&sample.station) {
                stations.push(sample.station.clone());
            }
        }
        // One labeled sub-asset per station, addressable as `path#station`.
        // Keeping the handles in the root asset gives users direct access.
        let mut series = Vec::new();
        for station in &stations {
            let rows = samples.iter().filter(|sample| &sample.station == station);
            let station_series = StationSeries {
                time_s: rows.clone().map(|sample| sample.time_s).collect(),
                temperature_c: rows.map(|sample| sample.temperature_c).collect(),
            };
            series
                .push(load_context.add_labeled_asset(station.clone(), station_series));
        }

        Ok(SensorLog {
            samples,
            stations,
            series,
            skipped_rows,
        })
    }

    fn extensions(&self) -> &[&str] {
        &["csv"]
    }
}
// ANCHOR_END: loader

// ANCHOR: main
fn main() {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, AssetPlugin::default()))
        .init_asset::<SensorLog>()
        .init_asset::<StationSeries>()
        .init_asset_loader::<SensorLogLoader>();
    embed_reference_run(&mut app);
    app.add_systems(Startup, request_loads)
        .add_systems(
            Update,
            (log_asset_events, log_load_failures, report_when_settled).chain(),
        )
        .run();
}
// ANCHOR_END: main

// ANCHOR: embedded
/// Ships a known-good reference run inside the executable.
///
/// In a plugin crate you would write `embedded_asset!(app, "reference_run.csv")`
/// next to `lib.rs`; that macro derives the asset path from the crate layout.
/// A cargo example lives outside `src/`; calling the registry directly lets us
/// choose the asset path.
fn embed_reference_run(app: &mut App) {
    let registry = app.world().resource::<EmbeddedAssetRegistry>();
    registry.insert_asset(
        PathBuf::from(file!()), // only used when the `embedded_watcher` feature is on
        Path::new("ch16/reference_run.csv"),
        include_bytes!("../assets/ch16/reference_run.csv").as_slice(),
    );
}
// ANCHOR_END: embedded

// ANCHOR: request
/// Strong handles keep the assets alive for as long as this resource exists.
#[derive(Resource)]
struct Datasets {
    current: Handle<SensorLog>,
    night: Handle<SensorLog>,
    corrupt: Handle<SensorLog>,
    baseline: Handle<SensorLog>,
}

fn request_loads(mut commands: Commands, asset_server: Res<AssetServer>) {
    commands.insert_resource(Datasets {
        // A path relative to the `assets` folder (the default source).
        current: asset_server.load("ch16/press_line_log.csv"),
        // Loader settings for this one load.
        night: asset_server
            .load_builder()
            .with_settings(|settings: &mut SensorLogSettings| {
                settings.skip_malformed_rows = true;
            })
            .load("ch16/night_shift.csv"),
        // This file has a bad row and the default settings: the load fails.
        corrupt: asset_server.load("ch16/corrupt_log.csv"),
        // An asset compiled into the binary, served by the `embedded` source.
        baseline: asset_server.load("embedded://ch16/reference_run.csv"),
    });
}
// ANCHOR_END: request

// ANCHOR: events
fn log_asset_events(
    mut events: MessageReader<AssetEvent<SensorLog>>,
    asset_server: Res<AssetServer>,
) {
    for event in events.read() {
        if let AssetEvent::LoadedWithDependencies { id } = event {
            let path = asset_server.get_path(*id).unwrap();
            println!("loaded  {path}");
        }
    }
}

fn log_load_failures(mut failures: MessageReader<AssetLoadFailedEvent<SensorLog>>) {
    for failure in failures.read() {
        // Our loader's error type is inside; downcast to get it back.
        let reason = match &failure.error {
            AssetLoadError::AssetLoaderError(error) => error
                .error()
                .downcast_ref::<SensorLogError>()
                .map(ToString::to_string),
            _ => None,
        };
        let reason = reason.unwrap_or_else(|| failure.error.to_string());
        println!("FAILED  {}: {reason}", failure.path);
    }
}
// ANCHOR_END: events

// ANCHOR: report
/// Waits until every load has either finished or failed, then reports.
fn report_when_settled(
    datasets: Res<Datasets>,
    asset_server: Res<AssetServer>,
    logs: Res<Assets<SensorLog>>,
    series: Res<Assets<StationSeries>>,
    mut exit: MessageWriter<AppExit>,
) {
    let handles = [
        &datasets.current,
        &datasets.night,
        &datasets.corrupt,
        &datasets.baseline,
    ];
    if handles
        .iter()
        .any(|handle| asset_server.load_state(*handle).is_loading())
    {
        return;
    }
    assert!(asset_server.load_state(&datasets.corrupt).is_failed());

    let current = logs.get(&datasets.current).unwrap();
    let night = logs.get(&datasets.night).unwrap();
    let baseline = logs.get(&datasets.baseline).unwrap();
    println!("\ndataset        rows  skipped");
    for (name, log) in [
        ("current", current),
        ("night", night),
        ("baseline", baseline),
    ] {
        println!(
            "{name:<12} {:>6}  {:>7}",
            log.samples.len(),
            log.skipped_rows
        );
    }

    println!("\nstation  mean temp (C)  baseline   delta  max vib (mm/s)");
    for station in &current.stations {
        let now = mean_temperature(current, station);
        let reference = mean_temperature(baseline, station);
        let delta = now - reference;
        let vibration = max_vibration(current, station);
        println!(
            "{station:<8} {now:>13.1} {reference:>9.1} {delta:>+7.1} {vibration:>15.2}"
        );
    }

    // A sub-asset, reached through the handle stored in its root asset.
    let index = current.stations.iter().position(|s| s == "oven").unwrap();
    let oven_handle = &current.series[index];
    let oven = series.get(oven_handle).unwrap();
    let (peak_index, peak) = oven
        .temperature_c
        .iter()
        .enumerate()
        .max_by(|a, b| a.1.total_cmp(b.1))
        .unwrap();
    println!(
        "\n{}: {} points, peak {peak:.1} C at t = {} s",
        asset_server.get_path(oven_handle).unwrap(),
        oven.time_s.len(),
        oven.time_s[peak_index]
    );
    exit.write(AppExit::Success);
}

fn mean_temperature(log: &SensorLog, station: &str) -> f32 {
    let values: Vec<f32> = log
        .samples
        .iter()
        .filter(|sample| sample.station == station)
        .map(|sample| sample.temperature_c)
        .collect();
    values.iter().sum::<f32>() / values.len() as f32
}

fn max_vibration(log: &SensorLog, station: &str) -> f32 {
    log.samples
        .iter()
        .filter(|sample| sample.station == station)
        .map(|sample| sample.vibration_mm_s)
        .fold(0.0, f32::max)
}
// ANCHOR_END: report

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::asset::LoadState;
    use std::time::{Duration, Instant};

    fn sample(station: &str, temperature_c: f32, vibration_mm_s: f32) -> Sample {
        Sample {
            time_s: 0.0,
            station: station.to_string(),
            temperature_c,
            vibration_mm_s,
        }
    }

    fn log(samples: Vec<Sample>) -> SensorLog {
        SensorLog {
            samples,
            stations: Vec::new(),
            series: Vec::new(),
            skipped_rows: 0,
        }
    }

    #[test]
    fn statistics_only_look_at_one_station() {
        let log = log(vec![
            sample("press", 70.0, 2.0),
            sample("oven", 180.0, 0.5),
            sample("press", 80.0, 2.5),
            sample("press", 90.0, 1.5),
        ]);
        assert_eq!(mean_temperature(&log, "press"), 80.0);
        assert_eq!(mean_temperature(&log, "oven"), 180.0);
        assert_eq!(max_vibration(&log, "press"), 2.5);
        assert_eq!(max_vibration(&log, "oven"), 0.5);
    }

    /// An app with the asset plugin and our loader, reading from `assets/`.
    fn asset_app() -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<SensorLog>()
            .init_asset::<StationSeries>()
            .init_asset_loader::<SensorLogLoader>();
        app
    }

    /// Updates the app until `handle` has finished loading or failed.
    fn wait_for<A: Asset>(app: &mut App, handle: &Handle<A>) -> LoadState {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            app.update();
            let state = app.world().resource::<AssetServer>().load_state(handle);
            if !state.is_loading() || Instant::now() > deadline {
                return state;
            }
        }
    }

    #[test]
    fn loader_skips_malformed_rows_when_asked_and_adds_one_series_per_station() {
        let mut app = asset_app();
        let handle: Handle<SensorLog> = app
            .world()
            .resource::<AssetServer>()
            .load_builder()
            .with_settings(|settings: &mut SensorLogSettings| {
                settings.skip_malformed_rows = true;
            })
            .load("ch16/night_shift.csv");
        assert!(wait_for(&mut app, &handle).is_loaded());

        let log = app
            .world()
            .resource::<Assets<SensorLog>>()
            .get(&handle)
            .unwrap();
        assert_eq!((log.samples.len(), log.skipped_rows), (358, 2));
        assert_eq!(log.stations, ["press", "oven", "pack"]);
        let series = app.world().resource::<Assets<StationSeries>>();
        let points: usize = log
            .series
            .iter()
            .map(|handle| series.get(handle).unwrap().temperature_c.len())
            .sum();
        assert_eq!(points, log.samples.len());
    }

    #[test]
    fn loader_rejects_a_malformed_row_by_default() {
        let mut app = asset_app();
        let handle: Handle<SensorLog> = app
            .world()
            .resource::<AssetServer>()
            .load("ch16/corrupt_log.csv");
        let state = wait_for(&mut app, &handle);
        let LoadState::Failed(error) = state else {
            panic!("expected a failed load, got {state:?}");
        };
        let AssetLoadError::AssetLoaderError(error) = error.as_ref() else {
            panic!("expected a loader error, got {error}");
        };
        let error = error.error().downcast_ref::<SensorLogError>();
        assert!(matches!(error, Some(SensorLogError::Row(_))), "{error:?}");
    }

    #[test]
    fn a_labeled_sub_asset_can_be_loaded_by_its_path() {
        let mut app = asset_app();
        let handle: Handle<StationSeries> = app
            .world()
            .resource::<AssetServer>()
            .load("ch16/press_line_log.csv#oven");
        assert!(wait_for(&mut app, &handle).is_loaded());
        let oven = app
            .world()
            .resource::<Assets<StationSeries>>()
            .get(&handle)
            .unwrap();
        assert_eq!(oven.time_s.len(), 180);
        assert_eq!(oven.time_s.len(), oven.temperature_c.len());
    }
}
