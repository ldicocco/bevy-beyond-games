// harness: window frame=480
//! A signal-conditioning graph for a laboratory temperature probe, edited
//! with egui-snarl and run in `FixedUpdate`.
//!
//! The canvas shows a draft. "Apply" compiles it: a valid draft replaces the
//! running graph, an invalid one gets its problems marked on the nodes and
//! leaves the running graph alone. Output pins show the running graph's
//! latest values; the panel on the right plots the Plot nodes and lists the
//! alarms. At 4 s a short script does what a user might: it adds a Limit
//! node, forgets to wire it, and applies.
//!
//! Controls: drag a node to move it; drag from an output pin to an input pin
//! to wire them; right-click the canvas to add a node, a node to remove it, a
//! pin or a wire to disconnect. Drag or scroll the background to pan,
//! Ctrl+scroll (Cmd+scroll on macOS) to zoom, double-click to fit the graph.
//! Shift+drag selects a rectangle. "Save" and "Open" use `signal_graph.ron`
//! in the working directory.
//!
//! Run with: `cargo run -p ch03-node-graphs --example ch03_signal_graph`

use std::path::Path;

use bevy::prelude::*;
use bevy_egui::{EguiContexts, EguiPlugin, EguiPrimaryContextPass, egui};
use ch03_node_graphs::files;
use ch03_node_graphs::prelude::*;
use ch03_node_graphs::viewer::{self, ERROR_COLOR, FLAG_COLOR};
use egui_plot::{Legend, Line, Plot, PlotPoints};
use egui_snarl::Snarl;
use egui_snarl::ui::SnarlWidget;

/// Where "Save" writes and "Open" reads.
const SAVED: &str = "signal_graph.ron";

// ANCHOR: resources
/// The graph in the editor: a draft that the user changes freely.
#[derive(Resource)]
struct Draft(Snarl<SignalNode>);

/// The outcome of the last action, and the problems of the last failed
/// apply, which the viewer marks on the nodes.
#[derive(Resource, Default)]
struct Status {
    message: String,
    errors: Vec<CompileError>,
}
// ANCHOR_END: resources

/// Every alarm event, oldest first.
#[derive(Resource, Default)]
struct AlarmLog(Vec<(f64, String, bool)>);

fn main() {
    App::new()
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: "Signal graph".into(),
                resolution: (1600, 900).into(),
                ..default()
            }),
            ..default()
        }))
        .add_plugins((EguiPlugin::default(), SignalGraphPlugin))
        .init_resource::<Status>()
        .init_resource::<AlarmLog>()
        .add_observer(log_alarm)
        .add_systems(Startup, setup)
        .add_systems(Update, demo_script)
        .add_systems(EguiPrimaryContextPass, editor)
        .run();
}

fn setup(
    mut commands: Commands,
    mut running: ResMut<RunningGraph>,
    mut status: ResMut<Status>,
) {
    commands.spawn(Camera2d);
    let preset = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/graphs/lab.ron");
    let graph = files::load(&preset).expect("the preset graph loads");
    apply(&graph, &mut running, &mut status);
    commands.insert_resource(Draft(graph));
}

// ANCHOR: apply
/// The only way from the draft to the running graph.
fn apply(draft: &Snarl<SignalNode>, running: &mut RunningGraph, status: &mut Status) {
    match running.apply(draft) {
        Ok(()) => {
            status.message = format!("Applied: {} nodes run.", running.len());
            status.errors.clear();
        }
        Err(errors) => {
            let problems = match errors.len() {
                1 => "1 problem".to_owned(),
                n => format!("{n} problems"),
            };
            status.message =
                format!("Not applied: {problems}. The running graph is unchanged.");
            status.errors = errors;
        }
    }
}
// ANCHOR_END: apply

fn log_alarm(alarm: On<AlarmChanged>, mut log: ResMut<AlarmLog>) {
    log.0.push((alarm.at_s, alarm.label.clone(), alarm.on));
}

/// At 4 s, adds a Limit node without wiring it, and applies.
fn demo_script(
    time: Res<Time>,
    mut done: Local<bool>,
    mut draft: ResMut<Draft>,
    mut running: ResMut<RunningGraph>,
    mut status: ResMut<Status>,
) {
    if *done || time.elapsed_secs() < 4.0 {
        return;
    }
    *done = true;
    let limit = SignalNode::Limit {
        high: 25.0,
        hysteresis: 0.5,
    };
    draft.0.insert_node(egui::pos2(800.0, 200.0), limit);
    apply(&draft.0, &mut running, &mut status);
}

// ANCHOR: editor
fn editor(
    mut contexts: EguiContexts,
    mut draft: ResMut<Draft>,
    mut running: ResMut<RunningGraph>,
    mut status: ResMut<Status>,
    alarms: Res<AlarmLog>,
    time: Res<Time<Virtual>>,
) -> Result {
    let ctx = contexts.ctx_mut()?;
    // egui 0.36 shows panels inside a `Ui`; this one covers the window.
    let mut root = egui::Ui::new(
        ctx.clone(),
        "root".into(),
        egui::UiBuilder::new()
            .layer_id(egui::LayerId::background())
            .max_rect(ctx.viewport_rect()),
    );

    egui::Panel::top("toolbar").show(&mut root, |ui| {
        ui.horizontal(|ui| {
            if ui.button("Apply").clicked() {
                apply(&draft.0, &mut running, &mut status);
            }
            if ui.button("Save").clicked() {
                status.message = match files::save(&draft.0, Path::new(SAVED)) {
                    Ok(()) => format!("Saved {SAVED}."),
                    Err(e) => format!("Not saved: {e}"),
                };
            }
            if ui.button("Open").clicked() {
                status.message = match files::load(Path::new(SAVED)) {
                    Ok(graph) => {
                        draft.0 = graph;
                        format!("Opened {SAVED}. Apply runs it.")
                    }
                    Err(e) => format!("Not opened: {e}"),
                };
            }
            ui.separator();
            if running.is_running(&draft.0) {
                ui.label("The draft is the running graph.");
            } else {
                ui.colored_label(FLAG_COLOR, "The draft has changes. Apply runs them.");
            }
            ui.separator();
            if status.errors.is_empty() {
                ui.label(&status.message);
            } else {
                ui.colored_label(ERROR_COLOR, &status.message);
            }
            ui.separator();
            ui.label(format!("t = {:.1} s", time.elapsed_secs()));
        });
    });

    egui::Panel::right("monitor")
        .default_size(420.0)
        .show(&mut root, |ui| monitor(ui, &running, &status, &alarms));

    // ANCHOR: widget
    egui::CentralPanel::default().show(&mut root, |ui| {
        let mut viewer = SignalViewer {
            running: &running,
            errors: &status.errors,
        };
        SnarlWidget::new()
            .id(egui::Id::new("signal-graph"))
            .style(viewer::style())
            .show(&mut draft.0, &mut viewer, ui);
    });
    // ANCHOR_END: widget
    Ok(())
}
// ANCHOR_END: editor

/// The plots of the running graph, the problems of the last apply, and the
/// latest alarm events.
fn monitor(
    ui: &mut egui::Ui,
    running: &RunningGraph,
    status: &Status,
    alarms: &AlarmLog,
) {
    ui.heading("Plots");
    Plot::new("plots")
        .height(320.0)
        .legend(Legend::default())
        .show(ui, |plot| {
            for (label, history) in running.plots() {
                let points: PlotPoints = history.iter().copied().collect();
                plot.line(Line::new(label, points));
            }
        });

    if !status.errors.is_empty() {
        ui.heading("Problems");
        for error in &status.errors {
            ui.colored_label(ERROR_COLOR, error.to_string());
        }
    }

    ui.heading("Alarms");
    for (at_s, label, on) in alarms.0.iter().rev().take(14) {
        let text = format!("{at_s:7.2} s  {label}  {}", if *on { "ON" } else { "off" });
        if *on {
            ui.colored_label(FLAG_COLOR, text);
        } else {
            ui.label(text);
        }
    }
}
