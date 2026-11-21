// harness: headless timeout=30
//! Hot reloading a RON configuration asset, demonstrated without a human.
//!
//! The example copies `assets/ch16/line_config.ron` into a temporary folder,
//! serves that folder as a custom asset source (`live://`) with file watching
//! enabled, and then edits the copy itself: first with a valid change (picked
//! up through `AssetEvent::Modified`), then with a syntax error (the reload
//! fails and the last good configuration stays in place). The original file in
//! `assets/` is never modified, and the temporary folder is removed at the end.
//!
//! Demonstrates: a RON `AssetLoader`, `AssetPlugin::watch_for_changes_override`
//! and the `file_watcher` feature, custom asset sources
//! (`register_asset_source`, `AssetSourceBuilder::platform_default`),
//! `AssetEvent::Modified`, `AssetLoadFailedEvent`.
//!
//! Run with: `cargo run --example ch16_hot_config`

use std::path::{Path, PathBuf};
use std::time::Duration;

use bevy::app::ScheduleRunnerPlugin;
use bevy::asset::io::{AssetSourceBuilder, Reader};
use bevy::asset::{AssetLoadFailedEvent, AssetLoader, LoadContext, ReflectAsset};
use bevy::ecs::ensure;
use bevy::prelude::*;
use serde::Deserialize;

// ANCHOR: config_asset
#[derive(Asset, Reflect, Debug, Clone, Deserialize)]
#[reflect(Asset)]
struct LineConfig {
    takt_time_s: f32,
    alarm_temperature_c: f32,
    stations: Vec<StationConfig>,
}

#[derive(Reflect, Debug, Clone, Deserialize)]
struct StationConfig {
    name: String,
    cycle_time_s: f32,
}

#[derive(Default, TypePath)]
struct LineConfigLoader;

impl AssetLoader for LineConfigLoader {
    type Asset = LineConfig;
    type Settings = ();
    // Any error type that converts into `BevyError` works, including `BevyError`.
    type Error = BevyError;

    async fn load(
        &self,
        reader: &mut dyn Reader,
        _settings: &(),
        _load_context: &mut LoadContext<'_>,
    ) -> Result<LineConfig, BevyError> {
        let mut bytes = Vec::new();
        reader.read_to_end(&mut bytes).await?;
        let config: LineConfig = ron::de::from_bytes(&bytes)?;
        ensure!(
            !config.stations.is_empty(),
            "a line needs at least one station"
        );
        Ok(config)
    }

    fn extensions(&self) -> &[&str] {
        &["ron"]
    }
}
// ANCHOR_END: config_asset

/// The original lives in the default `assets` source.
const ORIGINAL: &str = "assets/ch16/line_config.ron";
const FILE_NAME: &str = "line_config.ron";

// ANCHOR: main
fn main() -> AppExit {
    let live_folder = prepare_live_folder();

    let exit = App::new()
        // Asset sources must be registered *before* `AssetPlugin` is added.
        .register_asset_source(
            "live",
            AssetSourceBuilder::platform_default(live_folder.to_str().unwrap(), None),
        )
        .add_plugins((
            MinimalPlugins
                .set(ScheduleRunnerPlugin::run_loop(Duration::from_millis(10))),
            AssetPlugin {
                // On by default when the `file_watcher` feature is enabled;
                // spelled out here because this example depends on it.
                watch_for_changes_override: Some(true),
                ..default()
            },
        ))
        .init_asset::<LineConfig>()
        .init_asset_loader::<LineConfigLoader>()
        .insert_resource(Script {
            file: live_folder.join(FILE_NAME),
            step: Step::WaitForFirstLoad,
            since: 0.0,
        })
        .add_systems(Startup, load_config)
        .add_systems(
            Update,
            (apply_config_changes, report_failed_reloads, run_script).chain(),
        )
        .run();

    std::fs::remove_dir_all(&live_folder).ok();
    exit
}

/// Copies the original config into a fresh temporary folder.
fn prepare_live_folder() -> PathBuf {
    let folder = std::env::temp_dir().join("bevy-beyond-games-ch16-hot-config");
    std::fs::create_dir_all(&folder).unwrap();
    // File watchers report canonical paths (on macOS `/var` is really
    // `/private/var`), so hand the asset source the canonical form too.
    let folder = folder.canonicalize().unwrap();
    let original = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(ORIGINAL);
    std::fs::copy(original, folder.join(FILE_NAME)).unwrap();
    folder
}
// ANCHOR_END: main

#[derive(Resource)]
struct ConfigHandle(Handle<LineConfig>);

fn load_config(mut commands: Commands, asset_server: Res<AssetServer>) {
    commands.insert_resource(ConfigHandle(asset_server.load("live://line_config.ron")));
}

// ANCHOR: react
/// Re-derives everything that depends on the config whenever it changes.
fn apply_config_changes(
    mut events: MessageReader<AssetEvent<LineConfig>>,
    configs: Res<Assets<LineConfig>>,
    handle: Res<ConfigHandle>,
    mut version: Local<u32>,
) {
    for event in events.read() {
        let (AssetEvent::Added { id } | AssetEvent::Modified { id }) = *event else {
            continue;
        };
        if id != handle.0.id() {
            continue;
        }
        let config = configs.get(id).unwrap();
        *version += 1;
        print_config(*version, event, config);
    }
}

fn print_config(version: u32, event: &AssetEvent<LineConfig>, config: &LineConfig) {
    let kind = if matches!(event, AssetEvent::Added { .. }) {
        "Added"
    } else {
        "Modified"
    };
    let stations: Vec<String> = config
        .stations
        .iter()
        .map(|station| format!("{} {:.1} s", station.name, station.cycle_time_s))
        .collect();
    println!(
        "config v{version} ({kind}): {} | takt {:.1} s, alarm at {:.0} C",
        stations.join(", "),
        config.takt_time_s,
        config.alarm_temperature_c
    );
    let bottleneck = config
        .stations
        .iter()
        .max_by(|a, b| a.cycle_time_s.total_cmp(&b.cycle_time_s))
        .unwrap();
    let verdict = if bottleneck.cycle_time_s <= config.takt_time_s {
        "meets"
    } else {
        "MISSES"
    };
    println!(
        "  bottleneck {} -> at most {:.0} parts/h, {verdict} the takt time",
        bottleneck.name,
        3600.0 / bottleneck.cycle_time_s
    );
}

fn report_failed_reloads(
    mut failures: MessageReader<AssetLoadFailedEvent<LineConfig>>,
    configs: Res<Assets<LineConfig>>,
    handle: Res<ConfigHandle>,
    mut script: ResMut<Script>,
) {
    for failure in failures.read() {
        // Bevy may report one failed reload more than once; react only once.
        if script.step != Step::WaitForFailure {
            continue;
        }
        let error = failure.error.to_string();
        println!("reload of {} FAILED: {}", failure.path, error.trim_end());
        // The previous, valid value is still in `Assets<LineConfig>`.
        let kept = configs.get(&handle.0).unwrap();
        let oven = kept.stations.iter().find(|s| s.name == "oven").unwrap();
        println!(
            "  still running with the last good config (oven {:.1} s)",
            oven.cycle_time_s
        );
        script.step = Step::Done;
    }
}
// ANCHOR_END: react

// ANCHOR: script
/// The "operator" who edits the file while the app runs.
#[derive(Resource)]
struct Script {
    file: PathBuf,
    step: Step,
    since: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Step {
    WaitForFirstLoad,
    EditValid,
    WaitForReload,
    EditBroken,
    WaitForFailure,
    Done,
}

fn run_script(
    mut script: ResMut<Script>,
    mut events: MessageReader<AssetEvent<LineConfig>>,
    time: Res<Time<Real>>,
    mut exit: MessageWriter<AppExit>,
) {
    let now = time.elapsed_secs();
    let changed = events.read().any(|event| {
        matches!(
            event,
            AssetEvent::Added { .. } | AssetEvent::Modified { .. }
        )
    });
    let previous = script.step;
    match script.step {
        Step::WaitForFirstLoad if changed => script.step = Step::EditValid,
        Step::WaitForReload if changed => script.step = Step::EditBroken,
        // Give the file watcher a moment between edits (it debounces events).
        Step::EditValid if now - script.since > 0.5 => {
            println!("operator: oven 3.5 s -> 2.5 s, alarm 220 C -> 235 C");
            edit_file(
                &script.file,
                &[
                    ("cycle_time_s: 3.5", "cycle_time_s: 2.5"),
                    ("220.0", "235.0"),
                ],
            );
            script.step = Step::WaitForReload;
        }
        Step::EditBroken if now - script.since > 0.5 => {
            println!("operator: saves the file with a typo");
            edit_file(&script.file, &[("cycle_time_s: 2.5", "cycle_time_s: fast")]);
            script.step = Step::WaitForFailure;
        }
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
    }
}

fn edit_file(path: &Path, replacements: &[(&str, &str)]) {
    let mut text = std::fs::read_to_string(path).unwrap();
    for (from, to) in replacements {
        text = text.replace(from, to);
    }
    std::fs::write(path, text).unwrap();
}
// ANCHOR_END: script

#[cfg(test)]
mod tests {
    use super::*;

    fn original_text() -> String {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(ORIGINAL);
        std::fs::read_to_string(path).unwrap()
    }

    fn replace(text: &str, from: &str, to: &str) -> String {
        assert_eq!(
            text.matches(from).count(),
            1,
            "{from:?} must occur exactly once"
        );
        text.replace(from, to)
    }

    #[test]
    fn the_shipped_config_is_valid() {
        let config: LineConfig = ron::from_str(&original_text()).unwrap();
        assert!(!config.stations.is_empty());
        let oven = config.stations.iter().find(|s| s.name == "oven").unwrap();
        assert_eq!(oven.cycle_time_s, 3.5);
        assert_eq!(config.alarm_temperature_c, 220.0);
    }

    #[test]
    fn the_operator_edits_match_the_file() {
        // The same replacements as `run_script`: first valid, then broken.
        let text = original_text();
        let text = replace(&text, "cycle_time_s: 3.5", "cycle_time_s: 2.5");
        let text = replace(&text, "220.0", "235.0");
        let edited: LineConfig = ron::from_str(&text).unwrap();
        let oven = edited.stations.iter().find(|s| s.name == "oven").unwrap();
        assert_eq!(
            (oven.cycle_time_s, edited.alarm_temperature_c),
            (2.5, 235.0)
        );

        let broken = replace(&text, "cycle_time_s: 2.5", "cycle_time_s: fast");
        assert!(ron::from_str::<LineConfig>(&broken).is_err());
    }
}
