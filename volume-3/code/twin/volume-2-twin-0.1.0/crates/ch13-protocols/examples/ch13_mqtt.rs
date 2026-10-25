// harness: headless timeout=60
//! MQTT: the cell publishes its signals through a broker, and a monitor
//! follows them as a device source.
//!
//! A broker (`rumqttd`) runs in this process. The machine (Chapter 6's cell
//! with `twin2-protocols`' `MqttPublisher`) reaches it through a cable
//! that the program cuts after a while: the broker publishes the machine's
//! last will, the monitor's link goes down, and its readings turn
//! uncertain, then bad. A spy subscribed to `plant/#` shows what travels on
//! the wire.
//!
//! Run with: `cargo run -p ch13-protocols --example ch13_mqtt`, or with
//! `CH13_MQTT_BROKER=127.0.0.1:1883` in the environment to use a broker of
//! your own.

use std::net::SocketAddr;

use bevy::prelude::*;
use ch13_protocols::broker::start_broker;
use ch13_protocols::cable::{Cable, CableState};
use ch13_protocols::machine::{MQTT_NODE, Machine, MachineConfig, STACK_LIGHT};
use ch13_protocols::monitor::{
    cell_tag_map, monitor_app, quick_link, spawn_cell_signals,
};
use rumqttc::v5::mqttbytes::QoS;
use rumqttc::v5::mqttbytes::v5::Packet;
use rumqttc::v5::{AsyncClient, Event, MqttOptions};
use twin2_io::prelude::*;
use twin2_protocols::prelude::*;
use twin2_signals::prelude::*;

const LIGHT_ON_S: f64 = 1.0;
const CUT_S: f64 = 2.0;
const RESTORE_S: f64 = 3.5;
const END_S: f64 = 5.5;

#[derive(Resource)]
struct Setup {
    broker: SocketAddr,
    cable: Cable,
    spy: tokio::sync::mpsc::UnboundedReceiver<String>,
}

// ANCHOR: monitor
/// The monitor's link: an MQTT source for the machine's node, writable
/// (for the stack light), with heartbeats on its own topic.
fn spawn_monitor(mut commands: Commands, setup: Res<Setup>) {
    let (host, port) = (setup.broker.ip().to_string(), setup.broker.port());
    let mut options = MqttOptions::new("monitor", host, port);
    options.set_keep_alive(std::time::Duration::from_secs(5));
    let map = cell_tag_map();
    let source = MqttSource::new(options, Topics::default(), MQTT_NODE, &map.signals);
    let link = commands
        .spawn_link("mqtt", source, quick_link())
        .insert(DeviceSource::writable(0.5, 0.2))
        .id();
    spawn_cell_signals(&mut commands, link);
}
// ANCHOR_END: monitor

/// The scenario: the stack light on, the cable cut and restored.
fn script(
    time: Res<Time>,
    setup: Res<Setup>,
    index: Res<SignalIndex>,
    mut commands: Query<&mut ActuatorCommand>,
    readings: Query<(&Signal, &Reading)>,
    mut exit: MessageWriter<AppExit>,
) -> Result {
    let now = time.elapsed_secs_f64();
    let reached = |t: f64| now >= t && now - time.delta_secs_f64() < t;
    if reached(LIGHT_ON_S) {
        let light = index.tag(STACK_LIGHT).ok_or("no stack light")?;
        println!("monitor: stack light on");
        commands.get_mut(light)?.set(Value::Bool(true));
    }
    if reached(CUT_S) {
        print_oven(&index, &readings);
        println!("cable: cut");
        setup.cable.set(CableState::Cut);
    }
    if reached(RESTORE_S) {
        println!("cable: restored");
        setup.cable.set(CableState::Connected);
    }
    if reached(END_S) {
        print_oven(&index, &readings);
        exit.write(AppExit::Success);
    }
    Ok(())
}

fn print_oven(index: &SignalIndex, readings: &Query<(&Signal, &Reading)>) {
    if let Some(oven) = index.tag("cell.oven_temp")
        && let Ok((signal, reading)) = readings.get(oven)
    {
        println!(
            "monitor: {} = {:.1} {}, {}",
            signal.tag,
            reading.value.to_f64(),
            signal.unit,
            reading.quality
        );
    }
}

/// Prints what the spy saw, in the frame it arrives.
fn print_spy(mut setup: ResMut<Setup>) {
    while let Ok(line) = setup.spy.try_recv() {
        println!("{line}");
    }
}

// ANCHOR: spy
/// A plain MQTT client that subscribes to everything under `plant/` and
/// reports the machine's status messages and the first value it sees.
fn start_spy(broker: SocketAddr) -> tokio::sync::mpsc::UnboundedReceiver<String> {
    let (lines, received) = tokio::sync::mpsc::unbounded_channel();
    std::thread::spawn(move || {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("the spy's runtime");
        runtime.block_on(async move {
            let options =
                MqttOptions::new("spy", broker.ip().to_string(), broker.port());
            let (client, mut events) = AsyncClient::new(options, 16);
            let _ = client.subscribe("plant/#", QoS::AtLeastOnce).await;
            let mut values = 0;
            while let Ok(event) = events.poll().await {
                let Event::Incoming(Packet::Publish(publish)) = event else {
                    continue;
                };
                let topic = String::from_utf8_lossy(&publish.topic).into_owned();
                let payload = String::from_utf8_lossy(&publish.payload).into_owned();
                let retained = if publish.retain { " (retained)" } else { "" };
                let status = topic == "plant/status/cell";
                let first_value = topic == "plant/cell/oven_temp" && values == 0;
                values += usize::from(first_value);
                if status || first_value {
                    let _ = lines.send(format!("spy: {topic}{retained} {payload}"));
                }
            }
        });
    });
    received
}
// ANCHOR_END: spy

fn main() -> Result<(), Box<dyn std::error::Error>> {
    // A broker of your own (Mosquitto, for example) with
    // `CH13_MQTT_BROKER=127.0.0.1:1883`; otherwise one in this process.
    let broker = match std::env::var("CH13_MQTT_BROKER") {
        Ok(addr) => addr.parse()?,
        Err(_) => {
            let broker = start_broker()?;
            println!("broker: rumqttd, MQTT 5, on 127.0.0.1 (OS-assigned port)");
            broker
        }
    };
    // The machine reaches the broker through a cable the script can cut.
    let cable = Cable::start(broker)?;
    let machine = Machine::start(MachineConfig {
        mqtt: Some(cable.addr()),
        ..default()
    });
    let spy = start_spy(broker);
    monitor_app()
        .insert_resource(Setup { broker, cable, spy })
        .add_systems(Startup, spawn_monitor)
        .add_systems(PreUpdate, print_spy.before(IoSystems::Receive))
        .add_systems(Update, script.in_set(SignalSystems::Control))
        .run();
    machine.stop();
    Ok(())
}
