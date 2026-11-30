// harness: headless timeout=180
//! Last night's recording on the timeline: an eight-hour shift of line 1,
//! recorded as Volume 2's recorder records it, then opened as the
//! workbench's recording view opens it, with what each move of its cursor
//! costs (Chapter 16).
//!
//! Run with: `cargo run -p twin2-studio --example twin2_timeline`
//! Options:  `-- --seed 7 --hours 8 --file night.mcap`

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use bevy::prelude::*;
use twin2_app::signal_files::{add_signal_files, finish_signal_files};
use twin2_core::prelude::*;
use twin2_recording::prelude::Selection;
use twin2_studio::{batch_app, run_batch};
use twin2_workbench::timeline::{LAND_AFTER_S, MarkKind, Move, RecordingTimeline};
use twin2_workbench::views::clock_text;

fn main() -> AppExit {
    let args: Vec<String> = std::env::args().collect();
    let option = |name: &str| {
        let at = args.iter().position(|a| a == name)?;
        args.get(at + 1).cloned()
    };
    let seed = option("--seed").and_then(|s| s.parse().ok()).unwrap_or(7);
    let hours = option("--hours")
        .and_then(|h| h.parse().ok())
        .unwrap_or(8.0);
    let file = PathBuf::from(option("--file").unwrap_or("night.mcap".into()));
    match run(seed, hours, &file) {
        Ok(()) => AppExit::Success,
        Err(error) => {
            eprintln!("{error}");
            AppExit::error()
        }
    }
}

fn ms(took: Duration) -> String {
    format!("{:.2} ms", took.as_secs_f64() * 1000.0)
}

fn moved(what: &str, m: Move) {
    let how = if m.jump { "jump" } else { "step" };
    println!(
        "  {what:<36} {how}, {:>5} samples, {}",
        m.samples,
        ms(m.took)
    );
}

fn run(seed: u64, hours: f64, file: &Path) -> Result<(), String> {
    // ANCHOR: record
    // The night: the studio's batch run with Volume 2's recorder.
    let mut app = batch_app("line1", Some(seed), true);
    add_signal_files(&mut app, Some(file), None)?;
    let wall = run_batch(&mut app, hours).map_err(|e| e.join("; "))?;
    println!(
        "Simulated {hours} h of line1 (seed {seed}) in {:.2} s",
        wall.as_secs_f64()
    );
    for line in finish_signal_files(app.world_mut())? {
        println!("{line}");
    }
    // ANCHOR_END: record

    // The live line's stations, in their order, as the workbench has them.
    let world = app.world_mut();
    let mut stations: Vec<(usize, String)> = (world.query::<(&Station, &Name)>())
        .iter(world)
        .map(|(s, n)| (s.index, n.to_string()))
        .collect();
    stations.sort();
    let line: Vec<String> = stations.into_iter().map(|(_, name)| name).collect();

    // ANCHOR: open
    let started = Instant::now();
    let mut timeline = RecordingTimeline::open(file)?;
    timeline.order_like(&line).map_err(|e| e.to_string())?;
    let count = |kind| timeline.marks.iter().filter(|m| m.kind == kind).count();
    println!(
        "\nOpened in {}: {} signals over {}, in {} chunks",
        ms(started.elapsed()),
        timeline.recording.signals().len(),
        clock_text(timeline.length_s()),
        timeline.recording.chunk_count(),
    );
    println!(
        "Marks: {} breakdowns, {} maintenance stops, {} signals turned bad",
        count(MarkKind::Breakdown),
        count(MarkKind::Maintenance),
        count(MarkKind::BadSignal),
    );
    // ANCHOR_END: open

    // ANCHOR: moves
    let breakdowns: Vec<f64> = (timeline.marks.iter())
        .filter(|m| m.kind == MarkKind::Breakdown)
        .map(|m| m.at_s + LAND_AFTER_S)
        .collect();
    let (Some(&first), Some(&last)) = (breakdowns.first(), breakdowns.last()) else {
        return Err("no breakdown in the recording".into());
    };
    let to_err = |e: twin2_recording::RecordingError| e.to_string();
    let end = timeline.length_s();
    println!("\nMoves of the cursor:");
    let m = timeline.seek(first).map_err(to_err)?;
    moved(&format!("to the first breakdown, {}", clock_text(first)), m);
    let mut steps = (0, Duration::ZERO);
    for second in 1..=60 {
        let m = timeline.seek(first + f64::from(second)).map_err(to_err)?;
        steps = (steps.0 + m.samples, steps.1 + m.took);
    }
    println!(
        "  {:<36} 60 steps, {:>5} samples, {}",
        "a minute on, a second at a time",
        steps.0,
        ms(steps.1)
    );
    let m = timeline.seek(last).map_err(to_err)?;
    moved(&format!("to the last breakdown, {}", clock_text(last)), m);
    moved(
        "back to the first one",
        timeline.seek(first).map_err(to_err)?,
    );
    moved("on to the last one", timeline.seek(last).map_err(to_err)?);
    // What reaching the last one from the start reads instead.
    let started = Instant::now();
    let start = timeline.recording.start_s();
    let from_start = Selection::between(start, start + last);
    let read = timeline.recording.samples(&from_start).map_err(to_err)?;
    println!(
        "  {:<36} read,  {:>5} samples, {}",
        "from the start to the last, in order",
        read.len(),
        ms(started.elapsed())
    );
    // A jump to each hour of the night, the best of three.
    let last_hour = (end / 3600.0) as u32;
    let mut hours = Vec::new();
    for hour in 0..=last_hour {
        let at = (f64::from(hour) * 3600.0).min(end);
        let best = (0..3)
            .map(|_| {
                timeline.seek(end).map_err(to_err)?;
                Ok(timeline.seek(at).map_err(to_err)?.took)
            })
            .collect::<Result<Vec<Duration>, String>>()?
            .into_iter()
            .min()
            .unwrap_or_default();
        hours.push(format!("{:.1}", best.as_secs_f64() * 1000.0));
    }
    println!(
        "  {:<36} {} ms",
        format!("to hours 0 to {last_hour}"),
        hours.join(", ")
    );
    // ANCHOR_END: moves

    let at = last;
    timeline.seek(at).map_err(to_err)?;
    println!("\nThe line at {}, as its sensors saw it:", clock_text(at));
    for station in &timeline.stations {
        let (status, good) = timeline.station_at(station);
        println!(
            "  {station:<8} {:<12} {good:>4} good",
            format!("{status:?}")
        );
    }
    Ok(())
}
