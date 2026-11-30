// harness: headless
//! Save a running production line to a RON snapshot and restore it in a fresh app.
//!
//! Demonstrates: `DynamicWorldBuilder` (filters, entity extraction, resources),
//! `#[reflect(skip_serializing)]`, `DynamicWorld::serialize`, `WorldDeserializer`,
//! `write_to_world` with an entity map (entity remapping for `#[entities]` fields and
//! `ChildOf`), and spawning a `DynamicWorld` asset with `DynamicWorldRoot`.
//!
//! Run with: `cargo run --example ch15_world_snapshot`

use bevy::{
    ecs::entity::EntityHashMap,
    prelude::*,
    world_serialization::{
        WorldInstanceReady, WorldSerializationPlugin, serde::WorldDeserializer,
    },
};
use serde::de::DeserializeSeed;

/// Simulated seconds per `app.update()`.
const DT: f32 = 1.0;

// ANCHOR: components
/// Marks the root entity of a production line.
#[derive(Component, Reflect, Default)]
#[reflect(Component, Default)]
#[type_path = "plant"] // a stable name for files, independent of this module
struct ProductionLine;

#[derive(Component, Reflect, Default)]
#[reflect(Component, Default)]
#[type_path = "plant"]
struct Station {
    cycle_time_s: f32,
    /// Seconds into the current cycle.
    progress_s: f32,
    produced: u32,
    /// Derived value, recomputed every tick: not worth saving.
    #[reflect(skip_serializing)]
    utilization: f32,
}

/// A conveyor *refers to* two other entities. `#[entities]` tells Bevy how to
/// rewrite these references when the entity ids change (on load, on clone).
#[derive(Component, Reflect)]
#[reflect(Component)]
#[type_path = "plant"]
struct Conveyor {
    #[entities]
    from: Entity,
    #[entities]
    to: Entity,
    speed_mps: f32,
}

/// Runtime-only data that we exclude from snapshots with a filter.
#[derive(Component, Reflect, Default)]
#[reflect(Component, Default)]
struct LiveTelemetry {
    last_tick_parts: u32,
}

#[derive(Resource, Reflect, Default)]
#[reflect(Resource, Default)]
#[type_path = "plant"]
struct ShiftClock {
    elapsed_s: f32,
}
// ANCHOR_END: components

fn make_app() -> App {
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        AssetPlugin::default(),
        WorldSerializationPlugin,
    ))
    .init_resource::<ShiftClock>()
    .add_systems(Update, simulate);
    // We step the app by hand (Chapter 4), so finish plugin setup ourselves.
    app.finish();
    app.cleanup();
    app
}

fn simulate(
    mut clock: ResMut<ShiftClock>,
    mut stations: Query<(&mut Station, Option<&mut LiveTelemetry>)>,
) {
    clock.elapsed_s += DT;
    for (mut station, telemetry) in &mut stations {
        station.progress_s += DT;
        let mut finished = 0;
        while station.progress_s >= station.cycle_time_s {
            station.progress_s -= station.cycle_time_s;
            finished += 1;
        }
        station.produced += finished;
        station.utilization =
            station.produced as f32 * station.cycle_time_s / clock.elapsed_s;
        if let Some(mut telemetry) = telemetry {
            telemetry.last_tick_parts = finished;
        }
    }
}

fn spawn_line(world: &mut World) {
    let line = world.spawn((Name::new("Line A"), ProductionLine)).id();
    let mut station = |name: &str, cycle_time_s: f32| {
        let station = Station {
            cycle_time_s,
            ..default()
        };
        world
            .spawn((
                Name::new(name.to_string()),
                station,
                LiveTelemetry::default(),
                ChildOf(line),
            ))
            .id()
    };
    let press = station("Press", 4.0);
    let oven = station("Oven", 6.0);
    let packer = station("Packer", 3.0);
    for (name, from, to) in [("Belt 1", press, oven), ("Belt 2", oven, packer)] {
        world.spawn((
            Name::new(name),
            Conveyor {
                from,
                to,
                speed_mps: 0.5,
            },
            ChildOf(line),
        ));
    }
}

fn main() {
    // ---- Phase 1: run a line for a while -------------------------------------
    let mut app = make_app();
    spawn_line(app.world_mut());
    for _ in 0..25 {
        app.update();
    }
    println!("== original world after 25 s ==");
    print_line(app.world_mut());

    // ---- Phase 2: snapshot to RON ---------------------------------------------
    let ron_text = save_snapshot(app.world_mut());
    let path = std::env::temp_dir().join("ch15_line_snapshot.scn.ron");
    std::fs::write(&path, &ron_text).expect("write snapshot");
    let file_name = path.file_name().unwrap().display();
    let line_count = ron_text.lines().count();
    println!("\n== saved {line_count} lines of RON to {file_name}; it begins ==");
    for line in ron_text.lines().take(9) {
        println!("{line}");
    }
    drop(app); // the original world is gone

    // ---- Phase 3: restore into a brand-new app --------------------------------
    let mut app = make_app();
    // Some unrelated entities already live here, so ids will not match the file.
    app.world_mut()
        .spawn_batch((0..8).map(|i| Name::new(format!("Other {i}"))));
    let text = std::fs::read_to_string(&path).expect("read snapshot");
    let snapshot = load_snapshot(app.world_mut(), &text);
    for _ in 0..5 {
        app.update();
    }
    println!("\n== restored world, 5 s later ==");
    print_line(app.world_mut());

    // ---- Phase 4: the same data as an asset, spawned twice -------------------
    spawn_as_instances(&mut app, snapshot);
}

// ANCHOR: save
fn save_snapshot(world: &mut World) -> String {
    // Which entities? Everything that belongs to a production line.
    let entities: Vec<Entity> = world
        .query_filtered::<Entity, Or<(With<ProductionLine>, With<Station>, With<Conveyor>)>>()
        .iter(world)
        .collect();

    let registry = world.resource::<AppTypeRegistry>().read();
    let snapshot = DynamicWorldBuilder::from_world(world, &registry)
        // Components: everything registered with ReflectComponent, except...
        .deny_component::<LiveTelemetry>()
        // Resources: only the ones we name (Time, etc. stay out of the file).
        .deny_all_resources()
        .allow_resource::<ShiftClock>()
        .extract_entities(entities.into_iter())
        .extract_resources()
        .build();
    snapshot.serialize(&registry).expect("serializable")
}
// ANCHOR_END: save

// ANCHOR: load
fn load_snapshot(world: &mut World, ron_text: &str) -> DynamicWorld {
    let registry = world.resource::<AppTypeRegistry>().clone();
    // Handles inside a snapshot are stored as asset paths; the deserializer asks
    // the AssetServer to turn them back into handles.
    let mut asset_server = world.resource::<AssetServer>().clone();
    let mut ron = ron::Deserializer::from_str(ron_text).expect("valid RON");
    let snapshot = WorldDeserializer {
        type_registry: &registry.read(),
        load_from_path: &mut asset_server,
    }
    .deserialize(&mut ron)
    .expect("snapshot matches the registered types");

    // `write_to_world` spawns one new entity per saved entity and records the
    // mapping saved-id -> new-id; references are rewritten through this map.
    let mut entity_map = EntityHashMap::default();
    snapshot
        .write_to_world(world, &mut entity_map)
        .expect("all types are registered");
    let mut pairs: Vec<_> = entity_map.iter().map(|(old, new)| (*old, *new)).collect();
    pairs.sort();
    let pairs: Vec<String> = pairs
        .iter()
        .map(|(old, new)| format!("{old}->{new}"))
        .collect();
    println!("\nentity map (file -> world): {}", pairs.join(" "));
    snapshot
}
// ANCHOR_END: load

// ANCHOR: instances
fn spawn_as_instances(app: &mut App, snapshot: DynamicWorld) {
    let world = app.world_mut();
    // A DynamicWorld is an asset. Loading `line.scn.ron` with the AssetServer
    // gives you the same kind of handle; here we add the one we already have.
    let handle = world.resource_mut::<Assets<DynamicWorld>>().add(snapshot);
    world.add_observer(
        |ready: On<WorldInstanceReady>, children: Query<&Children>| {
            let count = children.get(ready.entity).map_or(0, Children::len);
            println!("instance ready under {}: {count} root entity", ready.entity);
        },
    );
    world.spawn((Name::new("Copy 1"), DynamicWorldRoot(handle.clone())));
    world.spawn((Name::new("Copy 2"), DynamicWorldRoot(handle)));
    app.update(); // the spawner runs in the SpawnScene schedule

    let world = app.world_mut();
    let lines = world
        .query_filtered::<(), With<ProductionLine>>()
        .iter(world)
        .count();
    let stations = world.query::<&Station>().iter(world).count();
    println!(
        "\n== after spawning the asset twice: {lines} lines, {stations} stations =="
    );
}
// ANCHOR_END: instances

fn print_line(world: &mut World) {
    let clock = world.resource::<ShiftClock>().elapsed_s;
    println!("shift clock: {clock} s");
    let mut stations = world.query::<(Entity, &Name, &Station, &ChildOf)>();
    for (entity, name, s, child_of) in stations.iter(world) {
        let parent = world.get::<Name>(child_of.parent()).unwrap();
        println!(
            "  {entity} {name:<7} produced {:>2}, progress {:.0} s, utilization {:.2} (in {parent})",
            s.produced, s.progress_s, s.utilization
        );
    }
    let mut conveyors = world.query::<(Entity, &Name, &Conveyor)>();
    for (entity, name, c) in conveyors.iter(world) {
        let from = world.get::<Name>(c.from).unwrap();
        let to = world.get::<Name>(c.to).unwrap();
        println!(
            "  {entity} {name:<7} {from} ({}) -> {to} ({})",
            c.from, c.to
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn station_by_name<'w>(world: &'w mut World, name: &str) -> (Entity, &'w Station) {
        world
            .query::<(Entity, &Name, &Station)>()
            .iter(world)
            .find(|(_, n, _)| n.as_str() == name)
            .map(|(entity, _, station)| (entity, station))
            .unwrap()
    }

    #[test]
    fn simulate_counts_finished_cycles() {
        let mut app = make_app();
        spawn_line(app.world_mut());
        for _ in 0..25 {
            app.update();
        }
        let world = app.world_mut();
        let (_, press) = station_by_name(world, "Press"); // 4 s cycle
        assert_eq!((press.produced, press.progress_s), (6, 1.0));
        let (_, oven) = station_by_name(world, "Oven"); // 6 s cycle
        assert_eq!((oven.produced, oven.progress_s), (4, 1.0));
        assert_eq!(oven.utilization, 4.0 * 6.0 / 25.0);
    }

    #[test]
    fn snapshot_round_trip_restores_state_and_remaps_references() {
        let mut app = make_app();
        spawn_line(app.world_mut());
        for _ in 0..25 {
            app.update();
        }
        let ron_text = save_snapshot(app.world_mut());
        assert!(
            !ron_text.contains("LiveTelemetry"),
            "denied component saved"
        );
        assert!(!ron_text.contains("utilization"), "skipped field saved");

        let mut restored = make_app();
        // Occupy some entity ids so that the saved ids cannot be reused as is.
        restored
            .world_mut()
            .spawn_batch((0..8).map(|i| Name::new(format!("Other {i}"))));
        load_snapshot(restored.world_mut(), &ron_text);
        let world = restored.world_mut();

        assert_eq!(world.resource::<ShiftClock>().elapsed_s, 25.0);
        let (press, station) = station_by_name(world, "Press");
        assert_eq!((station.produced, station.progress_s), (6, 1.0));
        assert_eq!(
            station.utilization, 0.0,
            "not saved, so back to its default"
        );
        let (oven, _) = station_by_name(world, "Oven");
        let belt = world
            .query::<(&Name, &Conveyor)>()
            .iter(world)
            .find(|(name, _)| name.as_str() == "Belt 1")
            .map(|(_, conveyor)| (conveyor.from, conveyor.to))
            .unwrap();
        assert_eq!(belt, (press, oven), "references point at the new entities");
        let parent = world.get::<ChildOf>(press).unwrap().parent();
        assert_eq!(world.get::<Name>(parent).unwrap().as_str(), "Line A");
        assert!(world.query::<&LiveTelemetry>().iter(world).next().is_none());
    }
}
