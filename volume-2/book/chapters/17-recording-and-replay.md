# Chapter 17 · Recording and Replay

A plant does not repeat itself on request. The jam that stopped the line on Tuesday
night, the sensor that went silent for six seconds, the controller that sent two
commands in the wrong order: by the time you sit down to look, they are gone, unless
you recorded them.

Chapter 6 promised that a recording is just another source, and this chapter keeps
the promise. A *recorder* sits at the I/O boundary and writes every sample the signal
layer applied, every conclusion it drew and every change of a link, with both of each
sample's times, to a log file. A *replay source* reads the file and feeds the same
signal entities, at the original pace, faster, or as fast as the machine can go. The
rest of the application cannot tell the difference. That is what makes recordings
useful: for debugging, for demonstrations, for regression tests that run in `cargo
test`, and for running the twin in shadow mode against plant data without being
connected to the plant.

You will use two file formats, MCAP for recordings and Parquet for analysis, and meet
one honest comparison: if all you need is to look at recorded sensor data, a dedicated
viewer such as Rerun may serve you better than any Bevy application.

**In this chapter you will learn:**

- what to record so that a recording can be replayed: samples, the layer's
  conclusions, link states and the tag map
- how MCAP stores timestamped messages, what its two timestamps mean, and how to lay
  out channels and messages so that other tools can read them
- how a recorder thread writes without slowing a step, and what a crash leaves behind
- how Chapter 6's replay source plays a file at its original pace, ten times faster,
  or as fast as possible, and how to start in the middle
- when Parquet is the better file, and how to export to it
- how to turn a recording into a regression test, and how to run shadow mode against
  recorded data
- when Rerun is the better tool

## What a recording contains

Record at the boundary: what the application *saw*, not what the model computed. The
model can always be computed again from its inputs; the plant's behavior on Tuesday
night cannot. In the signal layer of Chapter 6 the boundary has a precise place. Every
value enters as a `Sample` message in `SignalSystems::Acquire`, and by
`SignalSystems::Publish` the step is complete: the layer has applied the samples,
judged their quality and followed the commands. A recorder that copies the step's
samples in `Publish` captures exactly what the application received, late and
out-of-order ones included, with the time each value was true (`at_s`) and the time
it arrived (`arrived_s`).

Samples alone would be enough to replay the readings. Three more things make a
recording worth keeping:

- **The layer's conclusions.** Quality changes and command states are derived, and a
  replay derives them again, but recording them costs little and turns every replay
  into a check: did the layer conclude the same things at the same moments? Command
  states are also the application's *outputs*, which is what a regression test
  compares.
- **Link states.** A lost link makes readings bad without any sample saying so. If
  the recording does not keep the link's states, a replay shows the outage as mere
  silence.
- **What the numbers mean.** The tag map, with units, scaling and limits, and the
  application, its version and its run seed. A recording without its tag map is a
  pile of numbers.

All of this lives in a new crate, `code/crates/twin2-recording`, which depends on
`twin2-signals` and `twin2-io` and on nothing of the twin's core, as the signal layer
itself does. The chapter's programs are in `code/crates/ch17-recording`, and they
record Chapter 6's cell, the belt through a curing oven, so that the plant is one you
already know.

## MCAP

MCAP is a container format for timestamped messages, made for robotics and now the
log format of ROS 2 and of Foxglove. A file holds *schemas* (what a message looks
like), *channels* (a topic, a message encoding and a schema), and *messages*, each
with its channel and two timestamps. Messages are grouped into *chunks*, which are
compressed, and a *summary* at the end of the file indexes the chunks by time and by
channel, so that a reader can find "the oven's samples between 120 and 130 seconds"
without decompressing the rest. Metadata records and attachments carry anything else
the file should keep.

![An MCAP recording: the data section is written as the run goes, with the metadata and the tag map first and then compressed chunks of messages; the summary written at the end indexes the chunks by time and channel. Each message has a log time and a publish time.](../images/ch17-mcap-file.svg)

The order matters, and the figure shows why. Everything a reader needs to make sense
of the numbers is written first, before the first sample. The summary is written last,
by `Writer::finish`, which is where the trouble with crashes comes from (the section
"What a crash leaves" returns to it).

The Rust crate is `mcap` 0.26 (`mcap = "0.26.0"` in the workspace). It has no Bevy
dependency and no runtime of its own: a `Writer` over any `Write + Seek`, and readers
that either take the whole file as a byte slice or, in its `sans_io` module, ask *you*
for the bytes they need next, so that you choose how to do the I/O.

### Two timestamps

Every MCAP message has a *log time* and a *publish time*, in nanoseconds. The
specification defines log time as "Time at which the message was recorded" and
publish time as "Time at which the message was published. If not available, must be
set to the log time." Both count from "a user-understood epoch (i.e unix epoch, robot
boot time, etc.)". The roles of the two follow from how tools use them: Foxglove's
documentation says that "Messages are always delivered in log time order to panels,
scripts, and range subscriptions", recommends log time as the primary timestamp for
playback, and warns that by publish time messages may "appear out of order". The
file's index, too, is built on log time.

That is exactly Chapter 6's distinction. The time a value *arrived* is the recorder's
time, monotonic, the order in which the application saw things: the log time. The
time the value *was true* is the device's time, mapped onto the application's
timeline, possibly out of order: the publish time. The epoch is the application's own
timeline, seconds since it started (simulated time in the twin), which the format
writes into the file's metadata so that no reader has to guess:

```rust
/// MCAP stores times as nanoseconds since an epoch that the file's users
/// agree on. Here it is the application's timeline: seconds since the
/// application started (simulated time in the twin), as the signal layer
/// uses it. Negative times do not occur on that timeline; they are clamped.
pub fn to_nanos(seconds: f64) -> u64 {
    (seconds.max(0.0) * 1e9).round() as u64
}

pub fn to_seconds(nanos: u64) -> f64 {
    nanos as f64 / 1e9
}
```

### Channels and messages

The layout of a recording is the format's first decision, and it is fixed in
`src/format.rs`:

```rust
/// The name and version of the format, in the recording's metadata.
pub const FORMAT: &str = "twin2-recording";
pub const FORMAT_VERSION: &str = "1";

/// Every signal has a channel of its own: `/signals/cell/oven_temp` for the
/// tag `cell.oven_temp` (the tag itself is in the channel's metadata).
pub const SIGNALS_PREFIX: &str = "/signals/";
/// What the layer concluded about readings and commands, and the links'
/// states: one channel each, the tag or link name in every message.
pub const QUALITY_TOPIC: &str = "/events/quality";
pub const COMMANDS_TOPIC: &str = "/events/commands";
pub const LINKS_TOPIC: &str = "/events/links";

/// The tag map travels inside the recording, as a CSV attachment...
pub const TAG_MAP_ATTACHMENT: &str = "tags.csv";
/// ...with a metadata record saying what the numbers mean, and another one
/// written last, when the recording was finished properly.
pub const INFO_METADATA: &str = "twin2.recording";
pub const END_METADATA: &str = "twin2.recording.end";

/// Messages are JSON, described by JSON Schemas.
pub const MESSAGE_ENCODING: &str = "json";
pub const SCHEMA_ENCODING: &str = "jsonschema";
```

**One channel per signal.** The alternative, one channel for all samples with the tag
in every message, is simpler to write and worse in every other way. Tools treat a
channel as one time series: Foxglove plots a channel's field, `mcap cat --topics`
filters by channel, and Rerun's importer turns each channel into an entity. MCAP's
index is per channel, so reading one signal over a time range skips the chunks that
do not contain it, and a partial replay ("only the oven") becomes a topic filter. The
cost is one channel record per signal and an index entry per channel and chunk,
negligible for a few hundred signals (channel ids are 16-bit numbers). Topics
replace the tag's dots with slashes (`/signals/cell/oven_temp`), because generic
tools use dots in paths to fields, and the tag itself goes into the channel's
metadata, with the unit, the address and the source that fed the signal.

**JSON messages with a JSON Schema.** A sample is a small object:

```rust
/// The message of a sample, on its signal's channel:
/// `{"value":143.2,"at_s":12.0,"arrived_s":12.5,"quality":"good"}`.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct SampleMessage {
    /// A JSON number or `true`/`false`, in the signal's engineering unit.
    #[serde(with = "plain_value")]
    pub value: Value,
    /// When the value was true, and when the application received it.
    pub at_s: f64,
    pub arrived_s: f64,
    /// `good`, `uncertain (stale)`, `bad (link lost)`, ...
    #[serde(with = "as_text")]
    pub quality: Quality,
}
```

A compact binary encoding such as `postcard` (the ESP32 nodes of Chapter 14 use it on
the wire) would make smaller messages that only our programs can read. JSON is in the
MCAP registry of well-known message encodings, `jsonschema` in its registry of schema
encodings, and Foxglove's documentation lists JSON Schema among its supported formats,
so tools that know MCAP's common encodings show these messages without our code (Rerun
is an exception, explained in its section). The size difference matters
less than it seems, because chunks are compressed: repeated keys compress to almost
nothing, and the section "What the file is made of" measures where the bytes really
go. Values are written with full precision, and a test in `src/format.rs` checks the
text of a sample to the last digit.

What was verified, and how: Foxglove is a desktop application that cannot run here,
so its side rests on its documentation. The files themselves were checked with three
independent readers: the MCAP project's command-line tool (`mcap doctor` finds no
problem, and `mcap cat --format=ndjson` decodes the messages through their schemas),
the `mcap` Python library (a time-range read of one topic), and Rerun's MCAP importer (the
section on Rerun shows what it makes of them).

## Writing a recording

### The writer

`RecordingWriter` in `src/writer.rs` wraps the `mcap` crate's `Writer` and knows the
layout. Creating one writes the header records before anything else:

```rust
let mut info = header.info.clone();
info.insert("format".into(), FORMAT.into());
info.insert("format_version".into(), FORMAT_VERSION.into());
info.insert(
    "time".into(),
    "nanoseconds since the application started; \
     log time = arrival, publish time = when the value was true"
        .into(),
);
mcap.write_metadata(&Metadata {
    name: INFO_METADATA.into(),
    metadata: info,
})?;
mcap.attach(&Attachment {
    log_time: 0,
    create_time: 0,
    name: TAG_MAP_ATTACHMENT.into(),
    media_type: "text/csv".into(),
    data: tag_map_csv(&header.tag_rows)?.into(),
})?;
```

`write_metadata` and `attach` close the current chunk and write their records between
chunks, uncompressed, so even a damaged file shows them at its start. The writer then
adds a schema for each kind of message and a channel for each event topic, with
`add_schema` and `add_channel`, which return the numeric ids that messages refer to.
A signal's channel is added the first time the signal is seen. Writing a sample is
one call:

```rust
/// Writes a sample on its signal's channel: logged at its arrival,
/// published at the time its value was true.
pub fn write_sample(
    &mut self,
    sample: &RecordedSample,
) -> Result<(), RecordingError> {
    let Some(&channel) = self.signals.get(&sample.tag) else {
        return Err(RecordingError::Format(format!(
            "no channel for `{}`: add the signal first",
            sample.tag
        )));
    };
    let message = SampleMessage::from_sample(sample);
    self.write(channel, sample.arrived_s, sample.at_s, &message)?;
    self.counts.samples += 1;
    Ok(())
}
```

The private `write` serializes the message with `serde_json`, builds an
`mcap::records::MessageHeader { channel_id, sequence, log_time, publish_time }` and
calls `write_to_known_channel`, the fast path for a channel whose id you already have.
The `sequence` field is optional in MCAP; the writer counts messages in it, so a reader
can spot gaps.

> [!NOTE]
> JSON round-trips a floating-point number exactly only if the parser is careful.
> `serde_json` writes the shortest representation that reads back to the same bits,
> but by default it *parses* with a fast, best-effort algorithm. The first test of
> this crate failed on `29.400000000000002`, which came back as `29.4`. The feature
> `float_roundtrip` makes the parser exact, at about twice the cost per number, and
> `twin2-recording` enables it, so that a replay feeds the layer exactly the values
> the original run applied.

### The recorder thread

The writer compresses chunks and writes to disk, which must not happen inside a step:
a slow disk would stretch the step, and the simulation would feel it. So the recorder
follows Volume 1, Chapter 13: a thread owns the file, and the systems hand it entries
through a bounded channel.

![The recorder: in Publish, a system copies the step's samples; observers copy quality changes, command states and link changes. Both hand entries to a bounded queue without waiting, and a thread that owns the file writes them, closing a chunk every ten seconds of application time.](../images/ch17-recorder.svg)

What crosses the queue is one enum:

```rust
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
```

The samples are copied in `Publish`, from the same `Sample` messages the layer
applied, with a `MessageReader` of the recorder's own (Volume 1, Chapter 7):

```rust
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
```

Without a recording in progress, the system clears its reader, so that a recording
started later does not begin with the leftovers of earlier steps. The layer's
conclusions arrive through observers on `QualityChanged` and `CommandStateChanged`,
which send their entry at once. `LinkStateChanged` is different: Chapter 5's plugin
applies link states in `PreUpdate`, outside the signal schedule, so the observer only
notes the change, and `record_samples` writes it with the time of the next step, the
first one whose readings the layer judged with the new state. That is the time a
replay must apply it.

Sending never waits:

```rust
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
```

Volume 1, Chapter 13 discussed the choice a bounded channel forces when it is full:
block the producer, or drop. For a recorder, blocking means that a slow disk slows
the simulation, or, in a monitoring tool, the reading of the devices. Dropping means
a gap in the recording. Neither is free, so the recorder drops, counts, and writes the
count into the file when it finishes it; a reader then knows whether the recording is
complete. The queue holds 65,536 entries by default, more than half an hour of the
cell's samples.

The thread is a loop over the queue:

```rust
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
```

The interesting line is the `flush` every `chunk_every_s` of application time.
`Writer::flush` "finishes the current chunk, if we have one, and flushes the
underlying writer", which makes everything up to that point readable whatever happens
to the process later. The interval trades crash safety against compression: a chunk
compresses better the larger it is, and the crate's default chunk size is 1 MiB, but
a chunk that is still open when the process dies is lost. Ten seconds of the cell are
about 25 kB before compression.

Starting and stopping are functions on the `World` (and commands, `StartRecording` and
`StopRecording`, for systems):

```rust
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
```

The tag map is built from the signals that exist, not read from the original file:
the recording describes what was recorded, even if signals were spawned by code. The
file is created on the calling thread, so that a bad path fails at once, not in the
thread a minute later. `stop_recording` sends a last message, waits for the thread to
finish the file and reports what it holds. The plugin also stops the recording in
`Last` when the app exits, and the resource's `Drop` does the same as a last resort:
`App::run` drops the world when the runner returns (Volume 1, Chapter 11), and a
process that ends while its thread is still writing leaves a file without its summary.

### What a crash leaves

A recorder that dies, by a panic that aborts, a kill or a power cut, leaves a file
without its end. In the `mcap` crate's writer, the record of the chunk being written
starts with a placeholder length that is only filled in when the chunk is finished, so
the last chunk is unreadable, and there is no summary, no index and no closing magic.
Everything before the last closed chunk is intact, though, and a reader that goes
through the file from the start can copy it into a new, indexed file:

```rust
/// Copies everything readable from a damaged recording into a new, indexed
/// file. A writer that dies leaves every chunk it closed intact, and the
/// chunk it was writing incomplete; reading from the start stops there.
/// MCAP's own `mcap recover` command does the same.
pub fn recover(damaged: &Path, out: &Path) -> Result<Recovered, RecordingError> {
    let bytes = std::fs::read(damaged)?;
    let mut writer = mcap::Writer::new(BufWriter::new(File::create(out)?))?;
    let mut found = Recovered {
        messages: 0,
        attachments: 0,
        metadata: 0,
        stopped: None,
    };
    // Metadata and attachments sit between the chunks, as records of
    // their own: copy them first, so the tag map comes back too.
    for record in mcap::read::LinearReader::new_with_options(
        &bytes,
        mcap::read::Options::IgnoreEndMagic.into(),
    )? {
        match record {
            Ok(Record::Metadata(metadata)) => {
                writer.write_metadata(&metadata)?;
                found.metadata += 1;
            }
            Ok(Record::Attachment { header, data, .. }) => {
                writer.attach(&Attachment {
                    log_time: header.log_time,
                    create_time: header.create_time,
                    name: header.name,
                    media_type: header.media_type,
                    data,
                })?;
                found.attachments += 1;
            }
            Ok(_) => {}
            Err(error) => {
                found.stopped = Some(error.to_string());
                break;
            }
        }
    }
    // The messages, with their channels and schemas, chunk by chunk.
    for message in MessageStream::new_with_options(
        &bytes,
        mcap::read::Options::IgnoreEndMagic.into(),
    )? {
        match message {
            Ok(message) => {
                writer.write(&message)?;
                found.messages += 1;
            }
            Err(_) => break,
        }
    }
    writer.finish()?;
    Ok(found)
}
```

`MessageStream` and `read::LinearReader` read a file from its start, and the option
`IgnoreEndMagic` lets them accept one that has no end. Messages are copied with
`Writer::write`, which adds their channel and schema as it meets them; metadata and
attachments are copied first, so the tag map comes back too. The MCAP project's
`mcap recover` command does the same for any MCAP file.

### Putting it together: `ch17_record`

`examples/ch17_record.rs` records ten simulated minutes of Chapter 6's cell, with two
faults along the way. The scenario is in the chapter's library, `src/scenario.rs`,
because several programs need the recording:

```rust
/// How long the scenario runs, and when things happen (simulated seconds).
pub const DURATION_S: f64 = 600.0;
pub const SILENT_FROM_S: f64 = 120.0;
pub const SILENT_UNTIL_S: f64 = 126.0;
pub const WELD_AT_S: f64 = 300.0;
pub const REPAIR_AT_S: f64 = 340.0;
```

The app is Chapter 6's, with the recorder plugin added, and every update is one step
of 50 ms:

```rust
/// The cell of Chapter 6, recorded into `path` from its first step. Every
/// update advances the simulation by one step of 50 ms.
pub fn record_app(path: PathBuf) -> App {
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        AssetPlugin {
            file_path: CELL_ASSETS.into(),
            ..default()
        },
        TagMapPlugin,
    ))
    .add_plugins((
        SignalsPlugin::default(),
        SimulationSourcePlugin,
        McapRecorderPlugin,
        CellPlugin,
    ))
    .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f64(
        STEP_S,
    )))
    .insert_resource(RecordTo(path))
    .add_systems(
        FixedPreUpdate,
        (start_recorder, script).run_if(resource_exists::<CellSignals>),
    );
    app
}
```

`CELL_ASSETS` points the asset server at Chapter 6's crate, so that the cell loads
the same `cell.tags.csv`. The recorder starts at the first step, with what a reader
will need to know about the run:

```rust
/// At the first step, once the cell's signals exist: start the recorder,
/// with what a reader of the file will need to know.
fn start_recorder(
    mut started: Local<bool>,
    target: Res<RecordTo>,
    time: Res<Time>,
    mut commands: Commands,
) {
    if std::mem::replace(&mut *started, true) {
        return;
    }
    let info = BTreeMap::from([
        ("application".to_string(), "ch17_record".to_string()),
        ("version".to_string(), env!("CARGO_PKG_VERSION").to_string()),
        (
            "plant".to_string(),
            "Chapter 6's cell (cell.tags.csv)".to_string(),
        ),
        ("run_seed".to_string(), RUN_SEED.to_string()),
        ("step_s".to_string(), STEP_S.to_string()),
    ]);
    commands.queue(StartRecording {
        path: target.0.clone(),
        info,
        settings: RecorderSettings::default(),
    });
    commands.trigger(Happened {
        at_s: time.elapsed_secs_f64(),
        what: "recorder started".into(),
    });
}
```

The program records into a folder `ch17` in the system's temporary directory, so
running it leaves nothing in the repository, prints what happened, reads the file
back, and then imitates a crash by cutting a copy of the file at 60 % of its length:

```rust
/// A recorder that dies leaves a file without its end: no summary, no
/// index, and an unfinished chunk. Cutting a copy short imitates that.
fn crash_and_recover(path: &std::path::Path) -> Result {
    let bytes = std::fs::read(path)?;
    let damaged = work_dir().join("cell-crashed.mcap");
    std::fs::write(&damaged, &bytes[..bytes.len() * 6 / 10])?;
    if let Err(error) = McapRecording::open(&damaged) {
        println!("a copy cut at 60 %: {error}");
    }
    let repaired = work_dir().join("cell-recovered.mcap");
    let found = recover(&damaged, &repaired)?;
    let recovered = McapRecording::open(&repaired)?;
    println!(
        "recovered: {} messages up to {:.2} s, the tag map ({} signals), complete: {}",
        found.messages,
        recovered.end_s(),
        recovered.tag_rows().len(),
        recovered.is_complete()
    );
    Ok(())
}
```

```sh
cargo run -p ch17-recording --example ch17_record
```

```text
recording 600 s of the cell into cell.mcap
  0.05  recorder started
120.00  fault: the temperature transmitter goes silent
121.55  cell.oven_temp: good -> uncertain (stale)
124.55  cell.oven_temp: uncertain (stale) -> bad (stale)
126.00  the transmitter is back
126.50  cell.oven_temp: bad (stale) -> good
126.50  cell.heater := true: pending -> sent
300.00  fault: the heater's contactor welds shut
305.55  cell.heater := false: sent -> timed out
307.50  cell.oven_temp: above its high limit (200.3 at 307.00 s)
307.50  cell.belt_drive := 0: pending -> sent
340.00  repair: the contactor is replaced
344.50  cell.oven_temp: back below its high limit (191.7 at 344.00 s)
344.50  cell.belt_drive := 0.5: pending -> sent
600.00  finished: 14461 samples, 361 events, 61 chunks, 455 KiB, 0 dropped
cell.mcap: 14822 messages from 0.05 s to 600.00 s, complete: true
  /signals/cell/belt_drive      6001 samples  m/s    from simulation
  /signals/cell/belt_encoder    6001 samples  count  from simulation
  /signals/cell/entry_barrier    337 samples  bool   from simulation
  /signals/cell/exit_barrier     335 samples  bool   from simulation
  /signals/cell/heater          1201 samples  bool   from simulation
  /signals/cell/oven_temp        586 samples  degC   from simulation
a copy cut at 60 %: the file has no index (its writer did not finish it): recover it first
recovered: 9168 messages up to 370.30 s, the tag map (6 signals), complete: false
```

The story is Chapter 6's, longer. The transmitter's silence turns its reading
uncertain and then bad; the controller keeps the heater off while it cannot trust the
temperature and switches it on with the first good sample. The welded contactor
ignores the command to switch off, which times out; the oven crosses its limit and the
belt stops until the repair. The recorder took 14,461 samples and 361 events (nine
quality changes and 352 command states), dropped nothing, and closed a chunk every ten
seconds. The cut copy cannot be opened, because it has no index; recovered, it holds
everything up to 370.30 s, the end of the last chunk that was complete at the cut,
and it knows that it is incomplete, because the metadata record written at the end
is missing.

### What the file is made of

The MCAP project's command-line tool, `mcap`, reads the file without any of this
chapter's code:

```sh
mcap info cell.mcap
```

```text
library:     twin2-recording/1 mcap-rust/0.26.0
profile:     
messages:    14822
duration:    9m59.95s
start:       0.050000000
end:         600.000000000
compression:
	zstd: [61/61 chunks] [1.42 MB/206.79 kB (85.39%)] [344.00 B/s]
...
```

It goes on with the chunks and the nine channels, each with its message count and its
schema, and `mcap cat` decodes the messages through those schemas:

```sh
mcap cat cell.mcap --topics /signals/cell/oven_temp --format=ndjson \
    --time-format=seconds
```

```text
{"topic":"/signals/cell/oven_temp","sequence":27,"log_time":"0.550000000","publish_time":"0.050000000","data":{"value":20.1,"at_s":0.05,"arrived_s":0.55,"quality":"good"}}
...
```

Note the transmitter's half second between publish and log time. Without
`--time-format=seconds`, the tool prints the times as dates, and ours, counted from the
start of the run, would all fall on 1 January 1970. The surprise is in
`mcap du cell.mcap`, which counts the bytes by record type:

```text
record          	sum bytes	% of total file bytes
------          	---------	---------------------
message index   	243257   	52.109490
chunk           	210020   	44.989600
chunk index     	8767     	1.878030
...
```

The compressed messages are less than half of the file. More than half is *message
indexes*: after each chunk, for each channel, the log time and offset of every message,
16 bytes per message, uncompressed. JSON compressed to about 14 bytes per message, so
the index of a message is larger than the message. The index lets a reader seek to a
single message inside a chunk, and the summary's chunk index lists the channels each
chunk has message indexes for, which the `mcap` crate's indexed reader uses to skip
chunks that do not hold a channel. With chunks of ten seconds, a reader loses little by
decompressing whole chunks, and `RecorderSettings::message_indexes` (MCAP's
`emit_message_indexes`) leaves those 237 KiB out. The default keeps them, as the
`mcap` crate does, but the lesson generalizes: before choosing an encoding to save
bytes, measure where the bytes go.

## Parquet for analysis

MCAP is made for appending messages as they happen and for playing them back. The
people who analyze a month of data want something else: one column of one signal,
read fast, from pandas, Polars, DuckDB or Spark. That is Parquet's job. A Parquet file
stores each column on its own, compressed with an encoding that suits it (a column of
tags repeats a few values and becomes a small dictionary), in *row groups* of many
rows. A question about one column reads only that column. The price is the row group:
Parquet is written in large batches, which makes it a poor fit for appending one
message at a time from a live process. The division of labor follows: record in
MCAP, export to Parquet when someone wants to analyze.

The Rust implementation is the `parquet` crate of the Apache Arrow project, which
writes through Arrow's in-memory columns. Both crates are released together with the
same version number, often (version 60 came out on the day this chapter was written),
and the writer takes the record batches of the `arrow` crate of the same version, so
the chapter's manifest pins the two side by side:

```toml
# The signal layer (Chapter 6), and the recorder and replay files written in
# this chapter.
twin2-signals = { path = "../twin2-signals" }
twin2-recording = { path = "../twin2-recording" }
# Parquet files, written through Arrow. The two crates are released together,
# with the same version number, and must stay on the same one: `parquet`'s
# writer takes `arrow`'s record batches.
parquet = { version = "60.0.0", default-features = false, features = ["arrow", "zstd"] }
arrow = { version = "60.0.0", default-features = false }
```

`default-features = false` keeps Parquet's Arrow integration and the zstd codec, and
leaves out the other codecs and Arrow's CSV and JSON support.
`examples/ch17_to_parquet.rs` writes one table per value type, because a Parquet
column has one type:

```rust
/// The columns of a table: one row per sample.
fn schema(value: DataType) -> Arc<Schema> {
    Arc::new(Schema::new(vec![
        Field::new("tag", DataType::Utf8, false),
        Field::new("at_s", DataType::Float64, false),
        Field::new("arrived_s", DataType::Float64, false),
        Field::new("value", value, false),
        Field::new("quality", DataType::Utf8, false),
    ]))
}
```

```rust
/// Writes samples of one value type as a Parquet file: Arrow arrays, one
/// per column, in a record batch, compressed column by column.
fn write_table(
    path: &Path,
    samples: &[&RecordedSample],
    metadata: &[KeyValue],
) -> Result<(i64, usize)> {
    let column = |f: fn(&RecordedSample) -> f64| -> ArrayRef {
        Arc::new(samples.iter().map(|s| f(s)).collect::<Float64Array>())
    };
    let text = |f: fn(&RecordedSample) -> String| -> ArrayRef {
        Arc::new(samples.iter().map(|s| Some(f(s))).collect::<StringArray>())
    };
    let (kind, values): (DataType, ArrayRef) = match samples.first().map(|s| s.value) {
        Some(Value::Bool(_)) => (
            DataType::Boolean,
            Arc::new(
                (samples.iter())
                    .map(|s| s.value.as_bool())
                    .collect::<BooleanArray>(),
            ),
        ),
        _ => (DataType::Float64, column(|s| s.value.to_f64())),
    };
    let batch = RecordBatch::try_new(
        schema(kind),
        vec![
            text(|s| s.tag.clone()),
            column(|s| s.at_s),
            column(|s| s.arrived_s),
            values,
            text(|s| s.quality.to_string()),
        ],
    )?;
    let properties = WriterProperties::builder()
        .set_compression(Compression::ZSTD(ZstdLevel::default()))
        .set_key_value_metadata(Some(metadata.to_vec()))
        .build();
    let mut writer =
        ArrowWriter::try_new(File::create(path)?, batch.schema(), Some(properties))?;
    writer.write(&batch)?;
    let written = writer.close()?;
    Ok((written.file_metadata().num_rows(), written.num_row_groups()))
}
```

Each column is an Arrow array built from an iterator (`Float64Array`, `StringArray`,
`BooleanArray`), the arrays become a `RecordBatch`, and `ArrowWriter` writes it as one
row group, compressed with zstd. The file's key-value metadata receives the
recording's metadata and its tag map, so the meaning of the numbers travels into the
Parquet file too. Reading back two of the five columns, as an analysis would:

```rust
/// An analysis reads only the columns it needs: here the tag and the value,
/// two of five, for the mean of every numeric signal.
fn mean_by_signal(path: &Path) -> Result {
    let builder = ParquetRecordBatchReaderBuilder::try_new(File::open(path)?)?;
    let columns = ProjectionMask::leaves(builder.parquet_schema(), [0, 3]);
    let mut sums: BTreeMap<String, (f64, u64)> = BTreeMap::new();
    for batch in builder.with_projection(columns).build()? {
        let batch = batch?;
        let tags = batch.column(0).as_string::<i32>();
        let values = batch.column(1).as_primitive::<Float64Type>();
        for (tag, value) in tags.iter().zip(values.iter()) {
            let (Some(tag), Some(value)) = (tag, value) else {
                continue;
            };
            let entry = sums.entry(tag.to_string()).or_default();
            entry.0 += value;
            entry.1 += 1;
        }
    }
    for (tag, (sum, n)) in sums {
        println!(
            "  mean of {tag:<18} {:>12.3} over {n} samples",
            sum / n as f64
        );
    }
    Ok(())
}
```

`ProjectionMask::leaves` selects columns by their index in the file's schema, and the
reader decodes only those.

```sh
cargo run -p ch17-recording --example ch17_to_parquet
```

```text
cell-numbers.parquet:  12588 rows in 1 row group
cell-switches.parquet:  1873 rows in 1 row group
sizes: MCAP 455 KiB (chunks 205 KiB, message indexes 237 KiB), Parquet 103 KiB, CSV 557 KiB
  mean of cell.belt_drive           0.469 over 6001 samples
  mean of cell.belt_encoder    141245.288 over 6001 samples
  mean of cell.oven_temp          177.018 over 586 samples
```

The same 14,461 samples take 557 KiB as Chapter 6's CSV, 455 KiB as MCAP, and 103 KiB
as Parquet, whose columns compress far better than messages. (`pyarrow` reads the two
files with their schema and metadata; that was checked while writing this chapter.)

## Replay

### A reader for Chapter 6's replay source

Chapter 6's `ReplaySource` reads through a small trait, `ReplayReader`: give me the
next sample that arrived no later than this time, tell me whether you are done, and,
if you stopped early, why. `McapReader` implements it for files, and the replay source
does not change:

```rust
/// Plays a recording file through Chapter 6's `ReplaySource`, unchanged:
/// the state at the start of the selection, then the samples in the order
/// they arrived. It reads one chunk at a time, so the file's size does not
/// matter.
pub struct McapReader {
    state: VecDeque<RecordedSample>,
    cursor: Option<Cursor>,
    /// The next sample, read ahead to compare its arrival with `until_s`.
    next: Option<RecordedSample>,
    read: u64,
    /// The read error that ended the replay early, if one did.
    failure: Option<String>,
}

impl ReplayReader for McapReader {
    fn next_until(&mut self, until_s: f64) -> Option<RecordedSample> {
        if let Some(first) = self.state.front() {
            return (first.arrived_s <= until_s)
                .then(|| self.state.pop_front())
                .flatten();
        }
        if self.next.is_none() {
            self.next = self.read_next();
        }
        if self.next.as_ref()?.arrived_s > until_s {
            return None;
        }
        self.read += 1;
        self.next.take()
    }

    fn is_finished(&self) -> bool {
        self.state.is_empty() && self.next.is_none() && self.cursor.is_none()
    }

    fn failure(&self) -> Option<&str> {
        self.failure.as_deref()
    }
}
```

It reads one sample ahead (the field `next`) to compare its arrival with the time the
replay has reached, and hands it out when that time comes. A read error, in a file
damaged halfway, ends the replay there; `failure` keeps the error, and the twin's
report adds it to the replay's line, so that a replay cut short does not pass for a
complete one. Underneath is the `mcap`
crate's `IndexedReader`, from its `sans_io` module. `McapRecording::open` reads only
the end of the file, the summary, through the footer (with a `SummaryReader` in the
same style), plus the records that the summary's indexes point at: the two metadata
records and the tag map. A reader for a time range and a set of signals is then a
matter of options:

```rust
let mut options = IndexedReaderOptions::new()
    .with_order(order)
    .include_topics(topics);
if let Some(from) = selection.from_s {
    options = options.starting_at(to_nanos(from));
}
if let Some(to) = selection.to_s {
    options = options.ending_before(to_nanos(to));
}
let reader = IndexedReader::new_with_options(&self.summary, options)?;
```

The range is half-open, `starting_at` inclusive and `ending_before` exclusive (the
crate also has `starting_after` and `ending_at`, and a range that ends before it starts
is an error, `McapError::EndBeforeStart`, not an empty read), and
`ReadOrder::LogTime` yields messages in log-time order, which is the
order in which the application received them. The reader does no I/O itself. It
returns events: either a message, or a request for the bytes of the next chunk it
needs, which the caller reads from wherever the file is:

```rust
fn next_message(&mut self) -> Result<Option<(u16, Vec<u8>)>, RecordingError> {
    loop {
        let (offset, length) = match self.reader.next_event() {
            None => return Ok(None),
            Some(Err(error)) => return Err(error.into()),
            Some(Ok(IndexedReadEvent::Message { header, data })) => {
                return Ok(Some((header.channel_id, data.to_vec())));
            }
            Some(Ok(IndexedReadEvent::ReadChunkRequest { offset, length })) => {
                (offset, length)
            }
        };
        self.file.seek(SeekFrom::Start(offset))?;
        self.buffer.resize(length, 0);
        self.file.read_exact(&mut self.buffer)?;
        self.reader.insert_chunk_record_data(offset, &self.buffer)?;
    }
}
```

This "sans I/O" design lets the same reader work on a local file, a memory map or a
network stream, and it bounds memory: only the chunks in use are held, decompressed,
so a recording of a day replays as easily as one of ten minutes. Each chunk is read
inside the step that needs it; at a few kilobytes per chunk that is invisible, and a
recording with much larger chunks would deserve a thread that reads ahead.

### The replay clock

A replay emits every sample whose arrival time the *replay clock* has reached.
Everything about speed is in that clock, and in a Bevy app the clock is already
there: Chapter 6's source maps recording time onto the application's timeline with a
fixed offset, and the application's timeline is the virtual clock of the signal
schedule (Volume 1, Chapter 9). Playing at the original pace means letting virtual time
follow real time; ten times faster means `Time<Virtual>::set_relative_speed_f64(10.0)`;
as fast as possible means stepping the app by hand, one fixed step per update, with
`TimeUpdateStrategy::ManualDuration`, the loop of Volume 1, Chapter 11.

`examples/ch17_replay.rs` does all three. Its replay app holds the signal layer, a
replay source and Chapter 6's in-memory recorder, and nothing else: no plant, no
device:

```rust
/// One replay: an app with the signal layer and a replay source, nothing
/// else. Chapter 6's in-memory recorder keeps what the layer applied.
fn replay(
    recording: &McapRecording,
    name: &str,
    selection: &Selection,
    pace: Pace,
) -> Result {
    let from = selection.from_s.unwrap_or(0.0);
    let to = selection.to_s.unwrap_or(recording.end_s());
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        SignalsPlugin::default(),
        ReplaySourcePlugin,
        RecorderPlugin,
    ))
    .insert_resource(Time::<Fixed>::from_seconds(STEP_S))
    .init_resource::<Seen>()
    .init_resource::<Limits>()
    .add_observer(collect)
    .add_observer(collect_limits);
    match pace {
        // The replay clock is the app's virtual clock, following real time.
        Pace::RealTime(speed) => app
            .world_mut()
            .resource_mut::<Time<Virtual>>()
            .set_relative_speed_f64(speed),
        // Every update is one step, as fast as the loop below goes.
        Pace::AsFastAsPossible => {
            let step = Duration::from_secs_f64(STEP_S);
            app.insert_resource(TimeUpdateStrategy::ManualDuration(step));
        }
    }
    // Recording time `from` falls on the app's first step.
    let replayed = spawn_replay(app.world_mut(), recording, selection, STEP_S)?;
    app.world_mut().resource_mut::<Recorder>().active = true;

    app.finish();
    app.cleanup();
    let started = Instant::now();
    let frame = Duration::from_secs_f64(1.0 / 60.0);
    while recording_time(app.world()).is_some_and(|t| t < to - 1e-9) {
        let frame_started = Instant::now();
        app.update();
        if let Pace::RealTime(_) = pace {
            std::thread::sleep(frame.saturating_sub(frame_started.elapsed()));
        }
    }
    let wall = started.elapsed().as_secs_f64();
```

The signals come from the recording itself. `spawn_replay`, in the chapter's library
(`src/replay.rs`), reads the tag map from the file and spawns the signals and the
equipment they are mounted on, all fed by one replay source:

```rust
/// Spawns the recording's signals, from the tag map stored in it, and a
/// replay of `selection` that feeds them. Recording time `from_s` (the
/// selection's start, or 0) falls on application time `now_s`.
pub fn spawn_replay(
    world: &mut World,
    recording: &McapRecording,
    selection: &Selection,
    now_s: f64,
) -> Result<Replayed> {
    let map = recording.tag_map()?;
    let from_s = selection.from_s.unwrap_or(0.0);
    let reader = recording.reader(selection)?;
    let source = world
        .spawn((
            Name::new("replay"),
            ReplaySource::new(reader, from_s, now_s),
        ))
        .id();
    // The equipment the signals are mounted on, by name.
    let mut equipment = HashMap::new();
    for station in &map.stations {
        if !equipment.contains_key(station) {
            let entity = world.spawn(Name::new(station.clone())).id();
            equipment.insert(station.clone(), entity);
        }
    }
    let mut commands = world.commands();
    let signals = spawn_signals(
        &mut commands,
        &map,
        |name| equipment.get(name).copied(),
        source,
    )?;
    world.flush();
    let replayed = Replayed { source, signals };
    world.insert_resource(replayed.clone());
    Ok(replayed)
}
```

The paced runs sleep out the rest of each frame of 1/60 s, as a window's frame loop
would. After each replay, the program compares what the layer applied, kept by the
in-memory recorder, with the recording read once more, and the quality changes the
replay app saw with the ones the original run recorded:

```rust
// What the layer applied and concluded, on the recording's timeline
// (a frame at 10x runs several steps, so the last one may pass `to`)...
let world = app.world_mut();
let offset = world.get::<ReplaySource>(replayed.source).unwrap().offset_s;
let mut replayed = std::mem::take(&mut world.resource_mut::<Recorder>().recording);
for sample in &mut replayed.samples {
    sample.at_s -= offset;
    sample.arrived_s -= offset;
}
let mut seen = std::mem::take(&mut world.resource_mut::<Seen>().0);
seen.iter_mut().for_each(|q| q.at_s -= offset);
seen.retain(|q| q.at_s < to - 1e-9);
// ...against the recording, read again: the state at the start, the
// samples of the range, and the quality changes the original run saw.
let state = match selection.from_s {
    Some(from) => recording.state_at(from, selection)?,
    None => Vec::new(),
};
let samples = recording.samples(selection)?;
let recorded: Vec<QualityEvent> = (recording.quality_events(selection)?)
    .into_iter()
    .filter(|q| q.from != Quality::Bad(Cause::NoValue))
    .collect();
// The state arrives when the replay starts; everything else arrives
// when it arrived in the original run.
let (first, rest) = replayed
    .samples
    .split_at(state.len().min(replayed.samples.len()));
let same_samples = rest.len() == samples.len()
    && state.iter().zip(first).all(|(a, b)| same_value(a, b))
    && samples
        .iter()
        .zip(rest)
        .all(|(a, b)| same_value(a, b) && close(a.arrived_s, b.arrived_s));
let same_qualities = recorded.len() == seen.len()
    && recorded.iter().zip(&seen).all(|(a, b)| {
        a.tag == b.tag && a.from == b.from && a.to == b.to && close(a.at_s, b.at_s)
    });
```

```sh
cargo run -p ch17-recording --example ch17_replay
```

```text
cell.mcap: 6 signals from its own tag map, 0.05 s to 600.00 s
1x   119-125 s: 6.0 s of recording in 6.1 s (1x), 146 samples, 2 quality changes, as recorded: true
     121.55  cell.oven_temp: good -> uncertain (stale)
     124.55  cell.oven_temp: uncertain (stale) -> bad (stale)
10x  295-355 s: 60.0 s of recording in 6.0 s (10x), 1427 samples, 0 quality changes, as recorded: true
     307.50  cell.oven_temp: above its high limit
     344.50  cell.oven_temp: back below its high limit
fast 0-600 s: 600.0 s of recording in 1.0 s (631x), 14461 samples, 3 quality changes, as recorded: true
```

The replays agree with the recording, and the agreement is not a tautology. The
staleness of the transmitter is nowhere in the samples: the layer of the replay app
found it again, from the silence between replayed arrivals, at 121.55 and 124.55
seconds, as the original layer did. The limit crossings at 307.50 and 344.50 are not
in the file either; the replayed temperatures crossed the limit at the moments the
original ones did. The pace did not matter: replayed at one, ten or about six hundred
times real time, the layer saw the same samples at the same moments of its timeline,
because the replay clock is the fixed-step clock, and how fast real time runs only
changes how many steps a frame contains. (The last speed depends on the machine and on
what else it is doing: with several builds running, the same replay took 2.1 s.)

### Starting in the middle

A replay of the window from 119 seconds cannot start with empty signals: the belt's
speed was reported a moment ago, but a barrier may not have changed for a minute.
So a reader that starts at `from_s` first hands out the *state* at that moment, the
last sample of every selected signal before it:

```rust
/// The state of the signals at `t_s`: for each, the last sample that
/// arrived before it. One reverse read through the index per signal,
/// which stops at the first message it finds.
pub fn state_at(
    &self,
    t_s: f64,
    selection: &Selection,
) -> Result<Vec<RecordedSample>, RecordingError> {
    let before = Selection {
        from_s: None,
        to_s: Some(t_s),
        tags: None,
    };
    let mut state = Vec::new();
    for topic in self.signal_topics(selection) {
        let mut cursor =
            self.cursor(vec![topic], &before, ReadOrder::ReverseLogTime)?;
        if let Some(sample) = cursor.next_sample()? {
            state.push(sample);
        }
    }
    state.sort_by(|a, b| a.arrived_s.total_cmp(&b.arrived_s));
    Ok(state)
}
```

`ReadOrder::ReverseLogTime` reads backwards from the start of the window, and the
first message found per signal is its last value; thanks to the index, the reader
visits only the chunks that hold that signal. A recording with very sparse signals
could instead write periodic snapshots of every value, at the price of a few messages
per chunk; this format does without them.

One detail of the check above follows from this. The state arrives when the replay
starts, so the replay source stamps it with that arrival time, not the original one,
and the
staleness of each signal counts from the start of the replay. A window that begins in
the middle of a silence shows the silence shorter than it was. The check therefore
compares the state's values and device times only, and the replays start a few
seconds before the faults.

Jumping somewhere else in a running replay, as a timeline does, is the same operation
on a live world. `seek` in `src/replay.rs` spawns a new replay source that starts at
the target time and points every signal at it. It must also make the signals forget
what they showed: the application's time keeps running forward, so after a jump
backwards a barrier's replayed state could carry a device time older than its current
reading, and the layer, which never lets an older sample replace a newer one, would
keep the stale reading:

```rust
/// Jumps to recording time `to_s`: a new replay source that starts with the
/// state of every signal at that moment, and signals that forget what they
/// showed before (their readings would otherwise look newer than the
/// replayed ones, and the layer would keep them).
pub fn seek(world: &mut World, recording: &McapRecording, to_s: f64) -> Result<()> {
    let old = world.resource::<Replayed>().clone();
    let now = world.resource::<SignalClock>().now_s;
    let reader = recording.reader(&Selection::from(to_s))?;
    let source = world
        .spawn((Name::new("replay"), ReplaySource::new(reader, to_s, now)))
        .id();
    for &signal in &old.signals {
        let kind = world.get::<Signal>(signal).map(|s| s.value);
        let mut entity = world.entity_mut(signal);
        entity.insert((FedBy(source), History::default(), LimitState::default()));
        if let Some(kind) = kind {
            entity.insert(Reading::none(kind));
        }
        if entity.contains::<ActuatorCommand>() {
            entity.insert(ActuatorCommand::default());
        }
    }
    world.despawn(old.source);
    world.insert_resource(Replayed {
        source,
        signals: old.signals,
    });
    Ok(())
}
```

A test in `tests/seek.rs` replays from 330 s, where the belt is stopped, jumps back to
290 s and checks that the belt runs and the oven shows the recorded value.

### Link states

The cell's sources are simulated, so its recording has no link states. A recording
from devices has them, and `tests/recording.rs` in `twin2-recording` records a link
that drops, is lost and comes back. Replaying the samples alone shows the outage as
silence, stale where the operator saw "reconnecting" and "lost". The layer judges
readings by the `LinkStatus` of the signal's source, though, and a replay source is an
entity like any other, so it can carry one:

```rust
/// On a `ReplaySource` entity: the recorded states of one link, applied to
/// the entity's `LinkStatus` as the replay reaches them.
#[derive(Component, Debug)]
#[require(LinkStatus)]
pub struct LinkReplay {
    pub link: String,
    events: VecDeque<LinkEvent>,
}
```

```rust
/// `Acquire`: sets each replayed link's status when the replay reaches the
/// recorded change, before the layer judges the step's readings.
fn replay_links(
    clock: Res<SignalClock>,
    mut replays: Query<(Entity, &ReplaySource, &mut LinkReplay, &mut LinkStatus)>,
    mut commands: Commands,
) {
    for (entity, source, mut replay, mut status) in &mut replays {
        let until = clock.now_s - source.offset_s + 1e-9;
        while let Some(event) = replay.events.front().filter(|e| e.at_s <= until) {
            let event = event.clone();
            replay.events.pop_front();
            let from = status.state;
            status.state = event.to.0;
            status.attempt = event.attempt;
            status.reason = event.reason.clone();
            if from != event.to.0 {
                commands.trigger(LinkStateChanged {
                    entity,
                    from,
                    to: event.to.0,
                    attempt: event.attempt,
                    reason: event.reason,
                    at: SystemTime::UNIX_EPOCH + Duration::from_secs_f64(event.at_s),
                });
            }
        }
    }
}
```

`LinkReplay::from_recording` takes the states of one link from the file, starting with
the state the link was in at the start of the selection. The system applies them in
`Acquire`, before the layer judges the step's readings, and triggers
`LinkStateChanged` so that panels and alarm lists hear about it as they would live.
Chapter 6's device source listens to the same event to resend commands after a
reconnect, but only on entities with a `DeviceSource`; a replay source has none, and
nothing is sent. With one replay source per recorded link (the channel metadata names
the link that fed each signal), the test's replay announces the same four quality
changes as the original run, `link down` and `link lost` included.

### Replay never writes to the plant

Commands to replayed actuators go to the replay source's log and fail with
`Failure::Replay` (Chapter 6). That is a property of the source, not of the
application's discipline: whatever the control logic does, a signal fed by a replay
has no device behind it. The replay apps of this chapter go one step further. They
contain no device source and no link at all, so they could not write to the plant even
if a signal were fed by something else. Keep it that way: a replay configuration that
needs a device for some signals is shadow mode, and shadow mode never commands
(section "Shadow mode with recorded data").

### A replay panel

`examples/ch17_replay_panel.rs` puts the replay on screen with `bevy_egui` and
`egui_plot`, in the style of Chapter 6's signal panel. The overview at the top is not
the replay: it is the whole recording, read from the file once at startup, with the
moments worth a jump (quality changes and timed-out commands) as dotted lines and the
replay's position as a solid one:

```rust
/// The overview and the moments come from the file, not from the replay:
/// two signals over the whole recording, and the events worth a jump.
fn load_timeline(recording: McapRecording) -> Result<Timeline> {
    let series = |tag: &str| -> Result<Vec<[f64; 2]>> {
        let samples = recording.samples(&Selection::all().tags([tag]))?;
        Ok(samples.iter().map(|s| [s.at_s, s.value.to_f64()]).collect())
    };
    let mut moments: Vec<(f64, String)> = Vec::new();
    for q in recording.quality_events(&Selection::all())? {
        if q.from != Quality::Bad(Cause::NoValue) && !q.to.is_good() {
            moments.push((q.at_s, format!("{} {}", short(&q.tag), q.to)));
        }
    }
    let commands = recording.command_events(&Selection::all())?;
    for c in &commands {
        if c.to.0 == CommandState::TimedOut {
            moments.push((c.at_s, format!("{} timed out", short(&c.tag))));
        }
    }
    moments.sort_by(|a, b| a.0.total_cmp(&b.0));
    Ok(Timeline {
        oven: series("cell.oven_temp")?,
        belt: series("cell.belt_drive")?,
        moments,
        commands,
        recording,
    })
}
```

Play, pause and the speed buttons write `Time<Virtual>`, nothing else. A click in the
overview or on a moment asks for a jump, which a system with the whole world in hand
performs before the next step:

```rust
/// Jumps need the whole world: a new replay source, and signals that start
/// again from the state at the target time.
fn apply_seek(world: &mut World) {
    let Some(to_s) = world.resource_mut::<SeekTo>().0.take() else {
        return;
    };
    world.resource_scope(|world, timeline: Mut<Timeline>| {
        if let Err(error) = seek(world, &timeline.recording, to_s) {
            error!("cannot jump to {to_s:.1} s: {error}");
        }
    });
}
```

The table shows the replayed readings and, for the actuators, the command the recorded
run had given by then, taken from the file's command events: the replay app itself has
no controller.

```sh
cargo run -p ch17-recording --example ch17_replay_panel -- --from 290 --speed 10
```

![The replay panel at 340 s of the recording, replayed ten times faster from 290 s: the overview shows the whole recording with the moments of the silence and the timeout; the table shows the belt stopped and the heater's recorded command "false: timed out"; the plots show the oven climbing past 240 degrees after the weld at 300 s and the belt stopping at 307.5 s.](../images/screens/ch17_replay_panel.png)

> [!WARNING]
> `Time<Virtual>` advances by at most `max_delta` per frame, 250 ms by default, and
> the limit applies *after* the speed: at 60x and 60 frames per second, each frame asks
> for one second and gets a quarter of it, so the replay quietly runs at 15x. The
> panel raises `max_delta` to two seconds and shows the effective speed
> (`effective_speed_f64`) next to the time.

## Regression tests from recordings

When a fault shows up in the plant, record it, fix the logic, and keep the recording as
a test. The test replays the fault into the application, headless and as fast as
possible, and asserts on what matters: the commands given, the alarms raised, the KPIs
within their bounds (Volume 1, Chapter 14).

A ten-minute recording is too large for a test and mostly uneventful. `trim` in
`twin2-recording` writes a selection of a recording into a new one: the state of its
signals at the start, then its samples and events, in log-time order, with the window
noted in the metadata. `examples/ch17_trim.rs` cuts the 80 seconds around the welded
contactor:

```rust
let window = Selection::between(280.0, 360.0);
let counts = trim(&recording, &window, &out)?;
```

```text
weld-280-360.mcap: 1901 samples and 31 events from 274.90 s to 359.90 s, 61 KiB
  application: ch17_record
  trimmed_from: cell.mcap
  trimmed_from_s: 280
  trimmed_to_s: 360
```

The file starts at 274.90 s because the state at 280 s includes the last change of the
exit barrier, at 274.90 s. Where should such files live? Small fixtures, up to a few
hundred kilobytes, belong in the repository next to the tests that use them, here
`code/crates/ch17-recording/tests/fixtures/`: they are versioned with the code they
test, and a clone runs the tests without anything else. Large recordings do not: git
keeps every version of every binary file forever. They belong in an artifact store or
in Git LFS, referenced by name and checksum, and fetched by the tests that need them.
This repository holds only the 61 KiB fixture.

The test, `tests/regression.rs`, runs Chapter 6's whole cell, its plant, its signals
and its controller, and at the first step points every signal at a replay of the
fixture, exactly as Chapter 6's example switched to its in-memory replay:

```rust
/// At the first step, before anything is measured: every signal of the cell
/// is fed by the replay instead of the simulation. The plant still runs,
/// but nobody reads its sensors, and nothing reaches its actuators.
fn replay_fixture(
    mut done: Local<bool>,
    fixture: Res<Fixture>,
    signals: Res<CellSignals>,
    clock: Res<Time>,
    mut commands: Commands,
) -> Result {
    if std::mem::replace(&mut *done, true) {
        return Ok(());
    }
    let selection = Selection::from(fixture.from_s);
    let reader = fixture.recording.reader(&selection)?;
    let now = clock.elapsed_secs_f64();
    let replay = ReplaySource::new(reader, fixture.from_s, now);
    let source = commands.spawn((Name::new("replay"), replay)).id();
    for signal in signals.all() {
        commands.entity(signal).insert(FedBy(source));
    }
    Ok(())
}
```

The plant still runs, but nobody reads its sensors, and the controller's commands go
to the replay's log. The test compares them with the commands the recorded run sent:

```rust
let recording = McapRecording::open(FIXTURE).unwrap();
let from_s: f64 = recording.info()["trimmed_from_s"].parse().unwrap();
let to_s: f64 = recording.info()["trimmed_to_s"].parse().unwrap();
// What the recorded run decided: every command when it went out.
let recorded: Vec<Decision> =
    (recording.command_events(&Selection::all()).unwrap())
        .into_iter()
        .filter(|c| c.to.0 == CommandState::Sent)
        .map(|c| (c.tag, c.value.unwrap(), c.at_s))
        .collect();

let mut app = App::new();
app.add_plugins((
    MinimalPlugins,
    AssetPlugin {
        file_path: CELL_ASSETS.into(),
        ..default()
    },
    TagMapPlugin,
))
.add_plugins((
    SignalsPlugin::default(),
    SimulationSourcePlugin,
    ReplaySourcePlugin,
    CellPlugin,
))
.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f64(
    STEP_S,
)))
.insert_resource(Fixture { recording, from_s })
.add_systems(
    FixedPreUpdate,
    replay_fixture.run_if(resource_exists::<CellSignals>),
);
app.finish();
app.cleanup();
let replay_time = |app: &mut App| {
    let mut sources = app.world_mut().query::<&ReplaySource>();
    let offset = sources.single(app.world()).ok().map(|s| s.offset_s);
    offset.map(|o| app.world().resource::<SignalClock>().now_s - o)
};
while replay_time(&mut app).is_none_or(|t| t < to_s - 1e-9) {
    app.update();
}

// What the controller decided this time: the replay logged it.
let mut sources = app.world_mut().query::<&ReplaySource>();
let replay = sources.single(app.world()).unwrap();
let replayed: Vec<Decision> = (replay.command_log.iter())
    .map(|c| (c.tag.clone(), c.value, c.at_s - replay.offset_s))
    .collect();
let after_warm_up = |decisions: &[Decision]| -> Vec<(String, Value, String)> {
    (decisions.iter())
        .filter(|(_, _, t)| *t >= from_s + WARM_UP_S && *t < to_s)
        .map(|(tag, value, t)| (tag.clone(), *value, format!("{t:.2}")))
        .collect()
};
assert_eq!(after_warm_up(&replayed), after_warm_up(&recorded));
```

The warm-up is the lesson of this test. A trimmed recording restores the *inputs* at
280 s, not the *application* at 280 s. The controller starts in its initial state,
with no command given yet, while the recorded controller had been cycling the heater
for minutes. With the warm-up set to zero, the test fails, and the difference shows
exactly that:

```text
assertion `left == right` failed
  left: [("cell.belt_drive", Number(0.5), "280.00"), ("cell.heater", Bool(false), "280.00"), ("cell.heater", Bool(true), "281.50"), ...
 right: [("cell.heater", Bool(true), "281.50"), ...
```

The replayed controller states its intent at once (belt at 0.5 m/s, heater off),
which the recorded one had done long before; from 281.50 s on the two lists are
identical. A window that starts where the application's state follows from its inputs
alone, or a warm-up long enough to reach such a point, makes the test meaningful. The
alternative is to save the application's state with the recording (Chapter 3's
scenarios) and start from it.

When the logic changes on purpose, the recorded commands no longer match, and that is
the test doing its job. Then the expected outputs are regenerated deliberately, by
recording the scenario again with the new version, and the difference is reviewed like
any other change, never silently. Such a test is only as deterministic as the
application: seeded streams (Chapter 2) and, in Part II, reproducible physics (Chapter
11) carry over.

## Shadow mode with recorded data

Shadow mode (Chapter 6) runs the twin next to the plant, fed by the plant's inputs,
and compares what the twin predicts with what the plant measures. With a recording,
you can do it before anyone lets you near the plant network. `examples/ch17_shadow.rs`
replays the belt's inputs into a model of the belt: the entry barrier (a part enters)
and the drive's measured speed. The model moves each part at the measured speed and
predicts when it reaches the exit barrier, and the recorded exit barrier says when it
did. The difference is the model's error.

The replay reads only three signals, through MCAP's topic filter:

```rust
let mut app = App::new();
app.add_plugins((MinimalPlugins, SignalsPlugin::default(), ReplaySourcePlugin))
    .insert_resource(Time::<Fixed>::from_seconds(STEP_S))
    .insert_resource(TimeUpdateStrategy::ManualDuration(
        Duration::from_secs_f64(STEP_S),
    ))
    .insert_resource(BeltModel {
        distance_m,
        entering: 0,
        travelled_m: VecDeque::new(),
        predicted_s: VecDeque::new(),
        measured_s: VecDeque::new(),
    })
    .init_resource::<Residuals>()
    .add_observer(on_edge)
    .add_systems(
        FixedUpdate,
        (
            move_parts.in_set(SignalSystems::Control),
            residuals.in_set(SignalSystems::Publish),
        ),
    );
// Only the signals the shadow needs are read from the file.
let tags = ["cell.entry_barrier", "cell.exit_barrier", "cell.belt_drive"];
spawn_replay(
    app.world_mut(),
    &recording,
    &Selection::all().tags(tags),
    0.0,
)?;
```

Parts enter and leave by edges, which carry the device time of the change (Chapter
6):

```rust
/// A part passed the entry barrier, or reached the exit: edges carry the
/// device time at which the barrier changed.
fn on_edge(edge: On<Edge>, signals: Query<&Signal>, mut model: ResMut<BeltModel>) {
    let Ok(signal) = signals.get(edge.entity) else {
        return;
    };
    match (signal.tag.as_str(), edge.rising) {
        ("cell.entry_barrier", true) => model.entering += 1,
        ("cell.exit_barrier", true) => model.measured_s.push_back(edge.at_s),
        _ => {}
    }
}
```

A system in `Control` moves the parts by the measured speed times the step and, when
a part passes the distance between the barriers, interpolates the moment within the
step. The pairing waits for the end of the step:

```rust
/// `Publish`: each measured exit against the prediction for the same part
/// (the n-th part predicted is the n-th part measured).
fn residuals(mut model: ResMut<BeltModel>, mut residuals: ResMut<Residuals>) {
    while !model.predicted_s.is_empty() && !model.measured_s.is_empty() {
        let predicted = model.predicted_s.pop_front().unwrap_or_default();
        let measured = model.measured_s.pop_front().unwrap_or_default();
        residuals.0.push(measured - predicted);
    }
}
```

The first version of this program paired each measured exit with a prediction
directly in the edge observer, and its residuals were wrong by whole parts. Edges are
triggered in `Evaluate`, before `Control`: when a part reached the exit within the step
in which the model predicted it, the measurement arrived first, found no prediction,
and every later pair was off by one. Comparing in `Publish`, when both sides of the
step are known, fixes it, and it is the general rule for shadow mode: compare at the
end of the step, at the same device time.

Three models disagree about the distance between the barriers:

```sh
cargo run -p ch17-recording --example ch17_shadow
```

```text
shadow mode: parts and belt speed in, exit times predicted
  barriers 2.5 m apart: 167 parts, residual mean +0.200 s, largest 0.210 s
  barriers 2.6 m apart: 167 parts, residual mean +0.000 s, largest 0.012 s
  barriers 2.7 m apart: 167 parts, residual mean -0.200 s, largest 0.212 s
```

With the right distance, 2.6 m, the residuals stay well within one step of 50 ms,
the resolution at which the barriers were sampled; ten centimeters off, every part is
predicted 0.2 s early or late, a tenth of a meter at half a meter per second. The
belt stopped for 37 seconds in the middle of the recording, and the model, which
integrates the measured speed instead of assuming the nominal one, did not care. That
is calibration in its simplest form: the residual's mean measures the error of a
parameter, and Chapter 20 calibrates the discrete mode's transit times from the
physical mode's in the same way.

Which signals drive a model and which are only compared is a property of the setup,
not of the signals: here the entry barrier and the drive are inputs, the exit barrier
an output. A twin in shadow mode against the real plant feeds its inputs from devices
and its outputs nowhere: it never commands.

## Rerun, and when not to use Bevy

Rerun is an SDK and a viewer for timestamped, multimodal data. A program logs scalars,
images, point clouds and transforms to *entity paths* on *timelines*, and the viewer
shows them with scrubbing, plots and 3D views. For a team that wants to look at
recorded sensor data, Rerun does out of the box what this part of the book builds by
hand. `examples/ch17_rerun.rs`, in a crate of its own (`code/crates/ch17-rerun`),
logs the recording to a Rerun file:

```rust
let rec = rerun::RecordingStreamBuilder::new("ch17_cell").save(&path)?;
let samples = recording.samples(&Selection::all())?;
for sample in &samples {
    // Two timelines: the viewer lets you switch between them.
    rec.set_duration_secs("device_time", sample.at_s);
    rec.set_duration_secs("arrival_time", sample.arrived_s);
    let entity = sample.tag.replace('.', "/");
    rec.log(entity, &rerun::Scalars::single(sample.value.to_f64()))?;
}
```

`RecordingStreamBuilder::save` writes an `.rrd` file instead of connecting to a viewer,
and `set_duration_secs` sets the time on a named timeline for everything logged after
it, so each sample sits on two timelines, the time its value was true and the time it
arrived, and the viewer switches between them. Quality changes and timeouts go to a
`TextLog`.

```text
cell.rrd: 14461 samples of 6 signals and 4 events, 419 KiB (cell.mcap: 455 KiB)
open it in Rerun's viewer: rerun cell.rrd
```

The size changes by about a kilobyte from run to run (418 or 419 KiB here): Rerun
stamps what it stores with ids and times of its own. The viewer is the `rerun` binary,
from `cargo install rerun-cli --locked` or Python's `rerun-sdk` package; take the
release that matches the SDK, 0.40 here. Its command line (`rerun rrd verify`) accepts
the file. Does Rerun read MCAP
directly? Yes: its viewer loads `.mcap` files, and the `rerun` binary has a `rerun mcap
convert` command. What it makes of a file depends on the message encoding. Rerun 0.40's
importer decodes ROS 2 and protobuf messages into its own types (with special support
for Foxglove's message types); other channels, our JSON ones among them, are imported
as raw message blobs, with `message_log_time` and `message_publish_time` timelines, but
not as plottable values. Converting `cell.mcap` confirms it: every channel with
messages arrives, as `McapMessage` data. To get plots from MCAP alone, the messages
would have to be protobuf or ROS 2; logging through the SDK, as above, needs neither.

The other side of the comparison is weight. The manifest asks for the SDK only:

```toml
# The SDK only: no viewer, no web server, no importers.
rerun = { version = "0.40.0", default-features = false, features = ["sdk"] }
```

Even so, `cargo tree` counts 682 crates for `ch17-rerun` against 488 for
`ch17-recording`, among them a gRPC client, TLS and Arrow 58, an older Arrow than the
`parquet` crate's 60. That is why Rerun has a crate of its own: in `ch17-recording` it
would have put two Arrows and a network stack into every program of the chapter. Its
first build, into an empty target directory, took six minutes here.

| Need | Bevy application | Rerun |
|---|---|---|
| Look at recorded signals over time | build it (egui plots, a timeline) | built in |
| A model that reacts to the data (shadow mode, what-if runs) | yes | no, it is a viewer |
| Operator actions and commands to devices | yes | no |
| Views specific to your domain (the line, a schematic) | yes | 3D, 2D, plots, maps, but not your schematic |
| Time to the first useful view | days | minutes |

If the question is "what happened?", log to Rerun (or open the MCAP file in Foxglove)
and look. If the question is "what would the twin have done?", or the data must drive
something, you need the application; and the application can still log to Rerun, as
one more sink next to its MCAP recorder, with one system in `Publish`.

## The twin, version 2

In this chapter's piece of the twin, the twin records its own runs into MCAP files and
replays them, its core gets a recording as a regression test, and it runs in shadow
mode against a recording, with each station's residual as a signal of its own. The code
is in `twin2-app` (`src/signal_files.rs` and `src/shadow.rs`) and in a test of
`twin2-core`.

### Recording and replaying the twin

Chapter 6 gave both binaries `--record-signals FILE` and `--replay-signals FILE`, and
let the file's extension choose the format. MCAP is the second arm, next to CSV:

```rust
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
                "{}: recordings are `.csv` or `.mcap` files, not `{}`",
                path.display(),
                other.map_or("without an extension".to_string(), |e| format!(".{e}"))
            )),
        }
    }
}
```

```sh
cargo run -p twin2-app --bin twin2-headless -- --report --record-signals line1.mcap
cargo run -p twin2-app --bin twin2-headless -- --report --seed 7 \
    --replay-signals line1.mcap
```

```text
Signals recorded to line1.mcap: 97755 samples of 55 signals, 55 events, 3084 KiB
...
Signals replayed from line1.mcap: 97745 samples to 45 sensors, 0 skipped
```

The CSV recorder keeps the whole run in memory and writes it at the end. The MCAP
recorder writes while the run goes on, from its thread, and it must start once the
line's signals exist, so that the tag map in the file and its channels describe all of
them. That is the first fixed step, after `TwinSignalsSync`:

```rust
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
```

The metadata says what the run was: the program, the plant, the line, the seed, and
whether the sensors were simulated or replayed. The clock is the line's simulated
clock (Chapter 3's `SimClock`), so eight simulated hours make an eight-hour recording,
written in about a second of wall time.

The chunk length took a measurement. With the recorder's default of a chunk every ten
seconds, a batch run, some 30,000 times faster than real time, wrote 2,880 chunks of a
few dozen messages each, and a file of 4,088 KiB, almost the size of the CSV file's 4.4
MB. A chunk per simulated minute gives 3,084 KiB, and a crash of a twin running at
speed 1 loses at most a minute. MCAP's message indexes are more than half of that: the
same recording without them has 1,364 KiB. The twin keeps them, for tools that seek.
Recording costs the batch run nothing measurable: eight hours take about a second with
or without it.

The replay gives each source of the recording a replay source of its own, which reads
only that source's sensors, through MCAP's topic filter. `McapRecording::sources`, added
to `twin2-recording` for this, groups the recorded signals by the source that fed them:

```rust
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
        let link = match links.contains(&source.name) {
            true => Some(LinkReplay::from_recording(
                &recording,
                &source.name,
                &selection,
            )?),
            false => None,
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
```

A recording of the twin has a single source, the simulation. A recording of a session
with devices has one per link, and a link whose states were recorded gets its
`LinkReplay`, so a replayed outage marks the same sensors "link down" and "link lost"
as it did live. Where Chapter 6's CSV replay skipped the actuators' ten samples, this
one skips nothing: the selection holds only sensors. A test in
`twin2-app/tests/recording.rs` records an hour of line 1 with seed 42 and replays it
into a twin with seed 7: the second twin's own recording holds exactly the first's
sensor samples, and its actuators are still fed by its own simulation. The served twin
(`--serve`) records and replays too, so a session with real devices on its links goes
into a file like a simulated run.

### A recording as the core's regression test

The KPI report of an eight-hour run is the twin's oldest regression test: each chapter
checks that it has not changed. It says *that* a run changed, not *where*.
`twin2-core/tests/recorded.rs` keeps a recording of an hour of the default line with
seed 7, 1,739 messages with two failures among them, as a fixture of 39 KB (no message
indexes), and checks that the twin still produces it, sample for sample. The new run
goes into a temporary file named after the test's process (`TempFile`, at the end of
the file), so that two test runs at the same time never write into the same file:

```rust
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
```

With the seed changed from 7 to 8, the test says where the runs part:

```text
sample 66 of 1687 differs from the golden recording:
  expected Some(RecordedSample { tag: "wash.good_count", value: Number(1.0), ...
  got      Some(RecordedSample { tag: "inspect.good_count", value: Number(1.0), ...
If the change of the twin is intended, record it again:
  cargo test -p twin2-core --test recorded -- --ignored
```

A change of the model, of a random stream or of the order in which the signal layer
handles events shows the same way, at the first signal it affects. When the change is
intended, the ignored test in the same file records the fixture again, and the new
fixture is reviewed with the commit that changed the twin, as in the cell's regression
test above. The fixture was written by another process, so the test also checks that
a run depends on nothing but its configuration and seed.

### Shadow mode

Shadow mode compares what the twin's model says with what the plant measures. For the
twin, the quantity to compare is the one the line file states for every station: its
cycle time. With `--shadow`, every station whose `good_count` comes from the plant
(from a recording, or a device) instead of the twin's simulation is in shadow. When the
counter rises, the plant has finished a good part, and the time the station worked on
it, counted while its `busy` signal was true, is the measurement:

```rust
/// `busy` changed (or was read again) at `at_s`.
fn busy(&mut self, busy: bool, at_s: f64) {
    match (busy, self.busy_since) {
        (true, None) => self.busy_since = Some(at_s),
        (false, Some(since)) => {
            self.worked_s += (at_s - since).max(0.0);
            self.busy_since = None;
        }
        _ => {}
    }
}

/// The counter reads `count` at `at_s`. Returns the working time per
/// part of the parts it counted since the last reading, if this shadow
/// saw the work on them start.
fn counted(&mut self, count: f64, at_s: f64) -> Option<f64> {
    let before = self.count.replace(count)?;
    if count < before {
        // The counter started again (a device restarted): so do we.
        self.last_part_s = None;
        self.worked_s = 0.0;
        return None;
    }
    if count == before {
        return None;
    }
    let worked = match self.busy_measured {
        true => {
            self.worked_s + self.busy_since.map_or(0.0, |s| (at_s - s).max(0.0))
        }
        false => at_s - self.last_part_s.unwrap_or(at_s),
    };
    let seen_from_start = self.last_part_s.is_some();
    self.worked_s = 0.0;
    if let Some(since) = self.busy_since.as_mut() {
        *since = at_s;
    }
    self.last_part_s = Some(at_s);
    let per_part = worked / (count - before);
    seen_from_start.then_some(per_part)
}
```

Failures, services, and the time a station waits for a part or for room downstream,
are not work, because `busy` is false. Without a measured `busy`, the time from one
good part to the next counts whole, which measures the cycle only while the station
never waits. The model's prediction is the line file's mean cycle per good part,
`mean_cycle_s / (1 - scrap_rate)`: a counter of good parts does not see a scrapped
part, whose cycle counts toward the next good one.

The plant `line1-slow-mill` is line 1 with a Mill that takes 60 s per part instead of
the 55 s in the line file. A recording of it stands in for the real line:

```sh
cargo run -p twin2-app --bin twin2-headless -- --report --plant line1-slow-mill \
    --record-signals plant.mcap
cargo run -p twin2-app --bin twin2-headless -- --report --replay-signals plant.mcap \
    --shadow
```

```text
Shadow mode: working time per good part, measured by the plant and predicted by the model
  station   parts  measured     model   residual (± standard error)
  Saw         405   40.58 s   40.20 s    +0.38 ± 0.33 s
  Mill        394   60.66 s   55.56 s    +5.11 ± 0.70 s
  Drill       395   45.49 s   45.23 s    +0.26 ± 0.46 s
  Wash        397   35.37 s   35.00 s    +0.37 ± 0.18 s
  Inspect     386   31.23 s   30.61 s    +0.62 ± 0.45 s
```

The Mill's residual is the model's error, $(60 - 55) / 0.99 = 5.05$ s, give or take its
standard error of 0.7 s. The other stations sit a little above zero, and the twin
replaying its own recording shows why:

```text
  Saw         439   40.45 s   40.20 s    +0.25 ± 0.31 s
  Mill        428   55.85 s   55.56 s    +0.29 ± 0.61 s
  Drill       429   45.36 s   45.23 s    +0.13 ± 0.43 s
  Wash        431   35.39 s   35.00 s    +0.39 ± 0.17 s
  Inspect     420   31.03 s   30.61 s    +0.41 ± 0.42 s
```

The mean of these five is 0.29 s, half of the twin's step of half a second: a station
finishes a part at the first step after its cycle has passed, a quarter of a second
late on average, and the twin's sensors see the twin's step. A real plant's sensors
would not, and a quarter of a second there would be an error of the model. The
standard errors are the other lesson: the Mill's cycle varies by 20 %, 11 s per part,
so it takes a shift of 400 parts to measure its mean to within about a second. Shadow
mode is statistics, and a residual means something only with its standard error.

The residual is a signal, `<station>.cycle_residual`, the mean of the last 20 parts,
fed by a source named `shadow`. The window's signal panel shows and plots it like any
other signal, and a run that records records it:

![The twin in shadow mode with the Mill selected: its sensors replayed from the slow mill's recording, its actuators simulated, and mill.cycle_residual at 6.5 s, fed by the shadow, with its plot of the last fifteen minutes at the bottom of the panel.](../images/screens/ch17_twin_shadow.png)

A device on a station works the same way: it feeds the station's `good_count`, and its
`busy` if it can, and the station is in shadow while the rest of the line stays
simulated. Chapter 14's station node is such a device, on the Mill of the plant
`line1-node` (`twin2-headless --serve --plant line1-node --node line1-mill@sim
--shadow` runs it on a simulated slow mill). A test in `twin2-app/tests/recording.rs` checks this with a recording
trimmed to the Mill's signals: only the Mill is in shadow, and its residual is the
slow mill's.

## When not to record this way

- **You only need to look at the data.** Rerun or Foxglove, as above. A few values for
  a report: CSV, as in Volume 1, Chapter 11.
- **Years of plant data.** A historian or a time-series database keeps, compresses,
  downsamples and serves long histories; this recorder is for sessions, incidents and
  fixtures, not archives. Export to Parquet when an analysis needs a session's data
  next to the archive's.
- **Hard guarantees that nothing is lost.** The recorder drops entries rather than
  slowing the application, and it counts what it drops. Regulatory records belong in a
  system designed for them, fed by the controller, not by a supervisory application.
- **Recording what the model computed.** Do not, as a rule: record inputs, and compute
  outputs again. The exceptions are conclusions a replay or a test compares, such as
  quality changes and commands.

## Common pitfalls

- **One timestamp.** A recording with only arrival times cannot be plotted correctly;
  one with only device times cannot be replayed as the application experienced it.
  Keep both, as log and publish time.
- **A recording without its tag map.** Store what the numbers mean in the file.
- **Writing the file inside a step.** Compression and disk I/O belong to a thread;
  the step hands entries over without waiting.
- **Never closing a chunk.** A crash loses the open chunk, and with the crate's default
  of 1 MiB that can be minutes of a slow plant. Flush on a schedule.
- **Trusting JSON with floats.** Without `serde_json`'s `float_roundtrip`, some values
  come back one bit off, and an exact replay is no longer exact.
- **A replay that starts with empty signals.** Start a window with the state at its
  start, and remember that the state's arrival is the replay's start.
- **A trimmed recording as if it restored the application.** It restores inputs; give
  the application a warm-up, or start from a saved state.
- **Speeds the virtual clock cannot reach.** `max_delta` clamps each frame after the
  speed is applied.
- **Comparing before the step is complete.** Events of a step arrive in `Evaluate`;
  compare predictions and measurements in `Publish`.
- **A replay configuration with device sources.** A replay that can reach a device is
  not a replay.

## Summary

- A recording keeps what the application saw at the I/O boundary: every applied
  sample with its device time and arrival time, the layer's conclusions (quality
  changes, command states), link states, and the tag map with what the run was.
- MCAP stores timestamped messages on channels, in compressed chunks, with an index by
  time and channel at the end. Log time is when a message was recorded (the arrival),
  publish time when it was published (when the value was true).
- `twin2-recording` uses one channel per signal and JSON messages with JSON Schemas,
  which the `mcap` tool, other MCAP libraries and Foxglove read without our code.
- `McapRecorderPlugin` copies samples in `Publish` and events through observers to a
  thread that owns the file, drops and counts instead of waiting, and closes a chunk
  every ten seconds; `recover` rebuilds a file whose writer crashed, up to its last
  closed chunk.
- `McapReader` reads through MCAP's index, chunk by chunk, and plugs into Chapter 6's
  `ReplaySource` unchanged. The replay clock is the app's virtual clock: 1x, 10x, or as
  fast as possible with a manual time strategy, with the same result.
- A replay that starts in the middle begins with the state at that moment; `LinkReplay`
  replays link states; a replay never writes to the plant.
- Parquet suits analysis: columns, compressed, read selectively. Record in MCAP, export
  to Parquet.
- A trimmed recording makes a regression test: the controller fed the recorded inputs
  must give the recorded commands, after a warm-up.
- Shadow mode against a recording feeds a model the recorded inputs and compares its
  predictions with the recorded outputs at device time, at the end of the step.
- Rerun is the better tool for looking at data; a Bevy application is the tool when
  the data must drive a model or a panel of your own.
- The twin records and replays its runs in MCAP (`--record-signals FILE.mcap`,
  `--replay-signals FILE.mcap`), keeps an hour of the default line as its core's
  regression test, and compares the cycle times a plant measures with its model's in
  shadow mode (`--shadow`).

## Exercises

1. **Snapshots instead of reverse reads.** Make the recorder write, at the start of
   every chunk, one message on a channel `/state` with the last sample of every
   signal, and make `state_at` use the last snapshot before the target time. Measure
   the file size and the time of a seek for both versions.
   *Hint:* the recorder thread already knows when it closes a chunk; keep the last
   sample per tag in a `HashMap` in the thread.
2. **A recording as an asset.** Write an `AssetLoader` (Volume 1, Chapter 16) that
   loads a small `.mcap` file into Chapter 6's in-memory `Recording`, so that an
   application can ship a demonstration clip in its `assets` folder.
   *Hint:* the loader receives the file's bytes; `MessageStream::new` reads the messages
   from a slice, and `mcap::read::attachment`, with an index from `Summary::read`, the
   attachment named `tags.csv`.
3. **Rotating files.** Give `RecorderSettings` a maximum duration per file, and make
   the thread finish the current file and start the next one (`cell-0001.mcap`, ...)
   when it is reached. Each file must be replayable on its own.
   *Hint:* each new file needs the tag map and, for on-change signals, the state at its
   start; the thread can keep the last sample of each signal for that.
4. **Messages without indexes.** Record the scenario with
   `RecorderSettings::message_indexes` off, and compare the file size and the time
   `ch17_replay` needs for its three replays. When would you choose each?
   *Hint:* `McapRecording::index_bytes` reports the indexes' size; a seek reads backwards
   through every chunk until it finds the signal.
5. **A live sink for Rerun.** Add a system in `Publish` to the cell of Chapter 6 that
   logs every applied sample to a Rerun recording stream while the app runs, next to
   the MCAP recorder.
   *Hint:* `RecordingStream` is cheap to clone and can live in a resource; set the
   timelines from the sample's `at_s` and `arrived_s`, not from the frame.
