//! The MQTT publisher and source against each other, through a broker in
//! the test's process.

mod common;

use std::collections::HashMap;
use std::time::Duration;

use bevy::prelude::*;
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

#[test]
fn a_new_signal_is_published_on_the_same_connection() {
    use rumqttc::v5::mqttbytes::QoS;
    use rumqttc::v5::mqttbytes::v5::Packet;
    use rumqttc::v5::{AsyncClient, Event};
    use twin2_signals::tags::parse_tag_rows;

    let port = start_broker();
    let mut server = server_app();
    let publisher = spawn_server(&mut server, |image| {
        let options = MqttOptions::new("cell", "127.0.0.1", port);
        MqttPublisher::new(options, Topics::default(), image)
    });
    // A plain subscriber to the topic of a signal that does not exist yet.
    let (sender, seen) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        runtime.block_on(async move {
            let options = MqttOptions::new("probe", "127.0.0.1", port);
            let (client, mut events) = AsyncClient::new(options, 16);
            client
                .subscribe("plant/cell/extra", QoS::AtLeastOnce)
                .await
                .unwrap();
            while let Ok(event) = events.poll().await {
                if let Event::Incoming(Packet::Publish(publish)) = event {
                    let _ = sender.send(publish.payload.to_vec());
                }
            }
        });
    });
    let connected = |server: &App| {
        server.world().get::<LinkStatus>(publisher).unwrap().state
            == LinkState::Connected
    };
    let start = std::time::Instant::now();
    while !connected(&server) && start.elapsed() < Duration::from_secs(5) {
        server.update();
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(connected(&server));

    // A signal appears, as a shadow comparison's residual does in the twin.
    let header = "tag,station,kind,unit,address,scale,offset,period_s,timeout_s,deadband,low,high\n";
    let rows = parse_tag_rows(&format!(
        "{header}cell.extra,Cell,sensor,degC,ir:10,,,,,,,\n"
    ));
    let extra = TagMap::new(&rows.unwrap()).unwrap().signals[0].clone();
    let mut names = server.world_mut().query::<(Entity, &Name)>();
    let mut find = |world: &World, name: &str| {
        names
            .iter(world)
            .find(|(_, n)| n.as_str() == name)
            .unwrap()
            .0
    };
    let cell = find(server.world(), "Cell");
    let simulation = find(server.world(), "simulation");
    let world = server.world_mut();
    let mut commands = world.commands();
    let entity = spawn_signal(&mut commands, &extra, cell, simulation);
    let sim = simulated(1, "cell.extra", Value::Number(42.0), Imperfections::IDEAL);
    commands.entity(entity).insert(sim);
    world.flush();

    let start = std::time::Instant::now();
    let payload = loop {
        server.update();
        if let Ok(payload) = seen.try_recv() {
            break payload;
        }
        assert!(start.elapsed() < Duration::from_secs(5), "never published");
        std::thread::sleep(Duration::from_millis(5));
    };
    assert!(String::from_utf8_lossy(&payload).contains("\"value\":42.0"));
    // One session: the publisher stayed online.
    let status = server.world().get::<LinkStatus>(publisher).unwrap();
    assert_eq!((status.state, status.sessions), (LinkState::Connected, 1));
}
