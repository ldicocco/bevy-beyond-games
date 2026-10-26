// harness: headless timeout=60 args="--demo"
//! The line's authority: the only process that runs the line.
//!
//! Serves the line over Replicon and renet2 on 127.0.0.1:5714 and prints
//! every connection and every command with what the server decided. Clients
//! are `ch15_line_client` windows, each with its own name and role.
//!
//! With `--demo`, three scripted clients run in the same process (a viewer,
//! an operator and an engineer) and the program stops after their script;
//! the operator leaves halfway, and the server releases the control they
//! held.
//!
//! Run with: `cargo run -p ch15-multi-user --example ch15_line_server`
//! (add `-- --demo` for the scripted session).

use std::net::{Ipv4Addr, SocketAddr};
use std::time::Duration;

use bevy::prelude::*;
use bevy_replicon_renet2::renet2::RenetClient;
use ch15_multi_user::commands::{CommandLog, LineCommand, Operator, Outcome, Role};
use ch15_multi_user::desk::{Desk, Issue};
use ch15_multi_user::local::{run_for, run_together};
use ch15_multi_user::model::*;
use ch15_multi_user::stack::{self, Stack};

const PORT: u16 = 5714;
const FPS: f64 = 60.0;

fn main() -> Result<()> {
    let demo = std::env::args().any(|a| a == "--demo");
    let mut server = stack::server_app(Stack::Renet2, 10.0, 12);
    server
        .add_observer(connected)
        .add_observer(disconnected)
        .add_systems(Last, print_commands);
    stack::start_server(Stack::Renet2, &mut server, PORT)?;
    println!("serving the line on 127.0.0.1:{PORT}");
    if !demo {
        loop {
            run_for(&mut [&mut server], FPS, Duration::from_secs(1));
        }
    }
    script(&mut server)
}

/// The line time, for log lines.
fn now(world: &mut World) -> String {
    let mut clock = world.query::<&SimClock>();
    let seconds = clock.iter(world).next().map_or(0.0, |c| c.seconds);
    format!("{:02}:{:04.1}", (seconds / 60.0) as u32, seconds % 60.0)
}

fn connected(
    add: On<Add<Operator>>,
    operators: Query<&Operator>,
    mut commands: Commands,
) {
    let who = operators.get(add.entity).expect("just added").clone();
    commands.queue(move |world: &mut World| {
        println!("{}  {} connected as {:?}", now(world), who.name, who.role);
    });
}

fn disconnected(
    remove: On<Remove<Operator>>,
    operators: Query<&Operator>,
    mut commands: Commands,
) {
    let who = operators.get(remove.entity).expect("still there").clone();
    commands.queue(move |world: &mut World| {
        let mut control = world.query::<&LineControl>();
        let holder = control.iter(world).next().and_then(|c| c.holder.clone());
        println!(
            "{}  {} disconnected; control: {}",
            now(world),
            who.name,
            holder.as_deref().unwrap_or("nobody")
        );
    });
}

/// Prints the commands the server handled since the last frame.
fn print_commands(log: Res<CommandLog>, mut printed: Local<usize>) {
    for entry in &log.0[*printed..] {
        let outcome = match &entry.outcome {
            Outcome::Applied => "applied".to_string(),
            Outcome::Rejected(reason) => format!("rejected: {reason}"),
        };
        let at = format!(
            "{:02}:{:04.1}",
            (entry.at_s / 60.0) as u32,
            entry.at_s % 60.0
        );
        println!("{at}  {:<5} {:<28} {outcome}", entry.who, entry.what);
    }
    *printed = log.0.len();
}

/// Which client (1 to 3) sends which command; the command may name the
/// Mill, by the client's own entity for it.
type Step = (usize, fn(Entity) -> LineCommand);

// ANCHOR: script
/// A viewer, an operator and an engineer, each a complete client app.
fn script(server: &mut App) -> Result<()> {
    let address = SocketAddr::new(Ipv4Addr::LOCALHOST.into(), PORT);
    let people = [
        ("Vera", Role::Viewer),
        ("Omar", Role::Operator),
        ("Erin", Role::Engineer),
    ];
    let mut clients = Vec::new();
    for (id, (name, role)) in people.into_iter().enumerate() {
        let mut client = stack::client_app(Stack::Renet2, 10.0);
        let who = Operator {
            name: name.into(),
            role,
        };
        stack::connect(
            Stack::Renet2,
            &mut client,
            address,
            address,
            id as u64 + 1,
            &who,
        )?;
        clients.push(client);
    }
    let [vera, omar, erin] = &mut clients[..] else {
        unreachable!()
    };
    let mut apps = [server, vera, omar, erin];
    // Wait until every client mirrors the line.
    run_together(&mut apps, FPS, Duration::from_secs(10), |apps| {
        apps[1..].iter_mut().all(|app| {
            let world = app.world_mut();
            world.query::<&Station>().iter(world).count() == STATIONS.len()
        })
    });
    let mill = |app: &mut App| {
        let world = app.world_mut();
        let mut stations = world.query::<(Entity, &Station)>();
        stations
            .iter(world)
            .find(|(_, station)| station.name == "Mill")
            .map(|(entity, _)| entity)
            .expect("the Mill is mirrored")
    };
    let steps: [Step; 8] = [
        (1, |_| LineCommand::Pause),
        (2, |_| LineCommand::Pause),
        (2, |_| LineCommand::TakeControl),
        (3, |_| LineCommand::TakeControl),
        (2, |_| LineCommand::SetSpeed(4.0)),
        (2, |mill| LineCommand::SetCycleTime {
            station: mill,
            seconds: 5.0,
        }),
        (3, |_| LineCommand::TakeControl),
        (3, |mill| LineCommand::SetCycleTime {
            station: mill,
            seconds: 5.0,
        }),
    ];
    for (index, (client, command)) in steps.into_iter().enumerate() {
        // The operator leaves before the engineer's second attempt.
        if index == 6 {
            apps[2]
                .world_mut()
                .resource_mut::<RenetClient>()
                .disconnect();
            run_for(&mut apps, FPS, Duration::from_millis(500));
        }
        // Each client names the Mill by its own entity.
        let mill = mill(apps[client]);
        apps[client].world_mut().write_message(Issue(command(mill)));
        run_together(&mut apps, FPS, Duration::from_secs(3), |apps| {
            apps[client].world().resource::<Desk>().pending() == 0
        });
        run_for(&mut apps, FPS, Duration::from_millis(300));
    }
    // What the viewer sees at the end.
    let world = apps[1].world_mut();
    let (control, speed) = world
        .query::<(&LineControl, &SimSpeed)>()
        .iter(world)
        .map(|(c, s)| (c.holder.clone(), s.0))
        .next()
        .expect("the line is mirrored");
    let mill_cycle = world
        .query::<&Station>()
        .iter(world)
        .find(|s| s.name == "Mill")
        .map(|s| s.cycle_s);
    println!(
        "Vera sees: control {}, speed {speed}x, Mill cycle {:?} s",
        control.as_deref().unwrap_or("nobody"),
        mill_cycle.unwrap_or_default()
    );
    Ok(())
}
// ANCHOR_END: script
