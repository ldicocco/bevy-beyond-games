//! The compile step and the apply rules, tested without a window.

use std::path::Path;

use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use bevy_egui::egui::pos2;
use ch03_node_graphs::files;
use ch03_node_graphs::prelude::*;
use egui_snarl::{InPinId, NodeId, OutPinId, Snarl};

fn wire(graph: &mut Snarl<SignalNode>, from: NodeId, to: NodeId) {
    graph.connect(
        OutPinId {
            node: from,
            output: 0,
        },
        InPinId { node: to, input: 0 },
    );
}

fn load(name: &str) -> Snarl<SignalNode> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/graphs");
    files::load(&dir.join(name)).unwrap()
}

fn sensor() -> SignalNode {
    SignalNode::Sensor {
        tag: "TT-1".into(),
        base: 20.0,
        swing: 0.0,
        period_s: 10.0,
        noise: 0.0,
        seed: 1,
    }
}

#[test]
fn every_input_is_computed_before_it_is_read() {
    let program = compile(&load("lab.ron")).unwrap();
    let position = |node: NodeId| program.steps.iter().position(|s| s.node == node);
    for &(from, to) in &program.wires {
        assert!(position(from.node) < position(to.node));
    }
}

#[test]
fn only_the_nodes_on_a_cycle_are_reported() {
    let errors = compile(&load("feedback.ron")).unwrap_err();
    let nodes: Vec<usize> = errors.iter().map(|e| e.node.0).collect();
    // Nodes 3 and 4 are downstream of the cycle, not on it.
    assert_eq!(nodes, [1, 2]);
}

#[test]
fn a_file_can_break_the_rules_the_editor_enforces() {
    let mut graph = Snarl::new();
    let a = graph.insert_node(pos2(0.0, 0.0), sensor());
    let b = graph.insert_node(pos2(0.0, 0.0), sensor());
    let plot =
        graph.insert_node(pos2(0.0, 0.0), SignalNode::Plot { label: "p".into() });
    // `Snarl::connect` does not ask the viewer: two wires into one input.
    wire(&mut graph, a, plot);
    wire(&mut graph, b, plot);
    let errors = compile(&graph).unwrap_err();
    assert_eq!(errors.len(), 1);
    assert_eq!(errors[0].message, "input 0 has two wires");
}

#[test]
fn an_older_file_reads_a_renamed_kind() {
    let graph = load("lab_v1.ron");
    assert!(matches!(
        graph[NodeId(1)],
        SignalNode::MovingAverage { window: 32 }
    ));
}

/// Runs `graph` for `steps` fixed steps and returns the app.
fn run(graph: &Snarl<SignalNode>, steps: u32) -> App {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, SignalGraphPlugin))
        .insert_resource(TimeUpdateStrategy::FixedTimesteps(1));
    app.finish();
    app.cleanup();
    app.world_mut()
        .resource_mut::<RunningGraph>()
        .apply(graph)
        .unwrap();
    for _ in 0..=steps {
        app.update();
    }
    app
}

fn plot_points(app: &App) -> usize {
    let running = app.world().resource::<RunningGraph>();
    running.plots().map(|(_, history)| history.len()).sum()
}

#[test]
fn applying_an_unchanged_graph_keeps_the_state() {
    let mut graph = load("lab.ron");
    let mut app = run(&graph, 10);
    assert_eq!(plot_points(&app), 20); // two plots, ten points each

    // Moving a node changes nothing that runs.
    graph.get_node_info_mut(NodeId(5)).unwrap().pos = pos2(500.0, 500.0);
    let mut running = app.world_mut().resource_mut::<RunningGraph>();
    assert!(running.is_running(&graph));
    running.apply(&graph).unwrap();
    assert_eq!(plot_points(&app), 20);

    // A changed parameter restarts that node, and only that node.
    if let SignalNode::Plot { label } = &mut graph[NodeId(5)] {
        *label = "renamed".into();
    }
    let mut running = app.world_mut().resource_mut::<RunningGraph>();
    assert!(!running.is_running(&graph));
    running.apply(&graph).unwrap();
    assert_eq!(plot_points(&app), 10);
}

#[test]
fn a_failed_apply_leaves_the_running_graph_alone() {
    let mut graph = load("lab.ron");
    let mut app = run(&graph, 5);
    graph.insert_node(
        pos2(0.0, 0.0),
        SignalNode::Alarm {
            label: "loose".into(),
        },
    );
    let mut running = app.world_mut().resource_mut::<RunningGraph>();
    assert!(running.apply(&graph).is_err());
    assert_eq!(running.len(), 9);
}
