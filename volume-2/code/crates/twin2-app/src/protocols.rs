//! The twin as a machine on the network (Volume 2, Chapter 13): its signals
//! served over OPC UA, Modbus TCP and MQTT with `twin2-protocols`, each
//! enabled by a command-line option.
//!
//! - `--opcua ADDR` serves `opc.tcp://ADDR/`: under `Objects/Twin`, one object
//!   per station and belt, one variable per signal (`ns=2;s=<tag>`).
//! - `--modbus ADDR` serves Modbus TCP; the tag map's addresses are the
//!   register map (`--print-register-map` prints it). `--modbus-watchdog S`
//!   sets the writes of a silent client back after `S` simulated seconds.
//! - `--hold S` serves every value for at least `S` simulated seconds, for
//!   clients that poll, and `--watchdog-hold TAG,TAG` names the actuators
//!   that keep their last command when a watchdog trips (Volume 2, Chapter
//!   19).
//! - `--mqtt HOST:PORT` publishes every signal through that broker, under
//!   `--mqtt-root` (default `twin`), as the participant named after the plant.
//!
//! Clients may write exactly the actuators that the line file gives to a
//! controller outside the twin: `<station>.load` of each station whose
//! `dispatch` is `external`, `<station>.service` of each whose `service` is,
//! and none when the twin runs its own `signal_program`. Their writes become
//! commands in `SignalSystems::Control`, as any controller's.

use std::collections::{BTreeMap, HashSet};
use std::fmt::Write as _;
use std::net::SocketAddr;
use std::time::{Duration, SystemTime};

use bevy::app::{RunFixedMainLoop, RunFixedMainLoopSystems};
use bevy::ecs::schedule::common_conditions::run_once;
use bevy::prelude::*;
use twin2_core::prelude::*;
use twin2_io::{LinkConfig, TwinIoPlugin};
use twin2_protocols::modbus::RegisterMap;
use twin2_protocols::mqtt::{MqttOptions, QoS};
use twin2_protocols::{
    ClientWrote, Layout, ModbusServer, MqttPublisher, OpcUaServer, ProcessImage,
    ProtocolsPlugin, ServedSignal, SpawnServerExt, Topics, WatchdogTripped, Writes,
};
use twin2_signals::prelude::{Signal, TagMap};

// ANCHOR: options
/// What the twin serves, from the command line. Nothing by default.
#[derive(Debug, Clone)]
pub struct ProtocolOptions {
    /// `--opcua ADDR`: an OPC UA server at `opc.tcp://ADDR/`.
    pub opcua: Option<SocketAddr>,
    /// `--modbus ADDR`: a Modbus TCP server.
    pub modbus: Option<SocketAddr>,
    /// `--modbus-watchdog S`: after `S` simulated seconds without a write,
    /// the actuators a Modbus client wrote go back to off.
    pub modbus_watchdog_s: Option<f64>,
    /// `--mqtt HOST:PORT`: publish every signal through this broker.
    pub mqtt: Option<String>,
    /// `--mqtt-root ROOT`: the first level of the twin's topics.
    pub mqtt_root: String,
    /// `--mqtt-qos 1`: publish the values with QoS 1, which a broker's
    /// bridge keeps while its uplink is down (Volume 2, Chapter 16).
    pub mqtt_qos: u8,
    /// `--hold S`: serve every value for at least `S` simulated seconds, so
    /// that a client polling twice in `S` misses no short state (Volume 2,
    /// Chapter 19).
    pub hold_s: Option<f64>,
    /// `--watchdog-hold TAG,TAG`: actuators that keep their last command
    /// when a watchdog trips, instead of going off (Volume 2, Chapter 19).
    pub watchdog_hold: HashSet<String>,
}
// ANCHOR_END: options

impl Default for ProtocolOptions {
    fn default() -> Self {
        Self {
            opcua: None,
            modbus: None,
            modbus_watchdog_s: None,
            mqtt: None,
            mqtt_root: "twin".to_string(),
            mqtt_qos: 0,
            hold_s: None,
            watchdog_hold: HashSet::new(),
        }
    }
}

impl ProtocolOptions {
    /// Whether any protocol is asked for.
    pub fn any(&self) -> bool {
        self.opcua.is_some() || self.modbus.is_some() || self.mqtt.is_some()
    }
}

/// Where the twin serves, once its servers are bound: for the report, and
/// for programs that bind port 0 and must tell their clients the port.
#[derive(Resource, Debug, Clone, Default)]
pub struct TwinEndpoints {
    pub opcua: Option<String>,
    pub modbus: Option<SocketAddr>,
    /// The broker, and the topic of the twin's status.
    pub mqtt: Option<(String, String)>,
}

/// Servers bound at start-up, spawned once the plant is loaded (their
/// writes depend on the line file).
#[derive(Resource, Default)]
struct PendingServers {
    opcua: Option<OpcUaServer>,
    modbus: Option<ModbusServer>,
    mqtt: Option<MqttPublisher>,
}

/// What the servers' clients did, for the report.
#[derive(Resource, Debug, Default)]
pub struct ServedLog {
    /// Writes that became commands, by actuator.
    pub writes: BTreeMap<String, u64>,
    pub watchdog_trips: u64,
}

// ANCHOR: add_protocols
/// Sets up what the options ask for: binds the servers now, so that a port
/// in use fails before anything runs, and spawns them once the plant is
/// loaded. Adds nothing at all when no protocol is asked for, so a run
/// without these options is the same run as before.
pub fn add_protocols(
    app: &mut App,
    options: &ProtocolOptions,
    node: &str,
) -> Result<(), String> {
    if !options.any() {
        return Ok(());
    }
    if !app.is_plugin_added::<TwinIoPlugin>() {
        app.add_plugins(TwinIoPlugin::default());
    }
    app.add_plugins(ProtocolsPlugin);
    if let Some(seconds) = options.hold_s {
        app.world_mut().resource_mut::<ProcessImage>().hold(seconds);
    }
    let image = app.world().resource::<ProcessImage>();
    let mut endpoints = TwinEndpoints::default();
    let mut pending = PendingServers::default();
    if let Some(addr) = options.opcua {
        let server = OpcUaServer::bind(addr, image.subscribe())
            .map_err(|e| format!("--opcua {addr}: {e}"))?;
        endpoints.opcua = server.endpoint_url().ok();
        pending.opcua = Some(server);
    }
    if let Some(addr) = options.modbus {
        let mut server = ModbusServer::bind(addr, image.subscribe())
            .map_err(|e| format!("--modbus {addr}: {e}"))?;
        if let Some(seconds) = options.modbus_watchdog_s {
            server = server
                .watchdog(seconds)
                .holding_on_watchdog(options.watchdog_hold.clone());
        }
        endpoints.modbus = server.local_addr().ok();
        pending.modbus = Some(server);
    }
    if let Some(broker) = &options.mqtt {
        let (host, port) = broker
            .rsplit_once(':')
            .and_then(|(host, port)| Some((host, port.parse::<u16>().ok()?)))
            .ok_or_else(|| format!("--mqtt {broker}: expected HOST:PORT"))?;
        let topics = Topics::new(options.mqtt_root.clone());
        endpoints.mqtt = Some((broker.clone(), topics.status(node)));
        let qos = match options.mqtt_qos {
            0 => QoS::AtMostOnce,
            1 => QoS::AtLeastOnce,
            _ => QoS::ExactlyOnce,
        };
        let client = MqttOptions::new(node, host, port);
        let publisher = MqttPublisher::new(client, topics, image.subscribe());
        pending.mqtt = Some(publisher.qos(qos));
    }
    app.insert_resource(endpoints)
        .insert_resource(pending)
        .init_resource::<ServedLog>()
        .add_observer(log_writes)
        .add_observer(log_watchdog)
        .add_systems(OnEnter(AppState::Ready), spawn_servers.after(TwinStartup))
        .add_systems(
            RunFixedMainLoop,
            anchor_timestamps
                .in_set(RunFixedMainLoopSystems::BeforeFixedMainLoop)
                .run_if(in_state(AppState::Ready))
                .run_if(run_once),
        );
    Ok(())
}
// ANCHOR_END: add_protocols

// ANCHOR: twin_writes
/// The actuators a client may write: those the line file hands to a
/// controller outside the twin, and none of the stations' while the twin
/// runs its own program over the signals.
pub fn twin_writes(config: &LineConfig) -> Writes {
    let mut tags = HashSet::new();
    let stations = match config.signal_program {
        SignalProgram::None => config.stations.as_slice(),
        SignalProgram::Builtin => &[],
    };
    for station in stations {
        let prefix = station_prefix(&station.name);
        if station.rules.dispatch.trim() == "external" {
            tags.insert(format!("{prefix}.load"));
        }
        if station.rules.service.trim() == "external" {
            tags.insert(format!("{prefix}.service"));
        }
    }
    // The robot cell of the physical mode, under outside control (Chapter 19).
    if config.cell_control == CellControl::External {
        tags.extend(["cell.arm", "cell.quill", "cell.vacuum_valve"].map(String::from));
    }
    if tags.is_empty() {
        Writes::None
    } else {
        Writes::Tags(tags)
    }
}
// ANCHOR_END: twin_writes

// ANCHOR: spawn_servers
/// `OnEnter(Ready)`: gives the servers their writes and starts them. A
/// server keeps running when a scenario is loaded or the line rebuilt; the
/// writes are those of the line file it started with.
fn spawn_servers(
    mut commands: Commands,
    config: Res<LineConfig>,
    tag_map: Option<Res<TagMap>>,
    mut pending: ResMut<PendingServers>,
) {
    let writes = twin_writes(&config);
    let link = LinkConfig::default();
    if let Some(server) = pending.opcua.take() {
        commands.spawn_server(
            "opcua-server",
            server.writes(writes.clone()),
            link.clone(),
        );
    }
    if let Some(server) = pending.modbus.take() {
        if let Some(map) = &tag_map
            && let Err(problems) = register_map(map, &writes)
        {
            error!(
                "the tag map is no Modbus register map: {}",
                problems.join("; ")
            );
        }
        commands.spawn_server(
            "modbus-server",
            server.writes(writes.clone()),
            link.clone(),
        );
    }
    if let Some(publisher) = pending.mqtt.take() {
        commands.spawn_server("mqtt-publisher", publisher.writes(writes), link);
    }
}
// ANCHOR_END: spawn_servers

// ANCHOR: anchor_timestamps
/// Source timestamps are the twin's simulated time on a wall-clock axis:
/// at the first step after the plant is ready, the twin's clock reads
/// "now", and from then on a simulated second is a second of the
/// timestamps. At `--speed 1` they are wall-clock times; at `--speed 60`
/// they run an hour ahead per minute, and say so.
fn anchor_timestamps(
    lines: Query<&SimClock, With<ProductionLine>>,
    mut image: ResMut<ProcessImage>,
) {
    let now_s = lines.iter().next().map_or(0.0, |clock| clock.now_s);
    image.set_epoch(SystemTime::now() - Duration::from_secs_f64(now_s.max(0.0)));
}
// ANCHOR_END: anchor_timestamps

fn log_writes(
    wrote: On<ClientWrote>,
    signals: Query<&Signal>,
    mut log: ResMut<ServedLog>,
) {
    if let Ok(signal) = signals.get(wrote.entity) {
        *log.writes.entry(signal.tag.clone()).or_default() += 1;
    }
}

fn log_watchdog(_tripped: On<WatchdogTripped>, mut log: ResMut<ServedLog>) {
    log.watchdog_trips += 1;
}

// ANCHOR: register_map
/// The Modbus register map of a tag map, as the Modbus server builds it
/// from its first process image.
pub fn register_map(map: &TagMap, writes: &Writes) -> Result<RegisterMap, Vec<String>> {
    let signals = map
        .signals
        .iter()
        .zip(&map.stations)
        .map(|(signal, station)| ServedSignal {
            tag: signal.tag.clone(),
            equipment: station.clone(),
            kind: signal.kind,
            value: signal.value,
            unit: signal.unit.clone(),
            address: signal.address.clone(),
            scale: signal.scale,
            offset: signal.offset,
        })
        .collect();
    let layout = Layout {
        version: 1,
        signals,
    };
    RegisterMap::new(&layout, writes)
}
// ANCHOR_END: register_map

/// `--print-register-map`: the loaded plant's register map, for the people
/// who program the controllers.
pub fn describe_register_map(world: &World, plant: &str) -> Result<String, String> {
    let config = world.resource::<LineConfig>();
    let map = world
        .get_resource::<TagMap>()
        .ok_or("the plant has no tag map")?;
    let writes = twin_writes(config);
    let registers =
        register_map(map, &writes).map_err(|problems| problems.join("\n"))?;
    let writable: Vec<&str> = registers
        .points
        .iter()
        .filter(|p| p.writable)
        .map(|p| p.tag.as_str())
        .collect();
    let mut out = format!(
        "Modbus register map of {plant} ({}): {} signals, unit 1\n",
        config.name,
        registers.points.len()
    );
    if writable.is_empty() {
        out.push_str("Read only: no station is `external`\n");
    } else {
        let _ = writeln!(out, "Clients may write: {}", writable.join(", "));
    }
    if !registers.unmapped.is_empty() {
        let _ = writeln!(out, "Not on Modbus: {}", registers.unmapped.join(", "));
    }
    out.push('\n');
    out.push_str(&registers.describe());
    Ok(out)
}

/// Where the twin serves, in lines for the start of a run.
pub fn serving(world: &World) -> Vec<String> {
    let Some(endpoints) = world.get_resource::<TwinEndpoints>() else {
        return Vec::new();
    };
    let mut lines = Vec::new();
    if let Some(url) = &endpoints.opcua {
        lines.push(format!("Serving OPC UA at {url}"));
    }
    if let Some(addr) = endpoints.modbus {
        lines.push(format!("Serving Modbus TCP at {addr}"));
    }
    if let Some((broker, status)) = &endpoints.mqtt {
        lines.push(format!(
            "Publishing over MQTT through {broker}, status {status}"
        ));
    }
    lines
}

/// What the servers' clients did, in lines for the report.
pub fn protocols_report(world: &World) -> Vec<String> {
    let mut lines = Vec::new();
    if world.get_resource::<TwinEndpoints>().is_none() {
        return lines;
    }
    if let Some(log) = world.get_resource::<ServedLog>() {
        let writes: Vec<String> = log
            .writes
            .iter()
            .map(|(tag, count)| format!("{tag} {count}"))
            .collect();
        if writes.is_empty() {
            lines.push("Client writes: none".to_string());
        } else {
            lines.push(format!("Client writes: {}", writes.join(", ")));
        }
        if log.watchdog_trips > 0 {
            lines.push(format!("Watchdog trips: {}", log.watchdog_trips));
        }
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    fn external(dispatch: &str, service: &str) -> StationConfig {
        let mut station = StationConfig::new("Drill", 45.0, 0.2, 3.0, 5.0, 0.005);
        station.rules.dispatch = dispatch.to_string();
        station.rules.service = service.to_string();
        station
    }

    #[test]
    fn any_protocol_needs_an_address() {
        let mut options = ProtocolOptions {
            hold_s: Some(1.0),
            modbus_watchdog_s: Some(2.0),
            ..default()
        };
        assert!(!options.any());
        options.mqtt = Some("localhost:1883".into());
        assert!(options.any());
    }

    #[test]
    fn writes_follow_the_rules_and_the_cell() {
        let mut config = LineConfig::default();
        assert_eq!(twin_writes(&config), Writes::None);
        config.stations[2] = external(" external ", "fifo");
        config.stations[3] = external("fifo", "external");
        config.stations[3].name = "Wash Bay".to_string();
        assert_eq!(
            twin_writes(&config),
            Writes::tags(["drill.load", "wash_bay.service"])
        );
        // The twin's own program drives the stations' signals: only the
        // cell is left to a client.
        config.signal_program = SignalProgram::Builtin;
        assert_eq!(twin_writes(&config), Writes::None);
        config.cell_control = CellControl::External;
        assert_eq!(
            twin_writes(&config),
            Writes::tags(["cell.arm", "cell.quill", "cell.vacuum_valve"])
        );
    }

    #[test]
    fn the_report_lines_say_where_the_twin_serves_and_who_wrote() {
        let mut world = World::new();
        assert!(serving(&world).is_empty());
        assert!(protocols_report(&world).is_empty());
        world.insert_resource(TwinEndpoints {
            opcua: Some("opc.tcp://127.0.0.1:4840/".into()),
            modbus: Some("127.0.0.1:5020".parse().unwrap()),
            mqtt: Some(("broker:1883".into(), "twin/line1/status".into())),
        });
        assert_eq!(
            serving(&world),
            [
                "Serving OPC UA at opc.tcp://127.0.0.1:4840/",
                "Serving Modbus TCP at 127.0.0.1:5020",
                "Publishing over MQTT through broker:1883, status twin/line1/status",
            ]
        );
        world.init_resource::<ServedLog>();
        assert_eq!(protocols_report(&world), ["Client writes: none"]);
        let mut log = world.resource_mut::<ServedLog>();
        log.writes.insert("saw.load".into(), 3);
        log.writes.insert("drill.load".into(), 12);
        log.watchdog_trips = 1;
        assert_eq!(
            protocols_report(&world),
            [
                "Client writes: drill.load 12, saw.load 3",
                "Watchdog trips: 1"
            ]
        );
    }
}
