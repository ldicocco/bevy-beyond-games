//! ESP32 nodes (Volume 2, Chapter 14) as sources of the signal layer: the
//! book's own nodes speak `twin2-messages` (postcard), over a serial line in
//! COBS frames or over MQTT with one topic per point.
//!
//! - [`NodeMap`] translates between a node's messages and Chapter 6's
//!   device contract, the same for every link: a point's address in the tag
//!   map is `<node>/<point>`, such as `line1-mill/parts`.
//! - [`SerialNode`] (feature `serial`) and [`MqttNode`] are `twin2-io`
//!   drivers (`In = DeviceUpdate`, `Out = DeviceCommand`): spawn one with
//!   `spawn_link` and put a `DeviceSource` on the link entity.
//! - [`sim`] runs a node's logic on the computer, for readers without a
//!   board and for tests: the twin's station node on a simulated station.
//! - [`hil`] (feature `serial`) puts a node that controls the robot cell in
//!   the loop (Volume 2, Chapter 19), and [`sim_cell`] runs that node's
//!   logic on the computer.
//!
//! ```ignore
//! let driver = MqttNode::new(MqttOptions::new("twin", "127.0.0.1", 1883),
//!     Topics::default(), "line1-mill");
//! commands.spawn_link("line1-mill", driver, LinkConfig::default())
//!     .insert(DeviceSource::read_only());
//! ```

#[cfg(feature = "serial")]
pub mod hil;
mod mqtt;
#[cfg(feature = "serial")]
mod serial;
pub mod sim;
#[cfg(feature = "serial")]
pub mod sim_cell;

pub use mqtt::MqttNode;
#[cfg(feature = "serial")]
pub use serial::{ESPRESSIF_VID, SerialNode, USB_SERIAL_JTAG_PID, find_esp32};

use twin2_io::DriverError;
use twin2_messages::{self as wire, Hello, HostMessage, NodeMessage, PROTOCOL, Point};
use twin2_signals::prelude::*;

/// Finds the port to open: it may change between connections, since a USB
/// port disappears when its cable is pulled and may come back under
/// another name.
pub type FindPort = Box<dyn FnMut() -> Result<String, DriverError> + Send>;

/// A point's address in the tag map: `<node>/<point>`.
pub fn node_address(node: &str, point: &str) -> String {
    format!("{node}/{point}")
}

// ANCHOR: node_map
/// What the application knows about one node, from its `Hello`: its name and
/// its points. A point's address in the tag map is `<node>/<point>`, such as
/// `bench-1/temp`.
#[derive(Clone, Debug)]
pub struct NodeMap {
    pub node: String,
    points: Vec<(String, bool)>,
}

impl NodeMap {
    /// Checks the node's protocol before anything else: a node that speaks
    /// another version would be decoded as garbage, so it is refused.
    pub fn from_hello(hello: &Hello) -> Result<Self, DriverError> {
        if hello.protocol != PROTOCOL {
            let (node, theirs) = (hello.node.as_str(), hello.protocol);
            return Err(format!(
                "{node} speaks protocol {theirs}, we speak {PROTOCOL}"
            )
            .into());
        }
        let points = hello.points.iter();
        Ok(Self {
            node: hello.node.to_string(),
            points: points.map(|p| (p.name.to_string(), p.writable)).collect(),
        })
    }

    /// The tag map's address of one of the node's points.
    pub fn address(&self, point: Point) -> Option<String> {
        let name = self.point_name(point)?;
        Some(node_address(&self.node, name))
    }

    /// The node's point at a tag map address, if the address is this node's.
    pub fn point(&self, address: &str) -> Option<Point> {
        let name = address.strip_prefix(&self.node)?.strip_prefix('/')?;
        let index = self.points.iter().position(|(n, _)| n == name)?;
        u8::try_from(index).ok().map(Point)
    }

    /// The point's name, for topics.
    pub fn point_name(&self, point: Point) -> Option<&str> {
        let (name, _) = self.points.get(usize::from(point.0))?;
        Some(name)
    }
}
// ANCHOR_END: node_map

// ANCHOR: update
impl NodeMap {
    /// A message from the node, for the device source. A `Hello` after the
    /// first means the node restarted; the caller replaces the map and
    /// reports `Restarted`, which resets the device clock.
    pub fn update(&self, message: NodeMessage) -> Option<DeviceUpdate> {
        match message {
            NodeMessage::Hello(_) => Some(DeviceUpdate::Restarted),
            NodeMessage::Ack { seq, refused } => Some(DeviceUpdate::Ack {
                seq,
                ok: refused.is_none(),
            }),
            NodeMessage::Reading(reading) => Some(DeviceUpdate::Value {
                address: self.address(reading.point)?,
                raw: match reading.value {
                    wire::Value::Bool(b) => Value::Bool(b),
                    wire::Value::Int(i) => Value::Number(f64::from(i)),
                },
                // Microseconds since boot: the device clock of Chapter 6.
                device_time_s: Some(reading.at_us as f64 / 1e6),
                quality: match reading.quality {
                    wire::Quality::Good => Quality::Good,
                    wire::Quality::Uncertain => Quality::Uncertain(Cause::Device),
                    wire::Quality::Bad => Quality::Bad(Cause::Device),
                },
            }),
        }
    }
}
// ANCHOR_END: update

impl NodeMap {
    /// A command from the device source, for the node. A write to an address
    /// the node does not have is refused here, as the node would refuse it.
    pub fn command(&self, command: DeviceCommand) -> Result<HostMessage, DeviceUpdate> {
        match command {
            DeviceCommand::Heartbeat { seq } => Ok(HostMessage::Heartbeat { seq }),
            DeviceCommand::Write { seq, address, raw } => {
                let Some(point) = self.point(&address) else {
                    return Err(DeviceUpdate::Ack { seq, ok: false });
                };
                let value = match raw {
                    Value::Bool(b) => wire::Value::Bool(b),
                    Value::Number(x) => wire::Value::Int(x.round() as i32),
                };
                Ok(HostMessage::Write { seq, point, value })
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use twin2_messages::heapless::Vec;
    use twin2_messages::{PointInfo, PointName};

    fn hello(protocol: u16) -> Hello {
        let mut points = Vec::new();
        for (name, writable) in [("parts", false), ("relay", true)] {
            let name = PointName::try_from(name).unwrap();
            points.push(PointInfo { name, writable }).unwrap();
        }
        Hello {
            protocol,
            node: "bench-1".try_into().unwrap(),
            uptime_us: 0,
            points,
        }
    }

    #[test]
    fn addresses_name_the_node_and_the_point() {
        let map = NodeMap::from_hello(&hello(PROTOCOL)).unwrap();
        assert_eq!(map.address(Point(0)).as_deref(), Some("bench-1/parts"));
        assert_eq!(map.point("bench-1/relay"), Some(Point(1)));
        assert_eq!(map.point("bench-2/relay"), None);
        let refused = map.command(DeviceCommand::Write {
            seq: 3,
            address: "bench-1/fan".into(),
            raw: Value::Bool(true),
        });
        assert_eq!(refused, Err(DeviceUpdate::Ack { seq: 3, ok: false }));
    }

    #[test]
    fn readings_and_writes_cross_the_device_contract() {
        let map = NodeMap::from_hello(&hello(PROTOCOL)).unwrap();
        let reading = |point, value| {
            NodeMessage::Reading(wire::Reading {
                point: Point(point),
                value,
                at_us: 2_500_000,
                quality: wire::Quality::Uncertain,
            })
        };
        let update = map.update(reading(0, wire::Value::Int(-7)));
        let expected = DeviceUpdate::Value {
            address: "bench-1/parts".into(),
            raw: Value::Number(-7.0),
            device_time_s: Some(2.5),
            quality: Quality::Uncertain(Cause::Device),
        };
        assert_eq!(update, Some(expected));
        // A point the node did not introduce.
        assert_eq!(map.update(reading(9, wire::Value::Bool(true))), None);
        let refused = NodeMessage::Ack {
            seq: 4,
            refused: Some(wire::Refusal::NotWritable),
        };
        assert_eq!(
            map.update(refused),
            Some(DeviceUpdate::Ack { seq: 4, ok: false })
        );

        let write = map.command(DeviceCommand::Write {
            seq: 5,
            address: "bench-1/relay".into(),
            raw: Value::Number(2.6),
        });
        let value = wire::Value::Int(3);
        let point = Point(1);
        assert_eq!(
            write,
            Ok(HostMessage::Write {
                seq: 5,
                point,
                value
            })
        );
        let beat = map.command(DeviceCommand::Heartbeat { seq: 6 });
        assert_eq!(beat, Ok(HostMessage::Heartbeat { seq: 6 }));
    }

    #[test]
    fn another_protocol_version_is_refused() {
        let error = NodeMap::from_hello(&hello(PROTOCOL + 1)).unwrap_err();
        assert_eq!(error.to_string(), "bench-1 speaks protocol 2, we speak 1");
    }
}
