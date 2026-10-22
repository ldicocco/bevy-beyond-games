//! The twin's vehicles (Volume 2, Chapter 12): every packed part goes into
//! a tote, vehicles take the totes away, a full dock backs up the line, and
//! runs repeat.

use std::time::Duration;

use bevy::prelude::*;
use bevy::state::app::StatesPlugin;
use bevy::time::TimeUpdateStrategy;
use twin2_core::prelude::*;
use twin2_physics::robot_cell::RobotCell;
use twin2_physics::vehicles::FloorPose;
use twin2_physics::{
    DeliveryPlugin, PHYSICS_STEP_S, PhysicalTransportPlugin, RobotCellPlugin,
    TwinPhysicsPlugin,
};

const MINUTE: Duration = Duration::from_secs(60);

/// Totes of four parts, so that Volume 1's slow line fills some in half an
/// hour.
fn vehicles(fleet: u32, transfer_s: f32) -> VehiclesConfig {
    VehiclesConfig {
        fleet,
        tote_capacity: 4,
        dock_places: 2,
        distance_m: 20.0,
        transfer_s,
        pickup_s: 60.0,
        round_trip_s: 150.0,
    }
}

fn twin(seed: u64, vehicles: Option<VehiclesConfig>, steps_per_update: u32) -> App {
    let core = TwinCorePlugin {
        config: Some(LineConfig {
            seed,
            step_s: PHYSICS_STEP_S,
            vehicles,
            ..default()
        }),
        ..default()
    };
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, StatesPlugin, core))
        .add_plugins((
            TwinPhysicsPlugin,
            PhysicalTransportPlugin,
            RobotCellPlugin,
            DeliveryPlugin,
        ));
    app.insert_resource(TimeUpdateStrategy::FixedTimesteps(steps_per_update))
        .insert_resource(Time::<Virtual>::from_max_delta(MINUTE * 2));
    app.finish();
    app.cleanup();
    app
}

fn run_minutes(app: &mut App, minutes: f64) {
    let target = run_time_s(app.world()) + minutes * 60.0;
    while run_time_s(app.world()) < target - 1e-6 {
        app.update();
    }
}

fn dock(app: &mut App) -> (ToteDock, RobotCell) {
    let world = app.world_mut();
    let mut docks = world.query::<(&ToteDock, &RobotCell)>();
    let (dock, robot) = docks.single(world).expect("a dock on the last station");
    (dock.clone(), *robot)
}

fn blocked_s(app: &mut App, station: &str) -> f64 {
    let world = app.world_mut();
    let mut stations = world.query::<(&Name, &StationStats)>();
    stations
        .iter(world)
        .find(|(name, _)| name.as_str() == station)
        .map(|(_, stats)| stats.blocked_s)
        .unwrap()
}

#[test]
fn every_packed_part_goes_into_a_tote_and_vehicles_take_them() {
    let mut app = twin(42, Some(vehicles(1, 15.0)), 64 * 60);
    run_minutes(&mut app, 30.0);
    let (dock, robot) = dock(&mut app);
    assert!(dock.delivered >= 3, "{dock:?}");
    // Every packed part is in a full tote or in the one being filled; a
    // full tote still in the filling place is counted once.
    let full_elsewhere = dock.totes - u32::from(dock.filled_at_s.is_some());
    assert_eq!(robot.packed, full_elsewhere * 4 + dock.filling);
    assert!(dock.delivered <= dock.taken && dock.taken <= dock.totes);
}

#[test]
fn a_full_dock_backs_up_the_line() {
    // Ten minutes to load a tote: the vehicle cannot keep up.
    let mut slow = twin(42, Some(vehicles(1, 600.0)), 64 * 60);
    let mut none = twin(42, None, 64 * 60);
    run_minutes(&mut slow, 60.0);
    run_minutes(&mut none, 60.0);
    let (_, slow_robot) = dock(&mut slow);
    let none_packed = {
        let world = none.world_mut();
        world.query::<&RobotCell>().single(world).unwrap().packed
    };
    assert!(
        slow_robot.packed < none_packed,
        "{} against {}",
        slow_robot.packed,
        none_packed
    );
    assert!(blocked_s(&mut slow, "Inspect") > blocked_s(&mut none, "Inspect") + 600.0);
}

/// The vehicles' poses and the dock's counts after ten minutes.
fn state(app: &mut App) -> (Vec<(String, Vec2, f32)>, u32, u32) {
    run_minutes(app, 10.0);
    let world = app.world_mut();
    let mut poses: Vec<(String, Vec2, f32)> = world
        .query::<(&Name, &FloorPose)>()
        .iter(world)
        .map(|(name, pose)| (name.to_string(), pose.at, pose.heading))
        .collect();
    poses.sort_by(|a, b| a.0.cmp(&b.0));
    let (dock, _) = dock(app);
    (poses, dock.taken, dock.delivered)
}

#[test]
fn the_vehicles_run_the_same_however_the_steps_are_sliced() {
    let mut one = twin(7, Some(vehicles(2, 15.0)), 1);
    let mut many = twin(7, Some(vehicles(2, 15.0)), 64 * 60);
    let (a, b) = (state(&mut one), state(&mut many));
    assert_eq!(a.0.len(), 2);
    assert!(a.1 > 0);
    assert_eq!(a, b);
}
