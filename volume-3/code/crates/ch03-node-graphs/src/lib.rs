//! A signal-conditioning graph for laboratory sensors (Chapter 3).
//!
//! The user draws the graph in an `egui-snarl` editor. The drawing is a draft:
//! `RunningGraph::apply` compiles it (`compile`) and, if it is valid, the
//! `SignalGraphPlugin` runs the compiled program in `FixedUpdate`.

pub mod compile;
pub mod files;
pub mod nodes;
pub mod runtime;
pub mod viewer;

pub mod prelude {
    pub use crate::compile::{CompileError, Program, compile};
    pub use crate::nodes::{PinType, SignalNode};
    pub use crate::runtime::{AlarmChanged, RunningGraph, SignalGraphPlugin, Value};
    pub use crate::viewer::SignalViewer;
}
