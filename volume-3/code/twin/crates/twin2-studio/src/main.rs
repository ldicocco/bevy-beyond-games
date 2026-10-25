// harness: window frame=420 args="--select Mill"
//! The twin as an engineering tool: Volume 2's twin with this volume's
//! interface, the docked workbench (Chapters 1, 2 and 5) around the 3D view
//! with touch input, station models, highlights and two looks (Chapters 4,
//! 7, 10 and 13), and every command through one layer, checked against the
//! user's role.
//!
//! Run with: `cargo run -p twin2-studio`
//! Options:  `-- --plant line1 --seed 7 --speed 60 --warmup-hours 2`
//!           `--physical` (Volume 2's physical mode), `--look presentation`,
//!           `--lang de`, `--role viewer|operator|engineer --name NAME`,
//!           `--select STATION`, `--layout FILE`, `--view line1`,
//!           `--connect HOST:PORT` to join `twin2-studio-headless --serve`
//!           as `--name` with `--role` (Chapter 14), `--recording FILE.mcap
//!           [--recording-at SECONDS]` to open a recording of the signals
//!           (Chapter 15)
//!
//! Keys: F1 lists them. Space pauses, [ and ] change the speed, A
//! acknowledges the selected station's alarm, Cmd or Ctrl and S saves a
//! scenario; in the scene, V switches the look, T and S the top and side
//! views, F frames the selection.

// The macOS linker reports that this debug binary's unwind tables no
// longer fit the compact encoding, as for Volume 2's window. Harmless.
#![allow(linker_messages)]

use bevy::prelude::*;
use twin2_studio::{StudioArgs, studio_app};

// ANCHOR: main
fn main() -> AppExit {
    let app = StudioArgs::from_env().and_then(|args| studio_app(&args));
    match app {
        Ok(mut app) => app.run(),
        Err(error) => {
            eprintln!("{error}");
            AppExit::error()
        }
    }
}
// ANCHOR_END: main
