// harness: headless
//! Trims the recording of `ch17_record` to the 80 seconds around the welded
//! contactor (280 s to 360 s): the state of every signal at 280 s, then the
//! samples and events of the window. The result is a recording of its own,
//! small enough to keep in the repository as a test fixture; the
//! regression test in `tests/regression.rs` replays it.
//!
//! By default the program writes into the system's temporary directory.
//! The fixture in `tests/fixtures/` was written with `--out`.
//!
//! Run with: `cargo run -p ch17-recording --example ch17_trim`
//! or: `cargo run -p ch17-recording --example ch17_trim -- --out
//! crates/ch17-recording/tests/fixtures/weld-280-360.mcap`

use std::path::PathBuf;

use bevy::prelude::*;
use ch17_recording::{open_or_record, work_dir};
use twin2_recording::prelude::*;
use twin2_recording::trim;

fn main() -> Result {
    let args: Vec<String> = std::env::args().collect();
    let out = match args.iter().position(|a| a == "--out") {
        Some(i) => PathBuf::from(args.get(i + 1).ok_or("--out needs a path")?),
        None => work_dir().join("weld-280-360.mcap"),
    };
    let recording = open_or_record()?;
    // ANCHOR: trim
    let window = Selection::between(280.0, 360.0);
    let counts = trim(&recording, &window, &out)?;
    // ANCHOR_END: trim
    let trimmed = McapRecording::open(&out)?;
    let size = std::fs::metadata(&out)?.len();
    println!(
        "{}: {} samples and {} events from {:.2} s to {:.2} s, {} KiB",
        out.file_name().unwrap_or_default().to_string_lossy(),
        counts.samples,
        counts.events,
        trimmed.start_s(),
        trimmed.end_s(),
        size / 1024
    );
    for (key, value) in trimmed.info() {
        if key.starts_with("trimmed") || key == "application" {
            println!("  {key}: {value}");
        }
    }
    Ok(())
}
