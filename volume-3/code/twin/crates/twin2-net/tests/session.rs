//! A whole session in one process: the twin's server and two clients, a
//! viewer and an operator, over real sockets on localhost.

use std::net::{Ipv4Addr, SocketAddr};
use std::thread;
use std::time::{Duration, Instant};

use bevy::prelude::*;
use bevy::state::app::StatesPlugin;
use twin2_commands::prelude::*;
use twin2_core::prelude::*;
use twin2_net::prelude::*;

const PORT: u16 = 5791;

fn server() -> App {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, StatesPlugin))
        .add_plugins(
            TwinCorePlugin::default()
                .with_config(LineConfig::default())
                .with_speed(60.0),
        )
        .add_plugins(LocalCommandsPlugin {
            name: "server".into(),
            role: Role::Engineer,
            control: false,
        })
        .add_plugins((TwinProtocolPlugin, TwinServerPlugin));
    app.finish();
    app.cleanup();
    let address = SocketAddr::new(Ipv4Addr::LOCALHOST.into(), PORT);
    start_server(app.world_mut(), PORT, address).expect("the port is free");
    app
}

fn client(name: &str, role: Role, id: u64) -> App {
    let who = Operator {
        name: name.into(),
        role,
    };
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, StatesPlugin))
        .add_plugins((TwinProtocolPlugin, TwinClientPlugin { who: who.clone() }));
    app.finish();
    app.cleanup();
    let address = SocketAddr::new(Ipv4Addr::LOCALHOST.into(), PORT);
    connect(app.world_mut(), address, id, &who).expect("a client socket");
    app
}

/// Updates every app about 60 times a second until `until` or `limit`.
fn run_until(
    apps: &mut [&mut App],
    limit: Duration,
    mut until: impl FnMut(&mut [&mut App]) -> bool,
) {
    let start = Instant::now();
    while start.elapsed() < limit {
        for app in apps.iter_mut() {
            app.update();
        }
        if until(apps) {
            return;
        }
        thread::sleep(Duration::from_millis(16));
    }
    panic!("not done after {limit:?}");
}

fn stations(app: &mut App) -> Vec<String> {
    let world = app.world_mut();
    let mut query = world.query::<(&Station, &Name)>();
    let mut rows: Vec<_> = query
        .iter(world)
        .map(|(s, n)| (s.index, n.to_string()))
        .collect();
    rows.sort();
    rows.into_iter().map(|(_, name)| name).collect()
}

fn issue(app: &mut App, command: TwinCommand) {
    app.world_mut().write_message(Issue(command));
}

fn last_outcome(app: &App) -> DeskState {
    app.world()
        .resource::<Desk>()
        .last()
        .expect("an entry")
        .state
        .clone()
}

fn run_state(app: &mut App) -> RunState {
    let world = app.world_mut();
    *world.query::<&RunState>().single(world).expect("one line")
}

// ANCHOR: session
#[test]
fn a_viewer_watches_and_an_operator_runs_the_twin() {
    let mut server = server();
    let mut vera = client("Vera", Role::Viewer, 1);
    let mut omar = client("Omar", Role::Operator, 2);
    let mut apps = [&mut server, &mut vera, &mut omar];

    // Both clients mirror the line: its stations, by name and in order.
    run_until(&mut apps, Duration::from_secs(10), |apps| {
        apps[1..].iter_mut().all(|app| stations(app).len() == 5)
    });
    let names = stations(apps[0]);
    assert_eq!(stations(apps[1]), names);
    assert_eq!(
        *apps[1].world().resource::<State<AppState>>().get(),
        AppState::Ready
    );

    // The viewer may not pause; the operator takes control and does.
    issue(apps[1], TwinCommand::Pause);
    issue(apps[2], TwinCommand::TakeControl);
    run_until(&mut apps, Duration::from_secs(5), |apps| {
        apps[1].world().resource::<Desk>().pending() == 0
            && apps[2].world().resource::<Desk>().pending() == 0
    });
    assert_eq!(
        last_outcome(apps[1]),
        DeskState::Rejected {
            reason: "Viewer may not pause".into()
        }
    );
    assert!(matches!(last_outcome(apps[2]), DeskState::Applied { .. }));
    issue(apps[2], TwinCommand::Pause);
    run_until(&mut apps, Duration::from_secs(5), |apps| {
        run_state(apps[1]) == RunState::Paused
    });
    assert_eq!(run_state(apps[0]), RunState::Paused);

    // Who controls the line travels too, and the authority logged all
    // three commands, with who sent them.
    let world = apps[1].world_mut();
    let control = world.query::<&LineControl>().single(world).unwrap().clone();
    assert_eq!(control.holder.as_deref(), Some("Omar"));
    let log = apps[0].world().resource::<CommandLog>();
    let who: Vec<&str> = log.0.iter().map(|e| e.who.as_str()).collect();
    assert_eq!(who, ["Vera", "Omar", "Omar"]);
}
// ANCHOR_END: session
