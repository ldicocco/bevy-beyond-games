// harness: headless timeout=180
//! Ten simulated minutes of Chapter 6's cell, recorded to an MCAP file:
//! every sample the signal layer applied, every quality change, every
//! command state, and the tag map. The transmitter goes silent for six
//! seconds at 120 s; the heater's contactor welds shut at 300 s, so a
//! command times out and the oven overheats, until it is repaired at 340 s.
//!
//! Then the program reads the file back, and imitates a crash: it cuts a
//! copy of the file at 60 % of its length, as a recorder that died while
//! writing would leave it, and recovers what can be recovered.
//!
//! Demonstrates: `McapRecorderPlugin`, `start_recording`/`stop_recording`,
//! the recorder thread, `McapRecording::open`, `recover`.
//!
//! Run with: `cargo run -p ch17-recording --example ch17_record`

use bevy::prelude::*;
use ch17_recording::scenario::{
    Happened, REPAIR_AT_S, SILENT_FROM_S, SILENT_UNTIL_S, WELD_AT_S, record_app,
    run_to_end,
};
use ch17_recording::{recording_path, secs, work_dir};
use twin2_recording::prelude::*;
use twin2_recording::recover;
use twin2_signals::prelude::*;

// ANCHOR: main
fn main() -> Result {
    let path = recording_path();
    println!("recording 600 s of the cell into cell.mcap");
    let mut app = record_app(path.clone());
    app.add_observer(print_happened)
        .add_observer(print_quality)
        .add_observer(print_commands)
        .add_observer(print_limits);
    let stats = run_to_end(&mut app)?;
    println!(
        "{}  finished: {} samples, {} events, {} chunks, {} KiB, {} dropped",
        secs(600.0),
        stats.samples,
        stats.events,
        stats.chunks,
        stats.bytes / 1024,
        stats.dropped
    );

    // What a reader of the file finds in it.
    let recording = McapRecording::open(&path)?;
    println!(
        "cell.mcap: {} messages from {:.2} s to {:.2} s, complete: {}",
        recording.message_count(),
        recording.start_s(),
        recording.end_s(),
        recording.is_complete()
    );
    for signal in recording.signals() {
        let channel = &signal.channel;
        println!(
            "  {:<28} {:>5} samples  {:<6} from {}",
            signal.topic, signal.samples, channel.unit, channel.source
        );
    }
    crash_and_recover(&path)?;
    Ok(())
}
// ANCHOR_END: main

// ANCHOR: crash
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
// ANCHOR_END: crash

/// The scenario's own steps.
fn print_happened(happened: On<Happened>) {
    println!("{}  {}", secs(happened.at_s), happened.what);
}

/// Whether `t` is near one of the faults.
fn eventful(t: f64) -> bool {
    (SILENT_FROM_S..SILENT_UNTIL_S + 1.0).contains(&t)
        || (WELD_AT_S..REPAIR_AT_S + 6.0).contains(&t)
}

fn print_quality(changed: On<QualityChanged>, signals: Query<&Signal>) {
    if changed.from == Quality::Bad(Cause::NoValue) || !eventful(changed.at_s) {
        return;
    }
    let tag = signals.get(changed.entity).map_or("?", |s| s.tag.as_str());
    println!(
        "{}  {tag}: {} -> {}",
        secs(changed.at_s),
        changed.from,
        changed.to
    );
}

/// The commands that did not simply succeed, and the belt's.
fn print_commands(
    changed: On<CommandStateChanged>,
    actuators: Query<(&Signal, &ActuatorCommand)>,
) {
    let Ok((signal, command)) = actuators.get(changed.entity) else {
        return;
    };
    let t = changed.at_s;
    let unusual =
        matches!(changed.to, CommandState::TimedOut | CommandState::Failed(_));
    let sent = changed.to == CommandState::Sent;
    let belt = signal.tag == "cell.belt_drive" && sent;
    let silent = (SILENT_FROM_S..SILENT_UNTIL_S + 1.0).contains(&t);
    if !eventful(t) || !(unusual || belt || (silent && sent)) {
        return;
    }
    let value = command.value.map(|v| v.to_string()).unwrap_or_default();
    println!(
        "{}  {} := {value}: {} -> {}",
        secs(changed.at_s),
        signal.tag,
        changed.from,
        changed.to
    );
}

fn print_limits(crossed: On<LimitCrossed>, time: Res<Time>, signals: Query<&Signal>) {
    let tag = signals.get(crossed.entity).map_or("?", |s| s.tag.as_str());
    let beyond = if crossed.beyond {
        "above"
    } else {
        "back below"
    };
    println!(
        "{}  {tag}: {beyond} its high limit ({:.1} at {:.2} s)",
        secs(time.elapsed_secs_f64()),
        crossed.value,
        crossed.at_s
    );
}
