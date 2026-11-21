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
        Value::Bool(b) => b.to_string(),
        Value::Number(x) => format!("{x:.2} {}", signal.unit),
    };
    format!(
        "{:<18} {value:>12} at {:6.2} s, arrived {:6.2} s, {}",
        signal.tag, reading.at_s, reading.arrived_s, reading.quality
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn oven_signal() -> Signal {
        Signal {
            tag: "cell.oven_temp".into(),
            kind: SignalKind::Sensor,
            value: ValueKind::Number,
            unit: "degC".into(),
            address: "ir:1".into(),
            scale: 0.1,
            offset: 0.0,
            period_s: Some(1.0),
            timeout_s: None,
            deadband: 1.0,
            low: None,
            high: Some(200.0),
        }
    }

    #[test]
    fn describes_a_reading_with_unit_times_and_quality() {
        let reading = Reading {
            value: Value::Number(181.234),
            at_s: 12.0,
            arrived_s: 12.5,
            quality: Quality::Uncertain(Cause::Stale),
        };
        assert_eq!(
            describe(&oven_signal(), &reading),
            "cell.oven_temp      181.23 degC at  12.00 s, arrived  12.50 s, \
             uncertain (stale)"
        );
    }

    #[test]
    fn a_signal_without_a_value_says_so() {
        let reading = Reading::none(ValueKind::Number);
        assert_eq!(
            describe(&oven_signal(), &reading),
            "cell.oven_temp     no value yet"
        );
    }
}
