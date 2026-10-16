// harness: headless timeout=120
//! The trial of the two input crates: the same key presses, with the same
//! focus, through bevy_enhanced_input and through leafwing-input-manager
//! (with one input map per context, and with one map for all), printing
//! the commands each one ran. "Primary" is Cmd on macOS and Ctrl elsewhere.
//!
//! Run with: `cargo run -p ch05-input-actions --example ch05_shortcut_trial`

use ch05_input_actions::trial::{InputCrate, Scenario, run, scenarios, summary};

// ANCHOR: main
const CRATES: [InputCrate; 3] = [
    InputCrate::Enhanced,
    InputCrate::LeafwingPerContext,
    InputCrate::Leafwing,
];

fn main() {
    let header = [
        "keys",
        "enhanced_input",
        "leafwing, 5 maps",
        "leafwing, 1 map",
    ];
    println!(
        "{:<28} {:<16} {:<18} {}",
        header[0], header[1], header[2], header[3]
    );
    for scenario in scenarios() {
        row(&scenario, true);
    }
    // What the crates do on their own, without the rule that a shortcut
    // runs only in the frame its key goes down.
    println!("\nwithout RequireKeyPress:");
    for scenario in scenarios() {
        if matches!(
            scenario.name,
            "Primary+S, Primary up first" | "Pause rebound to held P"
        ) {
            row(&scenario, false);
        }
    }
}

fn row(scenario: &Scenario, require_press: bool) {
    let [a, b, c] = CRATES.map(|input| summary(&run(input, scenario, require_press)));
    println!("{:<28} {a:<16} {b:<18} {c}", scenario.name);
}
// ANCHOR_END: main
