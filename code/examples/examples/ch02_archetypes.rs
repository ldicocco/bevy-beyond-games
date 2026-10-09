// harness: headless
//! Watch archetypes and tables appear as components are added to and removed from
//! sensor entities.
//!
//! Demonstrates: `world.archetypes()`, `Archetype` (id, table, components, entities),
//! `EntityRef::location`, table storage vs `#[component(storage = "SparseSet")]`,
//! and the fact that archetypes are never deleted.
//!
//! Run with: `cargo run --example ch02_archetypes`

use bevy::ecs::resource::IS_RESOURCE;
use bevy::prelude::*;

// ANCHOR: components
#[derive(Component)]
struct Sensor;

/// Latest measured value, in degrees Celsius.
#[derive(Component)]
struct Temperature(f32);

/// An active alarm. Table storage (the default).
#[derive(Component)]
struct Alarm {
    limit: f32,
}

/// Set while a technician calibrates the sensor. Sparse-set storage.
#[derive(Component)]
#[component(storage = "SparseSet")]
struct Calibrating;
// ANCHOR_END: components

// ANCHOR: print_archetypes
/// Prints every archetype that has at least one entity, skipping the archetypes
/// that hold resources (unless `show_resources` is set).
fn print_archetypes(world: &World, title: &str, show_resources: bool) {
    println!(
        "--- {title} ({} archetypes in total)",
        world.archetypes().len()
    );
    let components = world.components();
    for archetype in world.archetypes().iter() {
        let holds_resource = archetype.contains(IS_RESOURCE);
        if archetype.is_empty() || (holds_resource && !show_resources) {
            continue;
        }
        // Component ids are opaque numbers; `Components` knows their names.
        let names: Vec<String> = archetype
            .iter_components()
            .map(|id| components.get_name(id).unwrap().shortname().to_string())
            .collect();
        println!(
            "  archetype {:>2} | table {:>2} | entities: {} | {}",
            archetype.id().index(),
            archetype.table_id().as_usize(),
            archetype.len(),
            names.join(", ")
        );
    }
}
// ANCHOR_END: print_archetypes

// ANCHOR: print_location
/// Shows where an entity's data currently lives.
fn print_location(world: &World, entity: Entity, label: &str) {
    let location = world.entity(entity).location();
    println!(
        "  {label:<10} {entity}: archetype {}, table {} row {}",
        location.archetype_id.index(),
        location.table_id.as_usize(),
        location.table_row.index()
    );
}
// ANCHOR_END: print_location

fn main() {
    let mut world = World::new();
    print_archetypes(&world, "fresh world", true);

    // ANCHOR: spawn
    // Three sensors with the same component set share one archetype and one table.
    let sensors: Vec<Entity> = [85.3, 21.5, 22.0]
        .into_iter()
        .map(|t| world.spawn((Sensor, Temperature(t))).id())
        .collect();
    let (hot, calibrated, last) = (sensors[0], sensors[1], sensors[2]);
    print_archetypes(&world, "after spawning 3 sensors", false);
    for (entity, label) in [(hot, "hot"), (calibrated, "calibrated"), (last, "last")] {
        print_location(&world, entity, label);
    }
    // ANCHOR_END: spawn

    // ANCHOR: insert_table
    // Adding a table component moves the entity to a new archetype AND a new table:
    // every column value is copied into a row of the other table.
    let reading = world.get::<Temperature>(hot).unwrap().0;
    println!("Sensor {hot} reads {reading} C: raising an alarm");
    world.entity_mut(hot).insert(Alarm { limit: 80.0 });
    print_archetypes(&world, "after inserting Alarm into the hot sensor", false);
    print_location(&world, hot, "hot");
    // The last row of the old table was swapped into the row that became free.
    print_location(&world, last, "last");
    // ANCHOR_END: insert_table

    // ANCHOR: insert_sparse
    // Adding a sparse-set component creates a new archetype, but the entity keeps
    // its table row: the table only stores table components.
    world.entity_mut(calibrated).insert(Calibrating);
    print_archetypes(
        &world,
        "after inserting Calibrating into another sensor",
        false,
    );
    print_location(&world, calibrated, "calibrated");
    // ANCHOR_END: insert_sparse

    // ANCHOR: remove
    // Removing components moves the entities back. The archetypes they leave
    // behind become empty, but they are never deleted.
    world.entity_mut(hot).remove::<Alarm>();
    world.entity_mut(calibrated).remove::<Calibrating>();
    print_archetypes(&world, "after removing both again", false);
    let empty = world
        .archetypes()
        .iter()
        .filter(|archetype| archetype.is_empty())
        .count();
    println!("  ({empty} archetypes are now empty but still registered)");
    // ANCHOR_END: remove

    // ANCHOR: query_matching
    // A query matches archetypes, not individual entities.
    let mut alarms = world.query::<&Alarm>();
    let limits: Vec<f32> = alarms.iter(&world).map(|alarm| alarm.limit).collect();
    println!(
        "Query<&Alarm> matches {} archetype(s) and finds {} entities",
        alarms.matched_archetypes().count(),
        limits.len()
    );
    // ANCHOR_END: query_matching
}
