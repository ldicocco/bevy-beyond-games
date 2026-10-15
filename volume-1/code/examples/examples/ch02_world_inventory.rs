// harness: headless
//! A production-line inventory built with the raw `World` API: no `App`, no systems.
//!
//! Demonstrates: `World::new`, `spawn`, `Entity` (index + generation),
//! `entity`/`entity_mut`/`get_entity`, `get`/`get_mut`, `insert`/`remove`/`take`,
//! `despawn`, `world.query`/`query_filtered`, tuples as bundles, required components,
//! sparse-set storage, immutable components, `Disabled`, and a first resource.
//!
//! Run with: `cargo run --example ch02_world_inventory`

use bevy::ecs::entity_disabling::Disabled;
use bevy::prelude::*;

// ANCHOR: station_components
/// Marks an entity as a machine (station) on the production line.
/// Every station automatically receives an `OperatingState` and a `PartCounter`.
#[derive(Component)]
#[require(OperatingState, PartCounter)]
struct Station;

/// Seconds a station needs per part. The newtype gives a bare `f32` a meaning.
#[derive(Component, Debug, Clone, Copy)]
struct CycleTime(f32);

#[derive(Component, Debug, Default, Clone, Copy, PartialEq)]
enum OperatingState {
    #[default]
    Idle,
    Running,
    Down,
}

#[derive(Component, Debug, Default)]
struct PartCounter {
    good: u32,
    scrap: u32,
}
// ANCHOR_END: station_components

// ANCHOR: part_components
/// Marks a work item flowing through the line.
#[derive(Component)]
struct Part;

/// Serial numbers are stamped once. Immutable components can be replaced,
/// but never edited in place through `&mut`.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
#[component(immutable)]
struct SerialNumber(u32);

/// The station a part is currently waiting at. A component that holds an
/// `Entity` is how one entity points at another (Chapter 8 goes further).
#[derive(Component, Debug, Clone, Copy, PartialEq)]
struct AtStation(Entity);

/// A quality flag that is added and removed often. Sparse-set storage makes
/// adding and removing it cheap (see the archetype section of the chapter).
#[derive(Component)]
#[component(storage = "SparseSet")]
struct QualityHold;
// ANCHOR_END: part_components

// ANCHOR: resource
/// Line-wide data that exists exactly once: a resource (Chapter 5).
#[derive(Resource)]
struct LineInfo {
    name: &'static str,
    shift: u32,
}
// ANCHOR_END: resource

fn main() {
    // ANCHOR: new_world
    let mut world = World::new();
    println!("A fresh world holds {} entity", world.entity_count());
    // ANCHOR_END: new_world

    // ANCHOR: spawn_stations
    // A tuple of components is a bundle: all of them are inserted at once.
    let press = world
        .spawn((Station, Name::new("Press"), CycleTime(4.0)))
        .id();
    let drill = world
        .spawn((Station, Name::new("Drill"), CycleTime(6.5)))
        .id();
    // Values given explicitly win over the defaults of required components.
    let paint = world
        .spawn((
            Station,
            Name::new("Paint"),
            CycleTime(9.0),
            OperatingState::Down,
        ))
        .id();
    println!("Spawned stations {press}, {drill}, {paint}");
    println!(
        "  press: index {}, generation {}",
        press.index(),
        press.generation()
    );
    // ANCHOR_END: spawn_stations

    // ANCHOR: read_components
    // `entity` returns an `EntityRef`: read-only access to one entity.
    let press_ref = world.entity(press);
    println!(
        "  press has {:?} and {:?} (added by #[require])",
        press_ref.get::<OperatingState>().unwrap(),
        press_ref.get::<PartCounter>().unwrap()
    );
    // `World::get` is a shortcut for a single component.
    println!(
        "  paint is {:?}",
        world.get::<OperatingState>(paint).unwrap()
    );
    // ANCHOR_END: read_components

    // ANCHOR: spawn_parts
    let parts: Vec<Entity> = (1001..=1005)
        .map(|serial| {
            world
                .spawn((Part, SerialNumber(serial), AtStation(press)))
                .id()
        })
        .collect();
    println!("Spawned {} parts at the press", parts.len());
    // ANCHOR_END: spawn_parts

    // ANCHOR: mutate
    // `get_mut` returns `Mut<T>`, a smart pointer that also records the change.
    if let Some(mut state) = world.get_mut::<OperatingState>(press) {
        *state = OperatingState::Running;
    }
    // `entity_mut` returns an `EntityWorldMut`: read, write and reshape one entity.
    let mut drill_mut = world.entity_mut(drill);
    drill_mut.get_mut::<PartCounter>().unwrap().good += 12;
    drill_mut.insert(OperatingState::Running); // replaces the old value
    // Two parts move on to the drill: inserting an existing component overwrites it.
    for &part in &parts[..2] {
        world.entity_mut(part).insert(AtStation(drill));
    }
    // ANCHOR_END: mutate

    // ANCHOR: query_stations
    // A query reads many entities at once. `QueryState` caches which archetypes match.
    let mut stations =
        world.query::<(&Name, &CycleTime, &OperatingState, &PartCounter)>();
    println!("Stations:");
    for (name, cycle, state, counter) in stations.iter(&world) {
        let state = format!("{state:?}");
        println!(
            "  {name:<6} cycle {:>4.1} s  {state:<8} good {:>2} scrap {}",
            cycle.0, counter.good, counter.scrap
        );
    }
    // ANCHOR_END: query_stations

    // ANCHOR: query_parts
    // Flag one part. `QualityHold` lives in a sparse set, so this is cheap.
    world.entity_mut(parts[2]).insert(QualityHold);

    // `query_filtered` adds a filter; `Has<T>` reports presence without fetching data.
    let mut waiting = world
        .query_filtered::<(&SerialNumber, &AtStation, Has<QualityHold>), With<Part>>();
    println!("Parts:");
    for (serial, at, on_hold) in waiting.iter(&world) {
        let station = world.get::<Name>(at.0).unwrap();
        let hold = if on_hold { "  [quality hold]" } else { "" };
        println!("  #{} at {station}{hold}", serial.0);
    }
    // ANCHOR_END: query_parts

    // ANCHOR: despawn
    // The held part is scrapped: count it and remove the entity entirely.
    let scrapped = parts[2];
    world.get_mut::<PartCounter>(press).unwrap().scrap += 1;
    world.despawn(scrapped);
    match world.get_entity(scrapped) {
        Ok(_) => println!("still there?"),
        Err(error) => println!("Looking up {scrapped} after despawn:\n  {error}"),
    }
    // ANCHOR_END: despawn

    // ANCHOR: recycle
    // Freed indices are recycled in batches. After a busy shift in which 200 parts
    // came and went, a new part reuses an old index with a newer generation.
    for serial in 3000..3200 {
        let part = world.spawn((Part, SerialNumber(serial))).id();
        world.despawn(part);
    }
    let replacement = world
        .spawn((Part, SerialNumber(1006), AtStation(press)))
        .id();
    println!("Replacement part is {replacement}");
    // ANCHOR_END: recycle

    // ANCHOR: immutable
    // `world.get_mut::<SerialNumber>(..)` would not compile: the component is
    // immutable. To correct a serial number, replace the whole value.
    world.entity_mut(replacement).insert(SerialNumber(2006));
    println!(
        "Re-stamped: {:?}",
        world.get::<SerialNumber>(replacement).unwrap()
    );
    // ANCHOR_END: immutable

    // ANCHOR: take
    // The first part is shipped: `take` removes a component and hands it back.
    let last_stop = world.entity_mut(parts[0]).take::<AtStation>();
    let last_name = world.get::<Name>(last_stop.unwrap().0).unwrap();
    println!("Shipped #1001, last seen at {last_name}");
    // `remove` drops components without returning them (missing ones are ignored).
    world
        .entity_mut(parts[0])
        .remove::<(AtStation, QualityHold)>();
    // ANCHOR_END: take

    // ANCHOR: disabled
    // Paint goes into maintenance: `Disabled` hides it from ordinary queries.
    world.entity_mut(paint).insert(Disabled);
    let mut all_stations = world.query_filtered::<&Name, With<Station>>();
    let visible: Vec<&str> = all_stations.iter(&world).map(Name::as_str).collect();
    println!("Visible stations while paint is disabled: {visible:?}");
    // The entity still exists and can be reached directly or by asking for it.
    let mut disabled = world.query_filtered::<&Name, With<Disabled>>();
    let hidden: Vec<&str> = disabled.iter(&world).map(Name::as_str).collect();
    println!(
        "Disabled: {hidden:?}, still readable: {:?}",
        world.get::<CycleTime>(paint).unwrap()
    );
    world.entity_mut(paint).remove::<Disabled>();
    println!(
        "After re-enabling: {} stations",
        all_stations.iter(&world).count()
    );
    // ANCHOR_END: disabled

    // ANCHOR: resources
    world.insert_resource(LineInfo {
        name: "Line 1",
        shift: 1,
    });
    world.resource_mut::<LineInfo>().shift += 1;
    let info = world.resource::<LineInfo>();
    println!("{} is on shift {}", info.name, info.shift);
    // Since Bevy 0.19 a resource is stored on its own entity.
    let holder = world.resource_entity::<LineInfo>().unwrap();
    println!(
        "LineInfo lives on entity {holder}; the world now holds {} entities",
        world.entity_count()
    );
    // ANCHOR_END: resources
}
