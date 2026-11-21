// harness: headless
//! The built-in parent/child hierarchy, explored with the raw `World` API.
//!
//! Demonstrates: `ChildOf`/`Children` mirroring each other, re-parenting,
//! detaching, ordering children, `children!` and `with_children`, recursive
//! despawn, and `iter_ancestors`/`iter_descendants` on a `Query`.
//!
//! Run with: `cargo run --example ch08_hierarchy_basics`

use std::collections::HashMap;

use bevy::ecs::system::RunSystemOnce;
use bevy::prelude::*;

/// Names of an entity's children, or "-" if it has no `Children` component.
fn children_of(world: &World, parent: Entity) -> String {
    match world.get::<Children>(parent) {
        Some(children) => children
            .iter()
            .map(|c| world.get::<Name>(c).unwrap().as_str())
            .collect::<Vec<_>>()
            .join(", "),
        None => "-".to_string(),
    }
}

fn main() {
    let mut world = World::new();

    // ANCHOR: mirror
    let line = world.spawn(Name::new("Line 1")).id();
    let press = world.spawn((Name::new("Press"), ChildOf(line))).id();
    let oven = world.spawn((Name::new("Oven"), ChildOf(line))).id();
    // The hooks of ChildOf have already filled in the parent's Children.
    println!("Line 1 children: {}", children_of(&world, line));

    // Re-parenting is just inserting a new ChildOf value.
    let line2 = world.spawn(Name::new("Line 2")).id();
    world.entity_mut(oven).insert(ChildOf(line2));
    println!("after re-parenting the oven:");
    println!("  Line 1: {}", children_of(&world, line));
    println!("  Line 2: {}", children_of(&world, line2));

    // Removing the last ChildOf removes the (now empty) Children component.
    world.entity_mut(press).remove::<ChildOf>();
    println!(
        "after detaching the press, Line 1: {}",
        children_of(&world, line)
    );
    // ANCHOR_END: mirror

    // ANCHOR: spawn_apis
    // Declarative: a parent and its children in one bundle.
    let cell = world
        .spawn((
            Name::new("Cell A"),
            children![
                Name::new("Robot"),
                (Name::new("Fixture"), children![Name::new("Clamp")]),
            ],
        ))
        .id();
    // Imperative: a closure that receives a spawner bound to the parent.
    world.entity_mut(cell).with_children(|cell| {
        for name in ["Camera", "Light curtain"] {
            cell.spawn(Name::new(name));
        }
    });
    // Existing entities can be attached at a given position.
    world.entity_mut(cell).insert_children(0, &[press]);
    println!("Cell A children: {}", children_of(&world, cell));

    // Children is ordered and can be sorted in place (membership is untouched).
    let names: HashMap<Entity, String> = world
        .query::<(Entity, &Name)>()
        .iter(&world)
        .map(|(entity, name)| (entity, name.to_string()))
        .collect();
    let mut children = world.get_mut::<Children>(cell).unwrap();
    children.sort_by_cached_key(|entity| names[entity].clone());
    println!("sorted by name:  {}", children_of(&world, cell));
    // ANCHOR_END: spawn_apis

    // ANCHOR: traversal
    let clamp = world
        .run_system_once(|names: Query<(Entity, &Name)>| {
            names.iter().find(|(_, n)| n.as_str() == "Clamp").unwrap().0
        })
        .unwrap();
    world
        .run_system_once(
            move |parents: Query<&ChildOf>,
                  children: Query<&Children>,
                  names: Query<&Name>| {
                let name = |e: Entity| names.get(e).unwrap().as_str();
                let up: Vec<_> = parents.iter_ancestors(clamp).map(name).collect();
                println!("ancestors of Clamp: {}", up.join(" <- "));
                let root = parents.root_ancestor(clamp);
                let down: Vec<_> = children.iter_descendants(root).map(name).collect();
                println!(
                    "descendants of {} (breadth-first): {}",
                    name(root),
                    down.join(", ")
                );
            },
        )
        .unwrap();
    // ANCHOR_END: traversal

    // ANCHOR: despawn
    let before = world.entity_count();
    world.entity_mut(cell).despawn();
    let after = world.entity_count();
    println!("despawning Cell A removed {} entities", before - after);
    // ANCHOR_END: despawn
}
