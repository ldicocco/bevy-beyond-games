// harness: headless timeout=120
//! Saving physics state, and how far a restored run drifts. Housings ride a
//! belt into a queue, a turntable holds one more with a fixed joint. At
//! three seconds the dynamic entities are saved with `moonshine-save`, then
//! restored into a new app, which runs on next to the original. The table
//! gives the largest distance between any housing in the two runs, and
//! whether the turntable still holds its housing.
//!
//! Run with: `cargo run -p ch11-reproducible-physics --example ch11_physics_snapshot`

use bevy::prelude::*;
use ch11_reproducible_physics::run_for;
use ch11_reproducible_physics::snapshot::{
    Keep, positions, restore, save_state, snapshot_app, still_held,
};

const SAVED_AT_S: f64 = 3.0;
const AFTER_S: [f64; 3] = [0.1, 1.0, 5.0];

// ANCHOR: compare
/// The largest distance between a housing in one run and the same housing,
/// by serial number, in the other.
fn largest_gap(a: &mut World, b: &mut World) -> f32 {
    let (a, b) = (positions(a), positions(b));
    a.iter()
        .filter_map(|(serial, p)| {
            let (_, q) = b.iter().find(|(s, _)| s == serial)?;
            Some(p.distance(*q))
        })
        .fold(0.0, f32::max)
}

fn main() {
    let folder = std::env::temp_dir().join("ch11_snapshot");
    std::fs::create_dir_all(&folder).unwrap();
    println!("-- saved at {SAVED_AT_S} s, restored, run on next to the original");
    println!(
        "{:<27} {:>11} {:>11} {:>13}   turntable",
        "what was saved", "gap, 0.1 s", "1 s", "5 s"
    );
    for (label, keep) in [
        ("poses", Keep::Poses),
        ("poses and velocities", Keep::PosesAndVelocities),
        ("and the sleep timers", Keep::SleepTimers),
        ("poses, velocities, no grip", Keep::NoJoint),
    ] {
        let mut original = snapshot_app(true);
        run_for(&mut original, SAVED_AT_S, 1);
        let path = folder.join(format!("{keep:?}.ron"));
        save_state(original.world_mut(), &path, keep);
        let mut restored = restore(&path);
        let mut gaps = Vec::new();
        for after in AFTER_S {
            run_for(&mut original, SAVED_AT_S + after, 1);
            run_for(&mut restored, after, 1);
            gaps.push(largest_gap(original.world_mut(), restored.world_mut()));
        }
        let held = if still_held(restored.world_mut()) {
            "holds"
        } else {
            "dropped it"
        };
        println!(
            "{label:<27} {:>8.1} mm {:>8.1} mm {:>10.1} mm   {held}",
            gaps[0] * 1000.0,
            gaps[1] * 1000.0,
            gaps[2] * 1000.0
        );
    }
}
// ANCHOR_END: compare
