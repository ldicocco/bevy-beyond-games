//! The MQTT publisher and source against each other, through a broker in
//! the test's process.

mod common;

use std::collections::HashMap;
use std::time::Duration;

use common::*;
use rumqttd::{Broker, Config, ConnectionSettings, RouterConfig, ServerSettings};
use twin2_io::prelude::*;
use twin2_protocols::mqtt::MqttOptions;
use twin2_protocols::prelude::*;
use twin2_signals::prelude::*;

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

#[test]
fn mqtt_carries_values_commands_and_the_publishers_death() {
    let port = start_broker();
    let mut server = server_app();
    let publisher = spawn_server(&mut server, |image| {
        let options = MqttOptions::new("cell", "127.0.0.1", port);
        MqttPublisher::new(options, Topics::default(), image)
            .writes(Writes::tags(["cell.lamp"]))
    });
    let options = MqttOptions::new("panel", "127.0.0.1", port);
    let source =
        MqttSource::new(options, Topics::default(), "cell", &tag_map().signals);
    let (mut client, link) = client_app(source);

    set_truth(&mut server, "cell.temp", Value::Number(182.25));
    set_truth(&mut server, "cell.barrier", Value::Bool(true));
    let arrived =
        run_until(&mut server, &mut client, Duration::from_secs(10), |_, c| {
            reading(c, "cell.temp").value == Value::Number(182.25)
                && reading(c, "cell.barrier").value == Value::Bool(true)
        });
    assert!(arrived, "{:?}", reading(&client, "cell.temp"));

    set_command(&mut client, "cell.lamp", Value::Bool(true));
    let confirmed =
        run_until(&mut server, &mut client, Duration::from_secs(5), |_, c| {
            command(c, "cell.lamp").state == CommandState::Confirmed
        });
    assert!(confirmed, "{:?}", command(&client, "cell.lamp"));

    // The publisher goes away: its status turns `offline`, the source's
    // link drops, and the readings become bad.
    server.world_mut().despawn(publisher);
    let lost = run_until(&mut server, &mut client, Duration::from_secs(5), |_, c| {
        link_state(c, link) == LinkState::Lost
            && reading(c, "cell.temp").quality == Quality::Bad(Cause::LinkLost)
    });
    assert!(lost, "{:?}", reading(&client, "cell.temp"));
}
