//! Chapter 6, Signals in the ECS: the chapter's cell, shared by its programs.
//!
//! The signal layer itself is the crate `twin2-signals`; this library holds
//! the small plant the examples run it on (`cell`) and helpers to print
//! signals.

pub mod cell;

use twin2_signals::prelude::*;

/// A reading as the examples print it: value and unit, device time, quality.
pub fn describe(signal: &Signal, reading: &Reading) -> String {
    if !reading.has_value() {
        return format!("{:<18} no value yet", signal.tag);
    }
    let value = match reading.value {
        Value::Bool(b) => format!("{b}"),
        Value::Number(x) => format!("{x:.2} {}", signal.unit),
    };
    format!(
        "{:<18} {value:>12} at {:6.2} s, arrived {:6.2} s, {}",
        signal.tag, reading.at_s, reading.arrived_s, reading.quality
    )
}
