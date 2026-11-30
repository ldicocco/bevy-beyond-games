// harness: headless timeout=300
//! How many vehicles does the hall need? A fleet study on the 2D floor plan.
//!
//! Totes wait at P1 every 90 s and at P2 every 112.5 s, 72 an hour. The
//! hall runs an hour with two to five tote carriers, on `avian2d` bodies,
//! and reports deliveries, how long totes waited for a vehicle, and how the
//! vehicles spent their time. Then the same hour with four vehicles runs on
//! `avian3d` bodies, to compare results and cost.
//!
//! Run with: `cargo run -p ch12-vehicles --example ch12_fleet`

use std::time::Instant;

use bevy::prelude::*;
use ch12_vehicles::{hall_2d, hall_3d, headless_app, headless_app_2d};
use twin2_physics::vehicles::VehicleStats;
use twin2_physics::vehicles::jobs::Jobs;
use twin2_physics::vehicles::traffic::ReservePolicy;

const TOTES_EVERY_S: f64 = 90.0;
const STEPS: u32 = 64 * 3600;

/// One hour's results.
#[derive(Debug, Clone, Copy)]
struct Hour {
    delivered: u32,
    mean_wait_s: f64,
    worst_wait_s: f64,
    moving: f64,
    waiting: f64,
}

// ANCHOR: run_hour
/// Runs an hour of the hall and returns its results and the wall time.
fn run_hour(app: &mut App) -> (Hour, f64) {
    app.finish();
    app.cleanup();
    let started = Instant::now();
    for _ in 0..STEPS {
        app.update();
    }
    let wall_s = started.elapsed().as_secs_f64();
    let world = app.world_mut();
    let jobs = world.resource::<Jobs>();
    let waits = &jobs.tote_waits_s;
    let (delivered, n) = (jobs.delivered, waits.len().max(1) as f64);
    let mean_wait_s = waits.iter().sum::<f64>() / n;
    let worst_wait_s = waits.iter().copied().fold(0.0, f64::max);
    let stats: Vec<VehicleStats> = world
        .query::<&VehicleStats>()
        .iter(world)
        .copied()
        .collect();
    let share = |f: fn(&VehicleStats) -> f64| {
        stats.iter().map(f).sum::<f64>() / stats.len() as f64 / 3600.0
    };
    let hour = Hour {
        delivered,
        mean_wait_s,
        worst_wait_s,
        moving: share(|s| s.moving_s),
        waiting: share(|s| s.waiting_s),
    };
    (hour, wall_s)
}
// ANCHOR_END: run_hour

fn main() {
    println!("-- an hour on the 2D floor plan, 72 totes an hour");
    println!(
        "  vehicles  delivered  tote waits: mean   worst   moving  waiting for track"
    );
    let mut four = None;
    for vehicles in 2..=5 {
        let mut app = headless_app_2d(ReservePolicy::ToWaitingPoint);
        hall_2d(&mut app, vehicles, Some(TOTES_EVERY_S));
        let (hour, wall_s) = run_hour(&mut app);
        println!(
            "  {vehicles:>8}  {:>9}  {:>15.1} s {:>5.1} s  {:>5.1}%  {:>16.1}%",
            hour.delivered,
            hour.mean_wait_s,
            hour.worst_wait_s,
            100.0 * hour.moving,
            100.0 * hour.waiting
        );
        if vehicles == 4 {
            four = Some((hour, wall_s));
        }
    }

    println!("-- the hour with four vehicles, in 2D and in 3D");
    let (hour_2d, wall_2d) = four.unwrap();
    let mut app = headless_app(ReservePolicy::ToWaitingPoint);
    hall_3d(&mut app, 4, Some(TOTES_EVERY_S));
    let (hour_3d, wall_3d) = run_hour(&mut app);
    for (name, hour, wall_s) in
        [("avian2d", hour_2d, wall_2d), ("avian3d", hour_3d, wall_3d)]
    {
        println!(
            "  {name}: {} delivered, mean wait {:.1} s, moving {:.2}%; \
             {wall_s:.1} s for the hour, {:.0} µs per step",
            hour.delivered,
            hour.mean_wait_s,
            100.0 * hour.moving,
            wall_s / f64::from(STEPS) * 1e6
        );
    }
}
