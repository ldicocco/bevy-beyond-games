//! Tests of the configuration files and the loading flow of the twin.
//!
//! The book's plants are in `twin2-app/assets`; the plant whose files
//! disagree is a fixture in `tests/assets`.

use std::path::Path;
use std::time::{Duration, Instant};

use bevy::prelude::*;
use bevy::state::app::StatesPlugin;
use twin2_core::prelude::*;
use twin2_scenarios::config::{
    FloorPosition, LayoutFile, LineFile, TagRow, check_plant,
};
use twin2_scenarios::prelude::*;

/// The asset folder of the twin's binaries, relative to this crate.
const APP_ASSETS: &str = "../twin2-app/assets";

fn read(path: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join(APP_ASSETS)
        .join(path);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path:?}: {e}"))
}

fn tags(path: &str) -> Vec<TagRow> {
    let text = read(path);
    let mut reader = csv::Reader::from_reader(text.as_bytes());
    reader.deserialize().map(Result::unwrap).collect()
}

// ANCHOR: same_line_test
#[test]
fn the_plant_files_describe_volume_1s_demo_line() {
    let line: LineFile = toml::from_str(&read("plant/line1.line.toml")).unwrap();
    let layout: LayoutFile = toml::from_str(&read("plant/line1.layout.toml")).unwrap();
    let plant = check_plant(&line, &layout, &tags("plant/line1.tags.csv")).unwrap();
    // Field by field, floats included: the files reproduce the line that
    // Volume 1 built in code.
    assert_eq!(plant.line, LineConfig::default());
    // Eleven standard signals per station and its infeed, less the first
    // station's infeed, and the file's three process values (Chapter 6).
    assert_eq!(plant.tags.signals.len(), 5 * 11 - 3 + 3);
}
// ANCHOR_END: same_line_test

#[test]
fn the_second_plant_has_six_stations_in_process_order() {
    let line: LineFile = toml::from_str(&read("plant/line1-mill2.line.toml")).unwrap();
    let layout: LayoutFile =
        toml::from_str(&read("plant/line1-mill2.layout.toml")).unwrap();
    let plant = check_plant(&line, &layout, &tags("plant/line1.tags.csv")).unwrap();
    let names: Vec<&str> = plant
        .line
        .stations
        .iter()
        .map(|s| s.name.as_str())
        .collect();
    assert_eq!(names, ["Saw", "Mill", "Mill 2", "Drill", "Wash", "Inspect"]);
    assert_eq!(plant.line.stations[2].position, Vec2::new(-3.5, 0.0));
    assert_eq!(plant.line.conveyors.len(), 5);
}

// ANCHOR: test_app
/// A headless twin that loads `plant` from `folder`.
fn app_for(plant: &str, folder: &str) -> App {
    seeded_app_for(plant, folder, None)
}

/// The same, with the line file's seed replaced (`--seed`) if `seed` is set.
fn seeded_app_for(plant: &str, folder: &str, seed: Option<u64>) -> App {
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        AssetPlugin {
            file_path: folder.to_string(),
            // The tests edit assets in memory, not on disk.
            watch_for_changes_override: Some(false),
            ..default()
        },
        StatesPlugin,
        TwinCorePlugin::default(),
        TwinScenariosPlugin {
            plant: plant.to_string(),
            seed,
        },
    ));
    app.finish();
    app.cleanup();
    app
}

/// Updates until the loading state has decided (assets load on other
/// threads, so this takes a few frames of real time).
fn load(app: &mut App) -> AppState {
    let started = Instant::now();
    loop {
        app.update();
        let state = *app.world().resource::<State<AppState>>().get();
        if state != AppState::Loading || started.elapsed() > Duration::from_secs(10) {
            return state;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
}
// ANCHOR_END: test_app

fn station_names(app: &mut App) -> Vec<String> {
    let mut query = app.world_mut().query::<(&Station, &Name)>();
    let mut rows: Vec<(usize, String)> = query
        .iter(app.world())
        .map(|(station, name)| (station.index, name.to_string()))
        .collect();
    rows.sort();
    rows.into_iter().map(|(_, name)| name).collect()
}

#[test]
fn loading_line1_builds_the_line() {
    let mut app = app_for("line1", APP_ASSETS);
    assert_eq!(load(&mut app), AppState::Ready);
    assert_eq!(*app.world().resource::<LineConfig>(), LineConfig::default());
    assert_eq!(
        station_names(&mut app),
        ["Saw", "Mill", "Drill", "Wash", "Inspect"]
    );
    assert_eq!(app.world().resource::<TagMap>().signals.len(), 55);
    assert_eq!(
        *app.world().resource::<State<SimState>>().get(),
        SimState::Running
    );
}

#[test]
fn a_plant_whose_files_disagree_fails() {
    let mut app = app_for("inconsistent", "tests/assets");
    assert_eq!(load(&mut app), AppState::Failed);
    assert_eq!(
        app.world().resource::<LoadErrors>().0,
        ["layout: station `Mill 2` has no position"]
    );
}

#[test]
fn a_misspelled_plant_fails() {
    let mut app = app_for("line_1", APP_ASSETS);
    assert_eq!(load(&mut app), AppState::Failed);
    // Each problem once, though the missing file fails more than one load
    // (Chapter 1 prints these two lines).
    assert_eq!(
        app.world().resource::<LoadErrors>().0,
        [
            "plants/line_1.assets.ron: file not found",
            "plants/line_1.assets.ron must name a `line`, a `layout` and a `tags` file",
        ]
    );
}

#[test]
fn a_seed_from_the_command_line_replaces_the_files_also_after_an_edit() {
    let mut app = seeded_app_for("line1", APP_ASSETS, Some(7));
    assert_eq!(load(&mut app), AppState::Ready);
    let expected = LineConfig {
        seed: 7,
        ..LineConfig::default()
    };
    assert_eq!(*app.world().resource::<LineConfig>(), expected);
    // The line file says 42; an edit of it keeps the seed of the option.
    edit_line(&mut app, |line| line.stations[1].mean_cycle_s = 50.0);
    let config = app.world().resource::<LineConfig>();
    assert_eq!(config.stations[1].params.mean_cycle_s, 50.0);
    assert_eq!(config.seed, 7);
}

// ANCHOR: edit_test
/// Edits the loaded line file in memory, as a reload from disk would.
fn edit_line(app: &mut App, edit: impl FnOnce(&mut LineFile)) {
    let world = app.world_mut();
    let id = world.resource::<Assets<LineFile>>().ids().next().unwrap();
    edit(
        &mut world
            .resource_mut::<Assets<LineFile>>()
            .get_mut(id)
            .unwrap(),
    );
    for _ in 0..3 {
        app.update();
    }
}

/// The reload messages seen by the test.
#[derive(Resource, Default)]
struct Reloads(Vec<PlantReloaded>);

fn record_reloads(
    mut messages: MessageReader<PlantReloaded>,
    mut seen: ResMut<Reloads>,
) {
    seen.0.extend(messages.read().cloned());
}

#[test]
fn edited_files_reach_the_running_line_or_are_rejected() {
    let mut app = app_for("line1", APP_ASSETS);
    app.init_resource::<Reloads>()
        .add_systems(Last, record_reloads);
    assert_eq!(load(&mut app), AppState::Ready);

    // A parameter: patched into the running line.
    edit_line(&mut app, |line| line.stations[1].mean_cycle_s = 50.0);
    let config = app.world().resource::<LineConfig>();
    assert_eq!(config.stations[1].params.mean_cycle_s, 50.0);
    let mut params = app.world_mut().query::<(&Name, &StationParams)>();
    let mill = params
        .iter(app.world())
        .find(|(name, _)| name.as_str() == "Mill")
        .unwrap();
    assert_eq!(mill.1.mean_cycle_s, 50.0);

    // A second mill in the line, but not in the layout: rejected, and the
    // line keeps its five stations.
    edit_line(&mut app, |line| {
        let mut mill_2 = line.stations[1].clone();
        mill_2.name = "Mill 2".to_string();
        line.stations.insert(2, mill_2);
        line.conveyors[1].from = "Mill 2".to_string();
        let mut feed = line.conveyors[0].clone();
        (feed.from, feed.to) = ("Mill".to_string(), "Mill 2".to_string());
        line.conveyors.insert(1, feed);
    });
    assert_eq!(app.world().resource::<LineConfig>().stations.len(), 5);
    assert_eq!(station_names(&mut app).len(), 5);
    let reloads = &app.world().resource::<Reloads>().0;
    assert!(reloads[0].outcome.is_ok());
    let Err(problems) = &reloads[1].outcome else {
        panic!("the second edit should be rejected");
    };
    assert_eq!(problems.0, ["layout: station `Mill 2` has no position"]);

    // The layout follows: now the files agree, and the line is rebuilt as
    // run 2 with six stations.
    {
        let world = app.world_mut();
        let id = world.resource::<Assets<LayoutFile>>().ids().next().unwrap();
        let mut layouts = world.resource_mut::<Assets<LayoutFile>>();
        let mut layout = layouts.get_mut(id).unwrap();
        let position = FloorPosition { x: -3.5, z: 0.0 };
        layout.stations.insert("Mill 2".to_string(), position);
    }
    for _ in 0..3 {
        app.update();
    }
    assert_eq!(station_names(&mut app).len(), 6);
    let mut runs = app.world_mut().query::<&LineRun>();
    assert_eq!(runs.single(app.world()).unwrap().number, 2);
}
// ANCHOR_END: edit_test
