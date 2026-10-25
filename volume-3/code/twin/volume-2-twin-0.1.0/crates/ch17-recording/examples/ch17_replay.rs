// harness: headless timeout=180
//! Replays the recording of `ch17_record` three times: six seconds around
//! the transmitter's silence at the original pace, a minute around the
//! welded contactor ten times faster, and the whole ten minutes as fast as
//! the machine can go. Each replay builds its signals from the tag map
//! stored in the file, feeds them with Chapter 6's `ReplaySource` through
//! an `McapReader`, and checks that the layer applied the recorded samples
//! and drew the recorded conclusions (quality changes) at the same moments.
//!
//! Demonstrates: `McapRecording::reader` with a time range, the state at
//! the start of a range, `ReplaySource` unchanged, the replay clock as the
//! application's virtual clock (`Time<Virtual>` at 1x and 10x, a manual
//! `TimeUpdateStrategy` for as fast as possible).
//!
//! Run with: `cargo run -p ch17-recording --example ch17_replay`

use std::time::{Duration, Instant};

use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use ch06_signals::cell::STEP_S;
use ch17_recording::replay::{recording_time, spawn_replay};
use ch17_recording::{open_or_record, secs};
use twin2_recording::QualityEvent;
use twin2_recording::prelude::*;
use twin2_signals::prelude::*;

/// How fast a replay runs: a multiple of real time, or as fast as possible.
#[derive(Clone, Copy)]
enum Pace {
    RealTime(f64),
    AsFastAsPossible,
}

fn main() -> Result {
    let recording = open_or_record()?;
    println!(
        "cell.mcap: {} signals from its own tag map, {:.2} s to {:.2} s",
        recording.tag_rows().len(),
        recording.start_s(),
        recording.end_s()
    );
    let runs = [
        ("1x", Selection::between(119.0, 125.0), Pace::RealTime(1.0)),
        (
            "10x",
            Selection::between(295.0, 355.0),
            Pace::RealTime(10.0),
        ),
        ("fast", Selection::all(), Pace::AsFastAsPossible),
    ];
    for (name, selection, pace) in runs {
        replay(&recording, name, &selection, pace)?;
    }
    Ok(())
}

/// Quality changes the replay app saw, except the first value of each
/// signal (which a replay that starts in the middle sees at its start).
#[derive(Resource, Default)]
struct Seen(Vec<QualityEvent>);

/// Limits crossed during the replay: not in the file, found again by the
/// layer from the replayed values (app time, tag, description).
#[derive(Resource, Default)]
struct Limits(Vec<(f64, String, &'static str)>);

fn collect_limits(
    crossed: On<LimitCrossed>,
    clock: Res<SignalClock>,
    signals: Query<&Signal>,
    mut limits: ResMut<Limits>,
) {
    let tag = signals
        .get(crossed.entity)
        .map_or("?".into(), |s| s.tag.clone());
    let what = if crossed.beyond {
        "above its high limit"
    } else {
        "back below its high limit"
    };
    limits.0.push((clock.now_s, tag, what));
}

fn collect(
    changed: On<QualityChanged>,
    signals: Query<&Signal>,
    mut seen: ResMut<Seen>,
) {
    if changed.from == Quality::Bad(Cause::NoValue) {
        return;
    }
    seen.0.push(QualityEvent {
        tag: signals
            .get(changed.entity)
            .map_or("?".into(), |s| s.tag.clone()),
        from: changed.from,
        to: changed.to,
        at_s: changed.at_s,
    });
}

// ANCHOR: replay_app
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
    // ANCHOR_END: replay_app

    // ANCHOR: check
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
    // ANCHOR_END: check

    let speed = match pace {
        Pace::RealTime(speed) => format!("{speed}x"),
        Pace::AsFastAsPossible => format!("{:.0}x", (to - from) / wall),
    };
    println!(
        "{name:<4} {from:.0}-{to:.0} s: {:.1} s of recording in {wall:.1} s ({speed}), \
         {} samples, {} quality changes, as recorded: {}",
        to - from,
        replayed.samples.len(),
        seen.len(),
        same_samples && same_qualities
    );
    if let Pace::RealTime(_) = pace {
        for q in &seen {
            println!("     {}  {}: {} -> {}", secs(q.at_s), q.tag, q.from, q.to);
        }
        for (t, tag, what) in &app.world().resource::<Limits>().0 {
            println!("     {}  {tag}: {what}", secs(t - offset));
        }
    }
    Ok(())
}

/// The same tag, value, quality and device time.
fn same_value(a: &RecordedSample, b: &RecordedSample) -> bool {
    a.tag == b.tag
        && a.value == b.value
        && a.quality == b.quality
        && close(a.at_s, b.at_s)
}

/// Times on the two timelines differ by the rounding of the offset.
fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}
