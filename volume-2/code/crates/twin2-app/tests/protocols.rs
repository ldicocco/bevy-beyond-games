//! The twin as a server of its signals (Volume 2, Chapter 13): which
//! actuators clients may write, the register maps of the plants, and a
//! Modbus client that drives an `external` station.

use std::net::SocketAddr;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use bevy::prelude::*;
use bevy::state::app::StatesPlugin;
use bevy::time::TimeUpdateStrategy;
use tokio_modbus::client::{Reader, Writer, tcp};
use tokio_modbus::{ExceptionCode, Slave};
use twin2_app::load_plant;
use twin2_app::protocols::{
    ProtocolOptions, TwinEndpoints, add_protocols, describe_register_map, register_map,
    twin_writes,
};
use twin2_control::prelude::*;
use twin2_core::prelude::*;
use twin2_protocols::{ProcessImage, Writes};
use twin2_scenarios::prelude::*;

/// A batch twin of `plant`, `steps` fixed steps per update, with the given
/// protocols.
fn plant_app(plant: &str, steps: u32, options: &ProtocolOptions) -> App {
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        AssetPlugin::default(),
        StatesPlugin,
        TwinCorePlugin::default(),
        TwinScenariosPlugin {
            plant: plant.to_string(),
            seed: Some(42),
        },
        TwinControlPlugin,
    ))
    .insert_resource(TimeUpdateStrategy::FixedTimesteps(steps));
    add_protocols(&mut app, options, plant).expect("the servers bind");
    app.finish();
    app.cleanup();
    load_plant(&mut app).expect("the plant loads");
    let step = app.world().resource::<Time<Fixed>>().timestep();
    app.world_mut()
        .resource_mut::<Time<Virtual>>()
        .set_max_delta(step * steps);
    app
}

#[test]
fn clients_may_write_what_the_line_file_gives_to_an_outside_controller() {
    let none = ProtocolOptions::default();
    for (plant, writable) in [
        ("line1", vec![]),
        ("line1-signals", vec![]),
        ("line1-plc", vec!["drill.load", "drill.service"]),
    ] {
        let app = plant_app(plant, 1, &none);
        let writes = twin_writes(app.world().resource::<LineConfig>());
        let expected = if writable.is_empty() {
            Writes::None
        } else {
            Writes::tags(writable)
        };
        assert_eq!(writes, expected, "{plant}");
        // The tag map is a register map without problems.
        let map = app.world().resource::<TagMap>();
        let registers = register_map(map, &writes).expect("a register map");
        assert_eq!(registers.points.len(), 55, "{plant}");
        assert!(describe_register_map(app.world(), plant).is_ok());
    }
}

#[test]
fn without_protocol_options_nothing_is_added() {
    let app = plant_app("line1", 1, &ProtocolOptions::default());
    assert!(!app.world().contains_resource::<ProcessImage>());
    assert!(!app.world().contains_resource::<TwinEndpoints>());
}

/// What the client saw.
struct Seen {
    refused_saw: Option<ExceptionCode>,
    load_feedback: bool,
}

/// A client on a thread of its own: allows the drill to load (coil 4), tries
/// to allow the saw (coil 0, not external), and reads the drill's feedback
/// until it shows the permission.
fn client(addr: SocketAddr, seen: mpsc::Sender<Seen>) {
    std::thread::spawn(move || {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        runtime.block_on(async move {
            let mut modbus = tcp::connect_slave(addr, Slave(1)).await.unwrap();
            let refused_saw = modbus.write_single_coil(0, true).await.unwrap().err();
            let started = Instant::now();
            let mut load_feedback = false;
            while !load_feedback && started.elapsed() < Duration::from_secs(20) {
                modbus.write_single_coil(4, true).await.unwrap().unwrap();
                load_feedback = modbus.read_coils(4, 1).await.unwrap().unwrap()[0];
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            let _ = seen.send(Seen {
                refused_saw,
                load_feedback,
            });
        });
    });
}

#[test]
fn a_modbus_client_drives_the_external_drill() {
    let options = ProtocolOptions {
        modbus: Some("127.0.0.1:0".parse().unwrap()),
        ..Default::default()
    };
    // Twenty steps (ten simulated seconds) per update.
    let mut app = plant_app("line1-plc", 20, &options);
    let addr = app.world().resource::<TwinEndpoints>().modbus.unwrap();
    let (sender, seen) = mpsc::channel();
    client(addr, sender);
    let started = Instant::now();
    let seen = loop {
        app.update();
        std::thread::sleep(Duration::from_millis(5));
        if let Ok(seen) = seen.try_recv() {
            break seen;
        }
        assert!(started.elapsed() < Duration::from_secs(30), "no answer");
    };
    assert_eq!(seen.refused_saw, Some(ExceptionCode::IllegalDataAddress));
    assert!(seen.load_feedback, "the drill's load never followed");
    // With the permission, the drill works.
    let target = app.world().resource::<LineKpis>().sim_seconds + 1800.0;
    while app.world().resource::<LineKpis>().sim_seconds < target {
        app.update();
    }
    let mut stations = app.world_mut().query::<(&Name, &StationStats)>();
    let drilled = stations
        .iter(app.world())
        .find(|(name, _)| name.as_str() == "Drill")
        .map_or(0, |(_, stats)| stats.good);
    assert!(drilled > 10, "{drilled}");
}

/// What an OPC UA client found: the objects under `Objects/Twin`, the
/// variables of the drill, and the status of two writes.
struct Browsed {
    objects: Vec<String>,
    drill: Vec<String>,
    writes: Vec<String>,
}

fn browse(url: String, seen: mpsc::Sender<Browsed>) {
    use opcua::client::{ClientBuilder, IdentityToken};
    use opcua::types::{
        BrowseDescription, BrowseDirection, BrowseResultMask, MessageSecurityMode,
        NodeId, ReferenceTypeId, UserTokenPolicy, Variant, WriteValue,
    };
    std::thread::spawn(move || {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        runtime.block_on(async move {
            let pki = std::env::temp_dir().join("twin2-app-test-pki");
            let mut client = ClientBuilder::new()
                .application_name("twin2-app test")
                .application_uri("urn:twin2-app:test")
                .pki_dir(pki)
                .create_sample_keypair(true)
                .session_retry_limit(3)
                .client()
                .unwrap();
            let endpoint = (
                url.as_str(),
                "None",
                MessageSecurityMode::None,
                UserTokenPolicy::anonymous(),
            );
            let (session, event_loop) = client
                .connect_to_endpoint_directly(endpoint, IdentityToken::Anonymous)
                .unwrap();
            let event_loop = event_loop.spawn();
            session.wait_for_connection().await;
            let ns = session
                .get_namespace_index("urn:bevy-beyond-games:twin")
                .await
                .unwrap();
            let children = |node: NodeId| BrowseDescription {
                node_id: node,
                browse_direction: BrowseDirection::Forward,
                reference_type_id: ReferenceTypeId::HierarchicalReferences.into(),
                include_subtypes: true,
                node_class_mask: 0,
                result_mask: BrowseResultMask::All as u32,
            };
            let names = |result: &opcua::types::BrowseResult| -> Vec<String> {
                let references = result.references.clone().unwrap_or_default();
                references
                    .iter()
                    .map(|r| r.browse_name.name.to_string())
                    .collect()
            };
            let found = session
                .browse(
                    &[
                        children(NodeId::new(ns, "Twin")),
                        children(NodeId::new(ns, "Drill")),
                    ],
                    0,
                    None,
                )
                .await
                .unwrap();
            let mut writes = Vec::new();
            for tag in ["drill.load", "saw.load"] {
                let write = WriteValue::value_attr(
                    NodeId::new(ns, tag),
                    Variant::Boolean(true),
                );
                let status = session.write(&[write]).await.unwrap();
                writes.push(format!("{tag} {}", status[0]));
            }
            let _ = session.disconnect().await;
            event_loop.abort();
            let _ = seen.send(Browsed {
                objects: names(&found[0]),
                drill: names(&found[1]),
                writes,
            });
        });
    });
}

#[test]
fn an_opcua_client_finds_stations_and_belts_and_writes_the_drill() {
    let options = ProtocolOptions {
        opcua: Some("127.0.0.1:0".parse().unwrap()),
        ..Default::default()
    };
    let mut app = plant_app("line1-plc", 20, &options);
    let url = app
        .world()
        .resource::<TwinEndpoints>()
        .opcua
        .clone()
        .unwrap();
    let (sender, seen) = mpsc::channel();
    browse(url, sender);
    let started = Instant::now();
    let browsed = loop {
        app.update();
        std::thread::sleep(Duration::from_millis(5));
        if let Ok(browsed) = seen.try_recv() {
            break browsed;
        }
        assert!(started.elapsed() < Duration::from_secs(30), "no answer");
    };
    let mut objects = browsed.objects;
    objects.sort();
    assert_eq!(
        objects,
        [
            "Conveyor 0 -> 1",
            "Conveyor 1 -> 2",
            "Conveyor 2 -> 3",
            "Conveyor 3 -> 4",
            "Drill",
            "Inspect",
            "Mill",
            "Saw",
            "Wash",
        ]
    );
    let mut drill = browsed.drill;
    drill.sort();
    assert_eq!(
        drill,
        [
            "blocked",
            "busy",
            "fault",
            "good_count",
            "load",
            "maintenance",
            "part_present",
            "service",
        ]
    );
    assert_eq!(
        browsed.writes,
        ["drill.load Good", "saw.load BadUserAccessDenied"]
    );
}
