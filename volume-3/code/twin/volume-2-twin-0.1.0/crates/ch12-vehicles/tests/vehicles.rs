//! What Chapter 12 claims about vehicles, routes and traffic.

use avian3d::prelude::*;
use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use ch12_vehicles::corridor::{self, Outcome};
use ch12_vehicles::hall::HallNodes;
use ch12_vehicles::{hall_2d, hall_3d, headless_app, headless_app_2d};
use twin2_physics::flow::FlowLayer;
use twin2_physics::vehicles::body::vehicle_body;
use twin2_physics::vehicles::drive::Drive;
use twin2_physics::vehicles::follow::Route;
use twin2_physics::vehicles::jobs::Jobs;
use twin2_physics::vehicles::track::{TrackGraph, TrackPlan};
use twin2_physics::vehicles::traffic::ReservePolicy;
use twin2_physics::vehicles::{
    AtNode, FloorPose, Vehicle, VehicleStats, parked_at, send_to,
};

/// A vehicle at S facing E, on S to E to N, a quarter turn at E.
fn corner_app() -> (App, Entity, HallNodes) {
    let mut app = headless_app(ReservePolicy::ToWaitingPoint);
    let world = app.world_mut();
    let mut commands = world.commands();
    let plan = TrackPlan {
        nodes: vec![
            ("S", Vec2::ZERO, true),
            ("E", Vec2::new(8.0, 0.0), true),
            ("N", Vec2::new(8.0, 4.0), true),
        ],
        lanes: vec![("S", "E", 1.0, false), ("E", "N", 1.0, false)],
    };
    let nodes = HallNodes(plan.spawn(&mut commands));
    let vehicle = Vehicle::TOTE_CARRIER;
    let id = commands
        .spawn((
            parked_at("AGV1", vehicle, nodes.get("S")),
            vehicle_body(&vehicle, Vec2::ZERO, 0.0),
        ))
        .id();
    world.flush();
    app.finish();
    app.cleanup();
    app.update();
    app.update();
    (app, id, nodes)
}

fn send(app: &mut App, vehicle: Entity, goal: Entity) {
    let world = app.world_mut();
    let graph = world.remove_resource::<TrackGraph>().unwrap();
    let at = *world.get::<AtNode>(vehicle).unwrap();
    let mut route = world.get_mut::<Route>(vehicle).unwrap();
    send_to(&graph, &mut route, &at, goal).unwrap();
    world.insert_resource(graph);
}

#[test]
fn a_vehicle_stops_at_the_corner_turns_and_arrives() {
    let (mut app, vehicle, nodes) = corner_app();
    send(&mut app, vehicle, nodes.get("N"));
    let mut stopped_at_corner = None;
    for _ in 0..64 * 30 {
        app.update();
        let world = app.world();
        let drive = world.get::<Drive>(vehicle).unwrap();
        let pose = world.get::<FloorPose>(vehicle).unwrap();
        if stopped_at_corner.is_none() && drive.speed == 0.0 && pose.at.x > 7.0 {
            stopped_at_corner = Some(pose.at);
        }
        if world.get::<Route>(vehicle).unwrap().is_done() && drive.speed == 0.0 {
            break;
        }
    }
    let world = app.world();
    let pose = world.get::<FloorPose>(vehicle).unwrap();
    let corner = stopped_at_corner.expect("the vehicle stopped at E");
    assert!(
        corner.distance(Vec2::new(8.0, 0.0)) < 0.001,
        "stopped at {corner}"
    );
    assert!(
        pose.at.distance(Vec2::new(8.0, 4.0)) < 0.001,
        "arrived at {}",
        pose.at
    );
    assert!((pose.heading.to_degrees() - 90.0).abs() < 0.1);
    assert!(world.get::<VehicleStats>(vehicle).unwrap().turning_s > 1.0);
}

#[test]
fn reserving_a_segment_at_a_time_deadlocks_in_the_corridor() {
    let Outcome::Deadlock { waits, .. } = corridor::run(ReservePolicy::NextSegment)
    else {
        panic!("expected a deadlock");
    };
    assert_eq!(waits.len(), 2);
}

#[test]
fn reserving_to_the_next_waiting_point_does_not() {
    let Outcome::Arrived { waited_s, .. } =
        corridor::run(ReservePolicy::ToWaitingPoint)
    else {
        panic!("expected both to arrive");
    };
    // V1 reserved first; V2 waited for it.
    assert_eq!(waited_s[0].1, 0.0);
    assert!(waited_s[1].1 > 0.0);
}

#[test]
fn the_scanner_stops_the_vehicle_before_a_pallet() {
    let (mut app, vehicle, nodes) = corner_app();
    app.world_mut().spawn((
        RigidBody::Static,
        Collider::cuboid(0.8, 0.144, 1.2),
        FlowLayer::part(),
        Transform::from_xyz(4.0, 0.072, 0.0),
    ));
    send(&mut app, vehicle, nodes.get("E"));
    for _ in 0..64 * 20 {
        app.update();
    }
    let pose = app.world().get::<FloorPose>(vehicle).unwrap();
    let gap = 4.0 - 0.4 - (pose.at.x + 0.5);
    assert!(
        (0.15..0.35).contains(&gap),
        "stopped {gap} m before the pallet"
    );
    assert_eq!(app.world().get::<Drive>(vehicle).unwrap().speed, 0.0);
}

#[test]
fn avian2d_and_avian3d_share_an_app_without_two_interpolation_plugins() {
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        TransformPlugin,
        AssetPlugin::default(),
        bevy::mesh::MeshPlugin,
        bevy::scene::ScenePlugin,
        avian2d::prelude::PhysicsPlugins::default(),
        avian3d::prelude::PhysicsPlugins::default()
            .build()
            .disable::<avian3d::prelude::PhysicsInterpolationPlugin>(),
    ))
    .insert_resource(TimeUpdateStrategy::FixedTimesteps(1));
    let flat = app
        .world_mut()
        .spawn((
            avian2d::prelude::RigidBody::Dynamic,
            avian2d::prelude::Collider::circle(0.5),
            Transform::default(),
        ))
        .id();
    let round = app
        .world_mut()
        .spawn((
            avian3d::prelude::RigidBody::Dynamic,
            avian3d::prelude::Collider::sphere(0.5),
            Transform::default(),
        ))
        .id();
    app.finish();
    app.cleanup();
    for _ in 0..64 {
        app.update();
    }
    let fell = |entity| app.world().get::<Transform>(entity).unwrap().translation.y;
    assert!(fell(flat) < -4.0 && fell(round) < -4.0);
    assert_eq!(fell(flat), fell(round));
}

#[test]
#[should_panic(expected = "plugin was already added")]
fn both_with_interpolation_do_not() {
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        TransformPlugin,
        AssetPlugin::default(),
        bevy::mesh::MeshPlugin,
        bevy::scene::ScenePlugin,
        avian2d::prelude::PhysicsPlugins::default(),
        avian3d::prelude::PhysicsPlugins::default(),
    ));
}

/// Deliveries, tote waits and every vehicle's pose after `minutes`.
fn hall_state(app: &mut App, minutes: u32) -> (u32, Vec<f64>, Vec<(String, Vec2)>) {
    app.finish();
    app.cleanup();
    for _ in 0..64 * 60 * minutes {
        app.update();
    }
    let world = app.world_mut();
    let jobs = world.resource::<Jobs>();
    let (delivered, waits) = (jobs.delivered, jobs.tote_waits_s.clone());
    let mut poses: Vec<(String, Vec2)> = world
        .query::<(&Name, &FloorPose)>()
        .iter(world)
        .map(|(name, pose)| (name.to_string(), pose.at))
        .collect();
    poses.sort_by(|a, b| a.0.cmp(&b.0));
    (delivered, waits, poses)
}

#[test]
fn the_hall_runs_the_same_twice() {
    let mut runs = (0..2).map(|_| {
        let mut app = headless_app(ReservePolicy::ToWaitingPoint);
        hall_3d(&mut app, 3, Some(90.0));
        hall_state(&mut app, 10)
    });
    let (first, second) = (runs.next().unwrap(), runs.next().unwrap());
    assert!(first.0 > 0);
    assert_eq!(first, second);
}

#[test]
fn the_floor_plan_in_2d_gives_the_3d_deliveries() {
    let mut app = headless_app(ReservePolicy::ToWaitingPoint);
    hall_3d(&mut app, 3, Some(90.0));
    let (delivered_3d, waits_3d, _) = hall_state(&mut app, 15);
    let mut app = headless_app_2d(ReservePolicy::ToWaitingPoint);
    hall_2d(&mut app, 3, Some(90.0));
    let (delivered_2d, waits_2d, _) = hall_state(&mut app, 15);
    assert_eq!(delivered_3d, delivered_2d);
    assert_eq!(waits_3d, waits_2d);
}
