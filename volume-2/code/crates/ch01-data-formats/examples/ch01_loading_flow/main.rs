// harness: headless timeout=60
//! A loading flow for a plant made of three files, and a running line that
//! follows edits to them.
//!
//! The app starts in `AppState::Loading`. `bevy_asset_loader` reads which
//! files make up the plant from a `.assets.ron` file and loads the line
//! (TOML), its floor layout (TOML) and its tag map (CSV), reporting progress
//! to `iyes_progress`. A last loading task checks that the three files make
//! sense together. Then the app enters `Ready` and spawns the line, or
//! `Failed` and says why.
//!
//! A scripted operator then edits the files: a cycle time, which is patched
//! into the running line, and a second mill, which rebuilds it. The second
//! mill needs both the line and the layout, and the line runs on with the
//! last valid configuration until both are saved. The edits go to copies in
//! a temporary folder; the files in `assets/` are never modified.
//!
//! Demonstrates: `AssetCollection` with dynamic keys, `LoadingState`,
//! `on_failure_continue_to_state`, `.assets.ron` files, `ProgressPlugin` and
//! `track_progress`, `CsvAssetPlugin`, hot reloading with checks, patching
//! versus rebuilding a line.
//!
//! Run with: `cargo run -p ch01-data-formats --example ch01_loading_flow`
//! Options:  `-- --plant line1-mill2` (another plant, no script), or
//!           `-- --plant line1-typo` (a plant whose tag map is missing)

mod line;
mod loading;
mod operator;

use std::time::Duration;

use bevy::app::ScheduleRunnerPlugin;
use bevy::prelude::*;
use bevy::state::app::StatesPlugin;

// ANCHOR: main
fn main() -> AppExit {
    let plant = plant_from_args();
    // The operator edits copies of the files; the asset folder of this run
    // is a temporary copy of the crate's `assets` folder.
    let assets = operator::copy_assets_to_temp_folder();
    let exit = App::new()
        .add_plugins((
            MinimalPlugins
                .set(ScheduleRunnerPlugin::run_loop(Duration::from_millis(10))),
            AssetPlugin {
                file_path: assets.to_string_lossy().into_owned(),
                // Hot reloading needs the `file_watcher` feature (part of
                // the workspace's `dev` feature); this makes it explicit.
                watch_for_changes_override: Some(true),
                ..default()
            },
            StatesPlugin,
        ))
        .add_plugins((
            loading::LoadingFlowPlugin {
                plant_file: format!("plants/{plant}.assets.ron"),
            },
            line::LinePlugin,
        ))
        .add_plugins(operator::OperatorPlugin {
            // Only the default plant has a script; the others just load.
            script_folder: (plant == "line1").then(|| assets.clone()),
        })
        .run();
    std::fs::remove_dir_all(&assets).ok();
    exit
}
// ANCHOR_END: main

/// `--plant NAME` selects `plants/NAME.assets.ron`; the default is `line1`.
fn plant_from_args() -> String {
    let args: Vec<String> = std::env::args().collect();
    match args.iter().position(|arg| arg == "--plant") {
        Some(i) => args.get(i + 1).expect("--plant needs a name").clone(),
        None => "line1".to_string(),
    }
}
