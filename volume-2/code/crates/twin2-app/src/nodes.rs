//! The twin's nodes (Volume 2, Chapter 14): ESP32 nodes on the real line
//! feed some of the twin's sensors, chosen by their addresses in the plant's
//! tag map: a node's point is `<node>/<point>` (`line1-mill/parts`). With
//! `--shadow` (Chapter 17), a station whose `good_count` a node feeds is
//! compared with the model.
//!
//! `--node NAME@LINK`, repeatable, connects the node named `NAME` (its
//! `Hello`, and the prefix of its addresses) through one of these links:
//!
//! | `LINK` | the node |
//! |---|---|
//! | `serial:PATH` | on a serial port |
//! | `usb` | the first ESP32 found on USB |
//! | `pty:PATH` | a simulated node's pseudo-terminal |
//! | `mqtt:HOST:PORT` | behind a broker, topics under `plant` |
//! | `sim` | the twin's station node, simulated here, on a pseudo-terminal |
//!
//! A node runs on the wall clock, so the twin must too (`--serve --speed
//! 1`); only `sim`, whose clock follows `--speed`, allows another speed.
//! The links only read: nodes measure, and the twin's commands stay with
//! its simulation.

use std::fmt;
use std::str::FromStr;

use bevy::prelude::*;
use twin2_core::prelude::*;
use twin2_io::prelude::*;
use twin2_protocols::Topics;
use twin2_protocols::mqtt::MqttOptions;
use twin2_protocols::node::sim::{PTY_BAUD, SimNodeConfig, SimStationNode};
use twin2_protocols::node::{MqttNode, SerialNode};
use twin2_signals::prelude::*;

// ANCHOR: node_option
/// `--node NAME@LINK`: a node, by name, and how to reach it.
#[derive(Debug, Clone, PartialEq)]
pub struct NodeOption {
    pub name: String,
    pub link: NodeLink,
}

/// How the twin reaches a node (the `LINK` of `--node NAME@LINK`).
#[derive(Debug, Clone, PartialEq)]
pub enum NodeLink {
    Serial(String),
    Usb,
    Pty(String),
    Mqtt { host: String, port: u16 },
    Sim,
}
// ANCHOR_END: node_option

impl FromStr for NodeOption {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, String> {
        let wrong = || {
            format!(
                "--node {text}: NAME@serial:PATH, @usb, @pty:PATH, @mqtt:HOST:PORT or @sim"
            )
        };
        let (name, link) = text.split_once('@').ok_or_else(wrong)?;
        if name.is_empty() || name.contains('/') {
            return Err(wrong());
        }
        let link = match link.split_once(':') {
            None if link == "usb" => NodeLink::Usb,
            None if link == "sim" => NodeLink::Sim,
            Some(("serial", path)) => NodeLink::Serial(path.to_string()),
            Some(("pty", path)) => NodeLink::Pty(path.to_string()),
            Some(("mqtt", address)) => {
                let (host, port) = address.rsplit_once(':').ok_or_else(wrong)?;
                let port = port.parse().map_err(|_| wrong())?;
                NodeLink::Mqtt {
                    host: host.to_string(),
                    port,
                }
            }
            _ => return Err(wrong()),
        };
        Ok(Self {
            name: name.to_string(),
            link,
        })
    }
}

/// A node's link entity, and what its option said.
#[derive(Debug, Clone)]
pub struct TwinNode {
    pub option: NodeOption,
    pub link: Entity,
}

/// The twin's nodes: their links, and the simulated ones, which live as
/// long as the app.
#[derive(Resource, Default)]
pub struct TwinNodes {
    pub nodes: Vec<TwinNode>,
    simulated: Vec<SimStationNode>,
}

// ANCHOR: add_nodes
/// Connects the nodes the options name, and points the twin's sensors at
/// them. Adds nothing at all without nodes, so a run without `--node` is the
/// same run as before.
pub fn add_nodes(
    app: &mut App,
    options: &[NodeOption],
    speed: f64,
    plant: &str,
) -> Result<(), String> {
    if options.is_empty() {
        return Ok(());
    }
    if speed != 1.0 && options.iter().any(|o| o.link != NodeLink::Sim) {
        return Err(
            "a node runs on the wall clock: serve the twin at --speed 1 \
                    (only NAME@sim follows --speed)"
                .to_string(),
        );
    }
    if !app.is_plugin_added::<TwinIoPlugin>() {
        app.add_plugins(TwinIoPlugin::default());
    }
    if !app.is_plugin_added::<DeviceSourcePlugin>() {
        app.add_plugins(DeviceSourcePlugin::default());
    }
    let mut nodes = TwinNodes::default();
    let world = app.world_mut();
    let mut commands = world.commands();
    for option in options {
        let name = format!("node {}", option.name);
        let config = LinkConfig::default();
        let mut link = match &option.link {
            NodeLink::Serial(path) => {
                commands.spawn_link(name, SerialNode::at(path), config)
            }
            NodeLink::Usb => {
                commands.spawn_link(name, SerialNode::first_esp32(), config)
            }
            NodeLink::Pty(path) => {
                let path = path.clone();
                let driver =
                    SerialNode::new(Box::new(move || Ok(path.clone())), PTY_BAUD);
                commands.spawn_link(name, driver, config)
            }
            NodeLink::Mqtt { host, port } => {
                // A client of its own, beside the twin's publisher (`--mqtt`).
                let client = format!("{plant}-{}", option.name);
                let options = MqttOptions::new(client, host, *port);
                let driver = MqttNode::new(options, Topics::default(), &option.name);
                commands.spawn_link(name, driver, config)
            }
            NodeLink::Sim => {
                // The node's clock runs at the twin's speed: one timeline.
                let simulated = SimStationNode::start(SimNodeConfig {
                    speed,
                    ..SimNodeConfig::new(&option.name)
                });
                let driver = SerialNode::new(simulated.find_port(), PTY_BAUD);
                nodes.simulated.push(simulated);
                commands.spawn_link(name, driver, config)
            }
        };
        // The nodes measure: the twin reads, and never writes to them.
        let link = link.insert(DeviceSource::read_only()).id();
        nodes.nodes.push(TwinNode {
            option: option.clone(),
            link,
        });
    }
    world.flush();
    app.insert_resource(nodes).add_systems(
        FixedUpdate,
        follow_nodes
            .after(TwinSignalsSync)
            .before(SignalSystems::Acquire),
    );
    Ok(())
}
// ANCHOR_END: add_nodes

// ANCHOR: follow_nodes
/// Points every sensor whose address is `<node>/<point>` at that node's
/// link, including the sensors of a rebuilt or loaded line. Actuators stay
/// with the simulation.
fn follow_nodes(
    mut commands: Commands,
    nodes: Res<TwinNodes>,
    signals: Query<(Entity, &Signal), Added<Signal>>,
) {
    for (entity, signal) in &signals {
        let node = signal.address.split_once('/').map(|(node, _)| node);
        let link = nodes
            .nodes
            .iter()
            .find(|n| Some(n.option.name.as_str()) == node)
            .map(|n| n.link);
        if let (SignalKind::Sensor, Some(link)) = (signal.kind, link) {
            commands.entity(entity).insert(FedBy(link));
        }
    }
}
// ANCHOR_END: follow_nodes

/// How the twin reaches a node, in words, for the lines printed at start.
impl fmt::Display for NodeLink {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            NodeLink::Serial(path) => write!(f, "serial port {path}"),
            NodeLink::Usb => f.write_str("the first ESP32 on USB"),
            NodeLink::Pty(path) => write!(f, "pseudo-terminal {path}"),
            NodeLink::Mqtt { host, port } => write!(f, "MQTT through {host}:{port}"),
            NodeLink::Sim => f.write_str("simulated here, on a pseudo-terminal"),
        }
    }
}

/// Which nodes the twin follows, for the lines printed at start.
pub fn describe_nodes(world: &World) -> Vec<String> {
    let Some(nodes) = world.get_resource::<TwinNodes>() else {
        return Vec::new();
    };
    let node_lines = nodes.nodes.iter().map(|node| {
        let option = &node.option;
        format!("Node {}: {}", option.name, option.link)
    });
    node_lines.collect()
}

// ANCHOR: nodes_report
/// What the nodes delivered, in lines for the report: the link's state,
/// the values received, the sensors fed, and the values whose addresses the
/// tag map did not know.
pub fn nodes_report(world: &mut World) -> Vec<String> {
    let Some(nodes) = world.get_resource::<TwinNodes>() else {
        return Vec::new();
    };
    let nodes = nodes.nodes.clone();
    let mut fed = world.query::<&FedBy>();
    let mut lines = Vec::new();
    for node in nodes {
        let sensors = fed.iter(world).filter(|f| f.0 == node.link).count();
        let (Some(status), Some(source)) = (
            world.get::<LinkStatus>(node.link),
            world.get::<DeviceSource>(node.link),
        ) else {
            continue;
        };
        lines.push(format!(
            "Node {}: {}, {} values, {} sensors fed, {} unknown addresses",
            node.option.name, status.state, status.received, sensors, source.unknown
        ));
    }
    lines
}
// ANCHOR_END: nodes_report

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn node_options_parse() {
        let parse = |text: &str| text.parse::<NodeOption>().map(|o| o.link);
        assert_eq!(parse("m@sim"), Ok(NodeLink::Sim));
        assert_eq!(parse("m@usb"), Ok(NodeLink::Usb));
        assert_eq!(
            parse("m@serial:/dev/ttyACM0"),
            Ok(NodeLink::Serial("/dev/ttyACM0".into()))
        );
        assert_eq!(
            parse("m@mqtt:127.0.0.1:1883"),
            Ok(NodeLink::Mqtt {
                host: "127.0.0.1".into(),
                port: 1883
            })
        );
        assert!(parse("sim").is_err());
        assert!(parse("m@mqtt:host").is_err());
        assert!(parse("a/b@sim").is_err());
        assert_eq!(
            parse("m@pty:/dev/ttys004"),
            Ok(NodeLink::Pty("/dev/ttys004".into()))
        );
        assert!(parse("@sim").is_err());
        assert!(parse("m@mqtt:host:port").is_err());
        assert!(parse("m@wifi").is_err());
    }

    #[test]
    fn links_are_described_in_words() {
        let mqtt = NodeLink::Mqtt {
            host: "broker".into(),
            port: 1883,
        };
        assert_eq!(mqtt.to_string(), "MQTT through broker:1883");
        assert_eq!(NodeLink::Usb.to_string(), "the first ESP32 on USB");
        assert_eq!(
            NodeLink::Serial("/dev/ttyACM0".into()).to_string(),
            "serial port /dev/ttyACM0"
        );
    }

    #[test]
    fn without_nodes_nothing_is_added() {
        let mut app = App::new();
        assert_eq!(add_nodes(&mut app, &[], 60.0, "line1"), Ok(()));
        assert!(!app.world().contains_resource::<TwinNodes>());
        assert!(describe_nodes(app.world()).is_empty());
        assert!(nodes_report(app.world_mut()).is_empty());
    }

    #[test]
    fn real_nodes_need_the_wall_clock() {
        let mut app = App::new();
        let usb: NodeOption = "mill@usb".parse().unwrap();
        let error = add_nodes(&mut app, &[usb], 60.0, "line1").unwrap_err();
        assert!(
            error.starts_with("a node runs on the wall clock"),
            "{error}"
        );
        assert!(!app.world().contains_resource::<TwinNodes>());
    }
}
