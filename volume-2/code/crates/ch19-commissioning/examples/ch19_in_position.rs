// harness: headless timeout=120
//! How long the arm's feedback says `place`: the twin's own sequence runs
//! the robot cell of `line1-commissioning` for five simulated minutes, and
//! every step in which the arm has been sent to the place spot is sorted
//! into runs of `place` and of `moving`. A controller that polls sees a
//! run only if one of its polls falls into it.
//!
//! Run with: `cargo run -p ch19-commissioning --example ch19_in_position`

use std::collections::BTreeMap;

use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use ch19_commissioning::monitor::{CellState, run_time_s};
use ch19_commissioning::twin::{TwinOptions, commissioning_twin};
use twin2_core::prelude::*;
use twin2_physics::cell::position;

const SECONDS: f64 = 300.0;
const STEP_MS: f64 = 1000.0 / 64.0;

fn main() {
    let options = TwinOptions {
        cell_control: Some(CellControl::Twin),
        watchdog_s: None,
        ..default()
    };
    let mut app = commissioning_twin(&options).expect("the twin");
    // One step per update, so that every step's feedback is seen.
    app.insert_resource(TimeUpdateStrategy::FixedTimesteps(1));
    app.finish();
    app.cleanup();
    // ANCHOR: count
    // Runs of consecutive steps with the feedback at `place`, while the
    // arm is sent there: their lengths, in steps, and how many of each.
    let mut runs: BTreeMap<u32, u32> = BTreeMap::new();
    let (mut run, mut moves) = (0, 0);
    let mut was_sent = false;
    while run_time_s(app.world_mut()) < SECONDS {
        app.update();
        let Some(cell) = CellState::of(app.world_mut()) else {
            continue;
        };
        let sent = cell.arm == position::PLACE;
        if sent && !was_sent {
            moves += 1;
        }
        was_sent = sent;
        if sent && cell.arm_at == position::PLACE {
            run += 1;
        } else if run > 0 {
            *runs.entry(run).or_default() += 1;
            run = 0;
        }
    }
    // ANCHOR_END: count
    let windows: u32 = runs.values().sum();
    println!(
        "{SECONDS:.0} s: {moves} moves to the place spot, {windows} runs of `place`"
    );
    for (steps, count) in runs {
        let ms = f64::from(steps) * STEP_MS;
        println!("  {count:3} runs of {steps} step(s), {ms:4.1} ms");
    }
}
