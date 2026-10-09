//! Structural changes: spawning, and moving entities between archetypes.

use bevy::prelude::*;

use crate::{PARTICLES, median_ms, median_system_ms, particle, row, time};

// ANCHOR: churn_types
/// Which particles to flag: every tenth one, a different tenth each frame.
#[derive(Component)]
struct Id(u32);

/// Option A: the flag is *data* inside a component that is always present.
#[derive(Component, PartialEq)]
enum Phase {
    Moving,
    Resting,
}

/// Option B: the flag is the *presence* of a marker in table storage.
#[derive(Component, Default)]
struct RestingTable;

/// Option C: the same marker, stored in a sparse set.
#[derive(Component, Default)]
#[component(storage = "SparseSet")]
struct RestingSparse;
// ANCHOR_END: churn_types

// ANCHOR: churn_systems
fn selected(id: &Id, frame: u32) -> bool {
    id.0 % 10 == frame % 10
}

fn toggle_enum(mut frame: Local<u32>, mut particles: Query<(&Id, &mut Phase)>) {
    *frame += 1;
    for (id, mut phase) in &mut particles {
        if selected(id, *frame) {
            *phase = if *phase == Phase::Moving {
                Phase::Resting
            } else {
                Phase::Moving
            };
        }
    }
}

/// Generic over the marker type, so one system serves both storages.
fn toggle_marker<M: Component + Default>(
    mut frame: Local<u32>,
    mut commands: Commands,
    particles: Query<(Entity, &Id, Has<M>)>,
) {
    *frame += 1;
    for (entity, id, resting) in &particles {
        if selected(id, *frame) {
            if resting {
                commands.entity(entity).remove::<M>();
            } else {
                commands.entity(entity).insert(M::default());
            }
        }
    }
}
// ANCHOR_END: churn_systems

fn world_with_flags() -> World {
    let mut world = World::new();
    world.spawn_batch(
        (0..PARTICLES).map(|i| (particle(i), Id(i as u32), Phase::Moving)),
    );
    world
}

pub fn run() {
    println!();
    println!("2. Structural changes ({PARTICLES} entities)");

    // ANCHOR: spawn_bench
    let one_by_one = median_ms(|| {
        let mut world = World::new();
        time(|| {
            for i in 0..PARTICLES {
                world.spawn(particle(i));
            }
            world // returned, so it is dropped after the clock stopped
        })
    });
    let batched = median_ms(|| {
        let mut world = World::new();
        time(|| {
            world.spawn_batch((0..PARTICLES).map(particle));
            world
        })
    });
    // ANCHOR_END: spawn_bench
    row("spawn, one entity at a time", one_by_one);
    row("spawn_batch", batched);

    let mut world = world_with_flags();
    let ms = median_system_ms(&mut world, toggle_enum);
    row("flag 10% per frame: enum field", ms);
    print_storage(&world);

    let mut world = world_with_flags();
    let ms = median_system_ms(&mut world, toggle_marker::<RestingTable>);
    row("flag 10% per frame: table marker", ms);
    print_storage(&world);

    let mut world = world_with_flags();
    let ms = median_system_ms(&mut world, toggle_marker::<RestingSparse>);
    row("flag 10% per frame: sparse-set marker", ms);
    print_storage(&world);
}

// ANCHOR: storage_stats
/// How fragmented are the particles? Counts the non-empty archetypes and
/// the distinct tables that hold entities with an `Id`.
fn print_storage(world: &World) {
    let id = world.component_id::<Id>().expect("Id is registered");
    let mut archetypes = 0;
    let mut tables = Vec::new();
    for archetype in world.archetypes().iter() {
        if !archetype.is_empty() && archetype.contains(id) {
            archetypes += 1;
            if !tables.contains(&archetype.table_id()) {
                tables.push(archetype.table_id());
            }
        }
    }
    println!(
        "    (particles in {archetypes} archetype(s), {} table(s))",
        tables.len()
    );
}
// ANCHOR_END: storage_stats
