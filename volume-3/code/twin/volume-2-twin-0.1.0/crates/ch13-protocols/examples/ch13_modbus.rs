// harness: headless timeout=60
//! Modbus: the cell as a Modbus TCP server, read register by register with
//! a plain `tokio-modbus` client, then followed by a monitor through
//! `twin2-protocols`' `ModbusSource` and a cable that stalls.
//!
//! Part 1 reads the barriers (discrete inputs) and the oven's temperature
//! (a 32-bit float in input registers 2 and 3), decodes the float in both
//! word orders, and tries writes the register map refuses. Part 2 switches
//! the stack light on through the device source, stalls the cable (the
//! requests time out, the link drops, the server's watchdog puts the light
//! back off), and restores it.
//!
//! Run with: `cargo run -p ch13-protocols --example ch13_modbus`

use std::net::SocketAddr;
use std::time::Duration;

use bevy::prelude::*;
use ch13_protocols::cable::{Cable, CableState};
use ch13_protocols::machine::{Machine, MachineConfig, STACK_LIGHT};
use ch13_protocols::monitor::{
    cell_tag_map, monitor_app, quick_link, spawn_cell_signals,
};
use tokio_modbus::client::{Reader, Writer, tcp};
use tokio_modbus::{ExceptionCode, Slave};
use twin2_io::prelude::*;
use twin2_protocols::prelude::*;
use twin2_signals::prelude::*;

/// The heartbeat register of the machine's server (see `machine.rs`).
const HEARTBEAT: u16 = 100;
const LIGHT_ON_S: f64 = 0.5;
const STALL_S: f64 = 1.5;
const RESTORE_S: f64 = 4.5;
const END_S: f64 = 6.0;

// ANCHOR: registers
/// Part 1: what a Modbus client sees: numbered bits and words.
async fn read_registers(addr: SocketAddr) -> Result<(), Box<dyn std::error::Error>> {
    let mut modbus = tcp::connect_slave(addr, Slave(1)).await?;
    let barriers = modbus.read_discrete_inputs(0, 2).await??;
    println!("client: discrete inputs 0-1 = {barriers:?}");
    let words = modbus.read_input_registers(2, 2).await??;
    println!(
        "client: input registers 2-3 = [{:#06x}, {:#06x}]",
        words[0], words[1]
    );
    // The tag map says `ir:2:f32`: high word first. A device with the
    // other word order would be `ir:2:f32:cdab`.
    for text in ["ir:2:f32", "ir:2:f32:cdab"] {
        let oven: ModbusAddress = text.parse()?;
        println!("  decoded as {oven}: {}", oven.decode(&words) as f32);
    }
    // Writes the register map refuses: the heater (an actuator of the
    // cell's own controller), the belt drive, a register nobody has.
    let heater = modbus.write_single_coil(0, true).await?;
    println!("client: write coil 0 (heater) -> {}", outcome(heater));
    let belt = modbus.write_single_register(0, 500).await?;
    println!(
        "client: write holding register 0 (belt drive) -> {}",
        outcome(belt)
    );
    let missing = modbus.read_input_registers(40, 1).await?;
    println!("client: read input register 40 -> {}", outcome(missing));
    Ok(())
}

fn outcome<T>(answer: Result<T, ExceptionCode>) -> String {
    match answer {
        Ok(_) => "ok".into(),
        Err(exception) => {
            format!("exception {exception:?} ({:#04x})", u8::from(exception))
        }
    }
}
// ANCHOR_END: registers

#[derive(Resource)]
struct Setup {
    cable: Cable,
}

// ANCHOR: monitor
/// Part 2: the cell's signals, fed by polling the machine through the
/// cable, writable with heartbeats to the machine's heartbeat register.
fn spawn_monitor(mut commands: Commands, setup: Res<Setup>) -> Result {
    let map = cell_tag_map();
    let source = ModbusSource::new(setup.cable.addr(), &map.signals)?
        .poll_every(Duration::from_millis(100))
        .timeout(Duration::from_millis(500))
        .heartbeat_register(HEARTBEAT);
    let link = commands
        .spawn_link("modbus", source, quick_link())
        .insert(DeviceSource::writable(0.25, 0.2))
        .id();
    spawn_cell_signals(&mut commands, link);
    Ok(())
}
// ANCHOR_END: monitor

fn script(
    time: Res<Time>,
    setup: Res<Setup>,
    index: Res<SignalIndex>,
    mut commands: Query<&mut ActuatorCommand>,
    mut exit: MessageWriter<AppExit>,
) -> Result {
    let now = time.elapsed_secs_f64();
    let reached = |t: f64| now >= t && now - time.delta_secs_f64() < t;
    if reached(LIGHT_ON_S) {
        println!("monitor: stack light on");
        let light = index.tag(STACK_LIGHT).ok_or("no stack light")?;
        commands.get_mut(light)?.set(Value::Bool(true));
    }
    if reached(STALL_S) {
        println!("cable: stalled (connected, but no byte passes)");
        setup.cable.set(CableState::Stalled);
    }
    if reached(RESTORE_S) {
        println!("cable: restored");
        setup.cable.set(CableState::Connected);
    }
    if reached(END_S) {
        exit.write(AppExit::Success);
    }
    Ok(())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let machine = Machine::start(MachineConfig {
        modbus: Some("127.0.0.1:0".parse()?),
        modbus_watchdog_s: Some(1.5),
        verbose: true,
        ..Default::default()
    });
    let addr = machine.modbus.ok_or("no Modbus server")?;
    println!("machine: Modbus TCP server on 127.0.0.1 (OS-assigned port)");
    // Part 1, once the oven has reported its first temperature.
    std::thread::sleep(Duration::from_millis(1000));
    tokio::runtime::Runtime::new()?.block_on(read_registers(addr))?;

    // Part 2, through a cable.
    let cable = Cable::start(addr)?;
    monitor_app()
        .insert_resource(Setup { cable })
        .add_systems(Startup, spawn_monitor)
        .add_systems(Update, script.in_set(SignalSystems::Control))
        .run();
    machine.stop();
    Ok(())
}
