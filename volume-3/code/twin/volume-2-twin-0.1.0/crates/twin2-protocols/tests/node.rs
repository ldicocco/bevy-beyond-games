//! The book's ESP32 nodes as sources (Chapter 14): the simulated station
//! node, running the firmware's logic, feeds two signals of an application
//! through `MqttNode` (and `SerialNode`, with the feature `serial`).

mod common;

use std::collections::HashMap;
use std::time::{Duration, Instant};

use bevy::prelude::*;
use common::free_port;
use rumqttd::{Broker, Config, ConnectionSettings, RouterConfig, ServerSettings};
use twin2_io::Driver;
use twin2_io::prelude::*;
use twin2_protocols::Topics;
use twin2_protocols::mqtt::MqttOptions;
use twin2_protocols::node::MqttNode;
use twin2_protocols::node::sim::{SimLink, SimNodeConfig, SimStationNode};
use twin2_signals::prelude::*;
use twin2_signals::tags::parse_tag_rows;

const TAGS: &str =
    "tag,station,kind,unit,address,scale,offset,period_s,timeout_s,deadband,low,high
mill.good_count,Mill,sensor,count,line1-mill/parts,,,1,,,,
mill.busy,Mill,sensor,bool,line1-mill/busy,,,1,,,,
";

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

/// An application that follows the node: a read-only link, two signals.
fn app_with<D: Driver<In = DeviceUpdate, Out = DeviceCommand>>(driver: D) -> App {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins)
        .add_plugins(TwinIoPlugin::default())
        .add_plugins((
            SignalsPlugin::in_schedule(Update),
            DeviceSourcePlugin::default(),
        ));
    let map = TagMap::new(&parse_tag_rows(TAGS).unwrap()).unwrap();
    let world = app.world_mut();
    let mut commands = world.commands();
    // A connection attempt has all the time it needs on a busy machine: a
    // client that gives up before its `ConnAck` makes `rumqttd` 0.20 panic
    // at that client id's next connection, and accept no connection after.
    let config = LinkConfig {
        connect_timeout: DEADLINE,
        ..default()
    };
    let link = commands
        .spawn_link("line1-mill", driver, config)
        .insert(DeviceSource::read_only())
        .id();
    let mill = commands.spawn(Name::new("Mill")).id();
    spawn_signals(&mut commands, &map, |_| Some(mill), link).unwrap();
    world.flush();
    app
}

/// How long a test waits for the counts: far more than the few seconds they
/// take, so that a machine busy with other builds and tests does not fail it.
const DEADLINE: Duration = Duration::from_secs(120);

/// Runs the app until the node has counted `parts` good parts and the
/// application reads at least that count, with good quality. The test waits
/// for the count, not for a time: an app that runs late, on a busy machine,
/// may first read a count past `parts`. Every count it reads on the way is
/// checked: a whole number, never going back, never above the node's own.
fn follow_until(app: &mut App, node: &SimStationNode, parts: i32) -> f64 {
    let started = Instant::now();
    let mut last = 0.0;
    loop {
        app.update();
        let index = app.world().resource::<SignalIndex>();
        let count = index.tag("mill.good_count").unwrap();
        let reading = *app.world().get::<Reading>(count).unwrap();
        // Read after the reading: the node counts a part before sending it.
        let counted = node.parts();
        if reading.quality.is_good() {
            let Value::Number(value) = reading.value else {
                panic!("a count reads {:?}", reading.value);
            };
            assert!(
                value.fract() == 0.0 && value >= last && value <= f64::from(counted),
                "the node counted {counted} parts; the application read {last}, \
                 then {reading:?}"
            );
            last = value;
            if value >= f64::from(parts) {
                return reading.at_s;
            }
        }
        assert!(
            started.elapsed() < DEADLINE,
            "the node counted {counted} parts; the application reads {reading:?}"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn fast_node(link: SimLink) -> SimStationNode {
    SimStationNode::start(SimNodeConfig {
        // A minute of the station's time per second.
        speed: 60.0,
        link,
        ..SimNodeConfig::new("line1-mill")
    })
}

#[test]
fn a_station_node_feeds_its_counter_over_mqtt() {
    let port = start_broker();
    let topics = Topics::default();
    let node = fast_node(SimLink::Mqtt {
        host: "127.0.0.1".into(),
        port,
        topics: topics.clone(),
    });
    let mut options = MqttOptions::new("test-app", "127.0.0.1", port);
    options.set_connection_timeout(DEADLINE.as_secs());
    let mut app = app_with(MqttNode::new(options, topics, "line1-mill"));
    follow_until(&mut app, &node, 2);
}

#[cfg(all(unix, feature = "serial"))]
#[test]
fn a_station_node_feeds_its_counter_over_a_serial_line() {
    use twin2_protocols::node::SerialNode;
    use twin2_protocols::node::sim::PTY_BAUD;

    let node = fast_node(SimLink::Pty);
    let mut app = app_with(SerialNode::new(node.find_port(), PTY_BAUD));
    follow_until(&mut app, &node, 2);
}
