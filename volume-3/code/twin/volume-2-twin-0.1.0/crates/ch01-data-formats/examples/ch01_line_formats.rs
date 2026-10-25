// harness: headless
//! One production line in four formats, loaded as one asset type.
//!
//! The same line is written in TOML, YAML, RON and JSON. Four generic
//! loaders from `bevy_common_assets` read them into the same `LineFile`
//! type, and the program checks that the four results are equal. Then it
//! loads the same typo in each format, to compare the parsers' error
//! messages, and a file that parses but describes an impossible line.
//!
//! Demonstrates: `TomlAssetPlugin`, `YamlAssetPlugin`, `RonAssetPlugin`,
//! `JsonAssetPlugin`, double file extensions, `#[serde(deny_unknown_fields)]`,
//! `AssetLoadFailedEvent`, checks after parsing.
//!
//! Run with: `cargo run -p ch01-data-formats --example ch01_line_formats`

use std::collections::BTreeMap;

use bevy::asset::{AssetLoadError, AssetLoadFailedEvent};
use bevy::prelude::*;
use bevy_common_assets::json::JsonAssetPlugin;
use bevy_common_assets::ron::RonAssetPlugin;
use bevy_common_assets::toml::TomlAssetPlugin;
use bevy_common_assets::yaml::YamlAssetPlugin;
use ch01_data_formats::files::LineFile;
use ch01_data_formats::plant::LineConfig;

// ANCHOR: main
fn main() -> AppExit {
    App::new()
        .add_plugins((MinimalPlugins, AssetPlugin::default()))
        // Four generic loaders for one asset type, one per format. The
        // double extension says both what the file is and how it is written.
        .add_plugins((
            TomlAssetPlugin::<LineFile>::new(&["line.toml"]),
            YamlAssetPlugin::<LineFile>::new(&["line.yaml"]),
            RonAssetPlugin::<LineFile>::new(&["line.ron"]),
            JsonAssetPlugin::<LineFile>::new(&["line.json"]),
        ))
        .init_resource::<Failures>()
        .add_systems(Startup, load_files)
        .add_systems(Update, (record_failures, report_when_settled).chain())
        .run()
}
// ANCHOR_END: main

const FORMATS: [&str; 4] = ["toml", "yaml", "ron", "json"];

/// Every file the program asked for, by path.
#[derive(Resource)]
struct Requested(Vec<(String, Handle<LineFile>)>);

/// The parser's message for every file that failed to load, by path.
#[derive(Resource, Default)]
struct Failures(BTreeMap<String, String>);

fn load_files(mut commands: Commands, asset_server: Res<AssetServer>) {
    let mut paths: Vec<String> = Vec::new();
    for format in FORMATS {
        paths.push(format!("formats/line1.line.{format}"));
        paths.push(format!("broken/typo.line.{format}"));
    }
    paths.push("broken/dangling.line.toml".to_string());
    let requested = paths
        .into_iter()
        .map(|path| {
            let handle = asset_server.load(&path);
            (path, handle)
        })
        .collect();
    commands.insert_resource(Requested(requested));
}

// ANCHOR: failures
fn record_failures(
    mut events: MessageReader<AssetLoadFailedEvent<LineFile>>,
    mut failures: ResMut<Failures>,
) {
    for event in events.read() {
        // The loader's own error is inside Bevy's; its message is the
        // parser's, without Bevy's "Failed to load asset ..." around it.
        let message = match &event.error {
            AssetLoadError::AssetLoaderError(error) => error.error().to_string(),
            other => other.to_string(),
        };
        failures.0.insert(event.path.to_string(), message);
    }
}
// ANCHOR_END: failures

fn report_when_settled(
    requested: Res<Requested>,
    lines: Res<Assets<LineFile>>,
    failures: Res<Failures>,
    mut exit: MessageWriter<AppExit>,
) {
    // Every file has either arrived or failed, whatever the order.
    let settled = requested
        .0
        .iter()
        .all(|(path, handle)| lines.contains(handle) || failures.0.contains_key(path));
    if !settled {
        return;
    }
    let file = |path: &str| {
        let (_, handle) = requested.0.iter().find(|(p, _)| p == path).unwrap();
        lines.get(handle)
    };
    print_formats(&file);
    print_typos(&failures);
    print_dangling(&file);
    exit.write(AppExit::Success);
}

// ANCHOR: formats
fn print_formats<'a>(file: &impl Fn(&str) -> Option<&'a LineFile>) {
    println!(
        "{:<26} {:>8} {:>9}  bottleneck",
        "file", "stations", "conveyors"
    );
    let mut loaded = Vec::new();
    for format in FORMATS {
        let path = format!("formats/line1.line.{format}");
        let Some(line) = file(&path) else {
            println!("{path}: not loaded (see its error below)");
            continue;
        };
        let bottleneck = line
            .stations
            .iter()
            .max_by(|a, b| a.mean_cycle_s.total_cmp(&b.mean_cycle_s))
            .unwrap();
        println!(
            "{path:<26} {:>8} {:>9}  {} ({} s): at most {:.1} parts/h",
            line.stations.len(),
            line.conveyors.len(),
            bottleneck.name,
            bottleneck.mean_cycle_s,
            3600.0 / bottleneck.mean_cycle_s
        );
        loaded.push(line);
    }
    // `LineFile` derives `PartialEq`: the four values are compared field by
    // field, down to the last float.
    let same = loaded.windows(2).all(|pair| pair[0] == pair[1]);
    println!("the four files describe the same line: {same}");
}
// ANCHOR_END: formats

fn print_typos(failures: &Failures) {
    for format in FORMATS {
        let path = format!("broken/typo.line.{format}");
        println!("\n{path}:");
        match failures.0.get(&path) {
            Some(message) => {
                for line in message.trim_end().lines() {
                    println!("  {line}");
                }
            }
            None => println!("  loaded without an error"),
        }
    }
}

// ANCHOR: dangling
fn print_dangling<'a>(file: &impl Fn(&str) -> Option<&'a LineFile>) {
    let path = "broken/dangling.line.toml";
    let Some(line) = file(path) else {
        return;
    };
    println!("\n{path} parses, but:");
    match LineConfig::check(line) {
        Ok(_) => println!("  it is a valid line"),
        Err(problems) => print!("{problems}"),
    }
}
// ANCHOR_END: dangling
