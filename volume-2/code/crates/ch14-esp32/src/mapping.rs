//! From the node's messages to the device source's, and back. Every link
//! (serial, MQTT, Bluetooth LE) uses the same mapping; only the transport
//! differs.

use twin2_io::DriverError;
use twin2_messages::{self as wire, Hello, HostMessage, NodeMessage, PROTOCOL, Point};
use twin2_signals::prelude::*;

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

    pub fn address(&self, point: Point) -> Option<String> {
        let (name, _) = self.points.get(usize::from(point.0))?;
        Some(format!("{}/{name}", self.node))
    }

    pub fn point(&self, address: &str) -> Option<Point> {
        let name = address.strip_prefix(&self.node)?.strip_prefix('/')?;
        let index = self.points.iter().position(|(n, _)| n == name)?;
        Some(Point(index as u8))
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
    use ch14_node_logic::{LIMITS, Node};

    #[test]
    fn addresses_name_the_node_and_the_point() {
        let NodeMessage::Hello(hello) = Node::new("bench-1", LIMITS).hello(0) else {
            unreachable!()
        };
        let map = NodeMap::from_hello(&hello).unwrap();
        assert_eq!(map.address(Point(2)).as_deref(), Some("bench-1/temp"));
        assert_eq!(map.point("bench-1/relay"), Some(Point(4)));
        assert_eq!(map.point("bench-2/relay"), None);
        let refused = map.command(DeviceCommand::Write {
            seq: 3,
            address: "bench-1/fan".into(),
            raw: Value::Bool(true),
        });
        assert_eq!(refused, Err(DeviceUpdate::Ack { seq: 3, ok: false }));
    }

    #[test]
    fn another_protocol_version_is_refused() {
        let NodeMessage::Hello(mut hello) = Node::new("bench-1", LIMITS).hello(0)
        else {
            unreachable!()
        };
        hello.protocol = PROTOCOL + 1;
        let error = NodeMap::from_hello(&hello).unwrap_err().to_string();
        assert_eq!(error, "bench-1 speaks protocol 2, we speak 1");
    }
}
