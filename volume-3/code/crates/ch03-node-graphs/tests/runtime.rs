//! What the nodes compute when the compiled program runs, and graph files
//! that are saved and loaded again.

use std::path::{Path, PathBuf};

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

fn add(graph: &mut Snarl<SignalNode>, node: SignalNode) -> NodeId {
    graph.insert_node(pos2(0.0, 0.0), node)
}

fn probe(base: f64, swing: f64, period_s: f64, noise: f64) -> SignalNode {
    SignalNode::Sensor {
        tag: "TT-1".into(),
        base,
        swing,
        period_s,
        noise,
        seed: 7,
    }
}

fn plot(label: &str) -> SignalNode {
    SignalNode::Plot {
        label: label.into(),
    }
}

/// Every alarm event, in order: whether it came on, and when.
#[derive(Resource, Default)]
struct Events(Vec<(bool, f64)>);

/// Runs `graph` for `steps` fixed steps of 1/64 s and returns the app.
fn run(graph: &Snarl<SignalNode>, steps: u32) -> App {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, SignalGraphPlugin))
        .insert_resource(TimeUpdateStrategy::FixedTimesteps(1))
        .init_resource::<Events>()
        .add_observer(|alarm: On<AlarmChanged>, mut events: ResMut<Events>| {
            events.0.push((alarm.on, alarm.at_s));
        });
    app.finish();
    app.cleanup();
    app.world_mut()
        .resource_mut::<RunningGraph>()
        .apply(graph)
        .unwrap();
    // The first update only starts the clock.
    for _ in 0..=steps {
        app.update();
    }
    app
}

fn history(app: &App, label: &str) -> Vec<[f64; 2]> {
    let running = app.world().resource::<RunningGraph>();
    let (_, history) = running.plots().find(|(l, _)| *l == label).unwrap();
    history.iter().copied().collect()
}

#[test]
fn a_scale_node_computes_gain_times_input_plus_offset() {
    let mut graph = Snarl::new();
    let sensor = add(&mut graph, probe(20.0, 0.0, 10.0, 0.0));
    let scale = add(
        &mut graph,
        SignalNode::Scale {
            gain: 2.0,
            offset: 1.0,
        },
    );
    let out = add(&mut graph, plot("scaled"));
    wire(&mut graph, sensor, scale);
    wire(&mut graph, scale, out);
    let app = run(&graph, 5);

    let running = app.world().resource::<RunningGraph>();
    let pin = OutPinId {
        node: scale,
        output: 0,
    };
    assert_eq!(
        running.output_value(pin, &graph[scale]),
        Some(Value::Scalar(41.0))
    );
    // Asked about another kind of node, as after the id was reused: nothing.
    assert_eq!(running.output_value(pin, &plot("other")), None);
    let values: Vec<f64> = history(&app, "scaled").iter().map(|p| p[1]).collect();
    assert_eq!(values, [41.0; 5]);
}

#[test]
fn a_moving_average_is_the_mean_of_the_last_window_samples() {
    let mut graph = Snarl::new();
    let sensor = add(&mut graph, probe(20.0, 3.0, 2.0, 0.5));
    let average = add(&mut graph, SignalNode::MovingAverage { window: 4 });
    let raw = add(&mut graph, plot("raw"));
    let filtered = add(&mut graph, plot("filtered"));
    wire(&mut graph, sensor, raw);
    wire(&mut graph, sensor, average);
    wire(&mut graph, average, filtered);
    let app = run(&graph, 40);

    let raw = history(&app, "raw");
    let filtered = history(&app, "filtered");
    assert_eq!(raw.len(), 40);
    assert_eq!(filtered.len(), 40);
    for (i, [t, mean]) in filtered.iter().copied().enumerate() {
        // Fewer samples until the window has filled.
        let window = &raw[i.saturating_sub(3)..=i];
        let expected = window.iter().map(|p| p[1]).sum::<f64>() / window.len() as f64;
        assert_eq!(t, raw[i][0]);
        assert!(
            (mean - expected).abs() < 1e-9,
            "step {i}: {mean} != {expected}"
        );
    }
}

#[test]
fn a_limit_switches_off_only_below_its_hysteresis_and_an_alarm_reports_changes() {
    // 10 sin(2 pi t / 4), without noise: above 5 from t = 1/3 s, below 5
    // again after 5/3 s, below 3 after about 1.806 s.
    let mut graph = Snarl::new();
    let sensor = add(&mut graph, probe(0.0, 10.0, 4.0, 0.0));
    let limit = add(
        &mut graph,
        SignalNode::Limit {
            high: 5.0,
            hysteresis: 2.0,
        },
    );
    let alarm = add(
        &mut graph,
        SignalNode::Alarm {
            label: "high".into(),
        },
    );
    wire(&mut graph, sensor, limit);
    wire(&mut graph, limit, alarm);
    let app = run(&graph, 256); // four seconds: one period

    // Two events, not one per tick: on at the first step past 1/3 s
    // (22/64 s), off at the first step past 1.806 s (116/64 s).
    let events = &app.world().resource::<Events>().0;
    assert_eq!(*events, [(true, 22.0 / 64.0), (false, 116.0 / 64.0)]);
    let pin = OutPinId {
        node: limit,
        output: 0,
    };
    let running = app.world().resource::<RunningGraph>();
    assert_eq!(
        running.output_value(pin, &graph[limit]),
        Some(Value::Flag(false))
    );
}

#[test]
fn a_plot_keeps_at_most_its_number_of_points() {
    use ch03_node_graphs::runtime::PLOT_POINTS;
    let mut graph = Snarl::new();
    let sensor = add(&mut graph, probe(20.0, 0.0, 10.0, 0.0));
    let out = add(&mut graph, plot("p"));
    wire(&mut graph, sensor, out);
    let steps = PLOT_POINTS as u32 + 10;
    let app = run(&graph, steps);
    let points = history(&app, "p");
    assert_eq!(points.len(), PLOT_POINTS);
    // The oldest points went first: the last one is the latest tick.
    assert_eq!(points.last().unwrap()[0], f64::from(steps) / 64.0);
}

/// A file in this test binary's own temporary directory.
fn temporary(name: &str) -> PathBuf {
    Path::new(env!("CARGO_TARGET_TMPDIR")).join(name)
}

fn load(name: &str) -> Snarl<SignalNode> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/graphs");
    files::load(&dir.join(name)).unwrap()
}

#[test]
fn a_saved_graph_loads_back_with_its_nodes_positions_and_wires() {
    let graph = load("lab.ron");
    let path = temporary("ch03-saved-lab.ron");
    files::save(&graph, &path).unwrap();
    let loaded = files::load(&path).unwrap();

    let nodes = |g: &Snarl<SignalNode>| {
        g.nodes_pos_ids()
            .map(|(id, pos, node)| (id, pos, node.clone()))
            .collect::<Vec<_>>()
    };
    let wires = |g: &Snarl<SignalNode>| {
        let mut wires: Vec<(OutPinId, InPinId)> = g.wires().collect();
        wires.sort();
        wires
    };
    assert_eq!(nodes(&loaded), nodes(&graph));
    assert_eq!(wires(&loaded), wires(&graph));
}

#[test]
fn a_file_from_a_newer_version_is_refused() {
    let path = temporary("ch03-newer.ron");
    files::save(&load("lab.ron"), &path).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    let newer = text.replace(
        &format!("version: {}", files::FORMAT_VERSION),
        &format!("version: {}", files::FORMAT_VERSION + 1),
    );
    assert_ne!(newer, text);
    std::fs::write(&path, newer).unwrap();
    let error = files::load(&path).err().unwrap();
    assert_eq!(error, "format version 3 is newer than this tool");
}
