// harness: headless timeout=300
//! Faults on purpose: the commissioning suite of the robot cell, run
//! against one controller. The plant is `line1-commissioning` in the
//! physical mode; each case injects a fault at the same moment of the
//! cycle and judges the controller by what the plant shows.
//!
//! Controllers (`--controller`):
//! - `twin` (the default): the twin's own sequence, on simulated time;
//! - `soft-plc`: the sequence of `twin2-cell-logic` over Modbus, polled
//!   every `--poll` ms, four times faster than real time;
//! - `node`: the same logic as the ESP32 runs it, in the loop on a
//!   pseudo-terminal, twice as fast as real time;
//! - `modbus`: any controller that connects to `--modbus` (default
//!   `0.0.0.0:5020`), through a cable the suite can cut: OpenPLC, at real
//!   time.
//!
//! Run with: `cargo run -p ch19-commissioning --example ch19_fault_suite`
//! Options:  `-- --controller soft-plc --poll 50 --hold 0.1`,
//!           `--watchdog-hold cell.vacuum_valve,cell.arm`

use std::collections::HashSet;
use std::net::SocketAddr;
use std::time::Duration;

use bevy::prelude::*;
use ch19_commissioning::cable::Cable;
use ch19_commissioning::faults::{FaultSuite, FaultSuitePlugin, SUITE, SilenceSwitch};
use ch19_commissioning::monitor::{CellMonitorPlugin, run_time_s};
use ch19_commissioning::soft_plc::{PlcTiming, SoftPlc};
use ch19_commissioning::twin::{TwinOptions, commissioning_twin};
use twin2_app::in_the_loop::{CellNodeLink, SimulatedCellNode, add_cell_node};
use twin2_app::protocols::TwinEndpoints;
use twin2_core::prelude::*;
use twin2_protocols::WatchdogTripped;

/// The suite gives up after this much simulated time.
const LIMIT_S: f64 = 600.0;

#[derive(Debug, Clone)]
struct Options {
    controller: String,
    poll_ms: u64,
    hold_s: Option<f64>,
    watchdog_hold: HashSet<String>,
    modbus: SocketAddr,
}

fn options() -> Options {
    let mut options = Options {
        controller: "twin".to_string(),
        poll_ms: 50,
        hold_s: None,
        watchdog_hold: HashSet::new(),
        modbus: "0.0.0.0:5020".parse().expect("an address"),
    };
    let mut args = std::env::args().skip(1);
    while let Some(flag) = args.next() {
        let value = args.next().unwrap_or_default();
        match flag.as_str() {
            "--controller" => options.controller = value,
            "--poll" => options.poll_ms = value.parse().expect("--poll MS"),
            "--hold" => options.hold_s = Some(value.parse().expect("--hold S")),
            "--watchdog-hold" => {
                options.watchdog_hold = value.split(',').map(String::from).collect();
            }
            "--modbus" => options.modbus = value.parse().expect("--modbus ADDR:PORT"),
            _ => panic!("unknown option {flag}"),
        }
    }
    options
}

fn main() -> AppExit {
    let options = options();
    // Real controllers run on the wall clock; the others on scaled clocks.
    let speed = match options.controller.as_str() {
        "twin" => 8.0,
        "modbus" => 1.0,
        "node" => 2.0,
        _ => 4.0,
    };
    let twin = TwinOptions {
        speed,
        hold_s: options.hold_s,
        watchdog_hold: options.watchdog_hold.clone(),
        modbus: (options.controller != "twin" && options.controller != "node")
            .then(|| "127.0.0.1:0".parse().expect("an address")),
        cell_control: (options.controller == "twin").then_some(CellControl::Twin),
        ..default()
    };
    let mut app = commissioning_twin(&twin).expect("the twin");
    // The controller under test, and the switch that silences it. They
    // live as long as `main`.
    type Switch = Option<Box<dyn Fn(bool) + Send + Sync>>;
    let (_plc, _cable, silence): (Option<SoftPlc>, Option<Cable>, Switch) =
        match options.controller.as_str() {
            "twin" => (None, None, None),
            "soft-plc" => {
                let addr = app
                    .world()
                    .resource::<TwinEndpoints>()
                    .modbus
                    .expect("Modbus");
                let timing = PlcTiming {
                    poll: Duration::from_millis(options.poll_ms),
                    scan: Duration::from_millis(10),
                    speed,
                };
                let plc = SoftPlc::start(addr, timing);
                let switch = plc.silence_switch();
                (Some(plc), None, Some(Box::new(switch)))
            }
            "node" => {
                add_cell_node(
                    &mut app,
                    &CellNodeLink::Sim,
                    speed,
                    &options.watchdog_hold,
                )
                .expect("the node");
                let node = &app.world().resource::<SimulatedCellNode>().0;
                (None, None, Some(Box::new(node.silence_switch())))
            }
            "modbus" => {
                let addr = app
                    .world()
                    .resource::<TwinEndpoints>()
                    .modbus
                    .expect("Modbus");
                let cable = Cable::start(options.modbus, addr).expect("the cable");
                println!("waiting for a controller at {}", cable.addr());
                let switch = cable.switch();
                (None, Some(cable), Some(Box::new(switch)))
            }
            other => panic!("unknown controller {other}"),
        };
    println!(
        "fault suite: line1-commissioning, controller {}{}{}",
        options.controller,
        match options.controller.as_str() {
            "soft-plc" => format!(", polling every {} ms", options.poll_ms),
            _ => String::new(),
        },
        options
            .hold_s
            .map_or(String::new(), |s| format!(", values held {s} s")),
    );
    app.add_plugins((CellMonitorPlugin, FaultSuitePlugin))
        .insert_resource(FaultSuite::new(&SUITE))
        .insert_resource(SilenceSwitch(silence))
        .add_observer(|tripped: On<WatchdogTripped>| {
            println!(
                "    watchdog: {} actuator(s) to their defined state",
                tripped.actuators
            );
        })
        .add_systems(Last, report);
    let exit = twin2_app::run_until_exit(&mut app, Duration::from_millis(2));
    let suite = app.world().resource::<FaultSuite>();
    let passed = suite.verdicts.iter().filter(|v| v.passed).count();
    println!("{passed} of {} cases passed", suite.verdicts.len());
    exit
}

/// Prints each verdict as it comes, and ends the run.
fn report(world: &mut World, mut printed: Local<usize>) {
    let now = run_time_s(world);
    let suite = world.resource::<FaultSuite>();
    for verdict in &suite.verdicts[*printed..] {
        println!("{verdict}");
    }
    *printed = suite.verdicts.len();
    if suite.done() || now > LIMIT_S {
        world.write_message(AppExit::Success);
    }
}
