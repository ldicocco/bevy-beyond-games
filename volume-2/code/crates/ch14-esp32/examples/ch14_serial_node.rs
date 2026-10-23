// harness: headless
//! The serial link end to end: a node on a serial port, this chapter's
//! serial driver on a `twin2-io` link, and the device source of Chapter 6,
//! which turns the node's messages into signals.
//!
//! Without options, the node is the simulated one, on a pseudo-terminal: it
//! runs the firmware's logic on its own thread and clock. The application
//! switches the heater's relay on, shows the readings with their device
//! times mapped onto its own timeline, resets the node, and sends its
//! command again once the node is back.
//!
//! Options: `--port PATH` for a board, `--usb` for the first ESP32 found on
//! USB, `--pty PATH` for a node started with `ch14_node_sim --serve` or
//! `ch14_emulated_node --serve`, `--emulated IMAGE` for the firmware itself,
//! emulated here (see `ch14_emulated_node`).
//!
//! Run with: `cargo run -p ch14-esp32 --example ch14_serial_node`

use std::time::Duration;

use bevy::app::ScheduleRunnerPlugin;
use bevy::prelude::*;
use ch14_esp32::BENCH_TAGS;
use ch14_esp32::emu::{EmuConfig, EmuNode};
use ch14_esp32::serial::SerialNode;
use ch14_esp32::sim::{PTY_BAUD, SimConfig, SimNode};
use twin2_io::prelude::*;
use twin2_signals::prelude::*;
use twin2_signals::tags::parse_tag_rows;

const RELAY_ON_AT_S: f64 = 1.5;
const SNAPSHOT_AT_S: f64 = 3.0;
const RESET_AT_S: f64 = 3.5;
const RESEND_AT_S: f64 = 5.0;
const END_S: f64 = 6.0;

/// Where the node is.
#[derive(Resource)]
enum Port {
    Simulated(SimNode),
    Path(String),
    /// A pseudo-terminal, opened without setting its speed (see `PTY_BAUD`).
    Pty(String),
    FirstEsp32,
    /// The firmware's flash image, run by the emulator on a thread of its
    /// own, in real time, behind a pseudo-terminal.
    Emulated(EmuNode),
}

impl Port {
    /// Whether this program can press the node's reset button: on a board
    /// it is someone's finger.
    fn has_reset_button(&self) -> bool {
        matches!(self, Port::Simulated(_) | Port::Emulated(_))
    }

    fn press_reset(&self) {
        match self {
            Port::Simulated(node) => node.restart(),
            Port::Emulated(node) => node.restart(),
            _ => {}
        }
    }
}

#[derive(Resource)]
struct Bench {
    link: Entity,
    signals: Vec<Entity>,
    relay: Entity,
}

// ANCHOR: setup
/// The link with this chapter's driver and a writable device source, and the
/// six signals of the bench's tag map, fed by that link.
fn setup(mut commands: Commands, port: Res<Port>) -> Result {
    let driver = match &*port {
        Port::Simulated(node) => SerialNode::new(node.find_port(), PTY_BAUD),
        Port::Emulated(node) => SerialNode::new(node.find_port(), PTY_BAUD),
        Port::Path(path) => SerialNode::at(path),
        Port::Pty(path) => {
            let path = path.clone();
            SerialNode::new(Box::new(move || Ok(path.clone())), PTY_BAUD)
        }
        Port::FirstEsp32 => SerialNode::first_esp32(),
    };
    let config = LinkConfig {
        backoff: Backoff {
            initial: Duration::from_millis(100),
            max: Duration::from_secs(1),
            factor: 2.0,
        },
        lost_after: Duration::from_millis(500),
        ..default()
    };
    // Writing is explicit: heartbeats every 250 ms (the node gives up after
    // 1 s), at most one write per actuator every 500 ms.
    let link = commands
        .spawn_link("bench-1", driver, config)
        .insert(DeviceSource::writable(0.25, 0.5))
        .id();
    let bench = commands.spawn(Name::new("Bench")).id();
    let map = TagMap::new(&parse_tag_rows(BENCH_TAGS)?)?;
    let signals = spawn_signals(&mut commands, &map, |_| Some(bench), link)?;
    let relay = signals[4];
    commands.insert_resource(Bench {
        link,
        signals,
        relay,
    });
    Ok(())
}
// ANCHOR_END: setup

// ANCHOR: operator
/// The operator: the heater on, a look at the readings, a reset of the
/// node, and the command sent again, deliberately, once the node is back.
fn operator(
    time: Res<Time>,
    bench: Res<Bench>,
    port: Res<Port>,
    mut actuators: Query<&mut ActuatorCommand>,
    signals: Query<(&Signal, &Reading)>,
    links: Query<&DeviceSource>,
    mut exit: MessageWriter<AppExit>,
) -> Result {
    let now = time.elapsed_secs_f64();
    let previous = now - time.delta_secs_f64();
    let reached = |t: f64| now >= t && previous < t;
    if reached(RELAY_ON_AT_S) {
        println!("{now:5.2}  app: relay on");
        actuators.get_mut(bench.relay)?.set(Value::Bool(true));
    }
    if reached(SNAPSHOT_AT_S) {
        let offset = links.get(bench.link)?.clock.offset_s().unwrap_or(f64::NAN);
        println!("{now:5.2}  app: application time = node time {offset:+.3} s");
        for &entity in &bench.signals {
            let (signal, reading) = signals.get(entity)?;
            let value = match (reading.value, signal.unit.as_str()) {
                (Value::Number(x), "count" | "code") => format!("{x:.0}"),
                (value, _) => format!("{value:.2}"),
            };
            println!(
                "         {:<16} {value:>6} {:<5} at {:5.2} s, arrived {:5.2} s, {}",
                signal.tag,
                signal.unit,
                reading.at_s,
                reading.arrived_s,
                reading.quality
            );
        }
    }
    if reached(RESET_AT_S) && port.has_reset_button() {
        println!("{now:5.2}  app: (someone presses the node's reset button)");
        port.press_reset();
    }
    if reached(RESEND_AT_S) {
        let offset = links.get(bench.link)?.clock.offset_s().unwrap_or(f64::NAN);
        println!("{now:5.2}  app: application time = node time {offset:+.3} s");
        println!("{now:5.2}  app: relay on, again");
        actuators.get_mut(bench.relay)?.resend();
    }
    if now >= END_S {
        exit.write(AppExit::Success);
    }
    Ok(())
}
// ANCHOR_END: operator

fn on_link_state(changed: On<LinkStateChanged>, time: Res<Time>) {
    let reason = changed.reason.as_deref().map(|r| format!(": {r}"));
    let now = time.elapsed_secs_f64();
    println!(
        "{now:5.2}  link bench-1: {} -> {}{}",
        changed.from,
        changed.to,
        reason.unwrap_or_default()
    );
}

fn on_command(changed: On<CommandStateChanged>, signals: Query<&Signal>) {
    let tag = signals.get(changed.entity).map_or("?", |s| s.tag.as_str());
    println!(
        "{:5.2}  {tag} command {}: {} -> {}",
        changed.at_s, changed.seq, changed.from, changed.to
    );
}

/// Quality changes after the first values arrived.
fn on_quality(changed: On<QualityChanged>, signals: Query<&Signal>) {
    if changed.from == Quality::Bad(Cause::NoValue) {
        return;
    }
    let tag = signals.get(changed.entity).map_or("?", |s| s.tag.as_str());
    println!(
        "{:5.2}  {tag}: {} -> {}",
        changed.at_s, changed.from, changed.to
    );
}

/// The relay's feedback changing while its command stays: the node acted on
/// its own.
fn on_edge(
    edge: On<Edge>,
    commands: Query<(&Signal, &ActuatorCommand)>,
    time: Res<Time>,
) {
    let Ok((signal, command)) = commands.get(edge.entity) else {
        return;
    };
    let wanted = command.value.and_then(|v| v.as_bool());
    if wanted != Some(edge.rising) {
        let now = time.elapsed_secs_f64();
        println!(
            "{now:5.2}  {} feedback is now {}, but the command says {}",
            signal.tag,
            edge.rising,
            wanted.map_or("nothing".into(), |w| w.to_string())
        );
    }
}

fn report(bench: Res<Bench>, signals: Query<&Reading>) {
    if let Ok(parts) = signals.get(bench.signals[1]) {
        println!("parts counted by the node since its reset: {}", parts.value);
    }
}

fn main() -> AppExit {
    let args: Vec<String> = std::env::args().collect();
    let value = |option: &str| {
        let i = args.iter().position(|a| a == option)?;
        Some(args.get(i + 1).expect("a path after the option").clone())
    };
    let port = if let Some(path) = value("--port") {
        Port::Path(path)
    } else if let Some(path) = value("--pty") {
        Port::Pty(path)
    } else if args.iter().any(|a| a == "--usb") {
        Port::FirstEsp32
    } else if let Some(image) = value("--emulated") {
        let config = EmuConfig {
            image: image.into(),
            bench: Some(14),
            verbose: true,
        };
        match EmuNode::start(config) {
            Ok(node) => Port::Emulated(node),
            Err(problem) => {
                eprintln!("{problem}");
                return AppExit::error();
            }
        }
    } else {
        Port::Simulated(SimNode::start(SimConfig::default()))
    };
    App::new()
        .add_plugins(
            MinimalPlugins
                .set(ScheduleRunnerPlugin::run_loop(Duration::from_millis(10))),
        )
        .add_plugins(TwinIoPlugin::default())
        // An application that follows devices: the signal sets run once per
        // frame, in `Update`.
        .add_plugins((
            SignalsPlugin::in_schedule(Update),
            DeviceSourcePlugin::default(),
        ))
        .insert_resource(port)
        .add_systems(Startup, setup)
        .add_systems(Update, operator.in_set(SignalSystems::Control))
        .add_systems(Last, report.run_if(on_message::<AppExit>))
        .add_observer(on_link_state)
        .add_observer(on_command)
        .add_observer(on_quality)
        .add_observer(on_edge)
        .run()
}
