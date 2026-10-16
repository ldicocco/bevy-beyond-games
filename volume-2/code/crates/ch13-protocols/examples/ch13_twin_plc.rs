// harness: headless timeout=120
//! The twin as remote I/O: Line 1 with an `external` drill (the plant
//! `line1-plc`) serves its signals over Modbus TCP, as `twin2-headless
//! --serve --modbus` does, and a small PLC, a plain `tokio-modbus` client,
//! drives the drill through the twin's register map.
//!
//! The twin runs at 60 times real time, so a second here is a simulated
//! minute. The PLC lets the drill load parts for six seconds, writing its
//! output on every scan as a PLC does; then it stops writing, as a PLC in
//! STOP does, and the twin's watchdog takes the permission back after 30
//! simulated seconds of silence.
//!
//! Run with: `cargo run -p ch13-protocols --example ch13_twin_plc`

use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use bevy::prelude::*;
use bevy::state::app::StatesPlugin;
use ch13_protocols::headless_plugins;
use tokio_modbus::Slave;
use tokio_modbus::client::{Reader, Writer, tcp};
use twin2_app::protocols::{
    ProtocolOptions, TwinEndpoints, add_protocols, protocols_report,
};
use twin2_app::run_until_exit;
use twin2_control::TwinControlPlugin;
use twin2_core::prelude::*;
use twin2_protocols::WatchdogTripped;
use twin2_scenarios::prelude::*;

/// The twin's plants, in the crate of its binaries.
const TWIN_ASSETS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../twin2-app/assets");
const SPEED: f64 = 60.0;
const RUN_S: f64 = 6.0;
const END_S: f64 = 9.5;

// ANCHOR: register_map
/// The drill's points, from `twin2-headless --plant line1-plc
/// --print-register-map`: what a PLC programmer types into the PLC.
const DRILL_LOAD: u16 = 4; // coil 4, read/write
const DRILL_INPUTS: u16 = 16; // discrete inputs 16-22
const DRILL_COUNTS: u16 = 8; // input registers 8-9 (good, u32), 10 (infeed)
// ANCHOR_END: register_map

// ANCHOR: twin
/// The twin on a thread of its own, serving Modbus on a free port, with a
/// watchdog of 30 simulated seconds. Returns where it serves.
fn start_twin(stop: Arc<AtomicBool>) -> (SocketAddr, std::thread::JoinHandle<()>) {
    let (bound, address) = mpsc::channel();
    let thread = std::thread::spawn(move || {
        let mut app = App::new();
        app.add_plugins((
            headless_plugins(),
            AssetPlugin {
                file_path: TWIN_ASSETS.to_string(),
                watch_for_changes_override: Some(false),
                ..default()
            },
            StatesPlugin,
            TwinCorePlugin::default(),
            TwinScenariosPlugin {
                plant: "line1-plc".to_string(),
                seed: Some(42),
            },
            TwinControlPlugin,
        ))
        .insert_resource(SimSpeed(SPEED));
        let options = ProtocolOptions {
            modbus: Some("127.0.0.1:0".parse().expect("an address")),
            modbus_watchdog_s: Some(30.0),
            ..default()
        };
        add_protocols(&mut app, &options, "line1-plc").expect("the server binds");
        let addr = app.world().resource::<TwinEndpoints>().modbus;
        let _ = bound.send(addr.expect("a Modbus server"));
        app.add_observer(|tripped: On<WatchdogTripped>| {
            println!(
                "twin: watchdog, {:.0} s without a client: {} actuator(s) off",
                tripped.silent_s, tripped.actuators
            );
        })
        .add_systems(Last, move |mut exit: MessageWriter<AppExit>| {
            if stop.load(Ordering::SeqCst) {
                exit.write(AppExit::Success);
            }
        });
        run_until_exit(&mut app, Duration::from_secs_f64(1.0 / 60.0));
        report(app.world_mut());
    });
    (address.recv().expect("the twin's address"), thread)
}
// ANCHOR_END: twin

/// What the twin says at the end: its time, the drill, the client's writes.
fn report(world: &mut World) {
    let minutes = world.resource::<LineKpis>().sim_seconds / 60.0;
    let mut stations = world.query::<(&Name, &StationStats)>();
    for (name, stats) in stations.iter(world) {
        if name.as_str() == "Drill" {
            println!(
                "twin: after {minutes:.1} simulated min, the drill made {} good parts",
                stats.good
            );
        }
    }
    for line in protocols_report(world) {
        println!("twin: {line}");
    }
}

// ANCHOR: plc
/// The PLC's program: one scan every 100 ms. While it runs, it writes the
/// drill's permission on every scan; every 1.5 s it shows what it reads.
async fn plc(addr: SocketAddr) -> Result<(), Box<dyn std::error::Error>> {
    let mut modbus = tcp::connect_slave(addr, Slave(1)).await?;
    let start = Instant::now();
    let mut scan = tokio::time::interval(Duration::from_millis(100));
    let mut next_report = 0.0;
    let mut running = true;
    loop {
        scan.tick().await;
        let t = start.elapsed().as_secs_f64();
        if t >= END_S {
            return Ok(());
        }
        if running && t >= RUN_S {
            running = false;
            println!("plc: STOP, no more writes");
        }
        if running {
            modbus.write_single_coil(DRILL_LOAD, true).await??;
        }
        if t >= next_report {
            next_report += 1.5;
            let load = modbus.read_coils(DRILL_LOAD, 1).await??[0];
            let bits = modbus.read_discrete_inputs(DRILL_INPUTS, 7).await??;
            let counts = modbus.read_input_registers(DRILL_COUNTS, 3).await??;
            let good = (u32::from(counts[0]) << 16) | u32::from(counts[1]);
            let full = if bits[6] { ", full" } else { "" };
            println!(
                "plc {t:4.1} s: drill load {load:<5}  busy {:<5}  infeed {}{full}  good {good}",
                bits[1], counts[2],
            );
        }
    }
}
// ANCHOR_END: plc

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let stop = Arc::new(AtomicBool::new(false));
    let (addr, twin) = start_twin(stop.clone());
    println!(
        "twin: line1-plc at {SPEED}x real time, Modbus TCP on 127.0.0.1 \
         (OS-assigned port), watchdog 30 s"
    );
    tokio::runtime::Runtime::new()?.block_on(plc(addr))?;
    stop.store(true, Ordering::SeqCst);
    let _ = twin.join();
    Ok(())
}
