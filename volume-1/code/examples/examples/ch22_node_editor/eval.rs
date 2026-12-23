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
        let (kind, _) = self.nodes.get(node).ok()?;
        if visiting.contains(&node) {
            return None;
        }
        visiting.push(node);
        let mut input = |index| {
            let source = self.source_of(node, index)?;
            self.evaluate(source, visiting)
        };
        let value = match kind {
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

#[cfg(test)]
mod tests {
    use bevy::ecs::system::RunSystemOnce;

    use super::*;
    use crate::edges::Connect;

    /// A node with its port children, as `spawn_node` builds it (without meshes).
    struct TestNode {
        node: Entity,
        inputs: Vec<Entity>,
        output: Option<Entity>,
    }

    fn spawn(world: &mut World, kind: NodeKind) -> TestNode {
        let node = world.spawn(kind).id();
        let inputs = (0..kind.input_count())
            .map(|i| world.spawn((Port::Input(i), ChildOf(node))).id())
            .collect();
        let output = (!matches!(kind, NodeKind::Display))
            .then(|| world.spawn((Port::Output, ChildOf(node))).id());
        TestNode {
            node,
            inputs,
            output,
        }
    }

    fn connect(world: &mut World, from: &TestNode, to: &TestNode, input: usize) {
        Connect {
            from: from.output.unwrap(),
            to: to.inputs[input],
        }
        .apply(world);
    }

    fn value(world: &mut World, node: &TestNode) -> Option<f32> {
        world.run_system_once(evaluate_graph).unwrap();
        world.get::<NodeValue>(node.node).unwrap().0
    }

    fn edge_count(world: &mut World) -> usize {
        world.query::<&EdgeFrom>().iter(world).count()
    }

    #[test]
    fn evaluates_the_example_graph() {
        let mut world = World::new();
        let a = spawn(&mut world, NodeKind::Constant(3.0));
        let b = spawn(&mut world, NodeKind::Constant(4.0));
        let c = spawn(&mut world, NodeKind::Constant(2.5));
        let add = spawn(&mut world, NodeKind::Add);
        let mul = spawn(&mut world, NodeKind::Multiply);
        let display = spawn(&mut world, NodeKind::Display);
        connect(&mut world, &a, &add, 0);
        connect(&mut world, &b, &add, 1);
        connect(&mut world, &add, &mul, 0);
        connect(&mut world, &mul, &display, 0);

        // Multiply's second input is still open: the result is unknown.
        assert_eq!(value(&mut world, &add), Some(7.0));
        assert_eq!(value(&mut world, &display), None);

        // The wire the demo pointer draws completes the graph.
        connect(&mut world, &c, &mul, 1);
        assert_eq!(value(&mut world, &display), Some(17.5));
    }

    #[test]
    fn a_cycle_evaluates_to_none() {
        let mut world = World::new();
        let one = spawn(&mut world, NodeKind::Constant(1.0));
        let first = spawn(&mut world, NodeKind::Add);
        let second = spawn(&mut world, NodeKind::Add);
        connect(&mut world, &one, &first, 1);
        connect(&mut world, &one, &second, 1);
        connect(&mut world, &first, &second, 0);
        connect(&mut world, &second, &first, 0);

        assert_eq!(value(&mut world, &one), Some(1.0));
        assert_eq!(value(&mut world, &first), None);
        assert_eq!(value(&mut world, &second), None);
    }

    #[test]
    fn a_new_wire_replaces_the_old_one_on_an_input() {
        let mut world = World::new();
        let a = spawn(&mut world, NodeKind::Constant(3.0));
        let b = spawn(&mut world, NodeKind::Constant(4.0));
        let display = spawn(&mut world, NodeKind::Display);
        connect(&mut world, &a, &display, 0);
        assert_eq!(value(&mut world, &display), Some(3.0));

        connect(&mut world, &b, &display, 0);
        assert_eq!(edge_count(&mut world), 1);
        assert_eq!(value(&mut world, &display), Some(4.0));
    }

    #[test]
    fn connect_rejects_invalid_wires() {
        let mut world = World::new();
        let a = spawn(&mut world, NodeKind::Constant(3.0));
        let add = spawn(&mut world, NodeKind::Add);
        let invalid = [
            // input -> output (the wrong way round)
            (add.inputs[0], a.output.unwrap()),
            // output -> output
            (a.output.unwrap(), add.output.unwrap()),
            // a node wired into itself
            (add.output.unwrap(), add.inputs[0]),
        ];
        for (from, to) in invalid {
            Connect { from, to }.apply(&mut world);
        }
        assert_eq!(edge_count(&mut world), 0);
    }

    #[test]
    fn evaluate_leaves_the_path_empty() {
        let mut world = World::new();
        let a = spawn(&mut world, NodeKind::Constant(3.0));
        let display = spawn(&mut world, NodeKind::Display);
        connect(&mut world, &a, &display, 0);
        // A node without port children is not part of the graph.
        let loose = world.spawn(NodeKind::Constant(1.0)).id();

        let (values, visiting) = world
            .run_system_once(move |graph: Graph| {
                let mut visiting = Vec::new();
                let values = [display.node, loose, display.node]
                    .map(|node| graph.evaluate(node, &mut visiting));
                (values, visiting)
            })
            .unwrap();
        assert_eq!(values, [Some(3.0), None, Some(3.0)]);
        assert!(visiting.is_empty());
    }
}
