//! The line built from the configuration, and what happens to it when a
//! file changes: nothing, a patch, or a rebuild.

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use bevy_common_assets::csv::LoadedCsv;
use ch01_data_formats::files::{
    ConveyorFile, LayoutFile, LineFile, StationFile, TagRow,
};
use ch01_data_formats::plant::{Change, PlantConfig, compare};

use crate::loading::{AppState, CurrentPlant, PlantAssets, PlantFiles};

/// The line entity; its stations and conveyors are its children, so one
/// despawn removes the whole line. `run` numbers the runs of this process.
#[derive(Component)]
pub struct Line {
    pub run: u32,
}

#[derive(Component, PartialEq)]
pub struct StationParams(pub StationFile);

#[derive(Component, PartialEq)]
pub struct ConveyorParams(pub ConveyorFile);

/// A new configuration that passed the checks and differs from the
/// current one.
#[derive(Message)]
struct PlantChanged {
    change: Change,
    plant: PlantConfig,
}

/// How many file changes were handled, whatever the outcome. The scripted
/// operator waits for it before the next edit.
#[derive(Resource, Default)]
pub struct HandledChanges(pub u32);

pub struct LinePlugin;

impl Plugin for LinePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<HandledChanges>()
            .add_message::<PlantChanged>()
            .add_systems(OnEnter(AppState::Ready), start_first_run)
            .add_systems(
                Update,
                (recheck_on_file_change, apply_plant_change, print_bottleneck)
                    .chain()
                    .run_if(in_state(AppState::Ready)),
            );
    }
}

fn start_first_run(mut commands: Commands, plant: Res<CurrentPlant>) {
    let plant = &plant.0;
    println!(
        "ready: {}, {} stations, {} conveyors, {} tags",
        plant.line.name,
        plant.line.stations.len(),
        plant.line.conveyors.len(),
        plant.tags.len()
    );
    spawn_line(&mut commands, plant, 1);
}

// ANCHOR: spawn_line
/// Builds the line's entities from a checked configuration. Elements are
/// named as in the files: that name, never the `Entity`, is how a later
/// configuration finds them again.
fn spawn_line(commands: &mut Commands, plant: &PlantConfig, run: u32) {
    let line = commands
        .spawn((Name::new(plant.line.name.clone()), Line { run }))
        .id();
    let height = plant.station_size_m.y;
    for (station, at) in plant.line.stations.iter().zip(&plant.positions) {
        commands.spawn((
            Name::new(station.name.clone()),
            StationParams(station.clone()),
            Transform::from_xyz(at.x, height / 2.0, at.z),
            ChildOf(line),
        ));
    }
    for conveyor in &plant.line.conveyors {
        commands.spawn((
            Name::new(format!("{} -> {}", conveyor.from, conveyor.to)),
            ConveyorParams(conveyor.clone()),
            ChildOf(line),
        ));
    }
    println!(
        "run {run} starts: {} stations, {} conveyors",
        plant.line.stations.len(),
        plant.line.conveyors.len()
    );
}
// ANCHOR_END: spawn_line

/// The asset events of a plant's three files, as one system parameter.
#[derive(SystemParam)]
struct PlantFileEvents<'w, 's> {
    lines: MessageReader<'w, 's, AssetEvent<LineFile>>,
    layouts: MessageReader<'w, 's, AssetEvent<LayoutFile>>,
    tag_maps: MessageReader<'w, 's, AssetEvent<LoadedCsv<TagRow>>>,
}

// ANCHOR: recheck
/// Re-checks the whole plant whenever one of its files was reloaded.
/// An invalid edit changes nothing: the line keeps its last valid
/// configuration until the files agree again.
fn recheck_on_file_change(
    mut events: PlantFileEvents,
    files: Res<PlantFiles>,
    assets: PlantAssets,
    asset_server: Res<AssetServer>,
    current: Res<CurrentPlant>,
    mut changed: MessageWriter<PlantChanged>,
    mut handled: ResMut<HandledChanges>,
) {
    let mut modified = Vec::new();
    if events
        .lines
        .read()
        .any(|event| event.is_modified(&files.line))
    {
        modified.push(files.line.id().untyped());
    }
    if events
        .layouts
        .read()
        .any(|event| event.is_modified(&files.layout))
    {
        modified.push(files.layout.id().untyped());
    }
    if events
        .tag_maps
        .read()
        .any(|event| event.is_modified(&files.tags))
    {
        modified.push(files.tags.id().untyped());
    }
    if modified.is_empty() {
        return;
    }
    let paths: Vec<String> = modified
        .iter()
        .filter_map(|&id| asset_server.get_path(id))
        .map(|path| path.to_string())
        .collect();
    print!("{} changed: ", paths.join(", "));
    handled.0 += 1;

    match assets.check(&files) {
        Err(problems) => {
            println!("rejected, the line runs on unchanged");
            print!("{problems}");
        }
        Ok(plant) => match compare(&current.0, &plant) {
            None => println!("nothing that the line uses"),
            Some(change) => {
                changed.write(PlantChanged { change, plant });
            }
        },
    }
}
// ANCHOR_END: recheck

// ANCHOR: apply_change
/// Patches the running line, or replaces it.
fn apply_plant_change(
    mut changes: MessageReader<PlantChanged>,
    mut current: ResMut<CurrentPlant>,
    line: Single<(Entity, &Line)>,
    mut stations: Query<(&Name, &mut StationParams, &mut Transform)>,
    mut conveyors: Query<&mut ConveyorParams>,
    mut commands: Commands,
) {
    let Some(PlantChanged { change, plant }) = changes.read().last() else {
        return;
    };
    let (line, &Line { run }) = *line;
    match change {
        Change::Parameters(details) => {
            println!("parameters, patched into run {run}");
            for detail in details {
                println!("  {detail}");
            }
            patch_line(plant, &mut stations, &mut conveyors);
        }
        Change::Structure(details) => {
            println!("structure, run {run} ends");
            for detail in details {
                println!("  {detail}");
            }
            // Children are despawned with their parent: one command removes
            // the whole line, and the new one appears at the same sync point.
            commands.entity(line).despawn();
            spawn_line(&mut commands, plant, run + 1);
        }
    }
    current.0 = plant.clone();
}

/// Writes the new values into the existing entities, found by name.
fn patch_line(
    plant: &PlantConfig,
    stations: &mut Query<(&Name, &mut StationParams, &mut Transform)>,
    conveyors: &mut Query<&mut ConveyorParams>,
) {
    let line = &plant.line;
    for (name, mut params, mut transform) in stations.iter_mut() {
        let Some(i) = line.stations.iter().position(|s| s.name == name.as_str()) else {
            continue;
        };
        // `set_if_neq` marks only the stations whose values really changed.
        params.set_if_neq(StationParams(line.stations[i].clone()));
        let at = plant.positions[i];
        let floor = Vec3::new(at.x, transform.translation.y, at.z);
        if transform.translation != floor {
            transform.translation = floor;
        }
    }
    for mut conveyor in conveyors.iter_mut() {
        let new = line
            .conveyors
            .iter()
            .find(|c| c.from == conveyor.0.from && c.to == conveyor.0.to);
        if let Some(new) = new {
            conveyor.set_if_neq(ConveyorParams(new.clone()));
        }
    }
}
// ANCHOR_END: apply_change

// ANCHOR: bottleneck
/// Derived data follows the entities through change detection, whether
/// they were just spawned or patched.
fn print_bottleneck(
    changed: Query<(), Changed<StationParams>>,
    stations: Query<&StationParams>,
) {
    if changed.is_empty() {
        return;
    }
    let slowest = stations
        .iter()
        .map(|station| &station.0)
        .max_by(|a, b| a.mean_cycle_s.total_cmp(&b.mean_cycle_s))
        .unwrap();
    println!(
        "  bottleneck {} ({} s): at most {:.1} parts/h",
        slowest.name,
        slowest.mean_cycle_s,
        3600.0 / slowest.mean_cycle_s
    );
}
// ANCHOR_END: bottleneck
