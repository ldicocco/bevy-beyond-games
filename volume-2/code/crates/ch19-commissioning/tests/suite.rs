//! The commissioning suite, against three controllers: the twin's own
//! sequence, the ESP32's logic in the loop, and a soft PLC over Modbus.

use std::collections::HashSet;
use std::time::Duration;

use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use ch19_commissioning::faults::{
    FaultCase, FaultSuite, FaultSuitePlugin, SUITE, SilenceSwitch, Verdict,
};
use ch19_commissioning::monitor::CellMonitorPlugin;
use ch19_commissioning::soft_plc::{PlcTiming, SoftPlc};
use ch19_commissioning::twin::{TwinOptions, commissioning_twin};
use twin2_app::protocols::TwinEndpoints;
use twin2_core::prelude::*;

/// The actuators that keep their last command when the watchdog trips.
fn holding() -> HashSet<String> {
    ["cell.vacuum_valve", "cell.arm"].map(String::from).into()
}

/// Runs the suite until it is done, at most ten simulated minutes.
fn run(mut app: App, cases: &[FaultCase], silence: SilenceSwitch) -> Vec<Verdict> {
    app.add_plugins((CellMonitorPlugin, FaultSuitePlugin))
        .insert_resource(FaultSuite::new(cases))
        .insert_resource(silence);
    app.finish();
    app.cleanup();
    let started = std::time::Instant::now();
    while !app.world().resource::<FaultSuite>().done() {
        app.update();
        assert!(
            started.elapsed() < Duration::from_secs(300),
            "the suite took too long"
        );
        std::thread::sleep(Duration::from_millis(1));
    }
    let verdicts = app.world().resource::<FaultSuite>().verdicts.clone();
    for verdict in &verdicts {
        println!("{verdict}");
    }
    verdicts
}

#[test]
fn the_twins_own_sequence_passes() {
    let options = TwinOptions {
        cell_control: Some(CellControl::Twin),
        ..default()
    };
    let mut app = commissioning_twin(&options).unwrap();
    // On simulated time only: as fast as the machine goes.
    app.insert_resource(TimeUpdateStrategy::FixedTimesteps(8));
    let verdicts = run(app, &SUITE, SilenceSwitch(None));
    assert_eq!(verdicts.len(), SUITE.len());
    assert!(verdicts.iter().all(|v| v.passed));
}

#[cfg(unix)]
#[test]
fn the_esp32s_logic_in_the_loop_passes_with_holding_outputs() {
    use twin2_app::in_the_loop::{CellNodeLink, SimulatedCellNode, add_cell_node};
    let speed = 2.0;
    let options = TwinOptions { speed, ..default() };
    let mut app = commissioning_twin(&options).unwrap();
    add_cell_node(&mut app, &CellNodeLink::Sim, speed, &holding()).unwrap();
    let switch = app
        .world()
        .resource::<SimulatedCellNode>()
        .0
        .silence_switch();
    let verdicts = run(app, &SUITE, SilenceSwitch(Some(Box::new(switch))));
    assert!(verdicts.iter().all(|v| v.passed));
}

// ANCHOR: silent_test
/// A controller that falls silent in mid-swing: with every output off, the
/// cup lets go of its part; with the vacuum valve and the arm holding, the
/// part stays in the cup.
#[test]
fn a_silent_controller_drops_its_part_unless_the_outputs_hold() {
    let silent = [SUITE[4]];
    for (hold, keeps) in [(HashSet::new(), false), (holding(), true)] {
        let speed = 4.0;
        let options = TwinOptions {
            speed,
            modbus: Some("127.0.0.1:0".parse().unwrap()),
            watchdog_hold: hold,
            ..default()
        };
        let app = commissioning_twin(&options).unwrap();
        let twin = app.world().resource::<TwinEndpoints>().modbus.unwrap();
        let timing = PlcTiming {
            poll: Duration::from_millis(20),
            scan: Duration::from_millis(10),
            speed,
        };
        let plc = SoftPlc::start(twin, timing);
        let switch = SilenceSwitch(Some(Box::new(plc.silence_switch())));
        let verdicts = run(app, &silent, switch);
        assert_eq!(verdicts[0].passed, keeps, "{}", verdicts[0]);
    }
}
// ANCHOR_END: silent_test
