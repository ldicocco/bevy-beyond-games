//! Recording to MCAP and replaying from it, against Chapter 6's in-memory
//! recorder and replay, in simulated time.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use twin2_io::{LinkState, LinkStateChanged, LinkStatus};
use twin2_recording::prelude::*;
use twin2_recording::{QualityEvent, RecordedSource, RecordingWriter, recover};
use twin2_signals::prelude::*;
use twin2_signals::tags::parse_tag_rows;

const STEP: Duration = Duration::from_millis(50);

const TAGS: &str = "\
tag,station,kind,unit,address,scale,offset,period_s,timeout_s,deadband,low,high
oven.temp,Oven,sensor,degC,ir:1,0.1,,1,,1,,200
oven.door,Oven,sensor,bool,di:0,,,,,,,
oven.heater,Oven,actuator,bool,coil:0,,,0.5,2,,,
";

const PREFIX: &str = "twin2-recording-tests";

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

fn app() -> App {
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        SignalsPlugin::default(),
        SimulationSourcePlugin,
        ReplaySourcePlugin,
        RecorderPlugin,
        McapRecorderPlugin,
        LinkReplayPlugin,
    ))
    .insert_resource(Time::<Fixed>::from_duration(STEP))
    .insert_resource(TimeUpdateStrategy::ManualDuration(STEP))
    .init_resource::<Qualities>();
    app.add_observer(
        |e: On<QualityChanged>,
         signals: Query<&Signal>,
         mut seen: ResMut<Qualities>| {
            seen.0.push(QualityEvent {
                tag: signals.get(e.entity).unwrap().tag.clone(),
                from: e.from,
                to: e.to,
                at_s: e.at_s,
            });
        },
    );
    app
}

/// Every quality change the app saw.
#[derive(Resource, Default)]
struct Qualities(Vec<QualityEvent>);

fn run_until(app: &mut App, t: f64) {
    while app.world().resource::<SignalClock>().now_s < t - 1e-9 {
        app.update();
    }
}

/// Spawns the oven's signals from the tag map, fed by `source`.
fn spawn_oven(app: &mut App, rows: &[TagRow], source: Entity) -> Vec<Entity> {
    let map = TagMap::new(rows).unwrap();
    let world = app.world_mut();
    let oven = world.spawn(Name::new("Oven")).id();
    let mut commands = world.commands();
    let entities = spawn_signals(&mut commands, &map, |_| Some(oven), source).unwrap();
    world.flush();
    entities
}

/// A small plant: the oven heats while its heater is on, the door opens
/// every 7 s, and the transmitter is noisy, late and loses samples.
fn simulated_oven(app: &mut App) -> Vec<Entity> {
    let simulation = app
        .world_mut()
        .spawn((Name::new("simulation"), SimulationSource))
        .id();
    let rows = parse_tag_rows(TAGS).unwrap();
    let entities = spawn_oven(app, &rows, simulation);
    let noisy = Imperfections {
        noise_sd: 0.3,
        resolution: 0.1,
        delay_s: 0.5,
        dropout: 0.1,
        ..Imperfections::IDEAL
    };
    let initial = [Value::Number(20.0), Value::Bool(false), Value::Bool(false)];
    for ((entity, row), value) in entities.iter().zip(&rows).zip(initial) {
        let imperfect = if row.tag == "oven.temp" {
            noisy
        } else {
            Imperfections::IDEAL
        };
        let sim = simulated(7, &row.tag, value, imperfect);
        app.world_mut().entity_mut(*entity).insert(sim);
    }
    let [temp, door, heater] = entities[..] else {
        unreachable!()
    };
    app.add_systems(
        FixedUpdate,
        (move |time: Res<Time>,
               mut truths: Query<&mut TrueValue>,
               actuations: Query<&Actuation>,
               mut commands: Query<&mut ActuatorCommand>| {
            let t = time.elapsed_secs_f64();
            let on = actuations
                .get(heater)
                .is_ok_and(|a| a.0 == Value::Bool(true));
            let mut oven = truths.get_mut(temp).unwrap();
            let c = oven.0.as_number().unwrap();
            oven.0 = Value::Number(c + if on { 2.0 } else { -1.0 } * 0.05);
            truths.get_mut(door).unwrap().0 = Value::Bool((t % 7.0) < 1.0);
            truths.get_mut(heater).unwrap().0 = Value::Bool(on);
            commands
                .get_mut(heater)
                .unwrap()
                .set(Value::Bool((t % 10.0) < 6.0));
        })
        .before(SignalSystems::Acquire),
    );
    entities
}

fn info() -> BTreeMap<String, String> {
    BTreeMap::from([("application".to_string(), "tests".to_string())])
}

/// Records 30 s of the oven into `path`; returns the in-memory recording
/// of the same run and the quality changes the app saw.
fn record(path: &Path) -> (Recording, Vec<QualityEvent>) {
    let mut app = app();
    simulated_oven(&mut app);
    app.world_mut().resource_mut::<Recorder>().active = true;
    start_recording(app.world_mut(), path, info(), RecorderSettings::default())
        .unwrap();
    run_until(&mut app, 30.0);
    let stats = stop_recording(app.world_mut()).unwrap();
    assert_eq!(stats.dropped, 0);
    let memory =
        std::mem::take(&mut app.world_mut().resource_mut::<Recorder>().recording);
    assert_eq!(stats.samples as usize, memory.samples.len());
    let qualities = std::mem::take(&mut app.world_mut().resource_mut::<Qualities>().0);
    (memory, qualities)
}

#[test]
fn the_file_holds_what_the_in_memory_recorder_holds() {
    let path = TempFile::new("same.mcap");
    let (memory, qualities) = record(&path);

    let recording = McapRecording::open(&path).unwrap();
    assert!(recording.is_complete());
    assert_eq!(recording.info()["application"], "tests");
    // The tag map of the signals, by tag.
    let mut rows = parse_tag_rows(TAGS).unwrap();
    rows.sort_by(|a, b| a.tag.cmp(&b.tag));
    assert_eq!(recording.tag_rows(), rows);
    assert_eq!(recording.signals().len(), 3);
    assert_eq!(recording.signals()[2].channel.source, "simulation");
    // Exactly the same samples, to the last bit of every time and value.
    let samples = recording.samples(&Selection::all()).unwrap();
    assert_eq!(samples, memory.samples);
    // And the quality changes the layer announced.
    assert_eq!(
        recording.quality_events(&Selection::all()).unwrap(),
        qualities
    );
    let commands = recording.command_events(&Selection::all()).unwrap();
    assert!(commands.iter().any(|c| c.to.0 == CommandState::Confirmed));
}

#[test]
fn a_replay_of_the_file_repeats_the_run() {
    let path = TempFile::new("replay.mcap");
    let (memory, qualities) = record(&path);
    let recording = McapRecording::open(&path).unwrap();

    let mut app = app();
    let reader = recording.reader(&Selection::all()).unwrap();
    let replay = app
        .world_mut()
        .spawn((Name::new("replay"), ReplaySource::new(reader, 0.0, 0.0)))
        .id();
    spawn_oven(&mut app, recording.tag_rows(), replay);
    app.world_mut().resource_mut::<Recorder>().active = true;
    run_until(&mut app, 30.0);

    // The replayed samples arrive at the same times as the recorded ones,
    // and the layer draws the same conclusions from them.
    let replayed = &app.world().resource::<Recorder>().recording;
    assert_eq!(replayed.samples, memory.samples);
    assert_eq!(app.world().resource::<Qualities>().0, qualities);
}

#[test]
fn a_replay_from_the_middle_starts_with_the_state_at_that_moment() {
    let path = TempFile::new("seek.mcap");
    let (memory, _) = record(&path);
    let recording = McapRecording::open(&path).unwrap();

    let state = recording.state_at(12.0, &Selection::all()).unwrap();
    let tags: Vec<&str> = state.iter().map(|s| s.tag.as_str()).collect();
    assert_eq!(tags.len(), 3, "{tags:?}");
    for sample in &state {
        let last = memory
            .samples
            .iter()
            .rfind(|s| s.tag == sample.tag && s.arrived_s < 12.0)
            .unwrap();
        assert_eq!(sample, last);
    }
    // The reader: that state, then the samples from 12 s on, up to 20 s.
    let mut reader = recording.reader(&Selection::between(12.0, 20.0)).unwrap();
    let mut read = Vec::new();
    while let Some(sample) = reader.next_until(f64::INFINITY) {
        read.push(sample);
    }
    assert!(reader.is_finished());
    let window = memory.between(12.0, 20.0).samples;
    assert_eq!(read[..3], state[..]);
    assert_eq!(read[3..], window[..]);
}

#[test]
fn a_crashed_recording_is_recovered_up_to_its_last_closed_chunk() {
    let path = TempFile::new("crashed.mcap");
    let source_path = TempFile::new("crash-source.mcap");
    let (memory, _) = record(&source_path);
    let header = twin2_recording::RecordingHeader {
        info: info(),
        tag_rows: parse_tag_rows(TAGS).unwrap(),
    };
    let mut writer =
        RecordingWriter::create(&path, &header, mcap::WriteOptions::new()).unwrap();
    let source = McapRecording::open(&source_path).unwrap();
    for signal in source.signals() {
        writer.add_signal(&signal.channel).unwrap();
    }
    let (before, after) = memory.samples.split_at(memory.samples.len() / 2);
    for sample in before {
        writer.write_sample(sample).unwrap();
    }
    writer.flush().unwrap();
    for sample in after {
        writer.write_sample(sample).unwrap();
    }
    // The process dies: no summary, no index, an unfinished chunk.
    std::mem::forget(writer);

    assert!(matches!(
        McapRecording::open(&path),
        Err(RecordingError::NoSummary)
    ));
    let recovered_path = TempFile::new("recovered.mcap");
    let found = recover(&path, &recovered_path).unwrap();
    assert_eq!(found.attachments, 1);
    let recovered = McapRecording::open(&recovered_path).unwrap();
    assert!(!recovered.is_complete());
    assert_eq!(recovered.tag_rows().len(), 3);
    assert_eq!(recovered.samples(&Selection::all()).unwrap(), before);
}

/// Delivers a value for each signal of the link every step while it is up.
fn link_values(
    clock: Res<SignalClock>,
    links: Query<(&Feeds, &LinkStatus)>,
    signals: Query<&Signal>,
    mut samples: MessageWriter<Sample>,
) {
    for (feeds, status) in &links {
        if status.state != LinkState::Connected {
            continue;
        }
        for entity in feeds.iter() {
            let value = match signals.get(entity).unwrap().value {
                ValueKind::Number => Value::Number(clock.now_s.round()),
                ValueKind::Bool => Value::Bool(false),
            };
            samples.write(Sample {
                signal: entity,
                value,
                at_s: clock.now_s,
                arrived_s: clock.now_s,
                quality: Quality::Good,
            });
        }
    }
}

#[test]
fn link_states_are_recorded_and_replayed() {
    let path = TempFile::new("link.mcap");
    let rows = parse_tag_rows(TAGS).unwrap();
    let mut live = app();
    live.add_systems(FixedUpdate, link_values.in_set(SignalSystems::Acquire));
    let link = live
        .world_mut()
        .spawn((
            Name::new("oven-io"),
            LinkStatus {
                state: LinkState::Connected,
                ..default()
            },
        ))
        .id();
    spawn_oven(&mut live, &rows[..1], link);
    start_recording(
        live.world_mut(),
        &*path,
        info(),
        RecorderSettings::default(),
    )
    .unwrap();
    // The link drops at 2 s, is lost at 4 s, and is back at 6 s, as
    // Chapter 5's plugin would report it, between steps.
    for (t, to) in [
        (2.0, LinkState::Reconnecting),
        (4.0, LinkState::Lost),
        (6.0, LinkState::Connected),
    ] {
        run_until(&mut live, t);
        let world = live.world_mut();
        let mut status = world.get_mut::<LinkStatus>(link).unwrap();
        let from = std::mem::replace(&mut status.state, to);
        world.trigger(LinkStateChanged {
            entity: link,
            from,
            to,
            attempt: 1,
            reason: None,
            at: std::time::SystemTime::now(),
        });
    }
    run_until(&mut live, 8.0);
    stop_recording(live.world_mut()).unwrap();
    let original = std::mem::take(&mut live.world_mut().resource_mut::<Qualities>().0);
    let causes: Vec<String> = original.iter().map(|q| q.to.to_string()).collect();
    assert_eq!(
        causes,
        ["good", "uncertain (link down)", "bad (link lost)", "good"]
    );

    // The replay source carries the link's recorded states.
    let recording = McapRecording::open(&path).unwrap();
    assert_eq!(recording.signals()[0].channel.source_kind, "device");
    let source = RecordedSource {
        name: "oven-io".to_string(),
        kind: "device".to_string(),
        tags: vec!["oven.temp".to_string()],
    };
    assert_eq!(recording.sources(), [source]);
    let mut app = app();
    let selection = Selection::all();
    let reader = recording.reader(&selection).unwrap();
    let links = LinkReplay::from_recording(&recording, "oven-io", &selection).unwrap();
    let replay = app
        .world_mut()
        .spawn((
            Name::new("replay"),
            ReplaySource::new(reader, 0.0, 0.0),
            links,
        ))
        .id();
    spawn_oven(&mut app, &rows[..1], replay);
    run_until(&mut app, 8.0);
    assert_eq!(app.world().resource::<Qualities>().0, original);
}
