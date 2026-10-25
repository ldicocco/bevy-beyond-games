// harness: headless
//! The vehicle as a body.
//!
//! 1. A kinematic vehicle without a scanner drives into a pallet and a
//!    wall: it pushes the one and passes through the other. With its
//!    scanner, it stops in front of the pallet.
//! 2. A route with a corner, step by step: how the drive's limits shape the
//!    trip.
//! 3. The scanner's fields at four speeds.
//!
//! Run with: `cargo run -p ch12-vehicles --example ch12_drive`

use avian3d::prelude::*;
use bevy::prelude::*;
use ch12_vehicles::hall::HallNodes;
use ch12_vehicles::headless_app;
use twin2_physics::flow::FlowLayer;
use twin2_physics::sensing::Scanner;
use twin2_physics::vehicles::body::vehicle_body;
use twin2_physics::vehicles::drive::Drive;
use twin2_physics::vehicles::fields::{FieldSet, FieldState};
use twin2_physics::vehicles::follow::Route;
use twin2_physics::vehicles::track::{TrackGraph, TrackPlan};
use twin2_physics::vehicles::traffic::ReservePolicy;
use twin2_physics::vehicles::{
    AtNode, FloorPose, Vehicle, VehicleStats, parked_at, send_to,
};

/// A euro pallet lying across the track: 0.8 m along it, 1.2 m across,
/// 144 mm high, about 25 kg.
const PALLET: Vec3 = Vec3::new(0.8, 0.144, 1.2);
const PALLET_AT_X: f32 = 4.0;
const WALL_AT_X: f32 = 6.5;

fn main() {
    println!("-- 1. a kinematic body meets a pallet and a wall");
    for scanner in [false, true] {
        meet_obstacles(scanner);
    }
    println!("-- 2. a route with a corner: S to E, a quarter turn, E to N");
    corner();
    println!("-- 3. the fields, from the front edge");
    let vehicle = Vehicle::TOTE_CARRIER;
    for speed in [0.0, 0.3, 0.5, 1.0] {
        let fields = FieldSet::for_speed(&vehicle, speed);
        println!(
            "  at {speed:.1} m/s: protective {:.2} m, warning {:.2} m, stopping distance {:.2} m",
            fields.protective_m,
            fields.warning_m,
            vehicle.limits.stopping_distance(speed)
        );
    }
}

/// The straight track S to E, with a quarter turn to N for the second
/// experiment.
fn track() -> TrackPlan {
    TrackPlan {
        nodes: vec![
            ("S", Vec2::new(0.0, 0.0), true),
            ("E", Vec2::new(8.0, 0.0), true),
            ("N", Vec2::new(8.0, 4.0), true),
        ],
        lanes: vec![("S", "E", 1.0, false), ("E", "N", 1.0, false)],
    }
}

/// An app with the track, a floor and a vehicle parked at S facing E.
fn setup() -> (App, Entity) {
    let mut app = headless_app(ReservePolicy::ToWaitingPoint);
    let world = app.world_mut();
    let mut commands = world.commands();
    let nodes = HallNodes(track().spawn(&mut commands));
    commands.spawn((
        Name::new("floor"),
        RigidBody::Static,
        Collider::cuboid(40.0, 0.1, 40.0),
        Transform::from_xyz(0.0, -0.05, 0.0),
    ));
    let vehicle = Vehicle::TOTE_CARRIER;
    let id = commands
        .spawn((
            parked_at("AGV1", vehicle, nodes.get("S")),
            vehicle_body(&vehicle, Vec2::ZERO, 0.0),
        ))
        .id();
    commands.insert_resource(nodes);
    world.flush();
    app.finish();
    app.cleanup();
    app.update();
    app.update();
    (app, id)
}

fn send(app: &mut App, vehicle: Entity, to: &str) {
    let world = app.world_mut();
    let goal = world.resource::<HallNodes>().get(to);
    let graph = world.remove_resource::<TrackGraph>().unwrap();
    let at = *world.get::<AtNode>(vehicle).unwrap();
    let mut route = world.get_mut::<Route>(vehicle).unwrap();
    send_to(&graph, &mut route, &at, goal).expect("a way");
    world.insert_resource(graph);
}

// ANCHOR: meet_obstacles
fn meet_obstacles(scanner: bool) {
    let (mut app, vehicle) = setup();
    let world = app.world_mut();
    let pallet = world
        .spawn((
            Name::new("pallet"),
            RigidBody::Dynamic,
            Collider::cuboid(PALLET.x, PALLET.y, PALLET.z),
            Mass(25.0),
            Friction::new(0.4),
            FlowLayer::part(),
            Transform::from_xyz(PALLET_AT_X, PALLET.y / 2.0, 0.0),
        ))
        .id();
    world.spawn((
        Name::new("wall"),
        RigidBody::Static,
        Collider::cuboid(0.2, 1.5, 3.0),
        Transform::from_xyz(WALL_AT_X, 0.75, 0.0),
    ));
    if !scanner {
        // Blind, and colliding with everything, walls included.
        world
            .entity_mut(vehicle)
            .remove::<Scanner>()
            .insert(CollisionLayers::new(FlowLayer::Vehicle, LayerMask::ALL));
    }
    // ANCHOR_END: meet_obstacles
    send(&mut app, vehicle, "E");
    for _ in 0..64 * 20 {
        app.update();
    }
    let world = app.world_mut();
    let pose = *world.get::<FloorPose>(vehicle).unwrap();
    let pallet_x = world.get::<Position>(pallet).unwrap().x;
    let front = pose.at.x + Vehicle::TOTE_CARRIER.length_m / 2.0;
    if scanner {
        let fields = *world.get::<FieldState>(vehicle).unwrap();
        let stopped = world.get::<VehicleStats>(vehicle).unwrap().stopped_s;
        let speed = world.get::<Drive>(vehicle).unwrap().speed;
        println!(
            "  with its scanner: stopped {:.3} m before the pallet (speed {:.2} m/s), \
             protective field {}, braked for {:.1} s",
            pallet_x - PALLET.x / 2.0 - front,
            speed,
            if fields.protective {
                "occupied"
            } else {
                "clear"
            },
            stopped
        );
    } else {
        println!(
            "  blind: front edge at x = {front:.2} m, past the wall at {WALL_AT_X:.2} m; \
             the pallet pushed from x = {PALLET_AT_X:.2} to {pallet_x:.2} m"
        );
    }
}

// ANCHOR: corner
/// Drives S to N and reports what the drive did, step by step.
fn corner() {
    let (mut app, vehicle) = setup();
    send(&mut app, vehicle, "N");
    let graph_time = {
        let world = app.world_mut();
        let nodes = world.resource::<HallNodes>();
        let (s, n) = (nodes.get("S"), nodes.get("N"));
        world.resource::<TrackGraph>().route(s, n).unwrap().0
    };
    let mut last = Drive::default();
    for step in 1..=64 * 30 {
        app.update();
        let world = app.world_mut();
        let t = step as f32 / 64.0;
        let drive = *world.get::<Drive>(vehicle).unwrap();
        let pose = *world.get::<FloorPose>(vehicle).unwrap();
        let arrived = world.get::<Route>(vehicle).unwrap().is_done();
        let event = if last.speed < 1.0 && drive.speed >= 1.0 {
            Some("reaches 1.0 m/s")
        } else if last.speed >= 1.0 && drive.speed < 1.0 {
            Some("brakes")
        } else if last.speed > 0.0 && drive.speed == 0.0 {
            Some("stops")
        } else if last.turn_rate == 0.0 && drive.turn_rate != 0.0 && drive.speed == 0.0
        {
            Some("turns on the spot")
        } else if last.speed == 0.0 && drive.speed > 0.0 {
            Some("drives off")
        } else {
            None
        };
        if let Some(event) = event {
            println!(
                "  {t:>5.2} s  {event:<18} at ({:.3}, {:.3}), heading {:>5.1} deg",
                pose.at.x,
                pose.at.y,
                pose.heading.to_degrees()
            );
        }
        last = drive;
        if arrived && drive.speed == 0.0 {
            println!(
                "  arrived after {t:.2} s; at the speed limits the route takes {graph_time:.2} s"
            );
            break;
        }
    }
}
// ANCHOR_END: corner
