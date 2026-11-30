//! The trial behind decision 4: the same line, the same clients and the same
//! commands over the three stacks of `stack.rs`, measured the same way.
//!
//! Every client talks to the server through a `Relay`, which counts the
//! bytes on the wire.

use std::net::{Ipv4Addr, SocketAddr};
use std::time::Duration;

use bevy::prelude::*;
use bevy_replicon::prelude::*;

use crate::commands::*;
use crate::desk::*;
use crate::local::*;
use crate::model::*;
use crate::relay::{Relay, Traffic};
use crate::stack::*;

// ANCHOR: probe
/// What a client measures about itself.
#[derive(Resource, Default, Debug)]
pub struct Probe {
    /// Frames in which a new clock value arrived: one per replication
    /// update that reached this client, up to one per frame.
    pub clock_updates: u32,
    /// Replies that arrived while the client's world did not yet show
    /// their effect.
    pub early_replies: u32,
}

pub fn probe(
    clock: Query<(), (Changed<SimClock>, With<Remote>)>,
    mut replies: MessageReader<CommandReply>,
    line: Query<&RunState, With<Remote>>,
    desk: Res<Desk>,
    mut probe: ResMut<Probe>,
) {
    if !clock.is_empty() {
        probe.clock_updates += 1;
    }
    for reply in replies.read() {
        // The trial's pauses and resumes: an applied pause should find the
        // line paused, an applied resume running.
        let Some(entry) = desk.entries.iter().find(|entry| entry.id == reply.id) else {
            continue;
        };
        let expected = match entry.what.as_str() {
            "pause" => RunState::Paused,
            "resume" => RunState::Running,
            _ => continue,
        };
        if reply.outcome == Outcome::Applied
            && line.iter().next().is_some_and(|state| *state != expected)
        {
            probe.early_replies += 1;
        }
    }
}
// ANCHOR_END: probe

/// Whether every part a client's model refers to exists on that client:
/// the entity mapping reached through the slots and the conveyor queues.
pub fn mapping_holds(world: &mut World) -> (bool, usize) {
    let mut parts = world.query_filtered::<Entity, With<Part>>();
    let known: Vec<Entity> = parts.iter(world).collect();
    let mut referenced = Vec::new();
    let mut slots = world.query::<&WorkSlot>();
    referenced.extend(slots.iter(world).filter_map(|slot| slot.part));
    let mut loads = world.query::<&Load>();
    for load in loads.iter(world) {
        referenced.extend(load.parts.iter().map(|carried| carried.part));
    }
    let holds = referenced.iter().all(|part| known.contains(part));
    (holds, referenced.len())
}

/// The results of one stack.
#[derive(Debug, Default, Clone)]
pub struct Results {
    pub connected_after: Duration,
    pub updates_per_s: [f64; 2],
    pub down_bytes_per_s: [f64; 2],
    pub up_bytes_per_s: [f64; 2],
    pub down_packets_per_s: [f64; 2],
    pub up_packets_per_s: [f64; 2],
    pub replication_bytes_per_s: [f64; 2],
    pub reply_after: Option<Duration>,
    pub early_replies: Option<(u32, u32)>,
    pub mapping: (bool, usize),
    pub viewer_pause: Option<Outcome>,
}

const FPS: f64 = 60.0;

fn client_has_line(app: &mut App) -> bool {
    let world = app.world_mut();
    let mut stations = world.query::<&Station>();
    stations.iter(world).count() == STATIONS.len()
}

/// Runs the trial for one stack: a viewer through a relay, an operator
/// directly, the line at speed 1 and then 10.
pub fn run(
    stack: Stack,
    port: u16,
    window: Duration,
    commands: u32,
) -> Result<Results> {
    let rate_hz = 10.0;
    let server_addr = SocketAddr::new(Ipv4Addr::LOCALHOST.into(), port);
    let mut server = server_app(stack, rate_hz, 42);
    start_server(stack, &mut server, port)?;
    let relay = Relay::start(server_addr)?;
    let mut viewer = client_app(stack, rate_hz);
    let viewer_id = Operator {
        name: "Vera".into(),
        role: Role::Viewer,
    };
    connect(stack, &mut viewer, server_addr, relay.addr, 1, &viewer_id)?;
    let mut operator = client_app(stack, rate_hz);
    let operator_id = Operator {
        name: "Omar".into(),
        role: Role::Operator,
    };
    connect(
        stack,
        &mut operator,
        server_addr,
        server_addr,
        2,
        &operator_id,
    )?;

    let mut results = Results {
        connected_after: run_together(
            &mut [&mut server, &mut viewer, &mut operator],
            FPS,
            Duration::from_secs(10),
            |apps| client_has_line(apps[1]) && client_has_line(apps[2]),
        ),
        ..default()
    };
    run_for(
        &mut [&mut server, &mut viewer, &mut operator],
        FPS,
        Duration::from_secs(1),
    );

    // ANCHOR: windows
    for (index, speed) in [1.0, 10.0].into_iter().enumerate() {
        set_speed(&mut server, speed);
        run_for(
            &mut [&mut server, &mut viewer, &mut operator],
            FPS,
            Duration::from_secs(1),
        );
        let traffic_before = relay.traffic();
        let updates_before = viewer.world().resource::<Probe>().clock_updates;
        let bytes_before = replication_bytes(&viewer);
        run_for(&mut [&mut server, &mut viewer, &mut operator], FPS, window);
        let seconds = window.as_secs_f64();
        let traffic: Traffic = relay.traffic().since(&traffic_before);
        let updates = viewer.world().resource::<Probe>().clock_updates - updates_before;
        results.updates_per_s[index] = f64::from(updates) / seconds;
        results.down_bytes_per_s[index] = traffic.down_wire() as f64 / seconds;
        results.up_bytes_per_s[index] = traffic.up_wire() as f64 / seconds;
        results.down_packets_per_s[index] = traffic.down_packets as f64 / seconds;
        results.up_packets_per_s[index] = traffic.up_packets as f64 / seconds;
        results.replication_bytes_per_s[index] =
            (replication_bytes(&viewer) - bytes_before) as f64 / seconds;
    }
    // ANCHOR_END: windows
    set_speed(&mut server, 1.0);
    results.mapping = mapping_holds(viewer.world_mut());

    if stack.has_identity() {
        // The viewer tries to pause.
        viewer.world_mut().write_message(Issue(LineCommand::Pause));
        run_together(
            &mut [&mut server, &mut viewer, &mut operator],
            FPS,
            Duration::from_secs(3),
            |apps| apps[1].world().resource::<Desk>().pending() == 0,
        );
        results.viewer_pause =
            viewer
                .world()
                .resource::<Desk>()
                .entries
                .last()
                .map(|entry| match &entry.state {
                    DeskState::Applied { .. } => Outcome::Applied,
                    DeskState::Rejected { reason } => Outcome::Rejected(reason.clone()),
                    DeskState::Pending => Outcome::Rejected("no reply".into()),
                });
        // The operator takes control, then pauses and resumes in turn, one
        // command at a time, waiting for each reply.
        let issue = |command: LineCommand, apps: &mut [&mut App]| {
            apps[2].world_mut().write_message(Issue(command));
            run_together(apps, FPS, Duration::from_secs(3), |apps| {
                apps[2].world().resource::<Desk>().pending() == 0
            });
            // Let the change reach the world before the next command.
            run_for(apps, FPS, Duration::from_millis(250));
        };
        let apps = &mut [&mut server, &mut viewer, &mut operator];
        issue(LineCommand::TakeControl, apps);
        for index in 0..commands {
            let command = if index % 2 == 0 {
                LineCommand::Pause
            } else {
                LineCommand::Resume
            };
            issue(command, apps);
        }
        let desk = operator.world().resource::<Desk>();
        let mut times: Vec<Duration> = desk
            .entries
            .iter()
            .filter_map(|entry| match entry.state {
                DeskState::Applied { after } => Some(after),
                _ => None,
            })
            .collect();
        times.sort();
        results.reply_after = times.get(times.len() / 2).copied();
        results.early_replies =
            Some((operator.world().resource::<Probe>().early_replies, commands));
    }
    Ok(results)
}

fn set_speed(server: &mut App, speed: f32) {
    let world = server.world_mut();
    let mut line = world.query_filtered::<&mut SimSpeed, With<Line>>();
    for mut value in line.iter_mut(world) {
        value.0 = speed;
    }
}

fn replication_bytes(app: &App) -> usize {
    app.world()
        .get_resource::<ClientReplicationStats>()
        .map_or(0, |stats| stats.bytes)
}
