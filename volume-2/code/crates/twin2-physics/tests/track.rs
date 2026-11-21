//! The track network and its traffic, without bodies (Volume 2, Chapter
//! 12): routing on the cache, when the cache is rebuilt, and reservations.

use std::collections::BTreeMap;

use bevy::ecs::system::RunSystemOnce;
use bevy::prelude::*;
use twin2_physics::vehicles::follow::Route;
use twin2_physics::vehicles::track::{
    SegmentFrom, SegmentTo, TrackGraph, TrackNode, TrackPlan, TrackSegment,
    rebuild_track_graph,
};
use twin2_physics::vehicles::traffic::{
    Holds, Reservations, ReservePolicy, WaitingFor, Zone, deadlocked,
};
use twin2_physics::vehicles::{
    AtNode, FloorPose, Vehicle, VehiclesPlugin, parked_at, send_to,
};

/// Spawns `plan` and returns a lookup of its nodes by name.
fn spawn(world: &mut World, plan: TrackPlan) -> impl Fn(&str) -> Entity + use<> {
    let nodes = world
        .run_system_once(move |mut commands: Commands| plan.spawn(&mut commands))
        .unwrap();
    move |name| nodes.iter().find(|(n, _)| *n == name).unwrap().1
}

/// A slow straight lane from A to C through B, and a fast detour by D whose
/// second half is one way.
fn detour() -> TrackPlan {
    TrackPlan {
        nodes: vec![
            ("A", Vec2::new(0.0, 0.0), true),
            ("B", Vec2::new(4.0, 0.0), false),
            ("C", Vec2::new(8.0, 0.0), true),
            ("D", Vec2::new(4.0, 3.0), true),
            ("F", Vec2::new(20.0, 0.0), true),
        ],
        lanes: vec![
            ("A", "B", 0.5, true),
            ("B", "C", 0.5, true),
            ("A", "D", 2.0, true),
            ("D", "C", 2.0, false),
        ],
    }
}

fn path(legs: &[twin2_physics::vehicles::track::Leg]) -> Vec<Entity> {
    let mut nodes = vec![legs[0].from];
    nodes.extend(legs.iter().map(|leg| leg.to));
    nodes
}

#[test]
fn the_fastest_route_may_be_the_longer_one() {
    let mut world = World::new();
    world.init_resource::<TrackGraph>();
    let node = spawn(&mut world, detour());
    world.run_system_once(rebuild_track_graph).unwrap();
    let graph = world.resource::<TrackGraph>();
    assert_eq!(graph.size(), (5, 7));

    // 10 m at 2 m/s beats 8 m at 0.5 m/s.
    let (time_s, legs) = graph.route(node("A"), node("C")).unwrap();
    assert_eq!(time_s, 5.0);
    assert_eq!(path(&legs), [node("A"), node("D"), node("C")]);
    assert!(legs[0].waits_at_end);
    assert_eq!(legs[1].length(), 5.0);
    // The detour's second half is one way: back from C, only the lane.
    let (time_s, legs) = graph.route(node("C"), node("A")).unwrap();
    assert_eq!(time_s, 16.0);
    assert_eq!(path(&legs), [node("C"), node("B"), node("A")]);
    // F has no lanes, and an entity that is no node is no place.
    assert!(graph.route(node("A"), node("F")).is_none());
    assert!(graph.route(node("A"), Entity::PLACEHOLDER).is_none());
}

#[test]
fn the_cache_follows_the_network_and_nothing_else() {
    let mut world = World::new();
    world.init_resource::<TrackGraph>();
    let node = spawn(&mut world, detour());
    let rebuild = world.register_system(rebuild_track_graph);
    let rebuilds = |world: &World| world.resource::<TrackGraph>().rebuilds;
    world.run_system(rebuild).unwrap();
    world.run_system(rebuild).unwrap();
    assert_eq!(rebuilds(&world), 1);

    // A slow zone on the detour: the straight lane is faster now.
    let mut segments = world.query::<(&mut TrackSegment, &SegmentFrom, &SegmentTo)>();
    for (mut segment, from, to) in segments.iter_mut(&mut world) {
        if (from.0, to.0) == (node("D"), node("C")) {
            segment.speed_m_s = 0.1;
        }
    }
    world.run_system(rebuild).unwrap();
    assert_eq!(rebuilds(&world), 2);
    let (time_s, _) = world
        .resource::<TrackGraph>()
        .route(node("A"), node("C"))
        .unwrap();
    assert_eq!(time_s, 16.0);

    // A node taken out takes its segments along.
    world.entity_mut(node("D")).despawn();
    world.run_system(rebuild).unwrap();
    assert_eq!(rebuilds(&world), 3);
    assert_eq!(world.resource::<TrackGraph>().size(), (4, 4));
    assert!(world.query::<&TrackNode>().iter(&world).count() == 4);
}

/// A lane from A through the junction B to C, with a siding to D; A, C and
/// D are places to wait. Every segment is 3 m at 1 m/s.
fn siding() -> TrackPlan {
    TrackPlan {
        nodes: vec![
            ("A", Vec2::new(0.0, 0.0), true),
            ("B", Vec2::new(3.0, 0.0), false),
            ("C", Vec2::new(6.0, 0.0), true),
            ("D", Vec2::new(6.0, 3.0), true),
        ],
        lanes: vec![
            ("A", "B", 1.0, true),
            ("B", "C", 1.0, true),
            ("C", "D", 1.0, true),
        ],
    }
}

/// The vehicles' logic without bodies; vehicles stand where they are put.
fn fleet(policy: ReservePolicy) -> (App, impl Fn(&str) -> Entity) {
    let mut app = App::new();
    app.add_plugins(VehiclesPlugin { policy })
        .init_resource::<Time>();
    let node = spawn(app.world_mut(), siding());
    (app, node)
}

fn park(app: &mut App, name: &str, node: Entity) -> Entity {
    let at = app.world().get::<TrackNode>(node).unwrap().at;
    app.world_mut()
        .spawn((
            parked_at(name, Vehicle::TOTE_CARRIER, node),
            FloorPose { at, heading: 0.0 },
        ))
        .id()
}

fn send(app: &mut App, vehicle: Entity, goal: Entity) -> f32 {
    let world = app.world_mut();
    let at = *world.get::<AtNode>(vehicle).unwrap();
    let mut route = world.get::<Route>(vehicle).unwrap().clone();
    let time_s =
        send_to(world.resource::<TrackGraph>(), &mut route, &at, goal).unwrap();
    world.entity_mut(vehicle).insert(route);
    time_s
}

fn step(app: &mut App) {
    app.world_mut().run_schedule(FixedUpdate);
}

fn held(app: &App) -> BTreeMap<Zone, Entity> {
    app.world().resource::<Reservations>().held.clone()
}

#[test]
fn a_vehicle_reserves_up_to_a_place_to_wait_and_releases_behind_it() {
    let (mut app, node) = fleet(ReservePolicy::ToWaitingPoint);
    let agv = park(&mut app, "AGV1", node("A"));
    step(&mut app);
    assert_eq!(held(&app), BTreeMap::from([(Zone::Node(node("A")), agv)]));
    send(&mut app, agv, node("C"));
    step(&mut app);
    // Through the junction to C in one block, each zone with its far end.
    let zones = vec![
        (Zone::Node(node("A")), 0.0),
        (Zone::lane(node("A"), node("B")), 3.0),
        (Zone::Node(node("B")), 3.0),
        (Zone::lane(node("B"), node("C")), 6.0),
        (Zone::Node(node("C")), 6.0),
    ];
    assert_eq!(app.world().get::<Holds>(agv).unwrap().0, zones);
    assert!(held(&app).values().all(|&holder| holder == agv));
    assert_eq!(app.world().get::<Route>(agv).unwrap().reserved, 2);

    // A new goal goes on from the end of the reserved track.
    assert_eq!(send(&mut app, agv, node("D")), 3.0);
    assert_eq!(app.world().get::<Route>(agv).unwrap().legs.len(), 3);

    // Past B by more than its length and the margin: A, its lane and B are
    // free again, the rest is still held.
    app.world_mut().get_mut::<FloorPose>(agv).unwrap().at = Vec2::new(4.3, 0.0);
    step(&mut app);
    step(&mut app);
    assert_eq!(app.world().get::<AtNode>(agv).unwrap().0, node("B"));
    let free = [
        Zone::Node(node("A")),
        Zone::lane(node("A"), node("B")),
        Zone::Node(node("B")),
    ];
    assert!(free.iter().all(|zone| !held(&app).contains_key(zone)));
    assert!(held(&app).contains_key(&Zone::Node(node("C"))));
}

#[test]
fn segment_by_segment_a_vehicle_reserves_only_its_stopping_distance() {
    let (mut app, node) = fleet(ReservePolicy::NextSegment);
    let agv = park(&mut app, "AGV1", node("A"));
    step(&mut app);
    send(&mut app, agv, node("C"));
    step(&mut app);
    // 3 m ahead covers the 2 m it needs to stop from top speed, and more.
    let route = app.world().get::<Route>(agv).unwrap();
    assert_eq!(route.reserved, 1);
    assert_eq!(route.reserved_ahead(), 3.0);
    assert!(!held(&app).contains_key(&Zone::Node(node("C"))));
}

#[test]
fn two_vehicles_head_on_wait_for_each_other_forever() {
    let (mut app, node) = fleet(ReservePolicy::ToWaitingPoint);
    let first = park(&mut app, "AGV1", node("A"));
    let second = park(&mut app, "AGV2", node("C"));
    step(&mut app);
    send(&mut app, first, node("C"));
    send(&mut app, second, node("A"));
    step(&mut app);
    let waiting = |vehicle| *app.world().get::<WaitingFor>(vehicle).unwrap();
    assert_eq!(
        waiting(first),
        WaitingFor {
            zone: Some(Zone::Node(node("C"))),
            holder: Some(second),
        }
    );
    assert_eq!(waiting(second).holder, Some(first));
    let waits: BTreeMap<Entity, Entity> = [first, second]
        .into_iter()
        .filter_map(|vehicle| Some((vehicle, waiting(vehicle).holder?)))
        .collect();
    let mut cycle = deadlocked(&waits).expect("a deadlock");
    cycle.sort();
    let mut both = vec![first, second];
    both.sort();
    assert_eq!(cycle, both);
    // Neither got any of the track between them.
    assert_eq!(held(&app).len(), 2);
}
