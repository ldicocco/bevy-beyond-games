// harness: headless
//! Scripted touch gestures through the input plugin and Bevy's built-in
//! `PanOrbitCamera`, in headless apps: taps, orbits, pans and pinches, with
//! a fixed pivot and without, and with the UI holding the pointer.
//!
//! Demonstrates: TouchInput messages, the gesture recognizer, the
//! controller's motions, pinch zoom, zoom and pitch limits, PointerGate.
//!
//! Run with: `cargo run -p ch04-cameras --example ch04_gesture_trace`

use ch04_cameras::trace::{run, scenarios};

fn main() {
    println!(
        "{:<26}{:<13}{:>6}  {:<14}{:<16}pivot",
        "script", "gestures", "turned", "pitch", "distance"
    );
    for scenario in scenarios() {
        let outcome = run(&scenario);
        let [turned, pitch, distance, pivot] = outcome.result_columns();
        println!(
            "{:<26}{:<13}{:>6}  {:<14}{:<16}{}",
            scenario.name,
            outcome.gestures_text(),
            turned,
            pitch,
            distance,
            pivot
        );
    }
}
