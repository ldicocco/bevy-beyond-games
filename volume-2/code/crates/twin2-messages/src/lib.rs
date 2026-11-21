//! # twin2-messages: what the book's ESP32 nodes and the application say
//!
//! The message types shared by the firmware of the ESP32 nodes (Volume 2,
//! Chapter 14) and the Bevy application, so that the compiler keeps both
//! sides in agreement. The crate is `no_std` and needs no allocator: names
//! and lists are `heapless` strings and vectors with a fixed capacity.
//!
//! Messages are encoded with `postcard`, which is compact and not
//! self-describing: both sides must use the same types, which this crate
//! guarantees within one major version. That major version is the protocol's
//! version ([`PROTOCOL`]), and every node announces it in its [`Hello`].
//!
//! - On a serial line, each message is one COBS frame ([`frame`]).
//! - Over MQTT, each message goes to a topic of its own ([`topics`]).
//! - Over Bluetooth LE, each message is one notification or one write.
//!
//! ```
//! use twin2_messages::{frame, HostMessage};
//!
//! let mut buf = [0u8; frame::MAX_FRAME];
//! let bytes = frame::encode(&HostMessage::Heartbeat { seq: 7 }, &mut buf).unwrap();
//! assert_eq!(bytes.last(), Some(&0)); // a zero ends every frame
//! ```

#![no_std]
#![forbid(unsafe_code)]

use heapless::{String, Vec};
use serde::{Deserialize, Serialize};

pub mod frame;
pub mod topics;

/// The `heapless` this crate's types are built from, so that users build
/// names and point lists with the same version.
pub use heapless;

// ANCHOR: protocol
/// The protocol's version: this crate's major version. A change that a peer
/// built against the previous version could not decode is a new major
/// version; a node and the application compare it in [`Hello`].
pub const PROTOCOL: u16 = parse_u16(env!("CARGO_PKG_VERSION_MAJOR"));
// ANCHOR_END: protocol

/// `"12"` to 12, at compile time.
const fn parse_u16(text: &str) -> u16 {
    let bytes = text.as_bytes();
    let mut value: u16 = 0;
    let mut i = 0;
    while i < bytes.len() {
        value = value * 10 + (bytes[i] - b'0') as u16;
        i += 1;
    }
    value
}

// ANCHOR: names
/// A node's name, such as `bench-1`: up to 16 bytes, stored inline.
pub type NodeName = String<16>;

/// A point's name, such as `barrier`: up to 12 bytes, stored inline.
pub type PointName = String<12>;

/// The most points (inputs and outputs) a node may declare.
pub const MAX_POINTS: usize = 8;
// ANCHOR_END: names

// ANCHOR: values
/// One of a node's inputs or outputs: its index in the node's [`Hello`].
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Point(pub u8);

/// A raw value, as the node measures or drives it: a bit, or an integer
/// that the application's tag map scales (a temperature in thousandths of a
/// degree, as the sensor's driver delivers it). An integer stays exact, is
/// short on the wire, and can be compared for equality, which a float
/// cannot.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Value {
    Bool(bool),
    Int(i32),
}

/// What the node itself thinks of a value: a failed sensor read is `Bad`.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Quality {
    Good,
    Uncertain,
    Bad,
}
// ANCHOR_END: values

// ANCHOR: node_message
/// What a node sends. (Every value of this enum is as large as a `Hello`;
/// without an allocator it cannot be boxed, so channels of them stay short.)
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[allow(clippy::large_enum_variant)]
pub enum NodeMessage {
    /// Who the node is: sent at boot and whenever the application asks.
    Hello(Hello),
    /// A value of one point, stamped with the node's clock.
    Reading(Reading),
    /// The answer to a [`HostMessage::Write`]: done, or refused and why.
    Ack { seq: u64, refused: Option<Refusal> },
}

/// One measurement or one output's state, with the node's time: microseconds
/// since the node booted.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Reading {
    pub point: Point,
    pub value: Value,
    pub at_us: u64,
    pub quality: Quality,
}

/// A node introduces itself: the protocol it speaks, its name, how long it
/// has been running, and its points (name, writable) in index order.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Hello {
    pub protocol: u16,
    pub node: NodeName,
    pub uptime_us: u64,
    pub points: Vec<PointInfo, MAX_POINTS>,
}
// ANCHOR_END: node_message

/// One point of a node, as its [`Hello`] declares it.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct PointInfo {
    pub name: PointName,
    /// An output the application may write; otherwise an input.
    pub writable: bool,
}

// ANCHOR: refusal
/// Why a node refused a write. The node checks every command against rules
/// compiled into it, whatever the application asked for.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// The node has no such point.
    UnknownPoint,
    /// The point is an input.
    NotWritable,
    /// A number for a bit, or a bit for a number.
    WrongType,
    /// An interlock holds the output in its safe state.
    Interlocked,
    /// The output was switched too recently (it protects the relay).
    TooSoon,
}
// ANCHOR_END: refusal

// ANCHOR: host_message
/// What the application sends.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub enum HostMessage {
    /// "Introduce yourself": the node answers with its [`Hello`] and the
    /// current value of every point.
    Describe,
    /// "The application is alive." A node that misses them puts its outputs
    /// into their safe state.
    Heartbeat { seq: u64 },
    /// Drive an output. The node answers with an `Ack` carrying `seq`.
    Write {
        seq: u64,
        point: Point,
        value: Value,
    },
}
// ANCHOR_END: host_message

impl Hello {
    /// The name of a point, if the node declared it.
    pub fn point_name(&self, point: Point) -> Option<&str> {
        self.points.get(point.0 as usize).map(|p| p.name.as_str())
    }

    /// The point with this name, if the node declared it.
    pub fn point(&self, name: &str) -> Option<Point> {
        let index = self.points.iter().position(|p| p.name == name)?;
        Some(Point(index as u8))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_protocol_is_the_major_version() {
        assert_eq!(PROTOCOL, 1);
        assert_eq!(parse_u16("12"), 12);
    }
}
