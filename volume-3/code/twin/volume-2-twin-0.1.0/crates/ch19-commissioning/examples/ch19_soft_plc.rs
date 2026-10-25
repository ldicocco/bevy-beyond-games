// harness: headless timeout=240
//! What polling costs: the cell's sequence (`twin2-cell-logic`, the
//! ESP32's own) run as a soft PLC against the twin over Modbus, the way a
//! PLC's Modbus master runs a program against remote I/O, at polling
//! periods of 20 to 250 ms, without and with a hold of two periods on the
//! values the twin serves. The program scans every 10 ms. Twin and PLC run
//! four times faster than real time, on scaled clocks, for 90 simulated
//! seconds each; the cycle is measured from 20 s on.
//!
//! Run with: `cargo run -p ch19-commissioning --example ch19_soft_plc`
//! Options:  `-- --poll 20,50,100,250` (ms), `--seconds 90`, `--speed 4`

use std::time::Duration;

use bevy::prelude::*;
use ch19_commissioning::monitor::{CellLog, CellMonitorPlugin, run_time_s};
use ch19_commissioning::soft_plc::{PlcTiming, SoftPlc};
use ch19_commissioning::twin::{TwinOptions, commissioning_twin};
use twin2_app::protocols::TwinEndpoints;
use twin2_app::summary;
use twin2_cell_logic::Cause;

/// Cycles are measured after the warm-up.
const FROM_S: f64 = 20.0;

fn main() {
    let mut polls = vec![20, 50, 100, 250];
    let (mut seconds, mut speed) = (90.0, 4.0);
    let mut args = std::env::args().skip(1);
    while let Some(flag) = args.next() {
        let value = args.next().unwrap_or_default();
        match flag.as_str() {
            "--poll" => {
                polls = value.split(',').map(|p| p.parse().expect("ms")).collect()
            }
            "--seconds" => seconds = value.parse().expect("--seconds S"),
            "--speed" => speed = value.parse().expect("--speed X"),
            _ => panic!("unknown option {flag}"),
        }
    }
    println!("poll    hold     grips  cycle [s]              the cell");
    for poll_ms in polls {
        for hold_s in [None, Some(2.0 * poll_ms as f64 / 1000.0)] {
            println!("{}", run(poll_ms, hold_s, seconds, speed));
        }
    }
}

// ANCHOR: run
/// One run: the twin, served over Modbus with the hold if any, and the soft
/// PLC polling it every `poll_ms`.
fn run(poll_ms: u64, hold_s: Option<f64>, seconds: f64, speed: f64) -> String {
    let options = TwinOptions {
        speed,
        hold_s,
        modbus: Some("127.0.0.1:0".parse().expect("an address")),
        ..default()
    };
    let mut app = commissioning_twin(&options).expect("the twin");
    app.add_plugins(CellMonitorPlugin);
    app.finish();
    app.cleanup();
    let twin = app
        .world()
        .resource::<TwinEndpoints>()
        .modbus
        .expect("Modbus");
    let timing = PlcTiming {
        poll: Duration::from_millis(poll_ms),
        scan: Duration::from_millis(10),
        speed,
    };
    let plc = SoftPlc::start(twin, timing);
    let mut stopped = None;
    while run_time_s(app.world_mut()) < seconds {
        let started = std::time::Instant::now();
        app.update();
        let log = app.world().resource::<CellLog>();
        if let (None, Some((since, _))) = (stopped, log.stalls.first()) {
            stopped = Some((*since, plc.state().cause));
        }
        std::thread::sleep(Duration::from_millis(2).saturating_sub(started.elapsed()));
    }
    // ANCHOR_END: run
    let log = app.world().resource::<CellLog>();
    let grips = log.grips_s.iter().filter(|t| **t >= FROM_S).count();
    let cycles = log.cycles_s(FROM_S);
    let cycle = match cycles.len() {
        0 => "-".to_string(),
        _ => {
            let (mean, _, min, max) = summary(&cycles);
            format!("{mean:.2} ({min:.2} to {max:.2})")
        }
    };
    let cell = match stopped {
        Some((at, Some(Cause::TimedOut(step)))) => {
            format!("stopped at {at:.1} s: {step:?} timed out")
        }
        Some((at, _)) => format!("stopped at {at:.1} s"),
        None => "ran".to_string(),
    };
    let hold = hold_s.map_or("-".to_string(), |s| format!("{s:.2} s"));
    format!("{poll_ms:3} ms  {hold:<7} {grips:6}  {cycle:<22} {cell}")
}
