// harness: headless
//! Routing and traffic on a track network.
//!
//! 1. The hall's network: its routes from the `petgraph` cache, at the
//!    speed limits.
//! 2. One vehicle drives one of them: how long it really takes.
//! 3. The cross aisle closes: the cache is rebuilt, the route changes.
//! 4. Two vehicles meet head-on in a corridor, once reserving one segment
//!    at a time and once reserving to the next waiting point.
//!
//! Run with: `cargo run -p ch12-vehicles --example ch12_routes`

use bevy::prelude::*;
use ch12_vehicles::corridor::{self, Outcome, name_of};
use ch12_vehicles::hall::HallNodes;
use ch12_vehicles::{hall_3d, headless_app};
use twin2_physics::vehicles::follow::Route;
use twin2_physics::vehicles::track::{SegmentFrom, SegmentTo, TrackGraph};
use twin2_physics::vehicles::traffic::ReservePolicy;
use twin2_physics::vehicles::{AtNode, Vehicle, VehicleStats, send_to};

fn main() {
    println!("-- 1. routes through the hall, at the speed limits");
    let mut app = headless_app(ReservePolicy::ToWaitingPoint);
    hall_3d(&mut app, 1, None);
    app.finish();
    app.cleanup();
    // The first update starts the clocks; the second is the first step.
    app.update();
    app.update();
    let (nodes, segments) = app.world().resource::<TrackGraph>().size();
    println!("  network: {nodes} nodes, {segments} segments");
    for (from, to) in [("K1", "P1"), ("K1", "D3"), ("D3", "P2")] {
        print_route(app.world_mut(), from, to);
    }

    println!("-- 2. AGV1 drives from K1 to P1");
    send(app.world_mut(), "AGV1", "P1");
    let mut steps = 0;
    while !route_done(app.world_mut(), "AGV1") {
        app.update();
        steps += 1;
    }
    let stats = vehicle_stats(app.world_mut(), "AGV1");
    println!(
        "  arrived after {:.1} s, of which {:.1} s turning on the spot",
        f64::from(steps) / 64.0,
        stats.turning_s
    );

    println!("-- 3. the cross aisle closes");
    // ANCHOR: close_aisle
    let world = app.world_mut();
    let (from, to) = (node(world, "JXB"), node(world, "WXN"));
    let closed: Vec<Entity> = world
        .query::<(Entity, &SegmentFrom, &SegmentTo)>()
        .iter(world)
        .filter(|(_, a, b)| a.0 == from && b.0 == to)
        .map(|(entity, ..)| entity)
        .collect();
    for segment in closed {
        world.despawn(segment);
    }
    // ANCHOR_END: close_aisle
    let before = app.world().resource::<TrackGraph>().rebuilds;
    app.update();
    let graph = app.world().resource::<TrackGraph>();
    println!(
        "  cache rebuilt {} time(s); {} segments",
        graph.rebuilds - before,
        graph.size().1
    );
    print_route(app.world_mut(), "P1", "K1");
    print_route(app.world_mut(), "K1", "P1");

    println!("-- 4. head-on in a corridor");
    for policy in [ReservePolicy::NextSegment, ReservePolicy::ToWaitingPoint] {
        let label = match policy {
            ReservePolicy::NextSegment => "one segment at a time",
            ReservePolicy::ToWaitingPoint => "to the next waiting point",
        };
        println!("  reserving {label}:");
        match corridor::run(policy) {
            Outcome::Deadlock { after_s, waits } => {
                let names: Vec<&str> = waits.iter().map(|w| w.0.as_str()).collect();
                println!(
                    "    deadlock after {after_s:.1} s: {} wait for each other",
                    names.join(" and ")
                );
                // A vehicle that waits may still be driving to the end of
                // what it holds: it waits for the zone after that.
                for (vehicle, past, needs, holder) in waits {
                    println!(
                        "      {vehicle}, past {past}, needs {needs}, held by {holder}"
                    );
                }
            }
            Outcome::Arrived { after_s, waited_s } => {
                println!("    both arrived after {after_s:.1} s");
                for (vehicle, waited) in waited_s {
                    println!("      {vehicle} waited {waited:.1} s for track");
                }
            }
            Outcome::Undecided => {
                println!("    neither deadlocked nor arrived in a minute")
            }
        }
    }
}

fn node(world: &mut World, name: &str) -> Entity {
    world.resource::<HallNodes>().get(name)
}

fn print_route(world: &mut World, from: &str, to: &str) {
    let (a, b) = (node(world, from), node(world, to));
    let Some((time_s, legs)) = world.resource::<TrackGraph>().route(a, b) else {
        println!("  {from} to {to}: no way");
        return;
    };
    let length: f32 = legs.iter().map(|leg| leg.length()).sum();
    let mut names = vec![from.to_string()];
    for leg in &legs {
        names.push(name_of(world, leg.to));
    }
    println!(
        "  {from} to {to}: {:.1} m, {:.1} s at the limits, {} segments",
        length,
        time_s,
        legs.len()
    );
    println!("    {}", names.join(" "));
}

fn vehicle(world: &mut World, name: &str) -> Entity {
    world
        .query::<(Entity, &Name, &Vehicle)>()
        .iter(world)
        .find(|(_, n, _)| n.as_str() == name)
        .unwrap()
        .0
}

fn send(world: &mut World, name: &str, to: &str) {
    let (v, goal) = (vehicle(world, name), node(world, to));
    let graph = world.remove_resource::<TrackGraph>().unwrap();
    let at = *world.get::<AtNode>(v).unwrap();
    let mut route = world.get_mut::<Route>(v).unwrap();
    send_to(&graph, &mut route, &at, goal).expect("a way");
    world.insert_resource(graph);
}

fn route_done(world: &mut World, name: &str) -> bool {
    let v = vehicle(world, name);
    world.get::<Route>(v).unwrap().is_done()
}

fn vehicle_stats(world: &mut World, name: &str) -> VehicleStats {
    let v = vehicle(world, name);
    *world.get::<VehicleStats>(v).unwrap()
}
