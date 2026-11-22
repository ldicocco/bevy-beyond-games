//! Running a compiled program in `FixedUpdate`, with the state its nodes keep
//! from one tick to the next.

use std::collections::{HashMap, VecDeque};

use bevy::prelude::*;
use chacha20::ChaCha8Rng;
use egui_snarl::{InPinId, NodeId, OutPinId, Snarl};
use rand::SeedableRng;
use rand_distr::{Distribution, StandardNormal};

use crate::compile::{CompileError, Program, compile};
use crate::nodes::{PinType, SignalNode};

/// How many points a plot node keeps: 20 seconds at 64 ticks per second.
pub const PLOT_POINTS: usize = 1280;

/// Runs the applied graph once per fixed step.
pub struct SignalGraphPlugin;

impl Plugin for SignalGraphPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<RunningGraph>()
            .add_systems(FixedUpdate, evaluate);
    }
}

/// The value on a wire.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Value {
    Scalar(f64),
    Flag(bool),
}

impl Value {
    fn initial(ty: PinType) -> Self {
        match ty {
            PinType::Scalar => Self::Scalar(0.0),
            PinType::Flag => Self::Flag(false),
        }
    }

    fn scalar(self) -> f64 {
        match self {
            Self::Scalar(x) => x,
            Self::Flag(_) => unreachable!("the compiler checked the pin types"),
        }
    }

    fn flag(self) -> bool {
        match self {
            Self::Flag(on) => on,
            Self::Scalar(_) => unreachable!("the compiler checked the pin types"),
        }
    }
}

// ANCHOR: alarm_changed
/// An alarm node's input changed: the alarm came on, or went off again.
#[derive(Event, Clone, Debug)]
pub struct AlarmChanged {
    pub node: NodeId,
    pub label: String,
    pub on: bool,
    pub at_s: f64,
}
// ANCHOR_END: alarm_changed

// ANCHOR: node_state
/// What a node remembers from one tick to the next. It belongs to the
/// running program, not to the editor's nodes.
#[derive(Debug)]
enum NodeState {
    Stateless,
    Sensor(Box<ChaCha8Rng>),
    MovingAverage { window: VecDeque<f64>, sum: f64 },
    Limit { on: bool },
    Plot { history: VecDeque<[f64; 2]> },
    Alarm { on: bool },
}

impl NodeState {
    fn new(kind: &SignalNode) -> NodeState {
        match kind {
            SignalNode::Sensor { seed, .. } => {
                NodeState::Sensor(Box::new(ChaCha8Rng::seed_from_u64(*seed)))
            }
            SignalNode::MovingAverage { .. } => NodeState::MovingAverage {
                window: VecDeque::new(),
                sum: 0.0,
            },
            SignalNode::Scale { .. } => NodeState::Stateless,
            SignalNode::Limit { .. } => NodeState::Limit { on: false },
            SignalNode::Plot { .. } => NodeState::Plot {
                history: VecDeque::new(),
            },
            SignalNode::Alarm { .. } => NodeState::Alarm { on: false },
        }
    }
}
// ANCHOR_END: node_state

// ANCHOR: running_graph
/// The graph that runs: the last program applied, with its state and the
/// latest value of every output pin.
#[derive(Resource, Default)]
pub struct RunningGraph {
    program: Program,
    states: Vec<NodeState>,
    values: Vec<Value>,
    /// The step of each node, to look values up for the editor.
    step_of: HashMap<NodeId, usize>,
}
// ANCHOR_END: running_graph

impl RunningGraph {
    // ANCHOR: apply
    /// Compiles `draft` and, if it is valid, runs it from the next tick on.
    /// A node whose kind and parameters did not change keeps its state, so
    /// applying an unchanged graph does not restart its filters and alarms.
    pub fn apply(
        &mut self,
        draft: &Snarl<SignalNode>,
    ) -> Result<(), Vec<CompileError>> {
        let program = compile(draft)?;
        let mut old: HashMap<NodeId, (SignalNode, NodeState)> = self
            .program
            .steps
            .drain(..)
            .zip(self.states.drain(..))
            .map(|(step, state)| (step.node, (step.kind, state)))
            .collect();
        self.states = program
            .steps
            .iter()
            .map(|step| match old.remove(&step.node) {
                Some((kind, state)) if kind == step.kind => state,
                _ => NodeState::new(&step.kind),
            })
            .collect();
        self.values = program
            .slot_types
            .iter()
            .map(|&t| Value::initial(t))
            .collect();
        self.step_of = program
            .steps
            .iter()
            .enumerate()
            .map(|(i, step)| (step.node, i))
            .collect();
        self.program = program;
        Ok(())
    }
    // ANCHOR_END: apply

    /// The number of nodes that run.
    pub fn len(&self) -> usize {
        self.program.steps.len()
    }

    /// Whether no graph runs: nothing was applied yet, or an empty one.
    pub fn is_empty(&self) -> bool {
        self.program.steps.is_empty()
    }

    /// The evaluation order, as node ids.
    pub fn order(&self) -> impl Iterator<Item = NodeId> + '_ {
        self.program.steps.iter().map(|step| step.node)
    }

    // ANCHOR: output_value
    /// The latest value of an output pin, if `node` runs as this kind.
    pub fn output_value(&self, pin: OutPinId, node: &SignalNode) -> Option<Value> {
        let step = &self.program.steps[*self.step_of.get(&pin.node)?];
        // Node ids are reused after a node is removed: show nothing on a new
        // node of another kind that happens to get the id of a running one.
        if std::mem::discriminant(&step.kind) != std::mem::discriminant(node) {
            return None;
        }
        step.outputs.get(pin.output).map(|&slot| self.values[slot])
    }
    // ANCHOR_END: output_value

    /// Whether `draft` has the same nodes, parameters and wires as the graph
    /// that runs. Node positions do not matter.
    pub fn is_running(&self, draft: &Snarl<SignalNode>) -> bool {
        let mut wires: Vec<(OutPinId, InPinId)> = draft.wires().collect();
        wires.sort();
        wires == self.program.wires
            && draft.node_ids().count() == self.program.steps.len()
            && draft.node_ids().all(|(id, node)| {
                self.step_of
                    .get(&id)
                    .is_some_and(|&i| self.program.steps[i].kind == *node)
            })
    }

    /// The history of every plot node, with its label.
    pub fn plots(&self) -> impl Iterator<Item = (&str, &VecDeque<[f64; 2]>)> {
        self.program
            .steps
            .iter()
            .zip(&self.states)
            .filter_map(|(step, state)| match (&step.kind, state) {
                (SignalNode::Plot { label }, NodeState::Plot { history }) => {
                    Some((label.as_str(), history))
                }
                _ => None,
            })
    }
}

// ANCHOR: evaluate
/// One tick of the program: every step in the compiled order, so each input
/// was written earlier in the same tick.
fn evaluate(time: Res<Time>, mut graph: ResMut<RunningGraph>, mut commands: Commands) {
    let t = time.elapsed_secs_f64();
    let RunningGraph {
        program,
        states,
        values,
        ..
    } = &mut *graph;
    for (step, state) in program.steps.iter().zip(states.iter_mut()) {
        let input = |i: usize| values[step.inputs[i]];
        let output = match (&step.kind, state) {
            (
                SignalNode::Sensor {
                    base,
                    swing,
                    period_s,
                    noise,
                    ..
                },
                NodeState::Sensor(rng),
            ) => {
                let phase = std::f64::consts::TAU * t / period_s;
                let n: f64 = StandardNormal.sample(rng);
                Some(Value::Scalar(base + swing * phase.sin() + noise * n))
            }
            (
                SignalNode::MovingAverage { window: len },
                NodeState::MovingAverage { window, sum },
            ) => {
                let x = input(0).scalar();
                window.push_back(x);
                *sum += x;
                if window.len() > *len {
                    *sum -= window.pop_front().unwrap();
                }
                Some(Value::Scalar(*sum / window.len() as f64))
            }
            (SignalNode::Scale { gain, offset }, _) => {
                Some(Value::Scalar(gain * input(0).scalar() + offset))
            }
            (SignalNode::Limit { high, hysteresis }, NodeState::Limit { on }) => {
                let x = input(0).scalar();
                if x > *high {
                    *on = true;
                } else if x < high - hysteresis {
                    *on = false;
                }
                Some(Value::Flag(*on))
            }
            (SignalNode::Plot { .. }, NodeState::Plot { history }) => {
                history.push_back([t, input(0).scalar()]);
                if history.len() > PLOT_POINTS {
                    history.pop_front();
                }
                None
            }
            (SignalNode::Alarm { label }, NodeState::Alarm { on }) => {
                // Report changes, not states: an alarm that stays on for
                // a minute is one event, not 3,840.
                let now = input(0).flag();
                if now != *on {
                    *on = now;
                    commands.trigger(AlarmChanged {
                        node: step.node,
                        label: label.clone(),
                        on: now,
                        at_s: t,
                    });
                }
                None
            }
            _ => unreachable!("a node's state is created from its kind"),
        };
        if let Some(value) = output {
            values[step.outputs[0]] = value;
        }
    }
}
// ANCHOR_END: evaluate
