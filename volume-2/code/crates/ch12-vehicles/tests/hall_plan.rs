//! The hall's track network as the chapter describes it: every junction has
//! a waiting point before it, the loop runs one way, and every job a
//! dispatcher hands out has a route.

use std::collections::HashSet;

use bevy::ecs::system::RunSystemOnce;
use bevy::prelude::*;
use ch12_vehicles::corridor::corridor_plan;
use ch12_vehicles::hall::{
    self, DROP, HallNodes, JUNCTION_D, JUNCTION_K, JUNCTION_P, PARKING, PICKUP,
};
use twin2_physics::vehicles::track::{TrackGraph, TrackPlan, rebuild_track_graph};

/// Every segment of a plan, from and to: a lane driven both ways is two.
fn segments(plan: &TrackPlan) -> Vec<(&'static str, &'static str)> {
    plan.lanes
        .iter()
        .flat_map(|&(from, to, _, both_ways)| {
            let back = both_ways.then_some((to, from));
            std::iter::once((from, to)).chain(back)
        })
        .collect()
}

fn waits(plan: &TrackPlan, name: &str) -> bool {
    plan.nodes.iter().find(|(n, ..)| *n == name).unwrap().2
}

/// Names are unique, and every lane joins two of them.
fn assert_well_formed(plan: &TrackPlan) {
    let names: HashSet<_> = plan.nodes.iter().map(|(name, ..)| *name).collect();
    assert_eq!(names.len(), plan.nodes.len(), "a name used twice");
    for (from, to) in segments(plan) {
        assert!(names.contains(from) && names.contains(to), "{from}-{to}");
    }
}

#[test]
fn the_plans_are_well_formed() {
    assert_well_formed(&hall::plan());
    assert_well_formed(&corridor_plan());
}

#[test]
fn every_junction_has_a_waiting_point_before_it() {
    let plan = hall::plan();
    for (from, to) in segments(&plan) {
        if !waits(&plan, to) {
            assert!(waits(&plan, from), "{from} before the junction {to}");
        }
    }
    // The junctions are the places where a vehicle may not wait.
    for junction in JUNCTION_K.iter().chain(&JUNCTION_D).chain(&JUNCTION_P) {
        assert!(!waits(&plan, junction), "{junction}");
    }
    for dock in PARKING.iter().chain(&DROP).chain(&PICKUP) {
        assert!(waits(&plan, dock), "{dock}");
    }
}

/// The hall's network, spawned, with its routing cache built.
fn hall_graph() -> (World, HallNodes) {
    let mut world = World::new();
    world.init_resource::<TrackGraph>();
    let nodes = HallNodes(hall::plan().spawn(&mut world.commands()));
    world.flush();
    world.run_system_once(rebuild_track_graph).unwrap();
    (world, nodes)
}

fn route(
    world: &World,
    nodes: &HallNodes,
    from: &str,
    to: &str,
) -> Option<Vec<Entity>> {
    let graph = world.resource::<TrackGraph>();
    let (_, legs) = graph.route(nodes.get(from), nodes.get(to))?;
    Some(legs.iter().map(|leg| leg.to).collect())
}

#[test]
fn the_cache_holds_every_node_and_segment() {
    let (world, _) = hall_graph();
    let plan = hall::plan();
    let size = world.resource::<TrackGraph>().size();
    assert_eq!(size, (plan.nodes.len(), segments(&plan).len()));
    assert_eq!(size, (42, 54));
}

#[test]
fn every_job_has_a_route() {
    let (world, nodes) = hall_graph();
    // Parked or done, a vehicle goes to a pickup; loaded, to a drop dock;
    // then to the next pickup, or to park.
    let legs = [
        (&PARKING[..], &PICKUP[..]),
        (&PICKUP[..], &DROP[..]),
        (&DROP[..], &PICKUP[..]),
        (&DROP[..], &PARKING[..]),
    ];
    for (starts, goals) in legs {
        for from in starts {
            for to in goals {
                assert!(route(&world, &nodes, from, to).is_some(), "{from} to {to}");
            }
        }
    }
}

#[test]
fn the_loop_runs_one_way() {
    let (world, nodes) = hall_graph();
    let names = |route: Vec<Entity>| -> Vec<&'static str> {
        route
            .into_iter()
            .map(|e| nodes.0.iter().find(|(_, n)| *n == e).unwrap().0)
            .collect()
    };
    // Forward, the next parking place: out of the spur, along the aisle and
    // into the next spur.
    let next = names(route(&world, &nodes, "K1", "K2").unwrap());
    assert_eq!(next, ["JK1", "WK2", "JK2", "K2"]);
    // Back to the one behind: round the loop, at least by the cross aisle
    // and the top, past the corners C4 and C1.
    let back = names(route(&world, &nodes, "K2", "K1").unwrap());
    assert!(back.len() > 10, "{back:?}");
    for node in ["JXB", "WXN", "JXT", "C4", "C1", "JK1", "K1"] {
        assert!(back.contains(&node), "{back:?}");
    }
}
