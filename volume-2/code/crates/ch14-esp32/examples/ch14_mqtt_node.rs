// harness: headless
//! The MQTT link end to end: a broker (`rumqttd`, in this process), the
//! simulated node running the firmware's MQTT session (`minimq`, MQTT 5)
//! over a TCP socket, and the application's small MQTT driver (`rumqttc`)
//! behind Chapter 6's device source.
//!
//! The application switches the relay on; then the node's network cable is
//! pulled. The broker publishes the node's last will, the link goes down,
//! and the node, without heartbeats, drops its relay. When the cable is
//! back, the link reconnects and the device source sends the command again.
//!
//! Run with: `cargo run -p ch14-esp32 --example ch14_mqtt_node`

use std::collections::HashMap;
use std::time::Duration;

use bevy::app::ScheduleRunnerPlugin;
use bevy::prelude::*;
use ch14_esp32::mqtt::MqttNode;
use ch14_esp32::sim::{SimConfig, SimLink, SimNode};
use ch14_esp32::{BENCH_TAGS, free_port};
use rumqttc::v5::MqttOptions;
use rumqttd::{Broker, Config, ConnectionSettings, RouterConfig, ServerSettings};
use twin2_io::prelude::*;
use twin2_signals::prelude::*;
use twin2_signals::tags::parse_tag_rows;

const APP: &str = "ch14-app";
const RELAY_ON_AT_S: f64 = 1.5;
const UNPLUG_AT_S: f64 = 3.0;
const PLUG_AT_S: f64 = 5.0;
const END_S: f64 = 7.5;

/// An MQTT 5 broker on a free port of localhost, on a thread of its own.
fn start_broker() -> u16 {
    let port = free_port();
    let listener = ServerSettings {
        name: "v5".into(),
        listen: ([127, 0, 0, 1], port).into(),
        tls: None,
        next_connection_delay_ms: 1,
        connections: ConnectionSettings {
            connection_timeout_ms: 5000,
            max_payload_size: 20_480,
            max_inflight_count: 100,
            auth: None,
            external_auth: None,
            dynamic_filters: true,
        },
    };
    let config = Config {
        router: RouterConfig {
            max_connections: 100,
            max_outgoing_packet_count: 200,
            max_segment_size: 1024 * 1024,
            max_segment_count: 10,
            ..Default::default()
        },
        v5: Some(HashMap::from([("v5".to_string(), listener)])),
        ..Default::default()
    };
    let mut broker = Broker::new(config);
    std::thread::spawn(move || {
        let _ = broker.start();
    });
    port
}

#[derive(Resource)]
struct Bench {
    node: SimNode,
    relay: Entity,
    port: u16,
}

// ANCHOR: setup
fn setup(mut commands: Commands, mut bench: ResMut<Bench>) -> Result {
    let options = MqttOptions::new(APP, "127.0.0.1", bench.port);
    let driver = MqttNode {
        options,
        node: "bench-1".into(),
    };
    let config = LinkConfig {
        backoff: Backoff {
            initial: Duration::from_millis(100),
            max: Duration::from_millis(500),
            factor: 2.0,
        },
        lost_after: Duration::from_millis(1500),
        ..default()
    };
    let link = commands
        .spawn_link("bench-1 (MQTT)", driver, config)
        .insert(DeviceSource::writable(0.25, 0.5))
        .id();
    let station = commands.spawn(Name::new("Bench")).id();
    let map = TagMap::new(&parse_tag_rows(BENCH_TAGS)?)?;
    let signals = spawn_signals(&mut commands, &map, |_| Some(station), link)?;
    bench.relay = signals[4];
    Ok(())
}
// ANCHOR_END: setup

fn operator(
    time: Res<Time>,
    bench: Res<Bench>,
    mut actuators: Query<&mut ActuatorCommand>,
    mut exit: MessageWriter<AppExit>,
) -> Result {
    let now = time.elapsed_secs_f64();
    let previous = now - time.delta_secs_f64();
    let reached = |t: f64| now >= t && previous < t;
    if reached(RELAY_ON_AT_S) {
        println!("{now:5.2}  app: relay on");
        actuators.get_mut(bench.relay)?.set(Value::Bool(true));
    }
    if reached(UNPLUG_AT_S) {
        println!("{now:5.2}  bench: the node's network cable is pulled");
        bench.node.set_cable(false);
    }
    if reached(PLUG_AT_S) {
        println!("{now:5.2}  bench: the cable is back");
        bench.node.set_cable(true);
    }
    if now >= END_S {
        exit.write(AppExit::Success);
    }
    Ok(())
}

fn on_link_state(changed: On<LinkStateChanged>, time: Res<Time>) {
    let reason = changed.reason.as_deref().map(|r| format!(": {r}"));
    let now = time.elapsed_secs_f64();
    println!(
        "{now:5.2}  link: {} -> {}{}",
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

/// Quality changes of the temperature, as an example of all six.
fn on_quality(changed: On<QualityChanged>, signals: Query<&Signal>) {
    let tag = signals.get(changed.entity).map_or("?", |s| s.tag.as_str());
    if tag == "bench.temp" && changed.from != Quality::Bad(Cause::NoValue) {
        println!(
            "{:5.2}  {tag}: {} -> {}",
            changed.at_s, changed.from, changed.to
        );
    }
}

fn main() {
    let port = start_broker();
    let node = SimNode::start(SimConfig {
        link: SimLink::Mqtt {
            broker: ([127, 0, 0, 1], port).into(),
            app: APP.into(),
        },
        ..default()
    });
    App::new()
        .add_plugins(
            MinimalPlugins
                .set(ScheduleRunnerPlugin::run_loop(Duration::from_millis(10))),
        )
        .add_plugins(TwinIoPlugin::default())
        .add_plugins((
            SignalsPlugin::in_schedule(Update),
            DeviceSourcePlugin::default(),
        ))
        .insert_resource(Bench {
            node,
            relay: Entity::PLACEHOLDER,
            port,
        })
        .add_systems(Startup, setup)
        .add_systems(Update, operator.in_set(SignalSystems::Control))
        .add_observer(on_link_state)
        .add_observer(on_command)
        .add_observer(on_quality)
        .run();
}
