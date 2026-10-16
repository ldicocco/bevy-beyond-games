//! The node kinds of a signal-conditioning graph, and the pins each one has.
//!
//! This is ordinary Rust: `egui-snarl` stores values of this type in a
//! `Snarl<SignalNode>` and knows nothing about what they mean.

use serde::{Deserialize, Serialize};

// ANCHOR: pin_type
/// What travels along a wire. A scalar is a measured or computed number; a
/// flag is a boolean state such as "above the limit".
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PinType {
    Scalar,
    Flag,
}
// ANCHOR_END: pin_type

// ANCHOR: signal_node
/// One node of the graph, with its parameters.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum SignalNode {
    /// A simulated temperature probe: a slow swing around a base value, plus
    /// Gaussian noise from a seeded stream.
    Sensor {
        tag: String,
        base: f64,
        swing: f64,
        period_s: f64,
        noise: f64,
        seed: u64,
    },
    /// The mean of the last `window` samples.
    // Called `Average` in the first version of the file format.
    #[serde(alias = "Average")]
    MovingAverage { window: usize },
    /// `gain * x + offset`: a calibration or a change of units.
    Scale { gain: f64, offset: f64 },
    /// On above `high`, off again below `high - hysteresis`.
    Limit { high: f64, hysteresis: f64 },
    /// Keeps the history of its input for the plot panel.
    Plot { label: String },
    /// Reports every change of its input as an alarm event.
    Alarm { label: String },
}
// ANCHOR_END: signal_node

// ANCHOR: pins
impl SignalNode {
    /// The types of the node's input pins, in order.
    pub fn inputs(&self) -> &'static [PinType] {
        match self {
            SignalNode::Sensor { .. } => &[],
            SignalNode::MovingAverage { .. }
            | SignalNode::Scale { .. }
            | SignalNode::Limit { .. }
            | SignalNode::Plot { .. } => &[PinType::Scalar],
            SignalNode::Alarm { .. } => &[PinType::Flag],
        }
    }

    /// The types of the node's output pins, in order.
    pub fn outputs(&self) -> &'static [PinType] {
        match self {
            SignalNode::Sensor { .. }
            | SignalNode::MovingAverage { .. }
            | SignalNode::Scale { .. } => &[PinType::Scalar],
            SignalNode::Limit { .. } => &[PinType::Flag],
            SignalNode::Plot { .. } | SignalNode::Alarm { .. } => &[],
        }
    }
}
// ANCHOR_END: pins

impl SignalNode {
    /// The name of the node's kind, as the editor shows it.
    pub fn kind_name(&self) -> &'static str {
        match self {
            SignalNode::Sensor { .. } => "Sensor",
            SignalNode::MovingAverage { .. } => "Moving average",
            SignalNode::Scale { .. } => "Scale",
            SignalNode::Limit { .. } => "Limit",
            SignalNode::Plot { .. } => "Plot",
            SignalNode::Alarm { .. } => "Alarm",
        }
    }

    /// One node of every kind, with sensible parameters, for the graph menu.
    pub fn palette() -> Vec<SignalNode> {
        vec![
            SignalNode::Sensor {
                tag: "TT-102".into(),
                base: 21.0,
                swing: 3.0,
                period_s: 30.0,
                noise: 0.3,
                seed: 2,
            },
            SignalNode::MovingAverage { window: 32 },
            SignalNode::Scale {
                gain: 1.0,
                offset: 0.0,
            },
            SignalNode::Limit {
                high: 24.0,
                hysteresis: 0.5,
            },
            SignalNode::Plot {
                label: "plot".into(),
            },
            SignalNode::Alarm {
                label: "alarm".into(),
            },
        ]
    }
}
