//! A recording written with `RecordingWriter` alone, without Bevy, and read
//! back with `McapRecording`: samples and events by time range and signal,
//! the sources, the state at a moment, the replay reader, and a trimmed copy.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use twin2_io::LinkState;
use twin2_recording::format::{Link, State};
use twin2_recording::prelude::*;
use twin2_recording::{
    CommandEvent, Entry, LinkEvent, QualityEvent, RecordedSource, RecordingHeader,
    RecordingWriter, SignalChannel, trim,
};
use twin2_signals::prelude::*;
use twin2_signals::tags::parse_tag_rows;

const TAGS: &str = "\
tag,station,kind,unit,address,scale,offset,period_s,timeout_s,deadband,low,high
oven.temp,Oven,sensor,degC,ir:1,0.1,,1,,1,,200
oven.door,Oven,sensor,bool,di:0,,,,,,,
oven.heater,Oven,actuator,bool,coil:0,,,0.5,2,,,
";

/// Each second, one sample of every signal, in tag order; a signal's
/// sample arrives this long after its value was true, so that no two
/// messages share a log time.
const DELAYS: [(&str, f64); 3] = [
    ("oven.door", 0.25),
    ("oven.heater", 0.5),
    ("oven.temp", 0.75),
];
const SECONDS: u32 = 10;

/// A file in the system's temporary folder, named after this process, and
/// removed when the test ends.
struct TempFile(PathBuf);

impl TempFile {
    fn new(name: &str) -> Self {
        let file = format!("twin2-recording-files-{}-{name}", std::process::id());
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

impl Drop for TempFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

fn channel(tag: &str) -> SignalChannel {
    let (kind, value, unit, source, source_kind) = match tag {
        "oven.temp" => (
            SignalKind::Sensor,
            ValueKind::Number,
            "degC",
            "oven-io",
            "device",
        ),
        "oven.door" => (
            SignalKind::Sensor,
            ValueKind::Bool,
            "bool",
            "oven-io",
            "device",
        ),
        _ => (
            SignalKind::Actuator,
            ValueKind::Bool,
            "bool",
            "simulation",
            "simulation",
        ),
    };
    SignalChannel {
        tag: tag.to_string(),
        kind,
        value,
        unit: unit.to_string(),
        address: String::new(),
        source: source.to_string(),
        source_kind: source_kind.to_string(),
    }
}

fn samples() -> Vec<RecordedSample> {
    let mut samples = Vec::new();
    for t in 0..SECONDS {
        let at_s = f64::from(t);
        for (tag, delay) in DELAYS {
            let value = match tag {
                "oven.temp" => Value::Number(100.0 + at_s),
                "oven.door" => Value::Bool(t % 4 == 0),
                _ => Value::Bool(t >= 5),
            };
            samples.push(RecordedSample {
                tag: tag.to_string(),
                value,
                at_s,
                arrived_s: at_s + delay,
                quality: Quality::Good,
            });
        }
    }
    samples
}

fn link_event(from: LinkState, to: LinkState, at_s: f64) -> LinkEvent {
    LinkEvent {
        link: "oven-io".to_string(),
        from: Link(from),
        to: Link(to),
        attempt: 0,
        reason: None,
        at_s,
    }
}

fn quality_event() -> QualityEvent {
    QualityEvent {
        tag: "oven.temp".to_string(),
        from: Quality::Good,
        to: Quality::Uncertain(Cause::Stale),
        at_s: 6.0,
    }
}

fn command_event() -> CommandEvent {
    CommandEvent {
        tag: "oven.heater".to_string(),
        value: Some(Value::Bool(true)),
        seq: 1,
        from: State(CommandState::Pending),
        to: State(CommandState::Sent),
        at_s: 5.0,
    }
}

fn header() -> RecordingHeader {
    RecordingHeader {
        info: BTreeMap::from([("application".to_string(), "test".to_string())]),
        tag_rows: parse_tag_rows(TAGS).unwrap(),
    }
}

/// Writes the samples, a command at 5 s, a quality change at 6 s, and the
/// link's states: connected at 0 s, reconnecting at 7 s.
fn write(path: &Path) {
    let mut writer =
        RecordingWriter::create(path, &header(), mcap::WriteOptions::new()).unwrap();
    for (tag, _) in DELAYS {
        writer.add_signal(&channel(tag)).unwrap();
    }
    // A second time changes nothing.
    writer.add_signal(&channel("oven.temp")).unwrap();
    let mut entries: Vec<Entry> = samples().into_iter().map(Entry::Sample).collect();
    entries.extend([
        Entry::Link(link_event(LinkState::Connecting, LinkState::Connected, 0.0)),
        Entry::Command(command_event()),
        Entry::Quality(quality_event()),
        Entry::Link(link_event(
            LinkState::Connected,
            LinkState::Reconnecting,
            7.0,
        )),
    ]);
    // In log-time order, as the recorder writes them.
    entries.sort_by(|a, b| a.time_s().unwrap().total_cmp(&b.time_s().unwrap()));
    for entry in &entries {
        writer.write_entry(entry).unwrap();
    }
    let end = BTreeMap::from([("dropped".to_string(), "2".to_string())]);
    let counts = writer.finish(end).unwrap();
    assert_eq!((counts.samples, counts.events), (u64::from(SECONDS) * 3, 4));
}

fn recording(name: &str) -> (TempFile, McapRecording) {
    let path = TempFile::new(name);
    write(&path);
    let recording = McapRecording::open(&*path).unwrap();
    (path, recording)
}

fn arrived_in(from_s: f64, to_s: f64) -> Vec<RecordedSample> {
    let wanted = |s: &RecordedSample| (from_s..to_s).contains(&s.arrived_s);
    samples().into_iter().filter(wanted).collect()
}

#[test]
fn everything_written_is_read_back() {
    let (_path, recording) = recording("all.mcap");
    assert!(recording.is_complete());
    assert_eq!(recording.dropped(), Some(2));
    assert_eq!(recording.info()["application"], "test");
    assert_eq!(recording.info()["format"], "twin2-recording");
    assert_eq!(recording.tag_rows(), parse_tag_rows(TAGS).unwrap());
    assert_eq!(recording.tag_map().unwrap().signals.len(), 3);
    let tags: Vec<&str> = recording
        .signals()
        .iter()
        .map(|s| s.channel.tag.as_str())
        .collect();
    assert_eq!(tags, ["oven.door", "oven.heater", "oven.temp"]);
    assert_eq!(recording.signal("oven.temp").unwrap().samples, 10);
    assert_eq!(
        recording.signal("oven.temp").unwrap().channel,
        channel("oven.temp")
    );
    assert!(recording.signal("oven.fan").is_none());
    assert_eq!(recording.message_count(), 34);
    assert_eq!((recording.start_s(), recording.end_s()), (0.0, 9.75));

    let all = Selection::all();
    assert_eq!(recording.samples(&all).unwrap(), samples());
    assert_eq!(recording.to_recording(&all).unwrap().samples, samples());
    assert_eq!(recording.quality_events(&all).unwrap(), [quality_event()]);
    assert_eq!(recording.command_events(&all).unwrap(), [command_event()]);
    assert_eq!(
        recording.link_events(&all).unwrap(),
        [
            link_event(LinkState::Connecting, LinkState::Connected, 0.0),
            link_event(LinkState::Connected, LinkState::Reconnecting, 7.0),
        ]
    );
}

#[test]
fn a_selection_is_a_half_open_range_of_some_signals() {
    let (_path, recording) = recording("selection.mcap");
    let window = Selection::between(3.0, 6.0);
    assert_eq!(recording.samples(&window).unwrap(), arrived_in(3.0, 6.0));
    // The quality change at 6 s is the end of the range, outside it.
    assert!(recording.quality_events(&window).unwrap().is_empty());
    assert_eq!(
        recording.command_events(&window).unwrap(),
        [command_event()]
    );

    let temp = Selection::from(8.0).tags(["oven.temp"]);
    let mut expected = arrived_in(8.0, f64::INFINITY);
    expected.retain(|s| s.tag == "oven.temp");
    assert_eq!(recording.samples(&temp).unwrap(), expected);
    let door = Selection::all().tags(["oven.door"]);
    assert!(recording.quality_events(&door).unwrap().is_empty());
    assert!(recording.command_events(&door).unwrap().is_empty());
    // Link states belong to no signal: a selection of tags keeps them.
    assert_eq!(recording.link_events(&door).unwrap().len(), 2);
}

#[test]
fn sources_group_the_signals_by_what_fed_them() {
    let (_path, recording) = recording("sources.mcap");
    let source = |name: &str, kind: &str, tags: &[&str]| RecordedSource {
        name: name.to_string(),
        kind: kind.to_string(),
        tags: tags.iter().map(ToString::to_string).collect(),
    };
    assert_eq!(
        recording.sources(),
        [
            source("oven-io", "device", &["oven.door", "oven.temp"]),
            source("simulation", "simulation", &["oven.heater"]),
        ]
    );
}

#[test]
fn the_state_at_a_moment_is_the_last_sample_of_each_signal() {
    let (_path, recording) = recording("state.mcap");
    // At 4.2 s, the door's sample of 4 s (arrived at 4.25 s) is not in yet.
    let state = recording.state_at(4.2, &Selection::all()).unwrap();
    assert_eq!(state, arrived_in(3.0, 4.0));
    let temp = recording
        .state_at(4.2, &Selection::all().tags(["oven.temp"]))
        .unwrap();
    assert_eq!(temp, arrived_in(3.7, 3.8));
    assert!(
        recording
            .state_at(0.1, &Selection::all())
            .unwrap()
            .is_empty()
    );
}

#[test]
fn a_reader_hands_out_the_state_then_the_samples_as_they_arrive() {
    let (_path, recording) = recording("reader.mcap");
    let mut reader = recording.reader(&Selection::from(4.2)).unwrap();
    let state = arrived_in(3.0, 4.0);
    // The state's samples, too, wait for their arrival.
    assert_eq!(reader.next_until(3.3).as_ref(), Some(&state[0]));
    assert_eq!(reader.next_until(3.3), None);
    let mut read: Vec<RecordedSample> =
        std::iter::from_fn(|| reader.next_until(4.3)).collect();
    assert_eq!(read[..2], state[1..]);
    assert_eq!(read[2..], arrived_in(4.2, 4.3)[..]);
    assert_eq!(reader.read(), 1);
    assert!(!reader.is_finished());
    read.extend(std::iter::from_fn(|| reader.next_until(f64::INFINITY)));
    assert!(reader.is_finished());
    assert_eq!(reader.failure(), None);
    assert_eq!(read[2..], arrived_in(4.2, f64::INFINITY)[..]);
    assert_eq!(reader.read(), read.len() as u64 - 2);
}

#[test]
fn a_trimmed_copy_is_a_recording_of_its_own() {
    let (path, recording) = recording("long.mcap");
    let out = TempFile::new("trimmed.mcap");
    let counts = trim(&recording, &Selection::between(3.0, 6.0), &out).unwrap();
    // The state at 3 s, the samples of the window, the link's state at its
    // start and the command at 5 s.
    assert_eq!((counts.samples, counts.events), (3 + 9, 2));

    let trimmed = McapRecording::open(&*out).unwrap();
    assert!(trimmed.is_complete());
    assert_eq!(trimmed.dropped(), Some(0));
    let info = trimmed.info();
    let file = path.file_name().unwrap().to_string_lossy();
    assert_eq!(info["trimmed_from"], file);
    assert_eq!(
        (
            info["trimmed_from_s"].as_str(),
            info["trimmed_to_s"].as_str()
        ),
        ("3", "6")
    );
    assert_eq!(info["application"], "test");
    assert_eq!(trimmed.tag_rows(), recording.tag_rows());
    assert_eq!(trimmed.signals().len(), 3);
    assert_eq!(
        trimmed.samples(&Selection::all()).unwrap(),
        arrived_in(2.0, 6.0)
    );
    assert_eq!(
        trimmed.link_events(&Selection::all()).unwrap(),
        [link_event(LinkState::Connecting, LinkState::Connected, 0.0)]
    );
    assert_eq!(
        trimmed.command_events(&Selection::all()).unwrap(),
        [command_event()]
    );
    assert!(
        trimmed
            .quality_events(&Selection::all())
            .unwrap()
            .is_empty()
    );
}

#[test]
fn a_sample_needs_its_signals_channel() {
    let path = TempFile::new("no-channel.mcap");
    let mut writer =
        RecordingWriter::create(&path, &header(), mcap::WriteOptions::new()).unwrap();
    let sample = samples().remove(0);
    assert!(matches!(
        writer.write_sample(&sample),
        Err(RecordingError::Format(message)) if message.contains("oven.door")
    ));
}

#[test]
fn an_mcap_file_of_another_kind_is_refused() {
    let path = TempFile::new("other.mcap");
    let file = std::io::BufWriter::new(std::fs::File::create(&*path).unwrap());
    let mut writer = mcap::Writer::new(file).unwrap();
    writer.finish().unwrap();
    drop(writer);
    assert!(matches!(
        McapRecording::open(&*path),
        Err(RecordingError::Format(message)) if message.contains("not a twin2-recording file")
    ));
}
