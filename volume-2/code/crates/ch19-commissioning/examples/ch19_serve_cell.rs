// harness: build-only
//! The twin as remote I/O for a controller outside it: the plant
//! `line1-commissioning` in the physical mode, at real time, its robot
//! cell under outside control, served over Modbus TCP with a watchdog of
//! one second. It prints the cell's register map, then, every 30 simulated
//! seconds, what the cell did, measured at the cup and the packing belt,
//! and it says when the cell stops while a part waits.
//!
//! It waits for a controller, so it does not run unattended: start OpenPLC
//! with the chapter's program (`openplc/openplc.sh`), or any Modbus client
//! that runs the cell. With `--node`, the controller is the ESP32's logic,
//! simulated here, in the loop instead; with `--node-at LINK`, it is the
//! controller at `LINK`, as the headless twin's `--cell-node` takes it
//! (`serial:PATH`, `usb`, `pty:PATH`, `sim`): an ESP32 on USB, or its
//! firmware emulated behind a pseudo-terminal (`ch14_emulated_node --serve
//! --bare`, Chapter 14). With a node, it prints the link's state changes,
//! and at the end the round trips of the twin's writes to the node.
//!
//! Run with: `cargo run -p ch19-commissioning --example ch19_serve_cell`
//! Options:  `-- --minutes 5` (default 3), `--modbus 0.0.0.0:5020` (default),
//!           `--hold 0.1` (serve every value at least 0.1 s),
//!           `--watchdog-hold cell.vacuum_valve,cell.arm`, `--node`,
//!           `--node-at LINK`

use std::collections::HashSet;
use std::net::SocketAddr;
use std::time::Duration;

use bevy::prelude::*;
use ch19_commissioning::monitor::{CellLog, CellMonitorPlugin, cell_line, run_time_s};
use ch19_commissioning::twin::{TwinOptions, cell_register_map, commissioning_twin};
use twin2_app::in_the_loop::{CellNodeLink, CellNodeRoundTrips, add_cell_node};
use twin2_app::protocols::{TwinEndpoints, protocols_report};
use twin2_app::run_until_exit;
use twin2_io::LinkStateChanged;
use twin2_protocols::WatchdogTripped;

const REPORT_EVERY_S: f64 = 30.0;

fn main() -> AppExit {
    let mut minutes = 3.0;
    let mut node: Option<CellNodeLink> = None;
    let mut options = TwinOptions {
        modbus: Some("0.0.0.0:5020".parse().expect("an address")),
        ..default()
    };
    let mut args = std::env::args().skip(1);
    while let Some(flag) = args.next() {
        if flag == "--node" {
            node = Some(CellNodeLink::Sim);
            options.modbus = None;
            continue;
        }
        let value = args.next().unwrap_or_default();
        match flag.as_str() {
            "--node-at" => {
                node = Some(value.parse().expect("--node-at LINK"));
                options.modbus = None;
            }
            "--minutes" => minutes = value.parse().expect("--minutes N"),
            "--modbus" => {
                options.modbus = Some(value.parse().expect("--modbus ADDR:PORT"))
            }
            "--hold" => options.hold_s = Some(value.parse().expect("--hold S")),
            "--watchdog-hold" => {
                options.watchdog_hold =
                    value.split(',').map(String::from).collect::<HashSet<_>>();
            }
            _ => panic!("unknown option {flag}"),
        }
    }
    let mut app = match commissioning_twin(&options) {
        Ok(app) => app,
        Err(problem) => {
            eprintln!("{problem}");
            return AppExit::error();
        }
    };
    if let Some(link) = &node {
        add_cell_node(&mut app, link, 1.0, &options.watchdog_hold).expect("the node");
    }
    let end_s = minutes * 60.0;
    app.add_plugins(CellMonitorPlugin)
        .add_observer(|tripped: On<WatchdogTripped>| {
            println!(
                "watchdog: {:.1} s without the controller, {} actuator(s) to their defined state",
                tripped.silent_s, tripped.actuators
            );
        })
        .add_systems(Last, move |world: &mut World| report(world, end_s));
    if node.is_some() {
        app.add_observer(print_node_link);
    }
    let addr: Option<SocketAddr> = app
        .world()
        .get_resource::<TwinEndpoints>()
        .and_then(|e| e.modbus);
    let controller = match (addr, &node) {
        (Some(addr), _) => format!("Modbus TCP at {addr}"),
        (None, Some(CellNodeLink::Sim) | None) => {
            "the ESP32's logic in the loop".to_string()
        }
        (None, Some(_)) => "the ESP32's firmware in the loop".to_string(),
    };
    println!(
        "line1-commissioning, physical mode, real time; {controller}, watchdog 1 s{}",
        options
            .hold_s
            .map_or(String::new(), |s| format!(", values held {s} s")),
    );
    let exit = run_until_exit(&mut app, Duration::from_millis(2));
    let world = app.world_mut();
    let log = world.resource::<CellLog>().clone();
    let now = run_time_s(world);
    println!("whole run:\n{}", cell_line(&log, 0.0, now));
    for line in protocols_report(world) {
        println!("{line}");
    }
    let trips = world.get_resource::<CellNodeRoundTrips>();
    if let Some(summary) = trips.and_then(|trips| trips.0.summary()) {
        println!("link: {summary}");
    }
    exit
}

/// The node's link going up and down, and why: a node that the twin refuses
/// says so here.
fn print_node_link(changed: On<LinkStateChanged>, names: Query<&Name>) {
    let name = names.get(changed.entity).map_or("?", |n| n.as_str());
    if name != "cell-node" {
        return;
    }
    let reason = changed.reason.as_deref().map(|r| format!(": {r}"));
    println!(
        "link {name}: {} -> {}{}",
        changed.from,
        changed.to,
        reason.unwrap_or_default()
    );
}

/// What has been printed: the map, when the last line was, the stalls.
#[derive(Resource, Default)]
struct Printed {
    map: bool,
    reported_s: f64,
    stalls: usize,
}

/// The cell's register map once; every 30 s a line about the cell; stalls
/// as they happen; the end.
fn report(world: &mut World, end_s: f64) {
    let now = run_time_s(world);
    let map = cell_register_map(world);
    let log = world.resource::<CellLog>().clone();
    let mut printed = world.get_resource_or_init::<Printed>();
    if let (false, Some(map)) = (printed.map, map) {
        printed.map = true;
        println!("{map}");
    }
    for (since, state) in &log.stalls[printed.stalls..] {
        println!("{since:6.1} s: the cell stopped with a part waiting: {state}");
    }
    printed.stalls = log.stalls.len();
    if now >= printed.reported_s + REPORT_EVERY_S {
        printed.reported_s += REPORT_EVERY_S;
        println!(
            "{}",
            cell_line(&log, printed.reported_s - REPORT_EVERY_S, now)
        );
    }
    if now >= end_s {
        world.write_message(AppExit::Success);
    }
}
