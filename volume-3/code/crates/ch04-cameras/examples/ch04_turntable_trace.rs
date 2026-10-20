// harness: headless
//! The scripts of `ch04_gesture_trace`, played through
//! `bevy_panorbit_camera`'s touch input instead of this chapter's, in
//! headless apps. The script in which the UI holds the pointer is left out:
//! the crate asks egui itself, and these apps have no egui.
//!
//! Demonstrates: the turntable's touch gestures, its zoom and pitch limits,
//! and how its orbit and pinch scale.
//!
//! Run with: `cargo run -p ch04-cameras --example ch04_turntable_trace`

use ch04_cameras::trace::scenarios;
use ch04_cameras::turntable::run_turntable;

fn main() {
    println!(
        "{:<26}{:>6}  {:<14}{:<16}pivot",
        "script", "turned", "pitch", "distance"
    );
    for scenario in scenarios().iter().filter(|s| s.gate_open) {
        let outcome = run_turntable(scenario);
        let [turned, pitch, distance, pivot] = outcome.result_columns();
        println!(
            "{:<26}{:>6}  {:<14}{:<16}{}",
            scenario.name, turned, pitch, distance, pivot
        );
    }
}
