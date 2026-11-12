//! Shapes as entities (Chapter 8).
//!
//! A small line whose state changes on a script (`line`), and the same line
//! drawn as a schematic with `bevy_prototype_lyon` (`schematic`): stations,
//! conveyors with arrowheads and buffers, and light barriers, as shapes on
//! the model's own entities, recolored, rebuilt and picked.

pub mod line;
pub mod schematic;

pub use line::{Conveyor, LinePlugin, Place, Queue, Route, Sensor, Station, Status};
pub use schematic::{SchematicPlugin, Selected, StrokeWidths, Tessellated};
