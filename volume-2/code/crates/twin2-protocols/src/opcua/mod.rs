//! OPC UA: a typed address space of nodes, with a status code and
//! timestamps on every value.
//!
//! The twin's namespace (URI [`NAMESPACE_URI`] by default) has one folder,
//! the root (`Twin`), under the server's `Objects` folder; one object per
//! piece of equipment (the `Name` of the entity a signal is mounted on),
//! with node id `s=<equipment>`; and one variable per signal, a component of
//! its equipment, with node id `s=<tag>`: `ns=2;s=cell.oven_temp`. Binary
//! signals are `Boolean`, numbers `Double`, in engineering units.

use std::time::SystemTime;

use opcua::types::{DateTime, DateTimeUtc, StatusCode, Variant};
use twin2_signals::prelude::*;

mod server;
mod source;

pub use server::OpcUaServer;
pub use source::OpcUaSource;

/// The namespace of the twin's nodes, unless configured otherwise.
pub const NAMESPACE_URI: &str = "urn:bevy-beyond-games:twin";

// ANCHOR: status_codes
/// A quality as the OPC UA status code Chapter 6 modeled it on.
pub fn status_code(quality: Quality) -> StatusCode {
    match quality {
        Quality::Good => StatusCode::Good,
        Quality::Uncertain(Cause::Stale) => StatusCode::UncertainLastUsableValue,
        Quality::Uncertain(Cause::LinkDown) => {
            StatusCode::UncertainNoCommunicationLastUsableValue
        }
        Quality::Uncertain(_) => StatusCode::Uncertain,
        Quality::Bad(Cause::NoValue) => StatusCode::BadWaitingForInitialData,
        Quality::Bad(Cause::LinkLost) => StatusCode::BadCommunicationError,
        Quality::Bad(Cause::Device) => StatusCode::BadSensorFailure,
        Quality::Bad(_) => StatusCode::Bad,
    }
}

/// The inverse of [`status_code`]; codes it does not produce map to the
/// device as the cause.
pub fn quality(code: StatusCode) -> Quality {
    if code.is_good() {
        Quality::Good
    } else if code.is_uncertain() {
        let cause = if code.bits() == StatusCode::UncertainLastUsableValue.bits() {
            Cause::Stale
        } else if code.bits()
            == StatusCode::UncertainNoCommunicationLastUsableValue.bits()
        {
            Cause::LinkDown
        } else {
            Cause::Device
        };
        Quality::Uncertain(cause)
    } else {
        let cause = if code.bits() == StatusCode::BadWaitingForInitialData.bits() {
            Cause::NoValue
        } else if code.bits() == StatusCode::BadCommunicationError.bits() {
            Cause::LinkLost
        } else {
            Cause::Device
        };
        Quality::Bad(cause)
    }
}
// ANCHOR_END: status_codes

/// A wall-clock time as an OPC UA `DateTime`.
pub fn date_time(time: SystemTime) -> DateTime {
    DateTime::from(DateTimeUtc::from(time))
}

/// An OPC UA `DateTime` as seconds since the Unix epoch.
pub fn unix_seconds(time: &DateTime) -> f64 {
    time.as_chrono().timestamp_micros() as f64 / 1e6
}

/// A value as a variant: `Boolean` or `Double`.
pub fn variant(value: Value) -> Variant {
    match value {
        Value::Bool(b) => Variant::from(b),
        Value::Number(x) => Variant::from(x),
    }
}

/// A variant as a value, for the types a device is likely to publish.
pub fn value(variant: &Variant) -> Option<Value> {
    Some(match *variant {
        Variant::Boolean(b) => Value::Bool(b),
        Variant::Double(x) => Value::Number(x),
        Variant::Float(x) => Value::Number(f64::from(x)),
        Variant::SByte(x) => Value::Number(f64::from(x)),
        Variant::Byte(x) => Value::Number(f64::from(x)),
        Variant::Int16(x) => Value::Number(f64::from(x)),
        Variant::UInt16(x) => Value::Number(f64::from(x)),
        Variant::Int32(x) => Value::Number(f64::from(x)),
        Variant::UInt32(x) => Value::Number(f64::from(x)),
        Variant::Int64(x) => Value::Number(x as f64),
        Variant::UInt64(x) => Value::Number(x as f64),
        _ => return None,
    })
}

/// `value` in the variant type of `like`, so that a write matches the data
/// type of the node it goes to (servers refuse a `Double` for a `Float`).
pub fn variant_like(value: Value, like: Option<&Variant>) -> Variant {
    let x = value.to_f64();
    match (like, value) {
        (_, Value::Bool(b)) => Variant::from(b),
        (Some(Variant::Float(_)), _) => Variant::from(x as f32),
        (Some(Variant::SByte(_)), _) => Variant::SByte(x.round() as i8),
        (Some(Variant::Byte(_)), _) => Variant::Byte(x.round() as u8),
        (Some(Variant::Int16(_)), _) => Variant::Int16(x.round() as i16),
        (Some(Variant::UInt16(_)), _) => Variant::UInt16(x.round() as u16),
        (Some(Variant::Int32(_)), _) => Variant::Int32(x.round() as i32),
        (Some(Variant::UInt32(_)), _) => Variant::UInt32(x.round() as u32),
        (Some(Variant::Int64(_)), _) => Variant::Int64(x.round() as i64),
        (Some(Variant::UInt64(_)), _) => Variant::UInt64(x.round() as u64),
        _ => Variant::from(x),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_quality_survives_a_status_code() {
        for quality in [
            Quality::Good,
            Quality::Uncertain(Cause::Stale),
            Quality::Uncertain(Cause::LinkDown),
            Quality::Bad(Cause::NoValue),
            Quality::Bad(Cause::LinkLost),
            Quality::Bad(Cause::Device),
        ] {
            assert_eq!(super::quality(status_code(quality)), quality);
        }
        // Codes the twin does not produce: the device is the cause.
        let other = super::quality(StatusCode::BadOutOfRange);
        assert_eq!(other, Quality::Bad(Cause::Device));
    }

    #[test]
    fn writes_take_the_data_type_of_their_node() {
        assert_eq!(value(&Variant::UInt16(7)), Some(Value::Number(7.0)));
        assert_eq!(value(&Variant::from("seven")), None);
        let float = Variant::Float(0.0);
        assert_eq!(
            variant_like(Value::Number(0.5), Some(&float)),
            Variant::Float(0.5)
        );
        let int = Variant::Int16(0);
        let rounded = variant_like(Value::Number(-2.6), Some(&int));
        assert_eq!(rounded, Variant::Int16(-3));
        let unknown = variant_like(Value::Number(2.6), None);
        assert_eq!(unknown, Variant::Double(2.6));
        let on = variant_like(Value::Bool(true), Some(&int));
        assert_eq!(on, Variant::Boolean(true));
    }

    #[test]
    fn date_times_keep_their_microseconds() {
        let time = crate::system_time(1_760_531_234.512_345);
        let seconds = unix_seconds(&date_time(time));
        assert!((seconds - 1_760_531_234.512_345).abs() < 1e-6, "{seconds}");
    }
}
