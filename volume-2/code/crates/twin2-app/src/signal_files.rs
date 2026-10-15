//! Recording and replaying the twin's signals (Volume 2, Chapter 6):
//! `--record-signals FILE` keeps every sample the twin's signal layer
//! applied and writes it when the run ends; `--replay-signals FILE` feeds
//! the twin's sensors that appear in a recording from that recording, from
//! the start of the run, while everything else stays simulated.
//!
//! The file's extension chooses the format. This program knows `.csv`
//! (`twin2_signals::replay::Recording`); a format is one more arm in
//! [`RecordingFormat`] and in the two functions that match on it (Chapter 17
//! adds `.mcap`).

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use bevy::prelude::*;
use twin2_core::prelude::*;
use twin2_signals::prelude::*;

// ANCHOR: format
/// The recording formats this program reads and writes, by extension.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecordingFormat {
    /// `tag,at_s,arrived_s,value,quality`, one row per sample.
    Csv,
}

impl RecordingFormat {
    pub fn of(path: &Path) -> Result<Self, String> {
        match path.extension().and_then(|e| e.to_str()) {
            Some("csv") => Ok(Self::Csv),
            other => Err(format!(
                "{}: recordings are `.csv` files, not `{}`",
                path.display(),
                other.map_or("without an extension".to_string(), |e| format!(".{e}"))
            )),
        }
    }
}
// ANCHOR_END: format

/// `--record-signals`: where the recording goes when the run ends.
#[derive(Resource, Debug, Clone)]
struct RecordTo(PathBuf, RecordingFormat);

/// `--replay-signals`: a recording waiting for the first step, and then the
/// source that plays it.
#[derive(Resource)]
struct Replay {
    path: PathBuf,
    pending: Option<(Box<dyn ReplayReader>, f64)>,
    /// The tags in the recording: these sensors are fed from it.
    tags: HashSet<String>,
    source: Option<Entity>,
}

// ANCHOR: add_signal_files
/// Sets up what `--record-signals` and `--replay-signals` ask for. Fails,
/// before anything runs, if a file has a format this program does not
/// know or a recording cannot be read.
pub fn add_signal_files(
    app: &mut App,
    record: Option<&Path>,
    replay: Option<&Path>,
) -> Result<(), String> {
    if let Some(path) = record {
        let format = RecordingFormat::of(path)?;
        if !app.is_plugin_added::<RecorderPlugin>() {
            app.add_plugins(RecorderPlugin);
        }
        app.world_mut().resource_mut::<Recorder>().active = true;
        app.insert_resource(RecordTo(path.to_path_buf(), format))
            .add_systems(Last, write_on_exit.run_if(on_message::<AppExit>));
    }
    if let Some(path) = replay {
        let (reader, start_s, tags) = match RecordingFormat::of(path)? {
            RecordingFormat::Csv => {
                let file = std::fs::File::open(path)
                    .map_err(|e| format!("{}: {e}", path.display()))?;
                let recording = Recording::read_csv(file)
                    .map_err(|e| format!("{}: {e}", path.display()))?;
                let tags = recording.samples.iter().map(|s| s.tag.clone()).collect();
                let start_s = recording.start_s().unwrap_or(0.0);
                let reader: Box<dyn ReplayReader> = Box::new(recording.reader());
                (reader, start_s, tags)
            }
        };
        if !app.is_plugin_added::<ReplaySourcePlugin>() {
            app.add_plugins(ReplaySourcePlugin);
        }
        app.insert_resource(Replay {
            path: path.to_path_buf(),
            pending: Some((reader, start_s)),
            tags,
            source: None,
        })
        .add_systems(
            FixedUpdate,
            follow_replay
                .after(TwinSignalsSync)
                .before(SignalSystems::Acquire),
        );
    }
    Ok(())
}
// ANCHOR_END: add_signal_files

// ANCHOR: follow_replay
/// Starts the replay at the first step, so that the recording's start falls
/// on the run's start, and points every sensor in the recording at it,
/// including the sensors of a rebuilt or loaded line. Actuators stay with
/// the simulation: commands must reach the plant.
fn follow_replay(
    mut commands: Commands,
    clock: Res<SignalClock>,
    mut replay: ResMut<Replay>,
    signals: Query<(Entity, &Signal), Added<Signal>>,
) {
    if let Some((reader, start_s)) = replay.pending.take() {
        let source = ReplaySource::new(reader, start_s, clock.now_s);
        let name = Name::new(format!("replay of {}", replay.path.display()));
        replay.source = Some(commands.spawn((name, source)).id());
    }
    let Some(source) = replay.source else {
        return;
    };
    for (entity, signal) in &signals {
        if signal.kind == SignalKind::Sensor && replay.tags.contains(&signal.tag) {
            commands.entity(entity).insert(FedBy(source));
        }
    }
}
// ANCHOR_END: follow_replay

/// For apps that end with `AppExit` (the window): writes the recording.
fn write_on_exit(world: &mut World) {
    match finish_signal_files(world) {
        Ok(lines) => lines.iter().for_each(|line| println!("{line}")),
        Err(error) => eprintln!("{error}"),
    }
}

// ANCHOR: finish_signal_files
/// Writes the recording, if the run records, and says what the signal files
/// did, in lines for the report.
pub fn finish_signal_files(world: &mut World) -> Result<Vec<String>, String> {
    let mut lines = Vec::new();
    if let Some(RecordTo(path, format)) = world.remove_resource::<RecordTo>() {
        let mut recorder = world.resource_mut::<Recorder>();
        recorder.active = false;
        let recording = std::mem::take(&mut recorder.recording);
        let signals: HashSet<&str> =
            recording.samples.iter().map(|s| s.tag.as_str()).collect();
        let count = signals.len();
        match format {
            RecordingFormat::Csv => {
                let file = std::fs::File::create(&path)
                    .map_err(|e| format!("{}: {e}", path.display()))?;
                recording
                    .write_csv(std::io::BufWriter::new(file))
                    .map_err(|e| format!("{}: {e}", path.display()))?;
            }
        }
        lines.push(format!(
            "Signals recorded to {}: {} samples of {count} signals",
            path.display(),
            recording.samples.len()
        ));
    }
    let replayed = world.get_resource::<Replay>().and_then(|replay| {
        let source = replay.source?;
        let played = world.get::<ReplaySource>(source)?;
        Some((
            replay.path.clone(),
            source,
            played.delivered,
            played.skipped,
        ))
    });
    if let Some((path, source, delivered, skipped)) = replayed {
        let mut fed = world.query::<&FedBy>();
        let sensors = fed.iter(world).filter(|f| f.0 == source).count();
        lines.push(format!(
            "Signals replayed from {}: {delivered} samples to {sensors} sensors, \
             {skipped} skipped",
            path.display()
        ));
    }
    Ok(lines)
}
// ANCHOR_END: finish_signal_files
