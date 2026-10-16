// harness: headless
//! Loads saved signal graphs, compiles them, and runs the valid one.
//!
//! Three files are rejected, each for its own reasons: a cycle; a flag wired
//! into a scalar input and an input left unconnected; a node kind that the
//! tool does not know. Two compile: a graph saved by an older version of the
//! format, and the laboratory graph, which then runs for a thousand fixed
//! steps without a window. The alarm events it raises are printed.
//!
//! Run with: `cargo run -p ch03-node-graphs --example ch03_graph_compile`

use std::path::Path;

use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use ch03_node_graphs::files;
use ch03_node_graphs::prelude::*;
use egui_snarl::Snarl;

const FILES: [&str; 5] = [
    "feedback.ron",
    "mixed_types.ron",
    "retired.ron",
    "lab_v1.ron",
    "lab.ron",
];
const STEPS: u32 = 1000;

fn main() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/graphs");
    let mut lab = None;
    for name in FILES {
        if let Some(graph) = check(&dir.join(name)) {
            lab = Some(graph);
        }
    }
    println!();
    run(lab.expect("lab.ron compiles"));
}

// ANCHOR: check
/// Loads and compiles one file, and says what is wrong with it, if anything.
fn check(path: &Path) -> Option<Snarl<SignalNode>> {
    let name = path.file_name().unwrap().to_string_lossy();
    let graph = match files::load(path) {
        Ok(graph) => graph,
        Err(error) => {
            println!("{name}: not loaded\n    {error}");
            return None;
        }
    };
    match compile(&graph) {
        Ok(program) => {
            println!("{name}: compiles to {} steps", program.steps.len());
            Some(graph)
        }
        Err(errors) => {
            println!("{name}: {} problems", errors.len());
            for error in errors {
                println!("    {error}");
            }
            None
        }
    }
}
// ANCHOR_END: check

// ANCHOR: run
/// Runs the graph headless: every `update` is exactly one fixed step.
fn run(graph: Snarl<SignalNode>) {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, SignalGraphPlugin))
        .insert_resource(TimeUpdateStrategy::FixedTimesteps(1))
        .add_observer(print_alarm);
    app.finish();
    app.cleanup();
    app.world_mut()
        .resource_mut::<RunningGraph>()
        .apply(&graph)
        .expect("the graph compiled above");

    println!("running lab.ron for {STEPS} fixed steps");
    // The first update only starts the clock: it records the first instant.
    // Every later one advances it by exactly one fixed step.
    for _ in 0..=STEPS {
        app.update();
    }

    let elapsed = app.world().resource::<Time<Fixed>>().elapsed_secs_f64();
    println!("simulated {elapsed:.3} s");
    for (label, history) in app.world().resource::<RunningGraph>().plots() {
        let values = history.iter().map(|[_, y]| *y);
        let low = values.clone().fold(f64::INFINITY, f64::min);
        let high = values.fold(f64::NEG_INFINITY, f64::max);
        println!("plot {label:<10} {low:6.2} to {high:6.2}");
    }
}

fn print_alarm(alarm: On<AlarmChanged>) {
    let state = if alarm.on { "ON" } else { "off" };
    println!("[{:6.3} s] {:<18} {state}", alarm.at_s, alarm.label);
}
// ANCHOR_END: run
