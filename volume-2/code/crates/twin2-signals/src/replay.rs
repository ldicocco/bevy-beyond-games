//! Recording and replay, in their simplest form: a recorder that keeps the
//! samples in memory (or writes them to a CSV file), and a replay source
//! that feeds them back at their original pace.
//!
//! The replay source reads through the [`ReplayReader`] trait, so other
//! recording formats plug in without changing it (Chapter 17 adds MCAP).

use std::io::{Read, Write};

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use crate::SignalSystems;
use crate::layer::{Sample, SignalClock};
use crate::model::*;

// ANCHOR: recording
/// One recorded sample: the signal by tag (entities do not survive a
/// run), both times, the value and its quality.
#[derive(Clone, Debug, PartialEq)]
pub struct RecordedSample {
    pub tag: String,
    pub value: Value,
    pub at_s: f64,
    pub arrived_s: f64,
    pub quality: Quality,
}

/// Samples in the order the application received them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Recording {
    pub samples: Vec<RecordedSample>,
}

/// Where a replay source takes its samples from, in arrival order: a
/// recording in memory, a file, a stream.
pub trait ReplayReader: Send + Sync + 'static {
    /// The next sample that arrived no later than `until_s`, recording time.
    fn next_until(&mut self, until_s: f64) -> Option<RecordedSample>;
    /// Whether every sample has been read.
    fn is_finished(&self) -> bool;
    /// Why the reader stopped before the end of the recording, if it did:
    /// a file can be damaged halfway.
    fn failure(&self) -> Option<&str> {
        None
    }
}
// ANCHOR_END: recording

impl Recording {
    /// The samples that arrived in `[from_s, to_s)`.
    pub fn between(&self, from_s: f64, to_s: f64) -> Recording {
        let samples = self
            .samples
            .iter()
            .filter(|s| (from_s..to_s).contains(&s.arrived_s))
            .cloned()
            .collect();
        Recording { samples }
    }

    /// The arrival time of the first sample.
    pub fn start_s(&self) -> Option<f64> {
        self.samples.first().map(|s| s.arrived_s)
    }

    /// A reader that plays this recording from the start.
    pub fn reader(self) -> RecordingReader {
        RecordingReader {
            recording: self,
            next: 0,
        }
    }

    /// Writes the recording as CSV: `tag,at_s,arrived_s,value,quality`.
    pub fn write_csv(&self, writer: impl Write) -> Result<(), csv::Error> {
        let mut csv = csv::Writer::from_writer(writer);
        for s in &self.samples {
            csv.serialize(CsvSample {
                tag: s.tag.clone(),
                at_s: s.at_s,
                arrived_s: s.arrived_s,
                value: s.value.to_string(),
                quality: s.quality.to_string(),
            })?;
        }
        csv.flush()?;
        Ok(())
    }

    /// Reads a recording written by [`Recording::write_csv`]. A value or a
    /// quality that does not parse is reported with its line (header = 1).
    pub fn read_csv(reader: impl Read) -> Result<Recording, String> {
        let mut samples = Vec::new();
        let rows = csv::Reader::from_reader(reader).into_deserialize::<CsvSample>();
        for (line, row) in (2..).zip(rows) {
            let row = row.map_err(|e| e.to_string())?;
            let on_line = |error: String| format!("line {line}: {error}");
            samples.push(RecordedSample {
                tag: row.tag,
                at_s: row.at_s,
                arrived_s: row.arrived_s,
                value: row.value.parse().map_err(on_line)?,
                quality: row.quality.parse().map_err(on_line)?,
            });
        }
        Ok(Recording { samples })
    }
}

#[derive(Serialize, Deserialize)]
struct CsvSample {
    tag: String,
    at_s: f64,
    arrived_s: f64,
    value: String,
    quality: String,
}

/// A reader chosen at run time, by the format of a file, is a reader too.
impl ReplayReader for Box<dyn ReplayReader> {
    fn next_until(&mut self, until_s: f64) -> Option<RecordedSample> {
        (**self).next_until(until_s)
    }

    fn is_finished(&self) -> bool {
        (**self).is_finished()
    }

    fn failure(&self) -> Option<&str> {
        (**self).failure()
    }
}

/// Plays a [`Recording`] held in memory.
pub struct RecordingReader {
    recording: Recording,
    next: usize,
}

impl ReplayReader for RecordingReader {
    fn next_until(&mut self, until_s: f64) -> Option<RecordedSample> {
        let sample = self.recording.samples.get(self.next)?;
        if sample.arrived_s > until_s {
            return None;
        }
        self.next += 1;
        Some(sample.clone())
    }

    fn is_finished(&self) -> bool {
        self.next >= self.recording.samples.len()
    }
}

// ANCHOR: replay_source
/// A source that feeds signals from a recording. Recording time plus
/// `offset_s` is application time: a sample that arrived at 12 s in the
/// recording arrives again at 12 s + `offset_s`, and keeps its delay.
#[derive(Component)]
pub struct ReplaySource {
    reader: Box<dyn ReplayReader>,
    pub offset_s: f64,
    /// Commands given to replayed actuators: logged here, never sent.
    pub command_log: Vec<LoggedCommand>,
    /// Samples delivered, and samples for signals this source does not feed.
    pub delivered: u64,
    pub skipped: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LoggedCommand {
    pub tag: String,
    pub value: Value,
    pub at_s: f64,
}

impl ReplaySource {
    /// Replays `reader` so that recording time `recording_start_s` falls on
    /// application time `now_s`.
    pub fn new(reader: impl ReplayReader, recording_start_s: f64, now_s: f64) -> Self {
        Self {
            reader: Box::new(reader),
            offset_s: now_s - recording_start_s,
            command_log: Vec::new(),
            delivered: 0,
            skipped: 0,
        }
    }

    pub fn is_finished(&self) -> bool {
        self.reader.is_finished()
    }

    pub fn failure(&self) -> Option<&str> {
        self.reader.failure()
    }
}
// ANCHOR_END: replay_source

// ANCHOR: replay_systems
/// `Acquire`: delivers every recorded sample whose arrival time has come,
/// to the signal with its tag, if this source feeds that signal.
fn replay_samples(
    clock: Res<SignalClock>,
    index: Res<SignalIndex>,
    mut sources: Query<(Entity, &mut ReplaySource)>,
    fed_by: Query<&FedBy>,
    mut samples: MessageWriter<Sample>,
) {
    let now = clock.now_s;
    for (source, mut replay) in &mut sources {
        // Recording time, with a margin for the rounding of summed steps.
        let until = now - replay.offset_s + 1e-9;
        let offset = replay.offset_s;
        while let Some(recorded) = replay.reader.next_until(until) {
            let target = index.tag(&recorded.tag);
            let Some(signal) =
                target.filter(|&s| fed_by.get(s).is_ok_and(|f| f.0 == source))
            else {
                replay.skipped += 1;
                continue;
            };
            replay.delivered += 1;
            samples.write(Sample {
                signal,
                value: recorded.value,
                at_s: recorded.at_s + offset,
                arrived_s: now,
                quality: recorded.quality,
            });
        }
    }
}

/// `Dispatch`: a replayed actuator has no device behind it. Its commands
/// go to the log and fail with `Failure::Replay`, structurally, whatever
/// the application does.
fn log_replayed_commands(
    clock: Res<SignalClock>,
    mut sources: Query<(&Feeds, &mut ReplaySource)>,
    mut actuators: Query<(&Signal, &mut ActuatorCommand)>,
    mut commands: Commands,
) {
    let now = clock.now_s;
    for (feeds, mut replay) in &mut sources {
        for entity in feeds.iter() {
            let Ok((signal, mut command)) = actuators.get_mut(entity) else {
                continue;
            };
            if let (CommandState::Pending, Some(value)) = (command.state, command.value)
            {
                replay.command_log.push(LoggedCommand {
                    tag: signal.tag.clone(),
                    value,
                    at_s: now,
                });
                let failed = CommandState::Failed(Failure::Replay);
                command.transition(entity, failed, now, &mut commands);
            }
        }
    }
}
// ANCHOR_END: replay_systems

/// Recordings as a source. Spawn an entity with a [`ReplaySource`] and point
/// signals at it with [`FedBy`].
pub struct ReplaySourcePlugin;

impl Plugin for ReplaySourcePlugin {
    fn build(&self, app: &mut App) {
        let schedule = crate::signal_schedule(app, "ReplaySourcePlugin");
        app.add_systems(
            schedule,
            (
                replay_samples.in_set(SignalSystems::Acquire),
                log_replayed_commands.in_set(SignalSystems::Dispatch),
            ),
        );
    }
}

// ANCHOR: recorder
/// Keeps every sample that passes the I/O boundary while `active`.
#[derive(Resource, Default)]
pub struct Recorder {
    pub active: bool,
    pub recording: Recording,
}

/// `Publish`: reads the same `Sample` messages the layer applied.
fn record_samples(
    mut samples: MessageReader<Sample>,
    signals: Query<&Signal>,
    mut recorder: ResMut<Recorder>,
) {
    for sample in samples.read() {
        if !recorder.active {
            continue;
        }
        let Ok(signal) = signals.get(sample.signal) else {
            continue;
        };
        recorder.recording.samples.push(RecordedSample {
            tag: signal.tag.clone(),
            value: sample.value,
            at_s: sample.at_s,
            arrived_s: sample.arrived_s,
            quality: sample.quality,
        });
    }
}
// ANCHOR_END: recorder

/// The in-memory recorder: a [`Recorder`] resource, filled in `Publish`.
pub struct RecorderPlugin;

impl Plugin for RecorderPlugin {
    fn build(&self, app: &mut App) {
        let schedule = crate::signal_schedule(app, "RecorderPlugin");
        app.init_resource::<Recorder>()
            .add_systems(schedule, record_samples.in_set(SignalSystems::Publish));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_recording_survives_a_csv_file() {
        let recording = Recording {
            samples: vec![
                RecordedSample {
                    tag: "cell.oven_temp".into(),
                    value: Value::Number(0.1 + 0.2),
                    at_s: 12.0,
                    arrived_s: 12.5,
                    quality: Quality::Good,
                },
                RecordedSample {
                    tag: "cell.exit_barrier".into(),
                    value: Value::Bool(true),
                    at_s: 13.05,
                    arrived_s: 13.05,
                    quality: Quality::Uncertain(Cause::LinkDown),
                },
            ],
        };
        let mut file = Vec::new();
        recording.write_csv(&mut file).unwrap();
        assert_eq!(Recording::read_csv(file.as_slice()), Ok(recording));
    }

    #[test]
    fn a_damaged_file_says_where() {
        let text = "tag,at_s,arrived_s,value,quality\n\
                    cell.oven_temp,12.0,12.5,182.3,good\n\
                    cell.oven_temp,13.0,13.5,182.4,so-so\n";
        let error = Recording::read_csv(text.as_bytes()).unwrap_err();
        assert_eq!(error, "line 3: not a quality: `so-so`");
    }

    #[test]
    fn the_reader_hands_out_samples_as_their_arrival_comes() {
        let sample = |arrived_s| RecordedSample {
            tag: "cell.exit_barrier".into(),
            value: Value::Bool(true),
            at_s: arrived_s,
            arrived_s,
            quality: Quality::Good,
        };
        let recording = Recording {
            samples: vec![sample(1.0), sample(2.0), sample(2.0), sample(3.0)],
        };
        assert_eq!(recording.between(2.0, 3.0).samples.len(), 2);
        assert_eq!(recording.start_s(), Some(1.0));

        let mut reader = recording.reader();
        let until = |reader: &mut RecordingReader, t| {
            std::iter::from_fn(|| reader.next_until(t)).count()
        };
        assert_eq!(until(&mut reader, 0.5), 0);
        assert_eq!(until(&mut reader, 2.0), 3);
        assert!(!reader.is_finished());
        assert_eq!(until(&mut reader, 10.0), 1);
        assert!(reader.is_finished());
    }

    /// A reader that stopped early, as a damaged file does.
    struct Damaged;

    impl ReplayReader for Damaged {
        fn next_until(&mut self, _until_s: f64) -> Option<RecordedSample> {
            None
        }
        fn is_finished(&self) -> bool {
            true
        }
        fn failure(&self) -> Option<&str> {
            Some("damaged at byte 42")
        }
    }

    #[test]
    fn a_boxed_reader_still_says_why_it_stopped() {
        // Readers chosen at run time, by a file's format, arrive boxed.
        let boxed: Box<dyn ReplayReader> = Box::new(Damaged);
        let source = ReplaySource::new(boxed, 0.0, 0.0);
        assert_eq!(source.failure(), Some("damaged at byte 42"));
    }
}
