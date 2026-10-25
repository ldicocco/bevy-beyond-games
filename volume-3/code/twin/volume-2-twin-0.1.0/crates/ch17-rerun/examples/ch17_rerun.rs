// harness: headless timeout=300
//! The recording of `ch17_record`, logged to Rerun: every sample as a
//! scalar on the entity of its signal, on two timelines (the time the value
//! was true and the time it arrived), and the quality changes and command
//! failures as text logs. The result is an `.rrd` file that Rerun's viewer
//! opens (`rerun cell.rrd`), with plots, scrubbing and both timelines, and
//! no Bevy code at all on the viewing side.
//!
//! Demonstrates: `RecordingStreamBuilder::save`, timelines with
//! `set_duration_secs`, the `Scalars` and `TextLog` archetypes.
//!
//! Run with: `cargo run -p ch17-rerun --example ch17_rerun`

use bevy::prelude::*;
use ch17_recording::{open_or_record, work_dir};
use twin2_recording::prelude::*;
use twin2_signals::prelude::*;

fn main() -> Result {
    let recording = open_or_record()?;
    let path = work_dir().join("cell.rrd");

    // ANCHOR: log
    let rec = rerun::RecordingStreamBuilder::new("ch17_cell").save(&path)?;
    let samples = recording.samples(&Selection::all())?;
    for sample in &samples {
        // Two timelines: the viewer lets you switch between them.
        rec.set_duration_secs("device_time", sample.at_s);
        rec.set_duration_secs("arrival_time", sample.arrived_s);
        let entity = sample.tag.replace('.', "/");
        rec.log(entity, &rerun::Scalars::single(sample.value.to_f64()))?;
    }
    // ANCHOR_END: log
    // ANCHOR: events
    // What the layer concluded, as a log next to the plots.
    let mut events = 0;
    let qualities = recording.quality_events(&Selection::all())?;
    for q in qualities
        .iter()
        .filter(|q| q.from != Quality::Bad(Cause::NoValue))
    {
        rec.set_duration_secs("device_time", q.at_s);
        rec.set_duration_secs("arrival_time", q.at_s);
        let level = if q.to.is_bad() { "ERROR" } else { "WARN" };
        let text = format!("{}: {} -> {}", q.tag, q.from, q.to);
        rec.log("events", &rerun::TextLog::new(text).with_level(level))?;
        events += 1;
    }
    let commands = recording.command_events(&Selection::all())?;
    for c in commands.iter().filter(|c| c.to.0 == CommandState::TimedOut) {
        rec.set_duration_secs("device_time", c.at_s);
        rec.set_duration_secs("arrival_time", c.at_s);
        let text = format!("{} command {}", c.tag, c.to);
        rec.log("events", &rerun::TextLog::new(text).with_level("ERROR"))?;
        events += 1;
    }
    rec.flush_blocking()?;
    // ANCHOR_END: events
    drop(rec);
    println!(
        "cell.rrd: {} samples of {} signals and {events} events, {} KiB (cell.mcap: {} KiB)",
        samples.len(),
        recording.signals().len(),
        std::fs::metadata(&path)?.len() / 1024,
        std::fs::metadata(recording.path())?.len() / 1024
    );
    println!("open it in Rerun's viewer: rerun cell.rrd");
    Ok(())
}
