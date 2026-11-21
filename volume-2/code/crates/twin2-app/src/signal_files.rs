//! Recording and replaying the twin's signals (Volume 2, Chapters 6 and 17):
//! `--record-signals FILE` keeps every sample the twin's signal layer
//! applied; `--replay-signals FILE` feeds the twin's sensors that appear in
//! a recording from that recording, from the start of the run, while
//! everything else stays simulated.
//!
//! The file's extension chooses the format: `.csv` (Chapter 6's
//! `twin2_signals::replay::Recording`, kept in memory and written when the
//! run ends) or `.mcap` (Chapter 17's `twin2-recording`: written by a thread
//! while the run goes on, with the tag map, quality changes, commands and
//! link states). A format is one more arm in [`RecordingFormat`] and in the
//! functions that match on it.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};

use bevy::prelude::*;
use twin2_core::prelude::*;
use twin2_recording::prelude::*;
use twin2_recording::{FinishOnExit, RecordingFinished};
use twin2_scenarios::prelude::PlantChoice;
use twin2_signals::prelude::*;

// ANCHOR: format
/// The recording formats this program reads and writes, by extension.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecordingFormat {
    /// `tag,at_s,arrived_s,value,quality`, one row per sample (Chapter 6).
    Csv,
    /// One MCAP channel per signal, plus the tag map and the events of the
    /// signal layer (Chapter 17).
    Mcap,
}

impl RecordingFormat {
    pub fn of(path: &Path) -> Result<Self, String> {
        match path.extension().and_then(|e| e.to_str()) {
            Some("csv") => Ok(Self::Csv),
            Some("mcap") => Ok(Self::Mcap),
            other => Err(format!(
                "{}: recordings are `.csv` or `.mcap` files, not {}",
                path.display(),
                other.map_or("a file with no extension".into(), |e| format!("`.{e}`"))
            )),
        }
    }
}
// ANCHOR_END: format

/// `--record-signals`: where the recording goes.
#[derive(Resource, Debug, Clone)]
struct RecordTo(PathBuf, RecordingFormat);

/// What the MCAP recorder said when it finished the file itself, at exit.
#[derive(Resource, Debug, Default)]
struct FinishedAtExit(Option<RecordingStats>);

/// A source of a replay, waiting for the first step.
struct PendingSource {
    name: String,
    reader: Box<dyn ReplayReader>,
    /// The recorded states of the link that fed these signals, if any.
    link: Option<LinkReplay>,
}

/// `--replay-signals`: the recording's sources waiting for the first step,
/// and then the entities that play them.
#[derive(Resource)]
struct Replay {
    path: PathBuf,
    /// The recording's start: it falls on the run's first step.
    start_s: f64,
    pending: Vec<PendingSource>,
    /// The sensors in the recording, and which source feeds each.
    feeds: HashMap<String, usize>,
    sources: Vec<Entity>,
}

// ANCHOR: add_signal_files
/// Sets up what `--record-signals` and `--replay-signals` ask for. Fails,
/// before anything runs, if a file has a format this program does not
/// know, a recording cannot be read or a file cannot be created.
pub fn add_signal_files(
    app: &mut App,
    record: Option<&Path>,
    replay: Option<&Path>,
) -> Result<(), String> {
    if let (Some(record), Some(replay)) = (record, replay)
        && record == replay
    {
        return Err(format!(
            "{}: cannot replay and record one file",
            record.display()
        ));
    }
    if let Some(path) = replay {
        let replay = match RecordingFormat::of(path)? {
            RecordingFormat::Csv => csv_replay(path),
            RecordingFormat::Mcap => mcap_replay(path).map_err(|e| e.to_string()),
        }
        .map_err(|e| format!("{}: {e}", path.display()))?;
        if !app.is_plugin_added::<ReplaySourcePlugin>() {
            app.add_plugins(ReplaySourcePlugin);
        }
        if replay.pending.iter().any(|p| p.link.is_some())
            && !app.is_plugin_added::<LinkReplayPlugin>()
        {
            app.add_plugins(LinkReplayPlugin);
        }
        app.insert_resource(replay).add_systems(
            FixedUpdate,
            follow_replay
                .after(TwinSignalsSync)
                .before(SignalSystems::Acquire),
        );
    }
    if let Some(path) = record {
        let format = RecordingFormat::of(path)?;
        match format {
            RecordingFormat::Csv => {
                if !app.is_plugin_added::<RecorderPlugin>() {
                    app.add_plugins(RecorderPlugin);
                }
                app.world_mut().resource_mut::<Recorder>().active = true;
            }
            RecordingFormat::Mcap => {
                // The file is written from the first step on; a path that
                // cannot be created fails now, not then.
                std::fs::File::create(path)
                    .map_err(|e| format!("{}: {e}", path.display()))?;
                if !app.is_plugin_added::<McapRecorderPlugin>() {
                    app.add_plugins(McapRecorderPlugin);
                }
                app.init_resource::<FinishedAtExit>()
                    .add_observer(
                        |finished: On<RecordingFinished>,
                         mut kept: ResMut<FinishedAtExit>| {
                            kept.0 = Some(finished.0.clone());
                        },
                    )
                    .add_systems(
                        FixedUpdate,
                        start_mcap
                            .after(TwinSignalsSync)
                            .after(follow_replay)
                            .before(SignalSystems::Acquire)
                            .run_if(in_state(AppState::Ready)),
                    );
            }
        }
        app.insert_resource(RecordTo(path.to_path_buf(), format))
            .add_systems(
                Last,
                write_on_exit
                    .run_if(on_message::<AppExit>)
                    .before(FinishOnExit),
            );
    }
    Ok(())
}
// ANCHOR_END: add_signal_files

/// Chapter 6's recording: one source for every sensor in it.
fn csv_replay(path: &Path) -> Result<Replay, String> {
    let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let recording = Recording::read_csv(file).map_err(|e| e.to_string())?;
    let feeds = recording
        .samples
        .iter()
        .map(|s| (s.tag.clone(), 0))
        .collect();
    Ok(Replay {
        path: path.to_path_buf(),
        start_s: recording.start_s().unwrap_or(0.0),
        pending: vec![PendingSource {
            name: format!("replay of {}", path.display()),
            reader: Box::new(recording.reader()),
            link: None,
        }],
        feeds,
        sources: Vec::new(),
    })
}

// ANCHOR: mcap_replay
/// Chapter 17's recording: one replay source per recorded source, each
/// reading only its own sensors, so that a device's recorded link states
/// judge only the readings that came through that link.
fn mcap_replay(path: &Path) -> Result<Replay, RecordingError> {
    let recording = McapRecording::open(path)?;
    let links: HashSet<String> = recording
        .link_events(&Selection::all())?
        .into_iter()
        .map(|event| event.link)
        .collect();
    let file = path.file_name().unwrap_or_default().to_string_lossy();
    let mut replay = Replay {
        path: path.to_path_buf(),
        start_s: recording.start_s(),
        pending: Vec::new(),
        feeds: HashMap::new(),
        sources: Vec::new(),
    };
    for source in recording.sources() {
        // Actuators stay with the simulation: commands must reach the plant.
        let sensors: Vec<String> = source
            .tags
            .into_iter()
            .filter(|tag| {
                recording
                    .signal(tag)
                    .is_some_and(|s| s.channel.kind == SignalKind::Sensor)
            })
            .collect();
        if sensors.is_empty() {
            continue;
        }
        let selection = Selection::all().tags(sensors.iter().cloned());
        let link = if links.contains(&source.name) {
            Some(LinkReplay::from_recording(
                &recording,
                &source.name,
                &selection,
            )?)
        } else {
            None
        };
        let index = replay.pending.len();
        replay
            .feeds
            .extend(sensors.into_iter().map(|tag| (tag, index)));
        replay.pending.push(PendingSource {
            name: format!("replay of {file}: {}", source.name),
            reader: Box::new(recording.reader(&selection)?),
            link,
        });
    }
    Ok(replay)
}
// ANCHOR_END: mcap_replay

// ANCHOR: follow_replay
/// Starts the replay at the first step, so that the recording's start falls
/// on the run's start, and points every sensor in the recording at its
/// source, including the sensors of a rebuilt or loaded line. Actuators
/// stay with the simulation: commands must reach the plant.
fn follow_replay(
    mut commands: Commands,
    clock: Res<SignalClock>,
    mut replay: ResMut<Replay>,
    signals: Query<(Entity, &Signal), Added<Signal>>,
) {
    let start_s = replay.start_s;
    for pending in std::mem::take(&mut replay.pending) {
        let source = ReplaySource::new(pending.reader, start_s, clock.now_s);
        let mut entity = commands.spawn((Name::new(pending.name), source));
        if let Some(link) = pending.link {
            entity.insert(link);
        }
        replay.sources.push(entity.id());
    }
    for (entity, signal) in &signals {
        let source = replay.feeds.get(&signal.tag).map(|&i| replay.sources[i]);
        if let (SignalKind::Sensor, Some(source)) = (signal.kind, source) {
            commands.entity(entity).insert(FedBy(source));
        }
    }
}
// ANCHOR_END: follow_replay

// ANCHOR: start_mcap
/// Starts the MCAP recording at the first step, once the line's signals
/// exist (and replayed ones know their source), so that the file's tag map
/// and channels describe them all. What the run is goes into the file's
/// metadata.
fn start_mcap(world: &mut World, mut started: Local<bool>) {
    if *started {
        return;
    }
    *started = true;
    let Some(RecordTo(path, _)) = world.get_resource::<RecordTo>().cloned() else {
        return;
    };
    let info = run_info(world);
    // A chunk per simulated minute: a crash at speed 1 loses at most a
    // minute, and a batch run, thousands of times faster than real time,
    // does not write thousands of chunks of a few dozen messages each.
    let settings = RecorderSettings {
        chunk_every_s: 60.0,
        ..RecorderSettings::default()
    };
    if let Err(error) = start_recording(world, &path, info, settings) {
        error!("{}: {error}", path.display());
        world.write_message(AppExit::error());
    }
}
// ANCHOR_END: start_mcap

/// The metadata of a recording of the twin.
fn run_info(world: &World) -> BTreeMap<String, String> {
    let program = std::env::args()
        .next()
        .and_then(|p| Some(Path::new(&p).file_name()?.to_string_lossy().into_owned()))
        .unwrap_or_default();
    let mut info = BTreeMap::from([
        ("application".to_string(), program),
        ("version".to_string(), env!("CARGO_PKG_VERSION").to_string()),
        (
            "clock".to_string(),
            "simulated (the line's SimClock)".to_string(),
        ),
    ]);
    if let Some(choice) = world.get_resource::<PlantChoice>() {
        info.insert("plant".into(), choice.plant.clone());
    }
    if let Some(config) = world.get_resource::<LineConfig>() {
        info.insert("line".into(), config.name.clone());
        info.insert("seed".into(), config.seed.to_string());
    }
    let replayed = world
        .get_resource::<Replay>()
        .map(|r| r.path.display().to_string());
    info.insert(
        "mode".into(),
        match replayed {
            Some(path) => format!("sensors replayed from {path}"),
            None => "simulation".to_string(),
        },
    );
    info
}

/// For apps that end with `AppExit` (the window, a stopped run): finishes
/// the recording before the recorder's own system would, to report on it.
fn write_on_exit(world: &mut World) {
    match finish_signal_files(world) {
        Ok(lines) => lines.iter().for_each(|line| println!("{line}")),
        Err(error) => eprintln!("{error}"),
    }
}

// ANCHOR: finish_signal_files
/// Finishes the recording, if the run records, and says what the signal
/// files did, in lines for the report.
pub fn finish_signal_files(world: &mut World) -> Result<Vec<String>, String> {
    let mut lines = Vec::new();
    if let Some(RecordTo(path, format)) = world.remove_resource::<RecordTo>() {
        let failed = |e: &dyn std::fmt::Display| format!("{}: {e}", path.display());
        let line = match format {
            RecordingFormat::Csv => {
                let mut recorder = world.resource_mut::<Recorder>();
                recorder.active = false;
                let recording = std::mem::take(&mut recorder.recording);
                let signals: HashSet<&str> =
                    recording.samples.iter().map(|s| s.tag.as_str()).collect();
                let count = signals.len();
                let file = std::fs::File::create(&path).map_err(|e| failed(&e))?;
                recording
                    .write_csv(std::io::BufWriter::new(file))
                    .map_err(|e| failed(&e))?;
                format!(
                    "Signals recorded to {}: {} samples of {count} signals",
                    path.display(),
                    recording.samples.len()
                )
            }
            RecordingFormat::Mcap => {
                let at_exit = world.resource_mut::<FinishedAtExit>().0.take();
                let stats = match at_exit {
                    Some(stats) => stats,
                    None => stop_recording(world).map_err(|e| failed(&e))?,
                };
                format!(
                    "Signals recorded to {}: {} samples of {} signals, {} events, \
                     {} KiB",
                    path.display(),
                    stats.samples,
                    stats.signals,
                    stats.events,
                    stats.bytes.div_ceil(1024)
                )
            }
        };
        lines.push(line);
    }
    let replayed = world.get_resource::<Replay>().map(|replay| {
        let (mut delivered, mut skipped, mut failure) = (0, 0, None);
        for played in replay
            .sources
            .iter()
            .filter_map(|&s| world.get::<ReplaySource>(s))
        {
            delivered += played.delivered;
            skipped += played.skipped;
            failure = failure.or(played.failure().map(str::to_string));
        }
        (
            replay.path.clone(),
            replay.sources.clone(),
            delivered,
            skipped,
            failure,
        )
    });
    if let Some((path, sources, delivered, skipped, failure)) = replayed
        && !sources.is_empty()
    {
        let mut fed = world.query::<&FedBy>();
        let sensors = fed.iter(world).filter(|f| sources.contains(&f.0)).count();
        // A replay cut short by a damaged file must not look complete.
        let failure = failure.map(|f| format!(", stopped early: {f}"));
        lines.push(format!(
            "Signals replayed from {}: {delivered} samples to {sensors} sensors, \
             {skipped} skipped{}",
            path.display(),
            failure.unwrap_or_default()
        ));
    }
    Ok(lines)
}
// ANCHOR_END: finish_signal_files

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_extension_chooses_the_format() {
        let format = |path: &str| RecordingFormat::of(Path::new(path));
        assert_eq!(format("run.csv"), Ok(RecordingFormat::Csv));
        assert_eq!(format("dir/run.mcap"), Ok(RecordingFormat::Mcap));
        assert_eq!(
            format("run.json"),
            Err("run.json: recordings are `.csv` or `.mcap` files, not `.json`".into())
        );
        assert_eq!(
            format("run"),
            Err("run: recordings are `.csv` or `.mcap` files, not a file with no extension"
                .into())
        );
    }

    #[test]
    fn one_file_is_not_both_replayed_and_recorded() {
        let mut app = App::new();
        let path = Path::new("same.csv");
        let error = add_signal_files(&mut app, Some(path), Some(path)).unwrap_err();
        assert_eq!(error, "same.csv: cannot replay and record one file");
        assert_eq!(add_signal_files(&mut app, None, None), Ok(()));
    }
}
