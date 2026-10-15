//! Live evaluation of the dataflow graph.

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;

use crate::edges::{EdgeFrom, IncomingEdges};
use crate::nodes::{NodeKind, Port, ValueLabel};

pub struct EvalPlugin;

impl Plugin for EvalPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, (evaluate_graph, update_labels).chain());
    }
}

/// The value a node currently outputs (`None`: an input is missing, or a cycle).
#[derive(Component, Default, PartialEq)]
pub struct NodeValue(pub Option<f32>);

// ANCHOR: graph_param
/// A read-only view of the graph, bundled as a custom system parameter so the
/// traversal code does not need a long list of queries.
#[derive(SystemParam)]
pub struct Graph<'w, 's> {
    nodes: Query<'w, 's, (&'static NodeKind, &'static Children)>,
    ports: Query<'w, 's, (&'static Port, Option<&'static IncomingEdges>)>,
    edges: Query<'w, 's, &'static EdgeFrom>,
    parents: Query<'w, 's, &'static ChildOf>,
}

impl Graph<'_, '_> {
    /// The node whose output is wired into input `index` of `node`.
    fn source_of(&self, node: Entity, index: u8) -> Option<Entity> {
        let (_, children) = self.nodes.get(node).ok()?;
        let edge = children
            .iter()
            .find_map(|child| match self.ports.get(child) {
                Ok((Port::Input(i), Some(incoming))) if *i == index => {
                    incoming.iter().next()
                }
                _ => None,
            })?;
        // edge -> output port -> the port's parent node
        let output_port = self.edges.get(edge).ok()?.0;
        Some(self.parents.get(output_port).ok()?.parent())
    }

    /// Evaluates `node` recursively. `visiting` holds the nodes on the current
    /// path, so a cycle evaluates to `None` instead of recursing forever.
    pub fn evaluate(&self, node: Entity, visiting: &mut Vec<Entity>) -> Option<f32> {
        if visiting.contains(&node) {
            return None;
        }
        visiting.push(node);
        let mut input = |index| {
            let source = self.source_of(node, index)?;
            self.evaluate(source, visiting)
        };
        let value = match self.nodes.get(node).ok()?.0 {
            NodeKind::Constant(value) => Some(*value),
            NodeKind::Add => input(0).zip(input(1)).map(|(a, b)| a + b),
            NodeKind::Multiply => input(0).zip(input(1)).map(|(a, b)| a * b),
            NodeKind::Display => input(0),
        };
        visiting.pop();
        value
    }
}
// ANCHOR_END: graph_param

// ANCHOR: evaluate
fn evaluate_graph(graph: Graph, mut values: Query<(Entity, &mut NodeValue)>) {
    for (node, mut value) in &mut values {
        // `set_if_neq` only marks the component changed if the value differs,
        // so `Changed<NodeValue>` below fires only when a result changes.
        value.set_if_neq(NodeValue(graph.evaluate(node, &mut Vec::new())));
    }
}

fn update_labels(
    nodes: Query<
        (&Name, &NodeKind, &NodeValue, &Children),
        Or<(Changed<NodeValue>, Changed<NodeKind>)>,
    >,
    mut labels: Query<&mut Text2d, With<ValueLabel>>,
    time: Res<Time>,
) {
    for (name, kind, value, children) in &nodes {
        let text = match (kind, value.0) {
            (NodeKind::Constant(constant), _) => format!("{constant:.1}"),
            (_, Some(value)) => format!("= {value:.2}"),
            (_, None) => "?".to_string(),
        };
        if matches!(kind, NodeKind::Display) {
            println!("[{:>5.2} s] {name}: {text}", time.elapsed_secs());
        }
        for child in children.iter() {
            if let Ok(mut label) = labels.get_mut(child) {
                label.0 = text.clone();
            }
        }
    }
}
// ANCHOR_END: evaluate
