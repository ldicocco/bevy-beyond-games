//! The recorder: systems at the I/O boundary hand what they see to a thread
//! that owns the file, so that writing never slows a step.
//!
//! Start it with [`start_recording`] (or the [`StartRecording`] command),
//! stop it with [`stop_recording`]. While the [`McapRecorder`] resource
//! exists, [`McapRecorderPlugin`]'s systems copy every sample of
//! `SignalSystems::Publish`, every quality change, command state and link
//! state into the thread's queue.

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::thread::JoinHandle;

use bevy::prelude::*;
use crossbeam_channel::{Receiver, Sender, TrySendError};
use mcap::{Compression, WriteOptions};
use twin2_io::{LinkStateChanged, LinkStatus};
use twin2_signals::SignalSchedule;
use twin2_signals::prelude::*;

use crate::RecordingError;
use crate::format::*;
use crate::writer::{RecordingHeader, RecordingWriter, WriterCounts};

// ANCHOR: entry
/// What the systems hand to the recorder thread.
#[derive(Clone, Debug, PartialEq)]
pub enum Entry {
    /// A signal the recording has not seen before: its channel.
    Signal(SignalChannel),
    Sample(RecordedSample),
    Quality(QualityEvent),
    Command(CommandEvent),
    Link(LinkEvent),
}
// ANCHOR_END: entry

impl Entry {
    /// The entry's time on the application's timeline (its log time).
    pub fn time_s(&self) -> Option<f64> {
        match self {
            Entry::Signal(_) => None,
            Entry::Sample(sample) => Some(sample.arrived_s),
            Entry::Quality(event) => Some(event.at_s),
            Entry::Command(event) => Some(event.at_s),
            Entry::Link(event) => Some(event.at_s),
        }
    }
}

enum ToThread {
    Entry(Entry),
    Finish { dropped: u64 },
}

// ANCHOR: settings
/// How the recorder writes.
#[derive(Clone, Debug)]
pub struct RecorderSettings {
    /// Close the current chunk after this much application time. A closed
    /// chunk is on disk for good: a crash loses at most this much. Larger
    /// chunks compress better.
    pub chunk_every_s: f64,
    /// Entries waiting for the thread. When the queue is full, entries are
    /// dropped and counted, never waited for: the step goes on.
    pub queue: usize,
    /// Compression of the chunks (zstd by default).
    pub compression: Option<Compression>,
    /// Write MCAP's message indexes: per chunk and channel, 16 bytes per
    /// message, uncompressed. They let a reader skip the chunks that do not
    /// hold a channel; for small, frequent messages they can be half the file.
    pub message_indexes: bool,
}

impl Default for RecorderSettings {
    fn default() -> Self {
        Self {
            chunk_every_s: 10.0,
            queue: 65_536,
            compression: Some(Compression::Zstd),
            message_indexes: true,
        }
    }
}
// ANCHOR_END: settings

impl RecorderSettings {
    /// The MCAP writer's options for these settings.
    pub fn options(&self) -> WriteOptions {
        WriteOptions::new()
            .compression(self.compression)
            .emit_message_indexes(self.message_indexes)
    }
}

/// What a finished recording holds.
#[derive(Clone, Debug, PartialEq)]
pub struct RecordingStats {
    pub path: PathBuf,
    /// Signals with a channel in the file.
    pub signals: usize,
    pub samples: u64,
    pub events: u64,
    pub chunks: u32,
    /// Entries dropped because the thread could not keep up.
    pub dropped: u64,
    pub bytes: u64,
}

/// Triggered when a recording has been finished by [`StopRecording`] or at
/// exit.
#[derive(Event, Clone, Debug)]
pub struct RecordingFinished(pub RecordingStats);

/// The recording in progress: the queue to the writer thread, and what the
/// systems need to remember. Exists only while recording.
#[derive(Resource)]
pub struct McapRecorder {
    path: PathBuf,
    sender: Sender<ToThread>,
    thread: Option<JoinHandle<Result<WriterCounts, RecordingError>>>,
    declared: HashSet<String>,
    pending_links: Vec<LinkEvent>,
    sent: u64,
    dropped: u64,
}

impl McapRecorder {
    /// The file being written.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Entries handed to the thread.
    pub fn sent(&self) -> u64 {
        self.sent
    }

    /// Entries dropped because the queue was full (or the thread gone).
    pub fn dropped(&self) -> u64 {
        self.dropped
    }

    // ANCHOR: send
    /// Hands an entry to the thread without waiting. A full queue means
    /// the disk cannot keep up: the entry is counted as dropped (and the
    /// count is written into the file) rather than stalling the step.
    fn send(&mut self, entry: Entry) {
        match self.sender.try_send(ToThread::Entry(entry)) {
            Ok(()) => self.sent += 1,
            Err(TrySendError::Full(_)) => self.dropped += 1,
            // The thread stopped: writing failed. `stop_recording` reports why.
            Err(TrySendError::Disconnected(_)) => self.dropped += 1,
        }
    }
    // ANCHOR_END: send

    /// Asks the thread to finish the file, and waits for it.
    fn finish(mut self) -> Result<RecordingStats, RecordingError> {
        let thread = self.thread.take().expect("the thread is joined only once");
        let dropped = self.dropped;
        let signals = self.declared.len();
        // A blocking send: the thread drains the queue, then finishes.
        let _ = self.sender.send(ToThread::Finish { dropped });
        let counts = thread.join().map_err(|_| {
            RecordingError::Thread("the recorder thread panicked".into())
        })??;
        Ok(RecordingStats {
            bytes: std::fs::metadata(&self.path)?.len(),
            path: self.path.clone(),
            signals,
            samples: counts.samples,
            events: counts.events,
            chunks: counts.chunks,
            dropped,
        })
    }
}

impl Drop for McapRecorder {
    /// A recorder dropped with the world still finishes its file.
    fn drop(&mut self) {
        if let Some(thread) = self.thread.take() {
            let _ = self.sender.send(ToThread::Finish {
                dropped: self.dropped,
            });
            let _ = thread.join();
        }
    }
}

// ANCHOR: thread
/// The recorder thread: owns the file, writes what arrives, closes a chunk
/// every `chunk_every_s` of application time, and finishes the file when
/// asked (or when the queue's sender is gone).
fn write_entries(
    mut writer: RecordingWriter,
    queue: Receiver<ToThread>,
    chunk_every_s: f64,
) -> Result<WriterCounts, RecordingError> {
    let mut chunk_from: Option<f64> = None;
    let mut end_s = 0.0_f64;
    let mut dropped = 0;
    for message in queue.iter() {
        let entry = match message {
            ToThread::Entry(entry) => entry,
            ToThread::Finish { dropped: count } => {
                dropped = count;
                break;
            }
        };
        writer.write_entry(&entry)?;
        if let Some(t) = entry.time_s() {
            end_s = end_s.max(t);
            let from = *chunk_from.get_or_insert(t);
            if t - from >= chunk_every_s {
                writer.flush()?;
                chunk_from = None;
            }
        }
    }
    let end = BTreeMap::from([
        ("end_s".to_string(), end_s.to_string()),
        ("dropped".to_string(), dropped.to_string()),
    ]);
    writer.finish(end)
}
// ANCHOR_END: thread

// ANCHOR: start_recording
/// Starts recording into `path`: the tag map and the channels of every
/// signal that exists now, the current state of every link, then whatever
/// the signal layer sees until [`stop_recording`]. The file is created here,
/// so a bad path fails at once.
pub fn start_recording(
    world: &mut World,
    path: impl Into<PathBuf>,
    info: BTreeMap<String, String>,
    settings: RecorderSettings,
) -> Result<(), RecordingError> {
    if world.contains_resource::<McapRecorder>() {
        return Err(RecordingError::Format("already recording".into()));
    }
    let path = path.into();
    let now = world.get_resource::<SignalClock>().map_or(0.0, |c| c.now_s);

    let mut signals = world.query::<(&Signal, Option<&MountedOn>, Option<&FedBy>)>();
    let mut found: Vec<(TagRow, SignalChannel)> = signals
        .iter(world)
        .map(|(signal, mounted, fed_by)| {
            let station = mounted
                .and_then(|m| world.get::<Name>(m.0))
                .map_or(String::new(), |name| name.to_string());
            let (source, kind) = describe_source(world, fed_by.map(|f| f.0));
            (
                tag_row(signal, &station),
                SignalChannel::new(signal, &source, kind),
            )
        })
        .collect();
    found.sort_by(|a, b| a.0.tag.cmp(&b.0.tag));
    let mut links = world.query::<(&LinkStatus, Option<&Name>)>();
    let links: Vec<LinkEvent> = links
        .iter(world)
        .map(|(status, name)| LinkEvent {
            link: name.map_or(String::new(), |n| n.to_string()),
            from: Link(status.state),
            to: Link(status.state),
            attempt: status.attempt,
            reason: status.reason.clone(),
            at_s: now,
        })
        .collect();

    let header = RecordingHeader {
        info,
        tag_rows: found.iter().map(|(row, _)| row.clone()).collect(),
    };
    let writer = RecordingWriter::create(&path, &header, settings.options())?;
    let (sender, queue) = crossbeam_channel::bounded(settings.queue);
    let chunk_every_s = settings.chunk_every_s;
    let thread = std::thread::Builder::new()
        .name("mcap-recorder".into())
        .spawn(move || write_entries(writer, queue, chunk_every_s))?;

    let mut recorder = McapRecorder {
        path,
        sender,
        thread: Some(thread),
        declared: HashSet::new(),
        pending_links: Vec::new(),
        sent: 0,
        dropped: 0,
    };
    for (_, channel) in found {
        recorder.declared.insert(channel.tag.clone());
        recorder.send(Entry::Signal(channel));
    }
    for link in links {
        recorder.send(Entry::Link(link));
    }
    world.insert_resource(recorder);
    Ok(())
}
// ANCHOR_END: start_recording

/// Finishes the recording in progress and reports what it holds.
pub fn stop_recording(world: &mut World) -> Result<RecordingStats, RecordingError> {
    let recorder = world
        .remove_resource::<McapRecorder>()
        .ok_or(RecordingError::NotRecording)?;
    recorder.finish()
}

/// [`start_recording`] as a command.
pub struct StartRecording {
    pub path: PathBuf,
    pub info: BTreeMap<String, String>,
    pub settings: RecorderSettings,
}

impl Command for StartRecording {
    type Out = Result<(), RecordingError>;

    fn apply(self, world: &mut World) -> Self::Out {
        start_recording(world, self.path, self.info, self.settings)
    }
}

/// [`stop_recording`] as a command; triggers [`RecordingFinished`].
pub struct StopRecording;

impl Command for StopRecording {
    type Out = Result<(), RecordingError>;

    fn apply(self, world: &mut World) -> Self::Out {
        let stats = stop_recording(world)?;
        world.trigger(RecordingFinished(stats));
        Ok(())
    }
}

/// The name and kind of a signal's source.
fn describe_source(world: &World, source: Option<Entity>) -> (String, &'static str) {
    let Some(source) = source else {
        return (String::new(), "other");
    };
    let name = world
        .get::<Name>(source)
        .map_or_else(|| source.to_string(), |n| n.to_string());
    let kind = source_kind(
        world.get::<SimulationSource>(source).is_some(),
        world.get::<ReplaySource>(source).is_some(),
        world.get::<LinkStatus>(source).is_some(),
    );
    (name, kind)
}

fn source_kind(simulation: bool, replay: bool, link: bool) -> &'static str {
    match (simulation, replay, link) {
        (true, _, _) => "simulation",
        (_, true, _) => "replay",
        (_, _, true) => "device",
        _ => "other",
    }
}

type SourceInfo = (
    Option<&'static Name>,
    Has<SimulationSource>,
    Has<ReplaySource>,
    Has<LinkStatus>,
);

// ANCHOR: record_samples
/// `Publish`: the samples of this step, exactly as the layer applied them,
/// and the link changes the layer saw in this step.
fn record_samples(
    recorder: Option<ResMut<McapRecorder>>,
    clock: Res<SignalClock>,
    mut samples: MessageReader<Sample>,
    signals: Query<(&Signal, Option<&FedBy>)>,
    sources: Query<SourceInfo>,
) {
    let Some(mut recorder) = recorder else {
        samples.clear();
        return;
    };
    for mut link in std::mem::take(&mut recorder.pending_links) {
        link.at_s = clock.now_s;
        recorder.send(Entry::Link(link));
    }
    for sample in samples.read() {
        let Ok((signal, fed_by)) = signals.get(sample.signal) else {
            continue;
        };
        if !recorder.declared.contains(&signal.tag) {
            // A signal spawned after the recording started.
            let source = fed_by.and_then(|f| sources.get(f.0).ok().map(|s| (f.0, s)));
            let (name, kind) = match source {
                Some((entity, (name, sim, replay, link))) => (
                    name.map_or_else(|| entity.to_string(), |n| n.to_string()),
                    source_kind(sim, replay, link),
                ),
                None => (String::new(), "other"),
            };
            recorder.declared.insert(signal.tag.clone());
            recorder.send(Entry::Signal(SignalChannel::new(signal, &name, kind)));
        }
        recorder.send(Entry::Sample(RecordedSample {
            tag: signal.tag.clone(),
            value: sample.value,
            at_s: sample.at_s,
            arrived_s: sample.arrived_s,
            quality: sample.quality,
        }));
    }
}
// ANCHOR_END: record_samples

// ANCHOR: record_events
/// What the layer concluded: quality changes...
fn record_quality(
    changed: On<QualityChanged>,
    recorder: Option<ResMut<McapRecorder>>,
    signals: Query<&Signal>,
) {
    let (Some(mut recorder), Ok(signal)) = (recorder, signals.get(changed.entity))
    else {
        return;
    };
    recorder.send(Entry::Quality(QualityEvent {
        tag: signal.tag.clone(),
        from: changed.from,
        to: changed.to,
        at_s: changed.at_s,
    }));
}

/// ...and the progress of every command, with its value.
fn record_commands(
    changed: On<CommandStateChanged>,
    recorder: Option<ResMut<McapRecorder>>,
    actuators: Query<(&Signal, &ActuatorCommand)>,
) {
    let (Some(mut recorder), Ok((signal, command))) =
        (recorder, actuators.get(changed.entity))
    else {
        return;
    };
    recorder.send(Entry::Command(CommandEvent {
        tag: signal.tag.clone(),
        value: command.value,
        seq: changed.seq,
        from: State(changed.from),
        to: State(changed.to),
        at_s: changed.at_s,
    }));
}

/// Link states change outside the signal schedule (Chapter 5 applies them
/// in `PreUpdate`). They are written with the time of the next step, the
/// first one whose readings were judged with the new state.
fn record_links(
    changed: On<LinkStateChanged>,
    recorder: Option<ResMut<McapRecorder>>,
    names: Query<&Name>,
) {
    let Some(mut recorder) = recorder else {
        return;
    };
    let link = names
        .get(changed.entity)
        .map_or_else(|_| changed.entity.to_string(), |n| n.to_string());
    recorder.pending_links.push(LinkEvent {
        link,
        from: Link(changed.from),
        to: Link(changed.to),
        attempt: changed.attempt,
        reason: changed.reason.clone(),
        at_s: f64::NAN, // set in `record_samples`
    });
}
// ANCHOR_END: record_events

/// The recorder's system in `Last` that finishes the recording when the app
/// exits. An application that stops the recording itself at exit, to report
/// on it, orders its system before this set.
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct FinishOnExit;

/// At exit, the file is finished before the process ends (the thread would
/// otherwise be killed with it).
fn finish_on_exit(world: &mut World) {
    if !world.contains_resource::<McapRecorder>() {
        return;
    }
    match stop_recording(world) {
        Ok(stats) => {
            info!(
                "recording {}: {} samples, {} events, {} bytes",
                stats.path.display(),
                stats.samples,
                stats.events,
                stats.bytes
            );
            world.trigger(RecordingFinished(stats));
        }
        Err(error) => error!("recording not finished: {error}"),
    }
}

// ANCHOR: plugin
/// Records the signal layer into MCAP files while an [`McapRecorder`]
/// exists. Add it after `SignalsPlugin`.
pub struct McapRecorderPlugin;

impl Plugin for McapRecorderPlugin {
    fn build(&self, app: &mut App) {
        let schedule = app
            .world()
            .get_resource::<SignalSchedule>()
            .expect("add SignalsPlugin before McapRecorderPlugin")
            .0;
        app.add_systems(schedule, record_samples.in_set(SignalSystems::Publish))
            .add_observer(record_quality)
            .add_observer(record_commands)
            .add_observer(record_links)
            .add_systems(
                Last,
                finish_on_exit
                    .run_if(on_message::<AppExit>)
                    .in_set(FinishOnExit),
            );
    }
}
// ANCHOR_END: plugin

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_source_is_the_simulation_a_replay_or_a_device() {
        assert_eq!(source_kind(true, false, true), "simulation");
        assert_eq!(source_kind(false, true, true), "replay");
        assert_eq!(source_kind(false, false, true), "device");
        assert_eq!(source_kind(false, false, false), "other");
    }

    #[test]
    fn a_source_without_an_entity_is_other() {
        let mut world = World::new();
        assert_eq!(describe_source(&world, None), (String::new(), "other"));
        let named = world
            .spawn((Name::new("oven-io"), LinkStatus::default()))
            .id();
        assert_eq!(
            describe_source(&world, Some(named)),
            ("oven-io".to_string(), "device")
        );
    }

    #[test]
    fn entries_are_timed_by_their_arrival() {
        let sample = RecordedSample {
            tag: "oven.temp".into(),
            value: Value::Number(180.0),
            at_s: 4.0,
            arrived_s: 4.5,
            quality: Quality::Good,
        };
        assert_eq!(Entry::Sample(sample).time_s(), Some(4.5));
        let channel = SignalChannel {
            tag: "oven.temp".into(),
            kind: SignalKind::Sensor,
            value: ValueKind::Number,
            unit: "degC".into(),
            address: String::new(),
            source: String::new(),
            source_kind: "other".into(),
        };
        assert_eq!(Entry::Signal(channel).time_s(), None);
    }

    #[test]
    fn stopping_without_a_recording_is_an_error() {
        let mut world = World::new();
        assert!(matches!(
            stop_recording(&mut world),
            Err(RecordingError::NotRecording)
        ));
    }
}
