//! A whole session over a real socket on localhost, for each stack with
//! identities: the mirror holds, and the authority decides.

use std::net::{Ipv4Addr, SocketAddr};
use std::time::Duration;

use bevy::prelude::*;
use ch15_multi_user::commands::{LineCommand, Operator, Role};
use ch15_multi_user::desk::{Desk, DeskState, Issue};
use ch15_multi_user::local::run_together;
use ch15_multi_user::model::*;
use ch15_multi_user::stack::{self, Stack};
use ch15_multi_user::trial::mapping_holds;

const FPS: f64 = 60.0;

fn session(stack: Stack, port: u16) -> [App; 3] {
    let address = SocketAddr::new(Ipv4Addr::LOCALHOST.into(), port);
    let mut server = stack::server_app(stack, 10.0, 12);
    stack::start_server(stack, &mut server, port).expect("free port");
    let mut viewer = stack::client_app(stack, 10.0);
    let mut operator = stack::client_app(stack, 10.0);
    let vera = Operator {
        name: "Vera".into(),
        role: Role::Viewer,
    };
    let omar = Operator {
        name: "Omar".into(),
        role: Role::Operator,
    };
    stack::connect(stack, &mut viewer, address, address, 1, &vera).unwrap();
    stack::connect(stack, &mut operator, address, address, 2, &omar).unwrap();
    let mut apps = [server, viewer, operator];
    {
        let [a, b, c] = &mut apps;
        run_together(&mut [a, b, c], FPS, Duration::from_secs(10), |apps| {
            apps[1..].iter_mut().all(|app| {
                let world = app.world_mut();
                world.query::<&Station>().iter(world).count() == STATIONS.len()
            })
        });
    }
    apps
}

/// Sends a command from client `index` and waits for the answer.
fn issue(apps: &mut [App; 3], index: usize, command: LineCommand) -> DeskState {
    apps[index].world_mut().write_message(Issue(command));
    let [a, b, c] = apps;
    run_together(&mut [a, b, c], FPS, Duration::from_secs(5), |apps| {
        apps[index].world().resource::<Desk>().pending() == 0
    });
    let state = apps[index]
        .world()
        .resource::<Desk>()
        .entries
        .last()
        .unwrap()
        .state
        .clone();
    // Let the change itself arrive too.
    let [a, b, c] = apps;
    run_together(&mut [a, b, c], FPS, Duration::from_millis(400), |_| false);
    state
}

fn run_state(app: &mut App) -> RunState {
    let world = app.world_mut();
    *world.query::<&RunState>().iter(world).next().unwrap()
}

fn the_authority_decides(stack: Stack, port: u16) {
    let mut apps = session(stack, port);
    assert!(matches!(
        issue(&mut apps, 1, LineCommand::Pause),
        DeskState::Rejected { .. }
    ));
    assert!(matches!(
        issue(&mut apps, 2, LineCommand::Pause),
        DeskState::Rejected { .. }
    ));
    assert!(matches!(
        issue(&mut apps, 2, LineCommand::TakeControl),
        DeskState::Applied { .. }
    ));
    assert!(matches!(
        issue(&mut apps, 2, LineCommand::Pause),
        DeskState::Applied { .. }
    ));
    // Every copy agrees: paused, and controlled by Omar.
    for app in &mut apps {
        assert_eq!(run_state(app), RunState::Paused);
    }
    let world = apps[1].world_mut();
    let holder = world
        .query::<&LineControl>()
        .iter(world)
        .next()
        .unwrap()
        .holder
        .clone();
    assert_eq!(holder.as_deref(), Some("Omar"));
    // The parts in slots and queues are the viewer's own entities.
    let (holds, references) = mapping_holds(apps[1].world_mut());
    assert!(holds && references > 0);
}

// ANCHOR: session_test
#[test]
fn replicon_with_renet2() {
    the_authority_decides(Stack::Renet2, 5901);
}

#[test]
fn lightyear() {
    the_authority_decides(Stack::Lightyear, 5902);
}
// ANCHOR_END: session_test
