//! What Chapter 12 claims about mobile robots on a navigation mesh.

use bevy::prelude::*;
use bevy_landmass::prelude::*;
use bevy_landmass::{FromAgentRadius, PointSampleDistance3d};
use ch12_vehicles::amr::{
    AMR_RADIUS_M, AmrPlugin, AmrStats, HallNavmesh, PALLET, PALLET_AT, finish_builds,
    pallet,
};
use ch12_vehicles::hall::{BLOCK_HEIGHT_M, BLOCKS, DROP, PICKUP, at};
use ch12_vehicles::{hall_amr, headless_app};
use twin2_physics::vehicles::body::world_at;
use twin2_physics::vehicles::traffic::ReservePolicy;
use twin2_physics::vehicles::{FloorPose, VehicleStats};

fn amr_app(robots: &[(&str, Vec<Vec2>)], with_pallet: bool) -> (App, Vec<Entity>) {
    let mut app = headless_app(ReservePolicy::default());
    app.add_plugins(AmrPlugin);
    let robots = hall_amr(&mut app, robots);
    if with_pallet {
        app.world_mut().spawn(pallet(PALLET_AT));
    }
    app.finish();
    app.cleanup();
    // The first update requests the mesh. Once it is built, landmass gets it
    // in the steps that follow: landmass_rerecast converts it on Bevy's asset
    // event, and the archipelago takes in the changed island.
    while app.world().resource::<HallNavmesh>().builds.is_empty() {
        app.update();
        finish_builds(&mut app);
    }
    for _ in 0..3 {
        app.update();
    }
    (app, robots)
}

/// Whether landmass finds floor at `at` on the floor plan, `height` above it.
fn is_floor(app: &mut App, at: Vec2, height: f32) -> bool {
    let world = app.world_mut();
    let archipelago = world
        .query::<&Archipelago3d>()
        .single(world)
        .expect("one archipelago");
    let distance = PointSampleDistance3d {
        horizontal_distance: 0.05,
        ..PointSampleDistance3d::from_agent_radius(AMR_RADIUS_M)
    };
    archipelago
        .sample_point(world_at(at, height), &distance)
        .is_ok()
}

#[test]
fn the_mesh_reaches_every_dock_but_not_the_blocks() {
    let (mut app, _) = amr_app(&[], false);
    for dock in PICKUP.iter().chain(&DROP) {
        assert!(is_floor(&mut app, at(dock), 0.0), "no floor at {dock}");
    }
    for (center, _) in BLOCKS {
        // Neither inside a block, nor on top of it.
        assert!(!is_floor(&mut app, center, 0.0), "floor inside a block");
        assert!(
            !is_floor(&mut app, center, BLOCK_HEIGHT_M),
            "floor on a block"
        );
    }
    // The mesh keeps the robot's radius from the blocks.
    let (center, size) = BLOCKS[0];
    let edge = center.y + size.y / 2.0;
    assert!(!is_floor(
        &mut app,
        Vec2::new(center.x, edge + AMR_RADIUS_M - 0.1),
        0.0
    ));
    assert!(is_floor(
        &mut app,
        Vec2::new(center.x, edge + AMR_RADIUS_M + 0.1),
        0.0
    ));
}

#[test]
fn a_pallet_is_an_obstacle_not_a_step() {
    let (mut app, _) = amr_app(&[], true);
    assert!(!is_floor(&mut app, PALLET_AT, 0.0));
    assert!(!is_floor(&mut app, PALLET_AT, PALLET.y));
    // Above and below it, the aisle is still floor.
    let clear = PALLET.z / 2.0 + AMR_RADIUS_M + 0.1;
    assert!(is_floor(&mut app, PALLET_AT + Vec2::Y * clear, 0.0));
    let world = app.world();
    assert_eq!(world.resource::<HallNavmesh>().builds.len(), 1);
}

#[test]
fn a_robot_drives_round_a_pallet_dropped_in_its_way() {
    let (mut app, robots) = amr_app(&[("AMR1", vec![at("P1"), at("D4")])], false);
    let robot = robots[0];
    let mut dropped = false;
    let mut closest = f32::MAX;
    for _ in 0..(64 * 60) {
        app.update();
        finish_builds(&mut app);
        let pose = *app.world().get::<FloorPose>(robot).unwrap();
        if !dropped && pose.at.x > 7.0 {
            app.world_mut().spawn(pallet(PALLET_AT));
            dropped = true;
        }
        if dropped {
            // The gap between the robot's center and the pallet's outline.
            let half = Vec2::new(PALLET.x, PALLET.z) / 2.0;
            let outside = ((pose.at - PALLET_AT).abs() - half).max(Vec2::ZERO);
            closest = closest.min(outside.length());
        }
        if app.world().get::<AmrStats>(robot).unwrap().arrivals == 1 {
            break;
        }
    }
    let world = app.world();
    let stats = world.get::<AmrStats>(robot).unwrap();
    assert_eq!(stats.arrivals, 1, "the robot did not reach D4");
    assert_eq!(world.resource::<HallNavmesh>().builds.len(), 2);
    // It kept the radius the mesh was built with, less a little for the
    // corners it cuts, and its scanner never had to stop it.
    assert!(
        closest > AMR_RADIUS_M - 0.15,
        "passed {closest} m from the pallet"
    );
    assert_eq!(world.get::<VehicleStats>(robot).unwrap().stopped_s, 0.0);
    // The detour costs well under a second.
    assert!(stats.legs_s[0] < 29.0, "took {} s", stats.legs_s[0]);
}

#[test]
fn two_robots_keep_their_rounds() {
    let (mut app, robots) = amr_app(
        &[
            ("AMR1", vec![at("P1"), at("D4")]),
            ("AMR2", vec![at("P2"), at("D1")]),
        ],
        false,
    );
    for _ in 0..(64 * 600) {
        app.update();
    }
    for robot in robots {
        let stats = app.world().get::<AmrStats>(robot).unwrap();
        // Ten minutes: a leg of about 31 s and 15 s at each dock.
        assert!(
            (12..=14).contains(&stats.arrivals),
            "{} stops",
            stats.arrivals
        );
        let stopped = app.world().get::<VehicleStats>(robot).unwrap().stopped_s;
        assert_eq!(stopped, 0.0);
    }
}

#[test]
fn a_pallet_the_mesh_does_not_know_stops_the_robot() {
    use avian3d::prelude::*;
    let (mut app, robots) = amr_app(&[("AMR1", vec![at("P1"), at("D4")])], false);
    let robot = robots[0];
    // The pallet without `Obstacle`: the mesh is not rebuilt for it.
    app.world_mut().spawn((
        RigidBody::Static,
        Collider::cuboid(PALLET.x, PALLET.y, PALLET.z),
        Transform::from_translation(world_at(PALLET_AT, PALLET.y / 2.0)),
    ));
    for _ in 0..(64 * 60) {
        app.update();
        finish_builds(&mut app);
    }
    let world = app.world();
    assert_eq!(world.resource::<HallNavmesh>().builds.len(), 1);
    // The scanner stopped the robot in front of it, as it stops an AGV, and
    // landmass still steers it into the pallet.
    let pose = world.get::<FloorPose>(robot).unwrap();
    let front = pose.at.x + 0.5;
    let gap = PALLET_AT.x - PALLET.x / 2.0 - front;
    assert!(
        (0.1..0.4).contains(&gap),
        "stopped {gap} m before the pallet"
    );
    assert!(world.get::<VehicleStats>(robot).unwrap().stopped_s > 40.0);
    assert_eq!(*world.get::<AgentState>(robot).unwrap(), AgentState::Moving);
    assert_eq!(world.get::<AmrStats>(robot).unwrap().arrivals, 0);
}
