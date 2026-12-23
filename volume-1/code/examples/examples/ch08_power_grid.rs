// harness: headless
//! A small electrical distribution grid modeled with relationships.
//!
//! Demonstrates: `ChildOf`/`Children`, `children!`/`related!`, related spawners,
//! a custom one-to-many relationship (`PoweredBy`/`Powers`), traversal helpers on
//! `Query`, many-to-many links through edge entities, despawn cascades
//! (`linked_spawn`) and component hooks that maintain a unique index.
//!
//! Run with: `cargo run --example ch08_power_grid`

use std::collections::HashMap;

use bevy::ecs::lifecycle::HookContext;
use bevy::ecs::system::RunSystemOnce;
use bevy::ecs::world::DeferredWorld;
use bevy::prelude::*;

// ANCHOR: grid_components
/// Kind markers: every grid asset carries exactly one of these.
#[derive(Component)]
struct Substation;

#[derive(Component)]
struct Feeder;

/// A customer connection with its present demand.
#[derive(Component)]
struct Consumer {
    load_kw: f32,
}

/// A measurement device. Sensors are *owned* by an asset: they are its children.
#[derive(Component)]
struct Sensor;

/// The protection of this asset has tripped.
#[derive(Component)]
struct Faulted;

/// This asset currently has no supply.
#[derive(Component)]
struct Deenergized;
// ANCHOR_END: grid_components

// ANCHOR: supply_relationship
/// "I am supplied by that asset." Lives on the downstream entity and is the
/// source of truth: to re-route power you insert a new `PoweredBy`.
#[derive(Component, Debug)]
#[relationship(relationship_target = Powers)]
struct PoweredBy(Entity);

/// "These assets are supplied by me." Maintained by Bevy's hooks; the field
/// is private so nobody can edit the list by hand.
#[derive(Component, Debug)]
#[relationship_target(relationship = PoweredBy)]
struct Powers(Vec<Entity>);
// ANCHOR_END: supply_relationship

// ANCHOR: tie_lines
/// An edge entity: a tie line between two substations. The edge carries its
/// own data (capacity) and points at both ends through two relationships.
#[derive(Component)]
struct TieLine {
    capacity_kw: f32,
}

#[derive(Component)]
#[relationship(relationship_target = LinesOut)]
struct LineFrom(Entity);

/// `linked_spawn`: despawning a substation also despawns its tie lines,
/// because an edge with a missing endpoint is meaningless.
#[derive(Component)]
#[relationship_target(relationship = LineFrom, linked_spawn)]
struct LinesOut(Vec<Entity>);

#[derive(Component)]
#[relationship(relationship_target = LinesIn)]
struct LineTo(Entity);

#[derive(Component)]
#[relationship_target(relationship = LineTo, linked_spawn)]
struct LinesIn(Vec<Entity>);
// ANCHOR_END: tie_lines

// ANCHOR: asset_tag
/// A unique asset identifier, like a UNIQUE column in a database table.
/// Immutable: the only way to change it is to insert a new value, and that
/// always runs the hooks, so the index below can never go stale.
#[derive(Component, Debug)]
#[component(immutable, on_insert = register_tag, on_discard = unregister_tag)]
struct AssetTag(&'static str);

/// The "index": tag -> entity, maintained exclusively by the hooks.
#[derive(Resource, Default)]
struct AssetRegistry(HashMap<&'static str, Entity>);

fn register_tag(mut world: DeferredWorld, ctx: HookContext) {
    let tag = world.get::<AssetTag>(ctx.entity).unwrap().0;
    let owner = world.resource::<AssetRegistry>().0.get(tag).copied();
    match owner {
        Some(owner) if owner != ctx.entity => {
            // Reject the duplicate. Hooks cannot change the world's structure
            // directly, but they can queue commands.
            let name = world.get::<Name>(ctx.entity).map_or("?", Name::as_str);
            println!("  rejected duplicate tag {tag} on '{name}'");
            world.commands().entity(ctx.entity).remove::<AssetTag>();
        }
        _ => {
            world
                .resource_mut::<AssetRegistry>()
                .0
                .insert(tag, ctx.entity);
        }
    }
}

fn unregister_tag(mut world: DeferredWorld, ctx: HookContext) {
    let tag = world.get::<AssetTag>(ctx.entity).unwrap().0;
    let mut registry = world.resource_mut::<AssetRegistry>();
    // Only remove the entry we own: a rejected duplicate being discarded
    // must not unregister the original holder of the tag.
    if registry.0.get(tag) == Some(&ctx.entity) {
        registry.0.remove(tag);
    }
}
// ANCHOR_END: asset_tag

// ANCHOR: bundles
fn feeder(tag: &'static str) -> impl Bundle {
    (
        Feeder,
        Name::new(tag),
        AssetTag(tag),
        // Every feeder owns a current sensor (ChildOf/Children).
        children![(Sensor, Name::new("current"))],
    )
}

fn consumer(name: &'static str, tag: &'static str, load_kw: f32) -> impl Bundle {
    (Consumer { load_kw }, Name::new(name), AssetTag(tag))
}
// ANCHOR_END: bundles

const SOUTH_CONSUMERS: &[(&str, &str, f32)] =
    &[("Laundry", "C-201", 60.0), ("Depot", "C-202", 150.0)];

// ANCHOR: build_grid
fn build_grid(mut commands: Commands) {
    // Declarative: the whole North subtree in a single spawn.
    let north = commands
        .spawn((
            Substation,
            Name::new("SS North"),
            AssetTag("SS-N"),
            children![(Sensor, Name::new("bus voltage"))],
            related!(Powers[
                (
                    feeder("F-N1"),
                    related!(Powers[
                        consumer("Bakery", "C-101", 40.0),
                        consumer("School", "C-102", 120.0),
                    ]),
                ),
                (
                    feeder("F-N2"),
                    related!(Powers[consumer("Clinic", "C-103", 80.0)]),
                ),
            ]),
        ))
        .id();

    // Data-driven: South's consumers come from a table, spawned in a loop.
    let south = commands
        .spawn((Substation, Name::new("SS South"), AssetTag("SS-S")))
        .with_related_entities::<PoweredBy>(|feeders| {
            feeders
                .spawn(feeder("F-S1"))
                .with_related_entities::<PoweredBy>(|consumers| {
                    for &(name, tag, kw) in SOUTH_CONSUMERS {
                        consumers.spawn(consumer(name, tag, kw));
                    }
                });
        })
        .id();

    // Many-to-many: an edge entity with two relationships.
    commands.spawn((
        TieLine { capacity_kw: 500.0 },
        Name::new("TL-1"),
        LineFrom(north),
        LineTo(south),
    ));
}
// ANCHOR_END: build_grid

// ANCHOR: print_grid
fn print_grid(
    substations: Query<(Entity, &Name), With<Substation>>,
    powers: Query<&Powers>,
    supplied_by: Query<&PoweredBy>,
    assets: Query<(
        &Name,
        Option<&Consumer>,
        Has<Deenergized>,
        Option<&Children>,
    )>,
    sensors: Query<&Name, With<Sensor>>,
) {
    let line = |entity: Entity, depth: usize| {
        let (name, consumer, dead, children) = assets.get(entity).unwrap();
        let load = consumer.map_or(String::new(), |c| format!(" {:.0} kW", c.load_kw));
        let state = if dead { " (de-energized)" } else { "" };
        // Children of a grid asset are its sensors.
        let owned: Vec<&str> = children
            .into_iter()
            .flatten()
            .filter_map(|&child| sensors.get(child).ok().map(Name::as_str))
            .collect();
        let owned = if owned.is_empty() {
            String::new()
        } else {
            format!("  [sensors: {}]", owned.join(", "))
        };
        println!("{}{name}{load}{state}{owned}", "  ".repeat(depth + 1));
    };

    let mut roots: Vec<_> = substations.iter().collect();
    roots.sort_by_key(|(_, name)| name.as_str());
    for (root, _) in roots {
        line(root, 0);
        // Depth-first walk down the supply tree...
        for node in powers.iter_descendants_depth_first(root) {
            // ...and the depth is simply the number of ancestors.
            line(node, supplied_by.iter_ancestors(node).count());
        }
    }
}
// ANCHOR_END: print_grid

// ANCHOR: supply_path
fn print_supply_path(
    In(customer): In<&'static str>,
    registry: Res<AssetRegistry>,
    supplied_by: Query<&PoweredBy>,
    names: Query<&Name>,
) {
    let entity = registry.0[customer];
    let path: Vec<&str> = std::iter::once(entity)
        .chain(supplied_by.iter_ancestors(entity))
        .map(|e| names.get(e).unwrap().as_str())
        .collect();
    let root = names.get(supplied_by.root_ancestor(entity)).unwrap();
    println!("  {}   (root: {root})", path.join(" <- "));
}
// ANCHOR_END: supply_path

fn trip(
    In(tag): In<&'static str>,
    registry: Res<AssetRegistry>,
    mut commands: Commands,
) {
    commands.entity(registry.0[tag]).insert(Faulted);
}

// ANCHOR: propagate_outage
fn propagate_outage(
    faulted: Query<(Entity, &Name), With<Faulted>>,
    powers: Query<&Powers>,
    assets: Query<(&Name, Option<&Consumer>)>,
    mut commands: Commands,
) {
    for (source, source_name) in &faulted {
        let mut affected = Vec::new();
        let mut lost_kw = 0.0;
        // Breadth-first: feeders first, then their consumers.
        for downstream in powers.iter_descendants(source) {
            commands.entity(downstream).insert(Deenergized);
            let (name, consumer) = assets.get(downstream).unwrap();
            affected.push(name.as_str());
            lost_kw += consumer.map_or(0.0, |c| c.load_kw);
        }
        println!("  {source_name} tripped; lost: {}", affected.join(", "));
        println!("  load not served: {lost_kw:.0} kW");
    }
}
// ANCHOR_END: propagate_outage

// ANCHOR: restore
fn restore_via_tie_lines(
    faulted: Query<(Entity, Option<&LinesOut>, Option<&LinesIn>), With<Faulted>>,
    lines: Query<(&Name, &TieLine, &LineFrom, &LineTo)>,
    healthy: Query<&Name, (With<Substation>, Without<Faulted>)>,
    powers: Query<&Powers>,
    consumers: Query<&Consumer>,
    mut commands: Commands,
) {
    for (failed, out, inc) in &faulted {
        // A substation that supplies nothing (any more) has nothing to move.
        let Ok(supplied) = powers.get(failed) else {
            continue;
        };
        let feeders: Vec<Entity> = supplied.iter().collect();
        let load: f32 = feeders
            .iter()
            .flat_map(|&f| powers.iter_descendants(f))
            .filter_map(|e| consumers.get(e).ok())
            .map(|c| c.load_kw)
            .sum();
        // Walk the edges: every tie line touching the failed substation.
        let edges = out.into_iter().flat_map(LinesOut::iter);
        let edges = edges.chain(inc.into_iter().flat_map(LinesIn::iter));
        for edge in edges {
            let (line, tie, from, to) = lines.get(edge).unwrap();
            let other = if from.0 == failed { to.0 } else { from.0 };
            let Ok(other_name) = healthy.get(other) else {
                continue;
            };
            if load > tie.capacity_kw {
                continue;
            }
            println!(
                "  {line}: moving {} feeders ({load:.0} of {:.0} kW) to {other_name}",
                feeders.len(),
                tie.capacity_kw
            );
            // Re-parenting is just inserting a new relationship value;
            // both `Powers` lists are updated by the hooks.
            commands.entity(other).add_related::<PoweredBy>(&feeders);
            for feeder in feeders {
                commands
                    .entity(feeder)
                    .remove_recursive::<Powers, Deenergized>();
            }
            break;
        }
    }
}
// ANCHOR_END: restore

// ANCHOR: decommission
fn decommission(
    In(tag): In<&'static str>,
    registry: Res<AssetRegistry>,
    children: Query<&Children>,
    mut commands: Commands,
) {
    let feeder = registry.0[tag];
    let owned = children.get(feeder).map_or(0, Children::len);
    println!("  despawning {tag} (owns {owned} sensor)");
    // Children (linked_spawn) are despawned with it; the consumers it
    // powers only lose their `PoweredBy` component.
    commands.entity(feeder).despawn();
}
// ANCHOR_END: decommission

// ANCHOR: inventory
fn print_inventory(
    unsupplied: Query<&Name, (With<Consumer>, Without<PoweredBy>)>,
    sensors: Query<(), With<Sensor>>,
    registry: Res<AssetRegistry>,
) {
    for name in &unsupplied {
        println!("  unsupplied consumer: {name}");
    }
    println!(
        "  sensors in world: {}, tags in registry: {}",
        sensors.iter().count(),
        registry.0.len()
    );
}
// ANCHOR_END: inventory

fn main() {
    let mut world = World::new();
    world.init_resource::<AssetRegistry>();

    println!("== Grid as built ==");
    world.run_system_once(build_grid).unwrap();
    world.run_system_once(print_grid).unwrap();
    world.run_system_once(print_inventory).unwrap();

    println!("\n== Supply path of a consumer ==");
    world
        .run_system_once_with(print_supply_path, "C-103")
        .unwrap();

    println!("\n== Fault at SS North ==");
    world.run_system_once_with(trip, "SS-N").unwrap();
    world.run_system_once(propagate_outage).unwrap();

    println!("\n== Restoration over tie lines ==");
    world.run_system_once(restore_via_tie_lines).unwrap();
    world.run_system_once(print_grid).unwrap();

    println!("\n== Decommission feeder F-N2 ==");
    world.run_system_once_with(decommission, "F-N2").unwrap();
    world.run_system_once(print_inventory).unwrap();

    // ANCHOR: invariants
    println!("\n== Invariants ==");
    // A duplicate tag is rejected by the hook.
    let annex = world
        .spawn((
            Consumer { load_kw: 5.0 },
            Name::new("Bakery annex"),
            AssetTag("C-101"),
        ))
        .id();
    println!(
        "  annex keeps its tag: {}",
        world.entity(annex).contains::<AssetTag>()
    );

    // By default a relationship may not point at its own entity.
    let loopback = world.spawn((Feeder, Name::new("F-X"))).id();
    world.entity_mut(loopback).insert(PoweredBy(loopback));
    let kept = world.entity(loopback).contains::<PoweredBy>();
    println!("  self-referential PoweredBy kept: {kept}");
    // ANCHOR_END: invariants
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grid() -> World {
        let mut world = World::new();
        world.init_resource::<AssetRegistry>();
        world.run_system_once(build_grid).unwrap();
        world
    }

    fn tagged(world: &World, tag: &str) -> Entity {
        world.resource::<AssetRegistry>().0[tag]
    }

    fn deenergized(world: &mut World) -> Vec<String> {
        let mut query = world.query_filtered::<&Name, With<Deenergized>>();
        let mut names: Vec<String> = query.iter(world).map(Name::to_string).collect();
        names.sort();
        names
    }

    #[test]
    fn the_registry_rejects_duplicates_and_forgets_despawned_assets() {
        let mut world = grid();
        let bakery = tagged(&world, "C-101");
        let annex = world.spawn((Name::new("annex"), AssetTag("C-101"))).id();
        assert!(!world.entity(annex).contains::<AssetTag>());
        assert_eq!(tagged(&world, "C-101"), bakery);

        world.despawn(bakery);
        assert!(!world.resource::<AssetRegistry>().0.contains_key("C-101"));
    }

    #[test]
    fn a_fault_deenergizes_everything_downstream_and_nothing_else() {
        let mut world = grid();
        world.run_system_once_with(trip, "SS-N").unwrap();
        world.run_system_once(propagate_outage).unwrap();
        let expected = ["Bakery", "Clinic", "F-N1", "F-N2", "School"];
        assert_eq!(deenergized(&mut world), expected);
    }

    #[test]
    fn the_tie_line_moves_the_feeders_to_the_healthy_substation() {
        let mut world = grid();
        world.run_system_once_with(trip, "SS-N").unwrap();
        world.run_system_once(propagate_outage).unwrap();
        world.run_system_once(restore_via_tie_lines).unwrap();

        assert!(deenergized(&mut world).is_empty());
        let (south, clinic) = (tagged(&world, "SS-S"), tagged(&world, "C-103"));
        let root = world
            .run_system_once(move |supplied_by: Query<&PoweredBy>| {
                supplied_by.root_ancestor(clinic)
            })
            .unwrap();
        assert_eq!(root, south);
        assert!(world.get::<Powers>(tagged(&world, "SS-N")).is_none());
    }

    /// Trips SS North, then runs the restoration `restorations` times.
    fn fault_and_restore(world: &mut World, restorations: usize) {
        world.run_system_once_with(trip, "SS-N").unwrap();
        world.run_system_once(propagate_outage).unwrap();
        for _ in 0..restorations {
            world.run_system_once(restore_via_tie_lines).unwrap();
        }
    }

    #[test]
    fn restoring_again_after_the_move_changes_nothing() {
        let mut world = grid();
        // SS North stays faulted, but it no longer supplies anything.
        fault_and_restore(&mut world, 2);
        let south = world.get::<Powers>(tagged(&world, "SS-S")).unwrap();
        assert_eq!(south.len(), 3);
        assert!(deenergized(&mut world).is_empty());
    }

    #[test]
    fn a_tie_line_too_weak_for_the_load_moves_nothing() {
        let mut world = grid();
        // North's feeders carry 240 kW.
        let mut lines = world.query::<&mut TieLine>();
        lines.single_mut(&mut world).unwrap().capacity_kw = 200.0;
        fault_and_restore(&mut world, 1);
        assert_eq!(deenergized(&mut world).len(), 5);
        let north = world.get::<Powers>(tagged(&world, "SS-N")).unwrap();
        assert_eq!(north.len(), 2);
    }
}
