// harness: headless
//! Schedule graphs of the cell's outfeed, which runs on Avian: the schedule
//! that runs the physics step and the two schedules inside it, drawn as
//! Graphviz DOT files with bevy_mod_debugdump, and the same schedules as
//! data, from the handler of BRP's `schedule.graph`.
//!
//! Writes the DOT files and one `schedule.graph` response to `--out DIR`
//! (default `target/ch06-graphs`), prints what the data says, then runs the
//! outfeed for ten simulated seconds: what the light barrier saw, and what
//! the physics step cost.
//!
//! Render a graph with Graphviz: `dot -Tsvg physics_schedule.dot -o x.svg`
//!
//! Run with: `cargo run -p ch06-developer-tooling --example ch06_schedule_graphs`

use std::path::PathBuf;

use avian3d::diagnostics::{PhysicsTotalDiagnostics, PhysicsTotalDiagnosticsPlugin};
use avian3d::prelude::*;
use bevy::diagnostic::DiagnosticsStore;
use bevy::ecs::intern::Interned;
use bevy::ecs::schedule::ScheduleLabel;
use bevy::prelude::*;
use bevy::remote::RemotePlugin;
use bevy::remote::builtin_methods::schedule_graph;
use bevy::time::TimeUpdateStrategy;
use bevy_mod_debugdump::schedule_graph::Settings;
use bevy_mod_debugdump::schedule_graph::settings::{RankDir, Style};
use bevy_mod_debugdump::schedule_graph_dot;
use ch06_developer_tooling::physics::{Outfeed, OutfeedPlugin, physics_plugins};
use serde_json::{Value, json};

// ANCHOR: app
/// The outfeed without a window: Avian needs transforms, and nothing else
/// beyond `MinimalPlugins` with the features this crate enables.
fn outfeed_app() -> App {
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        TransformPlugin,
        physics_plugins(),
        // Avian's timers, in Bevy's `DiagnosticsStore`.
        PhysicsDiagnosticsPlugin,
        PhysicsTotalDiagnosticsPlugin,
        OutfeedPlugin,
        // BRP without a transport, for the `schedule.graph` handler.
        RemotePlugin::default(),
    ))
    // Every update runs exactly one fixed step (Volume 1, Chapter 9).
    .insert_resource(TimeUpdateStrategy::FixedTimesteps(1));
    // Avian creates resources in `finish`; an app updated by hand must
    // call it (Volume 2, Chapter 7).
    app.finish();
    app.cleanup();
    app
}
// ANCHOR_END: app

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let out = args
        .iter()
        .position(|a| a == "--out")
        .and_then(|i| args.get(i + 1))
        .map_or_else(|| PathBuf::from("target/ch06-graphs"), PathBuf::from);
    std::fs::create_dir_all(&out).expect("cannot create the output folder");

    let mut app = outfeed_app();
    let schedules: [(&str, Interned<dyn ScheduleLabel>); 3] = [
        ("fixed_post_update", FixedPostUpdate.intern()),
        ("physics_schedule", PhysicsSchedule.intern()),
        ("substep_schedule", SubstepSchedule.intern()),
    ];

    // ANCHOR: dump
    // Light colors for print, and top to bottom, which suits a page.
    let style = Style {
        schedule_rankdir: RankDir::TopDown,
        ..Style::light()
    };
    let settings = || Settings {
        style: style.clone(),
        ..default()
    };
    // `Settings` holds closures, so each graph gets its own. The first
    // also draws unordered pairs of systems whose accesses conflict.
    let graphs = [
        (
            "fixed_post_update",
            schedules[0].1,
            Settings {
                ambiguity_enable: true,
                ..settings()
            },
        ),
        // The same, with only the outfeed's systems and Avian's own
        // (`avian3d::schedule`), and what they are ordered against.
        (
            "fixed_post_update_outfeed",
            schedules[0].1,
            Settings {
                ambiguity_enable: true,
                ..settings()
            }
            .filter_name(|name| {
                name.starts_with("ch06_developer_tooling")
                    || name.starts_with("avian3d::schedule")
            }),
        ),
        ("physics_schedule", schedules[1].1, settings()),
        ("substep_schedule", schedules[2].1, settings()),
    ];
    println!("DOT files in {}:", out.display());
    for (name, label, settings) in graphs {
        let dot = schedule_graph_dot(&mut app, label, &settings);
        let path = out.join(format!("{name}.dot"));
        std::fs::write(&path, &dot).expect("cannot write a DOT file");
        println!("  {:<30} {:>6} bytes", format!("{name}.dot"), dot.len());
    }
    // ANCHOR_END: dump

    // ANCHOR: schedule_graph
    // The handler BRP runs for `schedule.graph`, called without HTTP.
    println!("schedule.graph:");
    for (name, label) in schedules {
        let params = json!({ "schedule_label": format!("{label:?}") });
        let response = schedule_graph(In(Some(params)), app.world_mut())
            .expect("schedule.graph failed");
        let data = &response["schedule_data"];
        let count = |key: &str| data[key].as_array().map_or(0, Vec::len);
        println!(
            "  {:<16} {:>3} systems {:>3} sets {:>3} orderings {:>3} conflicts",
            data["name"].as_str().unwrap_or(name),
            count("systems"),
            count("system_sets"),
            count("dependency"),
            count("conflicts"),
        );
        if name == "fixed_post_update" {
            let path = out.join(format!("{name}.json"));
            let text = serde_json::to_string_pretty(&response).expect("not JSON");
            std::fs::write(path, text).expect("cannot write the response");
            for system in ["drive_pusher", "read_barrier"] {
                println!("    {}", access(data, system));
            }
        }
    }
    // ANCHOR_END: schedule_graph

    run_outfeed(&mut app);
}

/// What one system reads and writes, from `schedule.graph`'s data.
fn access(data: &Value, short_name: &str) -> String {
    let components = data["components"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();
    let name_of = |index: &Value| {
        let full = components[index.as_u64().unwrap_or(0) as usize]["name"]
            .as_str()
            .unwrap_or("?");
        short(full)
    };
    let systems = data["systems"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();
    let Some(system) = systems.iter().find(|s| {
        s["name"]
            .as_str()
            .is_some_and(|n| n.ends_with(&format!("::{short_name}")))
    }) else {
        return format!("{short_name}: not found");
    };
    let (mut reads, mut writes) = (Vec::new(), Vec::new());
    for filtered in system["filtered_accesses"].as_array().into_iter().flatten() {
        let access = &filtered["access"];
        reads.extend(
            access["reads"]
                .as_array()
                .into_iter()
                .flatten()
                .map(name_of),
        );
        writes.extend(
            access["writes"]
                .as_array()
                .into_iter()
                .flatten()
                .map(name_of),
        );
    }
    reads.retain(|r| !writes.contains(r));
    reads.sort();
    reads.dedup();
    writes.sort();
    writes.dedup();
    format!("{short_name}: reads {reads:?}, writes {writes:?}")
}

/// `avian3d::dynamics::...::LinearVelocity` -> `LinearVelocity`, generics
/// shortened the same way.
fn short(full: &str) -> String {
    let mut out = String::new();
    for (i, part) in full.split('<').enumerate() {
        if i > 0 {
            out.push('<');
        }
        out.push_str(part.rsplit("::").next().unwrap_or(part));
    }
    out
}

// ANCHOR: run
fn run_outfeed(app: &mut App) {
    let steps = 640; // ten seconds at 64 Hz
    for _ in 0..steps {
        app.update();
    }
    let world = app.world();
    let outfeed = world.resource::<Outfeed>();
    let times: Vec<String> = outfeed
        .detections
        .iter()
        .map(|t| format!("{t:.2} s"))
        .collect();
    println!("ran {steps} fixed steps ({:.1} s):", steps as f32 / 64.0);
    println!(
        "  {} boxes fed; the barrier saw boxes at {}",
        outfeed.boxes_fed,
        times.join(", ")
    );
    let store = world.resource::<DiagnosticsStore>();
    let step = store
        .get(PhysicsTotalDiagnostics::STEP_TIME)
        .and_then(|d| d.average());
    if let Some(ms) = step {
        println!("  physics step: {ms:.3} ms on average (avian/total_step_time)");
    }
}
// ANCHOR_END: run
