//! The twin's golden recording (Volume 2, Chapter 17): an hour of the default
//! line, recorded once and committed, which the twin must still produce,
//! sample for sample. The KPI report says *that* a run changed; this test
//! says *where*: the first signal, and the moment, at which it did.
//!
//! The run is deterministic (Chapter 2's streams), so a difference is a
//! change of the model, of its random streams or of the signal layer. If the
//! change is intended, record the fixture again:
//!
//! ```sh
//! cargo test -p twin2-core --test recorded -- --ignored
//! ```

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use bevy::prelude::*;
use bevy::state::app::StatesPlugin;
use bevy::time::TimeUpdateStrategy;
use twin2_core::prelude::*;
use twin2_recording::prelude::*;
use twin2_signals::prelude::*;

const STEPS_PER_UPDATE: u32 = 600;
const SEED: u64 = 7;
const HOURS: f64 = 1.0;

// ANCHOR: golden
/// The committed recording.
fn golden() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/default-line-seed7-1h.mcap")
}

/// Records `HOURS` of the default line with seed `SEED` into `path`.
fn record_run(path: &Path) {
    let config = LineConfig {
        seed: SEED,
        ..LineConfig::default()
    };
    let core = TwinCorePlugin {
        config: Some(config),
    };
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, StatesPlugin, core, McapRecorderPlugin))
        .insert_resource(TimeUpdateStrategy::FixedTimesteps(STEPS_PER_UPDATE))
        .insert_resource(RecordInto(path.to_path_buf()))
        .add_systems(
            FixedUpdate,
            start_at_first_step
                .after(TwinSignalsSync)
                .before(SignalSystems::Acquire),
        );
    let step = app.world().resource::<Time<Fixed>>().timestep();
    app.world_mut()
        .resource_mut::<Time<Virtual>>()
        .set_max_delta(step * STEPS_PER_UPDATE);
    app.finish();
    app.cleanup();
    while app.world().resource::<LineKpis>().sim_seconds < HOURS * 3600.0 - 1e-6 {
        app.update();
    }
    stop_recording(app.world_mut()).unwrap();
}

#[derive(Resource)]
struct RecordInto(PathBuf);

/// Starts recording once the line's signals exist: small chunks and no
/// message indexes, for a small fixture.
fn start_at_first_step(world: &mut World) {
    let Some(RecordInto(path)) = world.remove_resource::<RecordInto>() else {
        return;
    };
    let info = BTreeMap::from([
        ("line".to_string(), "LineConfig::default()".to_string()),
        ("seed".to_string(), SEED.to_string()),
    ]);
    let settings = RecorderSettings {
        chunk_every_s: 600.0,
        message_indexes: false,
        ..default()
    };
    start_recording(world, path, info, settings).unwrap();
}
// ANCHOR_END: golden

// ANCHOR: golden_test
#[test]
fn the_twin_still_produces_its_golden_recording() {
    let path = TempFile::new("golden-now.mcap");
    record_run(&path);
    let golden = McapRecording::open(golden()).expect("the committed recording");
    let now = McapRecording::open(&path).unwrap();
    let all = Selection::all();
    let (expected, got) = (golden.samples(&all).unwrap(), now.samples(&all).unwrap());
    let first =
        (0..expected.len().max(got.len())).find(|&i| expected.get(i) != got.get(i));
    if let Some(i) = first {
        panic!(
            "sample {i} of {} differs from the golden recording:\n  \
             expected {:?}\n  got      {:?}\n\
             If the change of the twin is intended, record it again:\n  \
             cargo test -p twin2-core --test recorded -- --ignored",
            expected.len(),
            expected.get(i),
            got.get(i)
        );
    }
    let quality = |r: &McapRecording| r.quality_events(&all).unwrap();
    assert_eq!(quality(&now), quality(&golden));
}
// ANCHOR_END: golden_test

/// Writes the golden recording. Run it after an intended change.
#[test]
#[ignore = "writes the golden recording into tests/fixtures"]
fn record_the_golden_recording() {
    record_run(&golden());
    let recording = McapRecording::open(golden()).unwrap();
    let faults = recording
        .samples(&Selection::all())
        .unwrap()
        .iter()
        .filter(|s| s.tag.ends_with(".fault") && s.value == Value::Bool(true))
        .count();
    println!(
        "{}: {} messages, {} failures, {} bytes",
        golden().display(),
        recording.message_count(),
        faults,
        std::fs::metadata(golden()).unwrap().len()
    );
}

const PREFIX: &str = "twin2-core-tests";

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
