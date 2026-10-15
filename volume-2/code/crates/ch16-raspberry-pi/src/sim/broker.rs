//! An MQTT broker in the program's own process: `rumqttd`, with one MQTT 5
//! listener on localhost, for the examples that run without Mosquitto. A
//! copy of Chapter 13's `ch13-protocols/src/broker.rs`.

use std::collections::HashMap;
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::time::{Duration, Instant};

use rumqttd::{Broker, Config, ConnectionSettings, RouterConfig, ServerSettings};

/// Starts a broker with an MQTT 5 listener on a free port of 127.0.0.1 and
/// returns its address once it accepts connections. The broker runs on
/// threads of its own until the process ends: `rumqttd` 0.20 has no way to
/// stop it.
pub fn start_broker() -> std::io::Result<SocketAddr> {
    // rumqttd cannot report the port it bound, so pick a free one first.
    let addr = TcpListener::bind("127.0.0.1:0")?.local_addr()?;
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
        id: 0,
        // The defaults are all zero, and a zero segment size panics the
        // router at the first subscription.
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
    std::thread::Builder::new()
        .name("broker".into())
        .spawn(move || {
            // Blocks for as long as the listener runs.
            let _ = broker.start();
        })?;
    wait_until_listening(addr)?;
    Ok(addr)
}

/// The broker gives no signal when its listener is up: try to connect.
fn wait_until_listening(addr: SocketAddr) -> std::io::Result<()> {
    let start = Instant::now();
    loop {
        match TcpStream::connect_timeout(&addr, Duration::from_millis(100)) {
            Ok(_) => return Ok(()),
            Err(error) if start.elapsed() > Duration::from_secs(3) => {
                return Err(error);
            }
            Err(_) => std::thread::sleep(Duration::from_millis(10)),
        }
    }
}
