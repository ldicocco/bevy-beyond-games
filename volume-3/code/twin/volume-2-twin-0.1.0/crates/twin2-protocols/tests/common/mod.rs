//! Two applications in one test: a server whose signals come from a
//! simulation the test controls, and a client whose signals are fed by a
//! protocol source. Both are updated in turn on the test's thread; each has
//! its own tokio runtime, as two programs would.

#![allow(dead_code)]

use std::time::{Duration, Instant};

use bevy::prelude::*;
use twin2_io::prelude::*;
use twin2_protocols::prelude::*;
use twin2_signals::prelude::*;
use twin2_signals::tags::parse_tag_rows;

pub const TAGS: &str =
    "tag,station,kind,unit,address,scale,offset,period_s,timeout_s,deadband,low,high
cell.barrier,Cell,sensor,bool,di:0,,,,,,,
cell.count,Cell,sensor,count,ir:0:u32,,,,,,,
cell.temp,Cell,sensor,degC,ir:2:f32,,,,,,,
cell.speed,Cell,actuator,m/s,hr:0,0.001,,,2,0.002,,
cell.lamp,Cell,actuator,bool,coil:0,,,,2,,,
";

pub fn tag_map() -> TagMap {
    TagMap::new(&parse_tag_rows(TAGS).unwrap()).unwrap()
}

fn base_app() -> App {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins)
        .add_plugins(TwinIoPlugin::default())
        .add_plugins(SignalsPlugin::in_schedule(Update));
    app
}

/// The server side: the signals of [`TAGS`], fed by the simulation, whose
/// actuators follow their commands at once; and the protocol servers'
/// plumbing.
pub fn server_app() -> App {
    let mut app = base_app();
    app.add_plugins((SimulationSourcePlugin, ProtocolsPlugin))
        .add_systems(Update, follow_actuation.before(SignalSystems::Acquire));
    let map = tag_map();
    let world = app.world_mut();
    let mut commands = world.commands();
    let cell = commands.spawn(Name::new("Cell")).id();
    let simulation = commands
        .spawn((Name::new("simulation"), SimulationSource))
        .id();
    let entities =
        spawn_signals(&mut commands, &map, |_| Some(cell), simulation).unwrap();
    for (signal, entity) in map.signals.iter().zip(entities) {
        let initial = signal.value.zero();
        let sim = simulated(1, &signal.tag, initial, Imperfections::IDEAL);
        commands.entity(entity).insert(sim);
    }
    world.flush();
    app
}

/// A simulated actuator whose feedback is its command.
fn follow_actuation(mut actuators: Query<(&Actuation, &mut TrueValue)>) {
    for (actuation, mut truth) in &mut actuators {
        truth.0 = actuation.0;
    }
}

/// The client side: the signals of [`TAGS`], fed by a writable device link
/// whose driver is the protocol source.
pub fn client_app<D>(driver: D) -> (App, Entity)
where
    D: Driver<In = DeviceUpdate, Out = DeviceCommand>,
{
    let mut app = base_app();
    app.add_plugins(DeviceSourcePlugin::default());
    let map = tag_map();
    let config = LinkConfig {
        lost_after: Duration::from_millis(500),
        ..default()
    };
    let world = app.world_mut();
    let mut commands = world.commands();
    let link = commands
        .spawn_link("source", driver, config)
        .insert(DeviceSource::writable(0.1, 0.0))
        .id();
    let cell = commands.spawn(Name::new("Cell")).id();
    spawn_signals(&mut commands, &map, |_| Some(cell), link).unwrap();
    world.flush();
    (app, link)
}

/// Updates both apps in turn until `done` or `limit`.
pub fn run_until(
    server: &mut App,
    client: &mut App,
    limit: Duration,
    mut done: impl FnMut(&mut App, &mut App) -> bool,
) -> bool {
    let start = Instant::now();
    while start.elapsed() < limit {
        server.update();
        client.update();
        if done(server, client) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    false
}

pub fn entity(app: &App, tag: &str) -> Entity {
    app.world().resource::<SignalIndex>().tag(tag).unwrap()
}

pub fn set_truth(app: &mut App, tag: &str, value: Value) {
    let entity = entity(app, tag);
    app.world_mut().get_mut::<TrueValue>(entity).unwrap().0 = value;
}

pub fn reading(app: &App, tag: &str) -> Reading {
    *app.world().get::<Reading>(entity(app, tag)).unwrap()
}

pub fn command(app: &App, tag: &str) -> ActuatorCommand {
    *app.world()
        .get::<ActuatorCommand>(entity(app, tag))
        .unwrap()
}

pub fn set_command(app: &mut App, tag: &str, value: Value) {
    let entity = entity(app, tag);
    let mut command = app.world_mut().get_mut::<ActuatorCommand>(entity).unwrap();
    command.set(value);
}

pub fn link_state(app: &App, link: Entity) -> LinkState {
    app.world().get::<LinkStatus>(link).unwrap().state
}

/// Spawns a server on the server app, through `make`, which receives the
/// process image.
pub fn spawn_server<S: ProtocolServer>(
    app: &mut App,
    make: impl FnOnce(tokio::sync::watch::Receiver<std::sync::Arc<Snapshot>>) -> S,
) -> Entity {
    let image = app.world().resource::<ProcessImage>().subscribe();
    let server = make(image);
    let world = app.world_mut();
    let entity = world
        .commands()
        .spawn_server("server", server, LinkConfig::default())
        .id();
    world.flush();
    entity
}

/// A free port on 127.0.0.1 (for programs that cannot bind port 0 and
/// report it).
pub fn free_port() -> u16 {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    listener.local_addr().unwrap().port()
}

pub fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}
