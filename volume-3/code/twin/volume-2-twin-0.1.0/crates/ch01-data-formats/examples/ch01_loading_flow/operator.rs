//! The operator who edits the plant's files while the line runs, played by
//! a script so that the example runs unattended. The script works on copies
//! of the files in a temporary folder.

use std::path::{Path, PathBuf};

use bevy::prelude::*;

use crate::line::{HandledChanges, Line};
use crate::loading::AppState;

/// Copies the plant files of the crate's `assets` folder into a fresh
/// temporary folder, and returns that folder's canonical path.
pub fn copy_assets_to_temp_folder() -> PathBuf {
    let original = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets");
    let folder = std::env::temp_dir().join(format!(
        "bevy-beyond-games-ch01-loading-flow-{}",
        std::process::id()
    ));
    for subfolder in ["plant", "plants"] {
        std::fs::create_dir_all(folder.join(subfolder)).unwrap();
        for entry in std::fs::read_dir(original.join(subfolder)).unwrap() {
            let path = entry.unwrap().path();
            let copy = folder.join(subfolder).join(path.file_name().unwrap());
            std::fs::copy(&path, copy).unwrap();
        }
    }
    // File watchers report canonical paths (on macOS, `/var` is really
    // `/private/var`), so the asset root must be canonical too.
    folder.canonicalize().unwrap()
}

pub struct OperatorPlugin {
    /// The asset folder of this run, whose files the operator edits; `None`
    /// to load the plant and exit without edits.
    pub script_folder: Option<PathBuf>,
}

impl Plugin for OperatorPlugin {
    fn build(&self, app: &mut App) {
        if let Some(folder) = &self.script_folder {
            app.insert_resource(Script {
                plant: folder.join("plant"),
                step: Step::LetItRun,
                since: 0.0,
                awaited: 0,
            })
            .add_systems(Update, run_script.run_if(in_state(AppState::Ready)));
        } else {
            app.add_systems(Update, exit.run_if(in_state(AppState::Ready)));
        }
    }
}

fn exit(mut exit: MessageWriter<AppExit>) {
    exit.write(AppExit::Success);
}

// ANCHOR: script
#[derive(Resource)]
struct Script {
    /// The folder with the line, layout and tag map files.
    plant: PathBuf,
    step: Step,
    /// When the current step began, in seconds of real time.
    since: f32,
    /// The count of handled changes that the last edit waits for.
    awaited: u32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Step {
    LetItRun,
    FasterMill,
    SecondMillInLine,
    SecondMillInLayout,
    Done,
}

fn run_script(
    mut script: ResMut<Script>,
    handled: Res<HandledChanges>,
    line: Option<Single<&Line>>,
    time: Res<Time<Real>>,
    mut exit: MessageWriter<AppExit>,
) {
    let now = time.elapsed_secs();
    // Each edit waits until the previous one was handled, and a moment
    // more, because the file watcher bundles events that come close.
    let ready = handled.0 == script.awaited && now - script.since > 0.5;
    let previous = script.step;
    let plant = script.plant.clone();
    match script.step {
        Step::LetItRun if line.is_some() && ready => {
            println!("operator: the mill gets a faster spindle, 55 s -> 50 s");
            edit(
                &plant.join("line1.line.toml"),
                "name = \"Mill\"\nmean_cycle_s = 55.0",
                "name = \"Mill\"\nmean_cycle_s = 50.0",
            );
            script.step = Step::FasterMill;
        }
        Step::FasterMill if ready => {
            println!("operator: splits milling over two stations, saves the line");
            save_as(&plant, "line1-mill2.line.toml", "line1.line.toml");
            script.step = Step::SecondMillInLine;
        }
        Step::SecondMillInLine if ready => {
            println!("operator: places the second mill, saves the layout");
            save_as(&plant, "line1-mill2.layout.toml", "line1.layout.toml");
            script.step = Step::SecondMillInLayout;
        }
        Step::SecondMillInLayout if ready => script.step = Step::Done,
        Step::Done => {
            exit.write(AppExit::Success);
        }
        _ if now - script.since > 10.0 => {
            println!("timed out in step {:?}", script.step);
            exit.write(AppExit::error());
        }
        _ => {}
    }
    if script.step != previous {
        script.since = now;
        // Every edit is answered by exactly one handled change.
        if script.step != Step::Done {
            script.awaited = handled.0 + 1;
        }
    }
}
// ANCHOR_END: script

fn edit(path: &Path, from: &str, to: &str) {
    let text = std::fs::read_to_string(path).unwrap();
    assert!(
        text.contains(from),
        "the script expects {from:?} in {path:?}"
    );
    std::fs::write(path, text.replace(from, to)).unwrap();
}

/// Overwrites a file with the content of another one, as an engineer who
/// saves a new version of the file would.
fn save_as(folder: &Path, new_version: &str, name: &str) {
    std::fs::copy(folder.join(new_version), folder.join(name)).unwrap();
}
