//! Recording the twin into MCAP files and replaying them (Volume 2, Chapter
//! 17): a replayed twin's sensors repeat the recording exactly, whatever its
//! own seed, and shadow mode finds the station whose cycle the model gets
//! wrong.

use std::path::{Path, PathBuf};

use bevy::prelude::*;
use bevy::state::app::StatesPlugin;
use bevy::time::TimeUpdateStrategy;
use twin2_app::load_plant;
use twin2_app::shadow::{CycleShadow, ShadowPlugin};
use twin2_app::signal_files::{add_signal_files, finish_signal_files};
use twin2_control::prelude::*;
use twin2_core::prelude::*;
use twin2_recording::prelude::*;
use twin2_recording::trim;
use twin2_scenarios::prelude::*;
use twin2_signals::prelude::*;

const STEPS_PER_UPDATE: u32 = 7200;

const PREFIX: &str = "twin2-app-tests";

/// A file in the system's temporary folder, named after this process so
/// that concurrent test runs never share one, and removed when the test
/// ends, whether it passes or fails.
struct TempFile(PathBuf);

impl TempFile {
    fn new(name: &str) -> Self {
        let file = format!("{PREFIX}-{}-{name}", std::process::id());
        let path = std::env::temp_dir().join(file);
        let _ = std::fs::remove_file(&path);
        Self(path)
    }
}

impl std::ops::Deref for TempFile {
    type Target = Path;

    fn deref(&self) -> &Path {
        &self.0
    }
}

impl AsRef<Path> for TempFile {
    fn as_ref(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// A batch twin as `twin2-headless` builds it, with its signal files.
fn plant_app(
    plant: &str,
    seed: u64,
    record: Option<&Path>,
    replay: Option<&Path>,
    shadow: bool,
) -> App {
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        AssetPlugin::default(),
        StatesPlugin,
        TwinCorePlugin::default(),
        TwinScenariosPlugin {
            plant: plant.to_string(),
            seed: Some(seed),
        },
        TwinControlPlugin,
    ))
    .insert_resource(TimeUpdateStrategy::FixedTimesteps(STEPS_PER_UPDATE));
    add_signal_files(&mut app, record, replay).unwrap();
    if shadow {
        app.add_plugins(ShadowPlugin);
    }
    app.finish();
    app.cleanup();
    load_plant(&mut app).expect("the plant loads");
    let step = app.world().resource::<Time<Fixed>>().timestep();
    app.world_mut()
        .resource_mut::<Time<Virtual>>()
        .set_max_delta(step * STEPS_PER_UPDATE);
    app
}

fn run_hours(app: &mut App, hours: f64) {
    let target = app.world().resource::<LineKpis>().sim_seconds + hours * 3600.0;
    while app.world().resource::<LineKpis>().sim_seconds < target - 1e-6 {
        app.update();
    }
}

/// The sensors' samples of a recording.
fn sensor_samples(recording: &McapRecording) -> Vec<RecordedSample> {
    let sensors = recording
        .signals()
        .iter()
        .filter(|s| s.channel.kind == SignalKind::Sensor)
        .map(|s| s.channel.tag.clone());
    let selection = Selection::all().tags(sensors);
    recording.samples(&selection).unwrap()
}

// ANCHOR: replay_test
#[test]
fn a_replayed_twin_repeats_the_recorded_sensors_whatever_its_seed() {
    let original = TempFile::new("original.mcap");
    let mut app = plant_app("line1", 42, Some(&original), None, false);
    run_hours(&mut app, 1.0);
    finish_signal_files(app.world_mut()).unwrap();
    let recorded = McapRecording::open(&original).unwrap();
    assert_eq!(recorded.signals().len(), 55);
    assert_eq!(recorded.info()["plant"], "line1");
    assert_eq!(recorded.info()["seed"], "42");

    // Another seed: another run of the plant, but the sensors replay.
    let again = TempFile::new("again.mcap");
    let mut app = plant_app("line1", 7, Some(&again), Some(&original), false);
    run_hours(&mut app, 1.0);
    let lines = finish_signal_files(app.world_mut()).unwrap();
    assert!(lines[1].ends_with("to 45 sensors, 0 skipped"), "{lines:?}");
    let replayed = McapRecording::open(&again).unwrap();
    assert_eq!(sensor_samples(&replayed), sensor_samples(&recorded));
    // The actuators stayed with the simulation.
    for signal in replayed.signals() {
        let expected = match signal.channel.kind {
            SignalKind::Sensor => "replay",
            SignalKind::Actuator => "simulation",
        };
        assert_eq!(
            signal.channel.source_kind, expected,
            "{}",
            signal.channel.tag
        );
    }
}
// ANCHOR_END: replay_test

// ANCHOR: shadow_test
#[test]
fn shadow_mode_finds_the_station_whose_cycle_the_model_gets_wrong() {
    // The "plant": line 1 with a Mill 5 s slower than the line file says.
    let plant = TempFile::new("slow-mill.mcap");
    let mut app = plant_app("line1-slow-mill", 42, Some(&plant), None, false);
    run_hours(&mut app, 4.0);
    finish_signal_files(app.world_mut()).unwrap();
    // Only the Mill's signals, as a device on the Mill would deliver them.
    let recording = McapRecording::open(&plant).unwrap();
    let mill: Vec<String> = (recording.signals().iter())
        .map(|s| s.channel.tag.clone())
        .filter(|tag| tag.starts_with("mill."))
        .collect();
    let mill_only = TempFile::new("mill-only.mcap");
    trim(&recording, &Selection::all().tags(mill), &mill_only).unwrap();

    let mut twin = plant_app("line1", 42, None, Some(&mill_only), true);
    run_hours(&mut twin, 4.0);
    let world = twin.world_mut();
    let mut shadows = world.query::<(&Name, &CycleShadow)>();
    let shadows: Vec<(String, f64, u64)> = shadows
        .iter(world)
        .map(|(name, s)| (name.to_string(), s.measured_s() - s.model_s, s.cycles))
        .collect();
    assert_eq!(shadows.len(), 1, "{shadows:?}");
    let (name, residual, parts) = &shadows[0];
    assert_eq!(name, "Mill");
    assert!(*parts > 150, "{parts}");
    assert!((3.0..7.5).contains(residual), "{residual}");
    // The residual is a signal of its own, fed by the shadow.
    let signal = world
        .resource::<SignalIndex>()
        .tag("mill.cycle_residual")
        .unwrap();
    let reading = world.get::<Reading>(signal).unwrap();
    assert!(
        reading.value.as_number().is_some_and(|r| r > 0.0),
        "{reading:?}"
    );
}
// ANCHOR_END: shadow_test
