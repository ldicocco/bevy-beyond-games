//! The robot cell's controller in the loop (Volume 2, Chapter 19). With
//! `--cell-node LINK`, an ESP32 that runs the cell's control firmware takes
//! its inputs from the twin's simulated cell, and its outputs drive the
//! cell's actuators:
//!
//! | `LINK` | the controller |
//! |---|---|
//! | `serial:PATH` | on a serial port |
//! | `usb` | the first ESP32 found on USB |
//! | `pty:PATH` | a simulated controller's pseudo-terminal |
//! | `sim` | the firmware's logic, simulated here, on a pseudo-terminal |
//!
//! The plant's `cell_control` must be `external`, and the twin runs in the
//! physical mode at real time (only `sim` follows `--speed`). The node's
//! writes pass through the same checks as a Modbus client's, with a watchdog
//! of one second that keeps the actuators of `--watchdog-hold`.

use std::collections::HashSet;
use std::str::FromStr;
use std::sync::Mutex;

use bevy::prelude::*;
use twin2_core::prelude::*;
use twin2_io::prelude::*;
use twin2_protocols::node::hil::{LoopMap, NodeInTheLoop, RoundTrips};
use twin2_protocols::node::sim::PTY_BAUD;
use twin2_protocols::node::sim_cell::SimCellNode;
use twin2_protocols::node::{FindPort, find_esp32};
use twin2_protocols::{ProcessImage, ProtocolsPlugin, SpawnServerExt};

/// The watchdog on the node's writes, in simulated seconds: the node
/// reports its outputs five times a second.
pub const CELL_NODE_WATCHDOG_S: f64 = 1.0;

// ANCHOR: cell_node_link
/// `--cell-node LINK`: where the cell's controller is.
#[derive(Debug, Clone, PartialEq)]
pub enum CellNodeLink {
    Serial(String),
    Usb,
    Pty(String),
    Sim,
}
// ANCHOR_END: cell_node_link

impl FromStr for CellNodeLink {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, String> {
        match text.split_once(':') {
            None if text == "usb" => Ok(Self::Usb),
            None if text == "sim" => Ok(Self::Sim),
            Some(("serial", path)) => Ok(Self::Serial(path.to_string())),
            Some(("pty", path)) => Ok(Self::Pty(path.to_string())),
            _ => Err(format!(
                "--cell-node {text}: serial:PATH, usb, pty:PATH or sim"
            )),
        }
    }
}

/// The simulated controller, which lives as long as the app.
#[derive(Resource)]
pub struct SimulatedCellNode(pub SimCellNode);

/// The round trips of the controller's link, as its driver measures them.
#[derive(Resource, Clone)]
pub struct CellNodeRoundTrips(pub RoundTrips);

/// The link of the controller in the loop, until the plant is ready. (A
/// driver may hold a port finder that is not `Sync`; the mutex makes the
/// resource shareable.)
#[derive(Resource)]
struct PendingCellNode(Mutex<Option<NodeInTheLoop>>);

// ANCHOR: add_cell_node
/// Puts the cell's controller in the loop: a server of the process image,
/// spawned once the plant is ready and has handed its cell to an outside
/// controller.
pub fn add_cell_node(
    app: &mut App,
    link: &CellNodeLink,
    speed: f64,
    watchdog_hold: &HashSet<String>,
) -> Result<(), String> {
    if speed != 1.0 && *link != CellNodeLink::Sim {
        return Err(
            "a controller runs on the wall clock: serve the twin at --speed 1 \
                    (only --cell-node sim follows --speed)"
                .to_string(),
        );
    }
    if !app.is_plugin_added::<TwinIoPlugin>() {
        app.add_plugins(TwinIoPlugin::default());
    }
    if !app.is_plugin_added::<ProtocolsPlugin>() {
        app.add_plugins(ProtocolsPlugin);
    }
    let image = app.world().resource::<ProcessImage>().subscribe();
    let at = |path: &str| -> FindPort {
        let path = path.to_string();
        Box::new(move || Ok(path.clone()))
    };
    let (find, baud): (FindPort, u32) = match link {
        CellNodeLink::Serial(path) => (at(path), 115_200),
        CellNodeLink::Pty(path) => (at(path), PTY_BAUD),
        CellNodeLink::Usb => (Box::new(find_esp32), 115_200),
        CellNodeLink::Sim => {
            let node = SimCellNode::start("cell-ctl", speed);
            let find = node.find_port();
            app.insert_resource(SimulatedCellNode(node));
            (find, PTY_BAUD)
        }
    };
    let driver = NodeInTheLoop::new(find, baud, LoopMap::cell("cell"), image)
        .watchdog(CELL_NODE_WATCHDOG_S)
        .holding_on_watchdog(watchdog_hold.clone());
    app.insert_resource(CellNodeRoundTrips(driver.round_trips()))
        .insert_resource(PendingCellNode(Mutex::new(Some(driver))))
        .add_systems(OnEnter(AppState::Ready), spawn_cell_node.after(TwinStartup));
    Ok(())
}

fn spawn_cell_node(
    mut commands: Commands,
    config: Res<LineConfig>,
    pending: Res<PendingCellNode>,
) {
    let Some(driver) = pending.0.lock().unwrap().take() else {
        return;
    };
    if config.cell_control != CellControl::External {
        error!(
            "--cell-node: the plant's cell_control is not `external`; no controller in the loop"
        );
        return;
    }
    commands.spawn_server("cell-node", driver, LinkConfig::default());
}
// ANCHOR_END: add_cell_node

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cell_node_links_parse() {
        let parse = |text: &str| text.parse::<CellNodeLink>();
        assert_eq!(parse("sim"), Ok(CellNodeLink::Sim));
        assert_eq!(parse("usb"), Ok(CellNodeLink::Usb));
        assert_eq!(
            parse("serial:/dev/ttyACM0"),
            Ok(CellNodeLink::Serial("/dev/ttyACM0".into()))
        );
        assert_eq!(
            parse("pty:/dev/ttys003"),
            Ok(CellNodeLink::Pty("/dev/ttys003".into()))
        );
        for wrong in ["", "mqtt:host:1883", "usb:0", "simulated"] {
            assert_eq!(
                parse(wrong),
                Err(format!(
                    "--cell-node {wrong}: serial:PATH, usb, pty:PATH or sim"
                ))
            );
        }
    }

    #[test]
    fn a_real_controller_needs_the_wall_clock() {
        let mut app = App::new();
        let error = add_cell_node(&mut app, &CellNodeLink::Usb, 60.0, &HashSet::new())
            .unwrap_err();
        assert!(
            error.starts_with("a controller runs on the wall clock"),
            "{error}"
        );
    }
}
