// harness: headless timeout=600
//! The hall's navigation mesh, and mobile robots on it, without a window.
//!
//! Recast builds the mesh from the hall's static colliders; the program
//! prints its size and how long the build took, with and without a pallet
//! in the top aisle. Then one robot drives from the line end P1 to the drop
//! dock D4 and back, three times: on a clear floor, with the pallet there
//! from the start, and with the pallet dropped in front of it while it
//! drives. Last, two robots for an hour of simulated time, and what a step
//! costs.
//!
//! Run with: `cargo run -p ch12-vehicles --example ch12_navmesh`

use std::time::Instant;

use bevy::prelude::*;
use ch12_vehicles::amr::{
    AmrPlugin, AmrStats, HallNavmesh, PALLET_AT, finish_builds, pallet,
};
use ch12_vehicles::hall::at;
use ch12_vehicles::{hall_amr, headless_app};
use twin2_physics::vehicles::traffic::ReservePolicy;
use twin2_physics::vehicles::{FloorPose, VehicleStats};

const STEP_S: f64 = 1.0 / 64.0;

/// When the pallet comes.
#[derive(Clone, Copy, PartialEq)]
enum Pallet {
    Never,
    FromTheStart,
    /// When the robot passes this `x` on its way east.
    WhenPassing(f32),
}

fn app_with(robots: &[(&str, Vec<Vec2>)], pallet_at_start: bool) -> (App, Vec<Entity>) {
    let mut app = headless_app(ReservePolicy::default());
    app.add_plugins(AmrPlugin);
    let robots = hall_amr(&mut app, robots);
    if pallet_at_start {
        app.world_mut().spawn(pallet(PALLET_AT));
    }
    app.finish();
    app.cleanup();
    (app, robots)
}

/// Steps until the mesh has been built `builds` times.
fn until_built(app: &mut App, builds: usize) {
    while app.world().resource::<HallNavmesh>().builds.len() < builds {
        app.update();
        finish_builds(app);
    }
}

fn print_mesh(app: &App, label: &str) {
    let mesh = app.world().resource::<HallNavmesh>();
    println!(
        "  {label:<24} {:>3} polygons, {:>3} vertices, built in {:>4.1} ms",
        mesh.polygons,
        mesh.vertices,
        mesh.builds.last().unwrap().as_secs_f64() * 1000.0,
    );
}

// ANCHOR: trip
/// One robot from P1 to D4 and back; returns what it did, how it spent its
/// time, and how often the mesh was built.
fn trip(when: Pallet) -> (AmrStats, VehicleStats, usize) {
    let (mut app, robots) = app_with(
        &[("AMR1", vec![at("P1"), at("D4")])],
        when == Pallet::FromTheStart,
    );
    let robot = robots[0];
    let mut dropped = false;
    for _ in 0..(64 * 300) {
        app.update();
        finish_builds(&mut app);
        if let Pallet::WhenPassing(x) = when
            && !dropped
            && app.world().get::<FloorPose>(robot).unwrap().at.x > x
        {
            app.world_mut().spawn(pallet(PALLET_AT));
            dropped = true;
        }
        if app.world().get::<AmrStats>(robot).unwrap().arrivals == 2 {
            break;
        }
    }
    let world = app.world();
    let stats = world.get::<AmrStats>(robot).unwrap().clone();
    let time = *world.get::<VehicleStats>(robot).unwrap();
    let builds = world.resource::<HallNavmesh>().builds.len();
    (stats, time, builds)
}
// ANCHOR_END: trip

fn main() {
    println!("The hall's navigation mesh:");
    let (mut app, _) = app_with(&[], false);
    until_built(&mut app, 1);
    print_mesh(&app, "clear floor");
    app.world_mut().spawn(pallet(PALLET_AT));
    until_built(&mut app, 2);
    print_mesh(&app, "pallet in the top aisle");

    println!();
    println!("AMR1 from P1 to D4 and back (15 s at each dock):");
    println!("                            out   back driven  slowed  stopped  builds");
    for (label, when) in [
        ("clear floor", Pallet::Never),
        ("pallet from the start", Pallet::FromTheStart),
        ("pallet dropped at x 7", Pallet::WhenPassing(7.0)),
    ] {
        let (stats, time, builds) = trip(when);
        println!(
            "  {label:<22} {:>4.1} s {:>4.1} s {:>5.1} m {:>5.1} s {:>6.1} s {builds:>7}",
            stats.legs_s[0],
            stats.legs_s[1],
            stats.driven_m,
            time.slowed_s,
            time.stopped_s,
        );
    }

    println!();
    println!("Two robots for an hour: AMR1 between P1 and D4, AMR2 between P2 and D1:");
    let (mut app, robots) = app_with(
        &[
            ("AMR1", vec![at("P1"), at("D4")]),
            ("AMR2", vec![at("P2"), at("D1")]),
        ],
        false,
    );
    let steps = (3600.0 / STEP_S) as usize;
    let start = Instant::now();
    for _ in 0..steps {
        app.update();
        finish_builds(&mut app);
    }
    let per_step = start.elapsed().as_secs_f64() / steps as f64;
    let world = app.world();
    for robot in robots {
        let name = world.get::<Name>(robot).unwrap();
        let stats = world.get::<AmrStats>(robot).unwrap();
        let time = world.get::<VehicleStats>(robot).unwrap();
        let mean = stats.legs_s.iter().sum::<f64>() / stats.legs_s.len() as f64;
        println!(
            "  {name}: {} stops, {:.1} s a leg on average, {:.0} m driven, moving {:.1}%",
            stats.arrivals,
            mean,
            stats.driven_m,
            100.0 * time.moving_s / 3600.0,
        );
    }
    println!("  a step takes {:.0} µs", per_step * 1e6);
}
