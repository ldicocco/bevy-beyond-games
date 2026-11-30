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
fn a_wire_to_a_missing_node_is_an_error_not_a_panic() {
    // A hand edit removed node 1 but left its wires: `Snarl`'s deserializer
    // does not check that a wire's nodes exist.
    let text = r#"(
        version: 2,
        graph: (
            nodes: {
                0: (value: Sensor(tag: "TT-1", base: 20.0, swing: 0.0,
                        period_s: 10.0, noise: 0.0, seed: 1),
                    pos: (x: 0.0, y: 0.0), open: true),
                2: (value: Plot(label: "p"), pos: (x: 0.0, y: 0.0), open: true),
            },
            wires: [
                (out_pin: (node: 0, output: 0), in_pin: (node: 1, input: 0)),
                (out_pin: (node: 1, output: 0), in_pin: (node: 2, input: 0)),
            ],
        ),
    )"#;
    let file: files::GraphFile = ron::from_str(text).unwrap();
    let errors = compile(&file.graph).unwrap_err();
    let messages: Vec<String> = errors.iter().map(ToString::to_string).collect();
    assert_eq!(
        messages,
        [
            "node 0: output 0 is wired to node 1, which does not exist",
            "node 2: input 0 is wired to node 1, which does not exist",
            "node 2: input 0 is not connected",
        ]
    );
}

#[test]
fn a_moving_average_needs_at_least_one_sample() {
    let mut graph = Snarl::new();
    let probe = graph.insert_node(pos2(0.0, 0.0), sensor());
    let average =
        graph.insert_node(pos2(0.0, 0.0), SignalNode::MovingAverage { window: 0 });
    let plot =
        graph.insert_node(pos2(0.0, 0.0), SignalNode::Plot { label: "p".into() });
    wire(&mut graph, probe, average);
    wire(&mut graph, average, plot);
    let errors = compile(&graph).unwrap_err();
    assert_eq!(errors.len(), 1);
    assert_eq!(errors[0].node, average);
    assert_eq!(
        errors[0].message,
        "the window must hold at least one sample"
    );

    graph[average] = SignalNode::MovingAverage { window: 1 };
    assert!(compile(&graph).is_ok());
}

#[test]
fn a_sensor_needs_a_period() {
    // The editor has no field for the period; only a file can set it.
    let mut graph = Snarl::new();
    let probe = graph.insert_node(pos2(0.0, 0.0), sensor());
    let plot =
        graph.insert_node(pos2(0.0, 0.0), SignalNode::Plot { label: "p".into() });
    wire(&mut graph, probe, plot);
    for bad in [0.0, -20.0, f64::NAN] {
        let SignalNode::Sensor { period_s, .. } = &mut graph[probe] else {
            unreachable!()
        };
        *period_s = bad;
        let errors = compile(&graph).unwrap_err();
        assert_eq!(errors.len(), 1, "period {bad}");
        assert_eq!(errors[0].node, probe);
        assert_eq!(errors[0].message, "the period must be greater than zero");
    }

    graph[probe] = sensor();
    assert!(compile(&graph).is_ok());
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

#[test]
fn every_input_reads_the_slot_of_the_output_wired_to_it() {
    let program = compile(&load("lab.ron")).unwrap();
    let step = |node: NodeId| program.steps.iter().find(|s| s.node == node).unwrap();
    for &(from, to) in &program.wires {
        let slot = step(from.node).outputs[from.output];
        assert_eq!(step(to.node).inputs[to.input], slot);
        assert_eq!(
            program.slot_types[slot],
            step(to.node).kind.inputs()[to.input]
        );
    }
    // One slot per output pin, and no more.
    let outputs: usize = program.steps.iter().map(|s| s.kind.outputs().len()).sum();
    assert_eq!(program.slot_types.len(), outputs);
}

#[test]
fn a_flag_wired_into_a_scalar_input_is_reported_at_the_input() {
    let errors = compile(&load("mixed_types.ron")).unwrap_err();
    let messages: Vec<String> = errors.iter().map(ToString::to_string).collect();
    assert_eq!(
        messages,
        [
            "node 5: input 0 expects a scalar, but is wired to a flag",
            "node 6: input 0 is not connected",
        ]
    );
}

#[test]
fn a_wire_from_a_pin_the_node_does_not_have_is_an_error() {
    let mut graph = Snarl::new();
    let probe = graph.insert_node(pos2(0.0, 0.0), sensor());
    let plot =
        graph.insert_node(pos2(0.0, 0.0), SignalNode::Plot { label: "p".into() });
    // A sensor has one output, number 0.
    graph.connect(
        OutPinId {
            node: probe,
            output: 1,
        },
        InPinId {
            node: plot,
            input: 0,
        },
    );
    let errors = compile(&graph).unwrap_err();
    assert_eq!(errors.len(), 1);
    assert_eq!(errors[0].node, plot);
    assert_eq!(errors[0].message, "wired to a pin that does not exist");
}

#[test]
fn ties_in_the_order_go_to_the_lower_node_id() {
    // Two independent chains, inserted out of order: plot 0 is fed by
    // sensor 2, plot 3 by sensor 1.
    let mut graph = Snarl::new();
    let first_plot =
        graph.insert_node(pos2(0.0, 0.0), SignalNode::Plot { label: "a".into() });
    let first_probe = graph.insert_node(pos2(0.0, 0.0), sensor());
    let second_probe = graph.insert_node(pos2(0.0, 0.0), sensor());
    let second_plot =
        graph.insert_node(pos2(0.0, 0.0), SignalNode::Plot { label: "b".into() });
    wire(&mut graph, first_probe, second_plot);
    wire(&mut graph, second_probe, first_plot);
    let program = compile(&graph).unwrap();
    let order: Vec<usize> = program.steps.iter().map(|s| s.node.0).collect();
    assert_eq!(order, [1, 2, 0, 3]);
}
