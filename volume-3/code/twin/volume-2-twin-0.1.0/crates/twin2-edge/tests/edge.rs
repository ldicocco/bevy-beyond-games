//! The edge binary as the Pi runs it, against a broker and Chapter 14's
//! simulated station node, both in this test's process: the twin follows the
//! node, compares the Mill with its model in shadow mode, and publishes its
//! values with QoS 1, which a bridge would keep through an outage.

use std::collections::HashMap;
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use rumqttc::v5::mqttbytes::QoS;
use rumqttc::v5::mqttbytes::v5::Packet;
use rumqttc::v5::{Client, Event, MqttOptions};
use rumqttd::{Broker, Config, ConnectionSettings, RouterConfig, ServerSettings};
use twin2_protocols::Topics;
use twin2_protocols::node::sim::{SimLink, SimNodeConfig, SimStationNode};

/// An MQTT 5 broker on a free port of localhost (as Chapter 13's helper).
fn start_broker() -> SocketAddr {
    let addr = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap();
    let listener = ServerSettings {
        name: "mqtt5".into(),
        listen: addr,
        tls: None,
        next_connection_delay_ms: 1,
        connections: ConnectionSettings {
            connection_timeout_ms: 5_000,
            max_payload_size: 64 * 1024,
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
        v5: Some(HashMap::from([("mqtt5".to_string(), listener)])),
        ..Default::default()
    };
    let mut broker = Broker::new(config);
    std::thread::spawn(move || {
        let _ = broker.start();
    });
    let started = Instant::now();
    while TcpStream::connect(addr).is_err() {
        assert!(
            started.elapsed() < Duration::from_secs(3),
            "the broker starts"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    addr
}

/// The QoS of every message received under `twin/`, by topic.
fn subscribe(addr: SocketAddr) -> Arc<Mutex<HashMap<String, QoS>>> {
    let received = Arc::new(Mutex::new(HashMap::new()));
    let seen = received.clone();
    let options = MqttOptions::new("plant-spy", addr.ip().to_string(), addr.port());
    let (client, mut connection) = Client::new(options, 64);
    client.subscribe("twin/#", QoS::AtLeastOnce).unwrap();
    std::thread::spawn(move || {
        for event in connection.iter() {
            if let Ok(Event::Incoming(Packet::Publish(publish))) = event {
                let topic = String::from_utf8_lossy(&publish.topic).to_string();
                seen.lock().unwrap().insert(topic, publish.qos);
            }
        }
    });
    received
}

#[test]
fn the_edge_twin_follows_a_node_through_a_broker() {
    let broker = start_broker();
    let received = subscribe(broker);
    let _node = SimStationNode::start(SimNodeConfig {
        link: SimLink::Mqtt {
            host: broker.ip().to_string(),
            port: broker.port(),
            topics: Topics::new("plant"),
        },
        ..SimNodeConfig::new("line1-mill")
    });
    let at = format!("127.0.0.1:{}", broker.port());
    let output = Command::new(env!("CARGO_BIN_EXE_twin2-edge"))
        .args(["--serve", "--plant", "line1-node", "--speed", "1"])
        .args(["--hours", "0.003", "--shadow", "--report"])
        .args(["--node", &format!("line1-mill@mqtt:{at}")])
        .args(["--mqtt", &at, "--mqtt-qos", "1"])
        // The plants are twin2-app's.
        .env(
            "BEVY_ASSET_ROOT",
            concat!(env!("CARGO_MANIFEST_DIR"), "/../twin2-app"),
        )
        .output()
        .expect("the edge binary runs");
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success(),
        "{stdout}\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(stdout.contains("Node line1-mill: Connected"), "{stdout}");
    assert!(stdout.contains("Shadow mode:"), "{stdout}");
    let received = received.lock().unwrap();
    assert_eq!(
        received.get("twin/status/line1-node"),
        Some(&QoS::AtLeastOnce)
    );
    let busy = received
        .get("twin/mill/busy")
        .expect("the Mill's busy signal is published");
    assert_eq!(*busy, QoS::AtLeastOnce, "values go out with QoS 1");
}
