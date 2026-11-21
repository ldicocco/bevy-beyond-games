//! The files as Bevy loads them: through the generic loaders of
//! `bevy_common_assets`, chosen by the files' double extensions.

use bevy::prelude::*;
use bevy_common_assets::csv::LoadedCsv;
use bevy_common_assets::json::JsonAssetPlugin;
use bevy_common_assets::ron::RonAssetPlugin;
use bevy_common_assets::toml::TomlAssetPlugin;
use bevy_common_assets::yaml::YamlAssetPlugin;
use ch01_data_formats::files::{LayoutFile, LineFile, PlantFilesPlugin, TagRow};
use ch01_data_formats::plant::PlantConfig;

/// Updates the app until `loaded` says so, or fails after many updates.
fn update_until(app: &mut App, loaded: impl Fn(&World) -> bool) {
    for _ in 0..100_000 {
        if loaded(app.world()) {
            return;
        }
        app.update();
        std::thread::yield_now();
    }
    panic!("the files did not load");
}

fn app() -> App {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, AssetPlugin::default()));
    app
}

#[test]
fn the_four_formats_load_into_the_same_line() {
    let mut app = app();
    app.add_plugins((
        TomlAssetPlugin::<LineFile>::new(&["line.toml"]),
        YamlAssetPlugin::<LineFile>::new(&["line.yaml"]),
        RonAssetPlugin::<LineFile>::new(&["line.ron"]),
        JsonAssetPlugin::<LineFile>::new(&["line.json"]),
    ));
    let handles: Vec<Handle<LineFile>> = ["toml", "yaml", "ron", "json"]
        .iter()
        .map(|format| {
            let path = format!("formats/line1.line.{format}");
            app.world().resource::<AssetServer>().load(path)
        })
        .collect();
    update_until(&mut app, |world| {
        let lines = world.resource::<Assets<LineFile>>();
        handles.iter().all(|handle| lines.contains(handle))
    });
    let lines = app.world().resource::<Assets<LineFile>>();
    let toml = lines.get(&handles[0]).unwrap();
    for handle in &handles[1..] {
        assert_eq!(lines.get(handle), Some(toml));
    }
}

#[test]
fn the_plant_files_plugin_loads_a_plant_that_passes_the_checks() {
    let mut app = app();
    app.add_plugins(PlantFilesPlugin);
    let server = app.world().resource::<AssetServer>().clone();
    let line: Handle<LineFile> = server.load("plant/line1.line.toml");
    let layout: Handle<LayoutFile> = server.load("plant/line1.layout.toml");
    let tags: Handle<LoadedCsv<TagRow>> = server.load("plant/line1.tags.csv");
    update_until(&mut app, |world| {
        world.resource::<Assets<LineFile>>().contains(&line)
            && world.resource::<Assets<LayoutFile>>().contains(&layout)
            && world
                .resource::<Assets<LoadedCsv<TagRow>>>()
                .contains(&tags)
    });
    let world = app.world();
    let plant = PlantConfig::check(
        world.resource::<Assets<LineFile>>().get(&line).unwrap(),
        world.resource::<Assets<LayoutFile>>().get(&layout).unwrap(),
        &world
            .resource::<Assets<LoadedCsv<TagRow>>>()
            .get(&tags)
            .unwrap()
            .rows,
    )
    .unwrap();
    assert_eq!(plant.line.stations.len(), 5);
    assert_eq!(plant.tags.len(), 9);
}
