//! The machine: Chapter 6's cell as a headless Bevy app on a thread of its
//! own, serving its signals over MQTT, OPC UA and Modbus with
//! `twin2-protocols`. It stands for any machine on the network: the other
//! programs of the chapter reach it only through the protocols.

use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::thread::JoinHandle;
use std::time::Duration;

use bevy::prelude::*;

use crate::headless_plugins;
use ch06_signals::cell::{CellPlugin, CellSignals};
use twin2_io::prelude::*;
use twin2_protocols::mqtt::MqttOptions;
use twin2_protocols::prelude::*;
use twin2_signals::prelude::*;

/// The actuator that clients may write: a stack light on the cell, which
/// the cell's own controller leaves alone.
pub const STACK_LIGHT: &str = "cell.stack_light";

/// What the machine serves, and how.
#[derive(Clone, Debug, Default)]
pub struct MachineConfig {
    /// Publish over MQTT through this broker address (perhaps a cable's).
    pub mqtt: Option<SocketAddr>,
    /// Serve OPC UA on this address (port 0: any free port).
    pub opcua: Option<SocketAddr>,
    /// Serve Modbus TCP on this address.
    pub modbus: Option<SocketAddr>,
    /// The Modbus server's watchdog, in seconds.
    pub modbus_watchdog_s: Option<f64>,
    /// A fault: the oven's transmitter goes silent at this simulated time.
    pub transmitter_silent_at_s: Option<f64>,
    /// Run this many simulated seconds at twenty times real time before
    /// serving at real-time pace, as if the machine had been running.
    pub warm_up_s: Option<f64>,
    /// Print what the Modbus watchdog does.
    pub verbose: bool,
}

/// The running machine, as its clients see it: where its servers are.
pub struct Machine {
    pub opcua_url: Option<String>,
    pub modbus: Option<SocketAddr>,
    stop: Arc<AtomicBool>,
    transmitter_silent: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

/// The MQTT client id of the machine, and its node name in topics.
pub const MQTT_NODE: &str = "cell";

#[derive(Resource, Clone)]
struct Controls {
    stop: Arc<AtomicBool>,
    transmitter_silent: Arc<AtomicBool>,
}

#[derive(Resource)]
struct SilentAt(f64);

#[derive(Resource)]
struct WarmUp(f64);

impl Machine {
    /// Starts the machine on its own thread and returns once its servers
    /// have bound their ports.
    pub fn start(config: MachineConfig) -> Machine {
        let controls = Controls {
            stop: Arc::new(AtomicBool::new(false)),
            transmitter_silent: Arc::new(AtomicBool::new(false)),
        };
        let (bound, addresses) = mpsc::channel();
        let thread_controls = controls.clone();
        let thread = std::thread::Builder::new()
            .name("machine".into())
            .spawn(move || run(config, thread_controls, bound))
            .expect("start the machine's thread");
        let (opcua_url, modbus) = addresses.recv().expect("the machine's servers");
        Machine {
            opcua_url,
            modbus,
            stop: controls.stop,
            transmitter_silent: controls.transmitter_silent,
            thread: Some(thread),
        }
    }

    /// A fault: the oven's temperature transmitter stops reporting.
    pub fn set_transmitter_silent(&self, silent: bool) {
        self.transmitter_silent.store(silent, Ordering::SeqCst);
    }

    /// Stops the machine, closing its connections properly.
    pub fn stop(mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

type Bound = (Option<String>, Option<SocketAddr>);

// ANCHOR: machine_app
fn run(config: MachineConfig, controls: Controls, bound: mpsc::Sender<Bound>) {
    let mut app = App::new();
    app.add_plugins(headless_plugins())
        .add_plugins((AssetPlugin::default(), TagMapPlugin))
        .add_plugins(TwinIoPlugin::default())
        .add_plugins((SignalsPlugin::default(), SimulationSourcePlugin, CellPlugin))
        .add_plugins(ProtocolsPlugin)
        .insert_resource(controls)
        .insert_resource(SilentAt(
            config.transmitter_silent_at_s.unwrap_or(f64::INFINITY),
        ))
        .add_systems(
            FixedUpdate,
            follow_stack_light
                .before(SignalSystems::Acquire)
                .run_if(resource_exists::<CellSignals>),
        )
        .add_systems(FixedUpdate, apply_controls.before(SignalSystems::Acquire))
        .add_systems(Update, stop_when_asked);
    if let Some(seconds) = config.warm_up_s {
        app.insert_resource(WarmUp(seconds))
            .add_systems(Startup, |mut time: ResMut<Time<Virtual>>| {
                time.set_relative_speed(20.0);
            })
            .add_systems(Update, end_warm_up.run_if(resource_exists::<WarmUp>));
    }
    if config.verbose {
        app.add_observer(print_watchdog);
    }

    // The servers, bound before the app runs.
    let image = app.world().resource::<ProcessImage>();
    let writes = Writes::tags([STACK_LIGHT]);
    let mut opcua = None;
    if let Some(addr) = config.opcua {
        let server = OpcUaServer::bind(addr, image.subscribe()).expect("bind OPC UA");
        opcua = Some((server.endpoint_url().ok(), server.writes(writes.clone())));
    }
    let mut modbus = None;
    if let Some(addr) = config.modbus {
        let server = ModbusServer::bind(addr, image.subscribe()).expect("bind Modbus");
        let mut server = server.writes(writes.clone()).heartbeat_register(100);
        if let Some(seconds) = config.modbus_watchdog_s {
            server = server.watchdog(seconds);
        }
        modbus = Some((server.local_addr().ok(), server));
    }
    let mqtt = config.mqtt.map(|broker| {
        let options =
            MqttOptions::new(MQTT_NODE, broker.ip().to_string(), broker.port());
        MqttPublisher::new(options, Topics::default(), image.subscribe()).writes(writes)
    });
    let link = LinkConfig {
        backoff: Backoff {
            initial: Duration::from_millis(100),
            max: Duration::from_millis(400),
            factor: 2.0,
        },
        ..default()
    };
    let addresses = (
        opcua.as_ref().and_then(|(url, _)| url.clone()),
        modbus.as_ref().and_then(|(addr, _)| *addr),
    );
    let world = app.world_mut();
    let mut commands = world.commands();
    if let Some((_, server)) = opcua {
        commands.spawn_server("opcua-server", server, link.clone());
    }
    if let Some((_, server)) = modbus {
        commands.spawn_server("modbus-server", server, link.clone());
    }
    if let Some(publisher) = mqtt {
        commands.spawn_server("mqtt-publisher", publisher, link);
    }
    world.flush();
    let _ = bound.send(addresses);
    app.run();
}
// ANCHOR_END: machine_app

// ANCHOR: stack_light
/// The stack light's model: it shows what it was told, at once.
fn follow_stack_light(
    index: Res<SignalIndex>,
    mut lights: Query<(&Actuation, &mut TrueValue)>,
) {
    if let Some(light) = index.tag(STACK_LIGHT)
        && let Ok((actuation, mut truth)) = lights.get_mut(light)
    {
        truth.0 = actuation.0;
    }
}
// ANCHOR_END: stack_light

/// The faults, set from outside or scheduled in simulated time.
fn apply_controls(
    controls: Res<Controls>,
    silent_at: Res<SilentAt>,
    clock: Res<SignalClock>,
    signals: Option<Res<CellSignals>>,
    mut sims: Query<&mut SimulatedSignal>,
) {
    let Some(signals) = signals else { return };
    let silent = controls.transmitter_silent.load(Ordering::SeqCst)
        || clock.now_s >= silent_at.0;
    if let Ok(mut sim) = sims.get_mut(signals.oven_temp) {
        let dropout = if silent { 1.0 } else { 0.02 };
        if sim.imperfections.dropout != dropout {
            sim.imperfections.dropout = dropout;
        }
    }
}

/// Back to real-time pace, with source timestamps that are wall-clock
/// times from now on.
fn end_warm_up(
    mut commands: Commands,
    warm_up: Res<WarmUp>,
    clock: Res<SignalClock>,
    mut time: ResMut<Time<Virtual>>,
    mut image: ResMut<ProcessImage>,
) {
    if clock.now_s >= warm_up.0 {
        time.set_relative_speed(1.0);
        let since_start = Duration::from_secs_f64(clock.now_s);
        image.set_epoch(std::time::SystemTime::now() - since_start);
        commands.remove_resource::<WarmUp>();
    }
}

fn stop_when_asked(controls: Res<Controls>, mut exit: MessageWriter<AppExit>) {
    if controls.stop.load(Ordering::SeqCst) {
        exit.write(AppExit::Success);
    }
}

fn print_watchdog(tripped: On<WatchdogTripped>) {
    println!(
        "machine: watchdog: no client heard from, {} actuator(s) to their defined state",
        tripped.actuators
    );
}
