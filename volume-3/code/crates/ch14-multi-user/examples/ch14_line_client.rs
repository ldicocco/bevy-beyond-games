// harness: window frame=600 args="--demo"
//! The operator panel: a client of the line's authority.
//!
//! Connects to `ch14_line_server` with a connect token for a name and a role,
//! mirrors the line through Replicon and renet2, draws it in 3D and offers
//! the commands of its role. Commands stay pending until the server answers;
//! their effect arrives through replication like every other change.
//!
//! Options: `--name NAME` (default Omar), `--role viewer|operator|engineer`
//! (default operator), `--server ADDRESS` (default 127.0.0.1:5714). With
//! `--demo`, the client starts its own server (this program again, with
//! `--serve`, as a separate process) and plays a short script: a pause
//! without control, taking control, speed 4x, a cycle time the role may not
//! set, and an acknowledgement when an alarm comes.
//!
//! Run with: `cargo run -p ch14-multi-user --example ch14_line_client`

use std::net::SocketAddr;
use std::time::{SystemTime, UNIX_EPOCH};

use bevy::prelude::*;
use ch14_multi_user::commands::{LineCommand, Operator, Role};
use ch14_multi_user::desk::{DeskPlugin, Issue};
use ch14_multi_user::local::{ChildServer, serve_forever};
use ch14_multi_user::model::{Acknowledged, Alarm, Station};
use ch14_multi_user::net_replicon::{
    self, Backend, RepliconProtocolPlugin, replication_rules,
};
use ch14_multi_user::stack::{self, Stack};
use ch14_multi_user::view::{LineViewPlugin, Me};

/// The demo's server: the seed makes the Mill fault after about 28 s.
const DEMO_SEED: u64 = 12;

#[derive(Resource)]
struct Server(SocketAddr);

// ANCHOR: main
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let value = |name: &str| {
        args.iter()
            .position(|a| a == name)
            .and_then(|i| args.get(i + 1).cloned())
    };
    let demo = args.iter().any(|a| a == "--demo");
    let role = match value("--role").as_deref() {
        Some("viewer") => Role::Viewer,
        Some("engineer") => Role::Engineer,
        _ => Role::Operator,
    };
    let me = Operator {
        name: value("--name").unwrap_or_else(|| "Omar".into()),
        role,
    };
    let server: SocketAddr = value("--server")
        .unwrap_or_else(|| "127.0.0.1:5714".into())
        .parse()
        .expect("an address such as 127.0.0.1:5714");
    // The demo's authority: this same program, started again with
    // `--serve` as a separate process.
    if args.iter().any(|a| a == "--serve") {
        let mut app = stack::server_app(Stack::Renet2, 10.0, DEMO_SEED);
        stack::start_server(Stack::Renet2, &mut app, server.port()).expect("port free");
        serve_forever(&mut app, 60.0);
    }

    let mut app = App::new();
    app.add_plugins(DefaultPlugins.set(WindowPlugin {
        primary_window: Some(Window {
            title: format!("Line client - {} ({:?})", me.name, me.role),
            resolution: (1600, 900).into(),
            ..default()
        }),
        ..default()
    }))
    .add_plugins((
        RepliconProtocolPlugin {
            backend: Backend::Renet2,
            rate_hz: 10.0,
            rules: replication_rules,
        },
        DeskPlugin,
        LineViewPlugin,
    ))
    .insert_resource(Me(me))
    .insert_resource(Server(server))
    .add_systems(Startup, connect);
    if demo {
        let child = ChildServer::spawn(&["--serve"]).expect("server started");
        app.insert_resource(child).add_systems(Update, demo_script);
    }
    app.run();
}

/// Connects with a token for this user. A real client would get the token
/// from a login service; here the client issues it itself (see
/// `identity.rs`).
fn connect(world: &mut World) -> Result {
    let me = world.resource::<Me>().0.clone();
    let server = world.resource::<Server>().0;
    let client_id = SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis() as u64;
    let token = net_replicon::issue_token(&[server], client_id, &me);
    net_replicon::connect(world, Backend::Renet2, server, Some(token))
}
// ANCHOR_END: main

/// The demo's script, by frame, and the acknowledgement of the first alarm.
fn demo_script(
    frames: Res<bevy::diagnostic::FrameCount>,
    stations: Query<(Entity, &Station)>,
    alarms: Query<Entity, (With<Alarm>, Without<Acknowledged>)>,
    mut issue: MessageWriter<Issue>,
    mut acknowledged: Local<bool>,
) {
    let mill = stations
        .iter()
        .find(|(_, station)| station.name == "Mill")
        .map(|(entity, _)| entity);
    match frames.0 {
        60 => {
            issue.write(Issue(LineCommand::Pause));
        }
        90 => {
            issue.write(Issue(LineCommand::TakeControl));
        }
        120 => {
            issue.write(Issue(LineCommand::SetSpeed(4.0)));
        }
        // A command the panel greys out for an operator: a modified client
        // could still send it, and the server answers.
        150 => {
            if let Some(mill) = mill {
                issue.write(Issue(LineCommand::SetCycleTime {
                    station: mill,
                    seconds: 4.0,
                }));
            }
        }
        _ => {}
    }
    if !*acknowledged && let Some(alarm) = alarms.iter().next() {
        issue.write(Issue(LineCommand::Acknowledge(alarm)));
        *acknowledged = true;
    }
}
