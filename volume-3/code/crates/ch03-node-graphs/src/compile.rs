//! Compiling a drafted graph into a program that a fixed-step system can run.
//!
//! The editor lets the user draw anything, including graphs that make no sense.
//! `compile` checks the whole graph, reports every problem at the node it
//! concerns, and only for a valid graph returns a `Program`: the nodes in an
//! order in which every input is computed before it is read, and one value
//! slot per output pin.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use egui_snarl::{InPinId, NodeId, OutPinId, Snarl};

use crate::nodes::{PinType, SignalNode};

/// A problem the compiler found, attached to the node it concerns, so that
/// the editor can mark that node.
#[derive(Clone, Debug, PartialEq)]
pub struct CompileError {
    pub node: NodeId,
    pub message: String,
}

impl fmt::Display for CompileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "node {}: {}", self.node.0, self.message)
    }
}

impl fmt::Display for PinType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            PinType::Scalar => "scalar",
            PinType::Flag => "flag",
        })
    }
}

/// The index of a value while the program runs: one slot per output pin.
pub type Slot = usize;

// ANCHOR: program
/// One node of a compiled program.
#[derive(Clone, Debug)]
pub struct Step {
    /// The node in the editor's graph, to report values and errors back.
    pub node: NodeId,
    pub kind: SignalNode,
    /// The slots this node reads, one per input pin.
    pub inputs: Vec<Slot>,
    /// The slots this node writes, one per output pin.
    pub outputs: Vec<Slot>,
}

/// A valid graph, ready to run: steps in evaluation order.
#[derive(Clone, Debug, Default)]
pub struct Program {
    pub steps: Vec<Step>,
    pub slot_types: Vec<PinType>,
    /// The graph's wires, sorted, to tell whether a draft still matches.
    pub wires: Vec<(OutPinId, InPinId)>,
}
// ANCHOR_END: program

fn error(node: NodeId, message: impl Into<String>) -> CompileError {
    CompileError {
        node,
        message: message.into(),
    }
}

// ANCHOR: compile
/// Checks `graph` and compiles it, or returns every problem found.
pub fn compile(graph: &Snarl<SignalNode>) -> Result<Program, Vec<CompileError>> {
    let mut errors = Vec::new();
    // The snarl keeps its wires in a hash set, whose order changes from one
    // run to the next. Sorting them makes compiling deterministic.
    let mut wires: Vec<(OutPinId, InPinId)> = graph.wires().collect();
    wires.sort();

    // 1. Every wire joins two nodes that exist. The editor removes a node's
    //    wires with the node, but a file can name a node it does not have,
    //    and `graph[id]` panics on one. Such a wire is reported at an end
    //    that exists, if one does, and left out of the other checks.
    let exists = |id: NodeId| graph.get_node(id).is_some();
    wires.retain(|&(from, to)| {
        let (at, pin, missing) = if !exists(from.node) {
            (to.node, format!("input {}", to.input), from.node)
        } else if !exists(to.node) {
            (from.node, format!("output {}", from.output), to.node)
        } else {
            return true;
        };
        let message =
            format!("{pin} is wired to node {}, which does not exist", missing.0);
        errors.push(error(at, message));
        false
    });

    // 2. Every wire joins two pins of the same type, and every input has at
    //    most one wire. The editor enforces both, but a file can break them.
    let mut feeds: BTreeMap<InPinId, OutPinId> = BTreeMap::new();
    for &(from, to) in &wires {
        let from_type = graph[from.node].outputs().get(from.output);
        let to_type = graph[to.node].inputs().get(to.input);
        match (from_type, to_type) {
            (Some(a), Some(b)) if a != b => errors.push(error(
                to.node,
                format!("input {} expects a {b}, but is wired to a {a}", to.input),
            )),
            (Some(_), Some(_)) => {}
            _ => errors.push(error(to.node, "wired to a pin that does not exist")),
        }
        if feeds.insert(to, from).is_some() {
            errors.push(error(to.node, format!("input {} has two wires", to.input)));
        }
    }

    // 3. Every input is connected, every moving average has a sample to
    //    average (the mean of none would be 0 / 0), and every sensor's period
    //    is positive (a period of zero makes the phase t / 0).
    for (id, node) in graph.node_ids() {
        for input in 0..node.inputs().len() {
            if !feeds.contains_key(&InPinId { node: id, input }) {
                errors.push(error(id, format!("input {input} is not connected")));
            }
        }
        if let SignalNode::MovingAverage { window: 0 } = node {
            errors.push(error(id, "the window must hold at least one sample"));
        }
        if let SignalNode::Sensor { period_s, .. } = node
            && (period_s.is_nan() || *period_s <= 0.0)
        {
            errors.push(error(id, "the period must be greater than zero"));
        }
    }

    // 4. There is an order in which to evaluate the nodes.
    let order = topological_order(graph, &wires).unwrap_or_else(|cycle| {
        for id in cycle {
            errors.push(error(id, "is part of a cycle"));
        }
        Vec::new()
    });

    if !errors.is_empty() {
        errors.sort_by_key(|e| e.node);
        return Err(errors);
    }
    Ok(assign_slots(graph, &order, &feeds, wires))
}
// ANCHOR_END: compile

// ANCHOR: topological_order
/// Kahn's algorithm: repeatedly take a node whose inputs all come from nodes
/// already taken. If nodes are left over, the graph has a cycle, and the
/// function returns the nodes on it.
fn topological_order(
    graph: &Snarl<SignalNode>,
    wires: &[(OutPinId, InPinId)],
) -> Result<Vec<NodeId>, Vec<NodeId>> {
    // How many wires into each node come from nodes not yet taken.
    let mut waiting: BTreeMap<NodeId, usize> =
        graph.node_ids().map(|(id, _)| (id, 0)).collect();
    for (_, to) in wires {
        *waiting.get_mut(&to.node).unwrap() += 1;
    }
    // A sorted set, so that ties are broken the same way in every run.
    let mut ready: BTreeSet<NodeId> = waiting
        .iter()
        .filter(|(_, n)| **n == 0)
        .map(|(id, _)| *id)
        .collect();
    let mut order = Vec::new();
    while let Some(id) = ready.pop_first() {
        order.push(id);
        for (_, to) in wires.iter().filter(|(from, _)| from.node == id) {
            let n = waiting.get_mut(&to.node).unwrap();
            *n -= 1;
            if *n == 0 {
                ready.insert(to.node);
            }
        }
    }
    if order.len() == waiting.len() {
        return Ok(order);
    }

    // Left over: the nodes on a cycle, and the nodes downstream of one. Peel
    // off the downstream ones: they feed no node that is left over.
    let mut left: BTreeSet<NodeId> = waiting
        .keys()
        .filter(|id| !order.contains(id))
        .copied()
        .collect();
    loop {
        let feeds_left = |id: NodeId| {
            wires
                .iter()
                .any(|(from, to)| from.node == id && left.contains(&to.node))
        };
        let downstream: Vec<NodeId> =
            left.iter().copied().filter(|&id| !feeds_left(id)).collect();
        if downstream.is_empty() {
            return Err(left.into_iter().collect());
        }
        for id in downstream {
            left.remove(&id);
        }
    }
}
// ANCHOR_END: topological_order

// ANCHOR: assign_slots
/// Gives every output pin a slot, and every input the slot of the output
/// that feeds it.
fn assign_slots(
    graph: &Snarl<SignalNode>,
    order: &[NodeId],
    feeds: &BTreeMap<InPinId, OutPinId>,
    wires: Vec<(OutPinId, InPinId)>,
) -> Program {
    let mut slot_of: BTreeMap<OutPinId, Slot> = BTreeMap::new();
    let mut slot_types = Vec::new();
    for &node in order {
        for (output, &ty) in graph[node].outputs().iter().enumerate() {
            slot_of.insert(OutPinId { node, output }, slot_types.len());
            slot_types.push(ty);
        }
    }
    let steps = order
        .iter()
        .map(|&node| {
            let kind = graph[node].clone();
            let inputs = (0..kind.inputs().len())
                .map(|input| slot_of[&feeds[&InPinId { node, input }]])
                .collect();
            let outputs = (0..kind.outputs().len())
                .map(|output| slot_of[&OutPinId { node, output }])
                .collect();
            Step {
                node,
                kind,
                inputs,
                outputs,
            }
        })
        .collect();
    Program {
        steps,
        slot_types,
        wires,
    }
}
// ANCHOR_END: assign_slots
