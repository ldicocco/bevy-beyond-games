// harness: headless timeout=60
//! A first mirror: the line's authority and one viewer, in one process,
//! over Replicon and renet2 on localhost.
//!
//! Prints the same entities on both sides: their ids differ, and every
//! reference between them (the stations' relationship to the line, the part
//! in a station's slot, the parts in a conveyor's queue) points at the
//! client's own entities. Then it follows the clock on the client, frame by
//! frame: the client runs no simulation, so its world changes only when an
//! update arrives.
//!
//! Run with: `cargo run -p ch15-multi-user --example ch15_mirror`

use std::net::{Ipv4Addr, SocketAddr};
use std::time::Duration;

use bevy::prelude::*;
use bevy_replicon::prelude::*;
use bevy_replicon::shared::server_entity_map::ServerEntityMap;
use ch15_multi_user::commands::{Operator, Role};
use ch15_multi_user::local::{run_for, run_together};
use ch15_multi_user::model::*;
use ch15_multi_user::stack::{self, Stack};

const PORT: u16 = 5713;

fn main() -> Result<()> {
    let address = SocketAddr::new(Ipv4Addr::LOCALHOST.into(), PORT);
    let mut server = stack::server_app(Stack::Renet2, 10.0, 12);
    stack::start_server(Stack::Renet2, &mut server, PORT)?;
    let mut client = stack::client_app(Stack::Renet2, 10.0);
    let vera = Operator {
        name: "Vera".into(),
        role: Role::Viewer,
    };
    stack::connect(Stack::Renet2, &mut client, address, address, 1, &vera)?;
    let connected = run_together(
        &mut [&mut server, &mut client],
        60.0,
        Duration::from_secs(5),
        |apps| {
            let world = apps[1].world_mut();
            world.query::<&Station>().iter(world).count() == STATIONS.len()
        },
    );
    println!(
        "the client mirrors the line after {:.2} s",
        connected.as_secs_f64()
    );
    // Let parts appear in slots and on conveyors.
    run_for(
        &mut [&mut server, &mut client],
        60.0,
        Duration::from_secs(6),
    );

    // ANCHOR: ids
    let map = client
        .world()
        .resource::<ServerEntityMap>()
        .to_client()
        .clone();
    let client_of = |server_entity: Entity| map.get(&server_entity).copied();
    println!("\n{:<18}{:>10}{:>10}", "entity", "server", "client");
    let world = server.world_mut();
    let mut named: Vec<(String, Entity)> = Vec::new();
    for (entity, line) in world.query::<(Entity, &Line)>().iter(world) {
        named.push((line.name.clone(), entity));
    }
    let mut stations: Vec<_> =
        world.query::<(Entity, &Station)>().iter(world).collect();
    stations.sort_by_key(|(_, s)| s.index);
    for (entity, station) in stations {
        named.push((station.name.clone(), entity));
    }
    for (name, entity) in &named {
        let mirrored = client_of(*entity).map_or("-".into(), |e| e.to_string());
        println!("{name:<18}{:>10}{mirrored:>10}", entity.to_string());
    }
    // ANCHOR_END: ids

    // ANCHOR: references
    println!();
    let line = |world: &mut World| -> Vec<Entity> {
        let mut lines = world.query::<&Stations>();
        lines
            .iter(world)
            .next()
            .map(|s| s.entities().to_vec())
            .unwrap_or_default()
    };
    println!("server: Line 1's Stations {:?}", line(server.world_mut()));
    println!("client: Line 1's Stations {:?}", line(client.world_mut()));
    for (side, app) in [("server", &mut server), ("client", &mut client)] {
        let world = app.world_mut();
        let serials: Vec<(Entity, u32)> = world
            .query::<(Entity, &Part)>()
            .iter(world)
            .map(|(e, p)| (e, p.serial))
            .collect();
        let serial = |e: Entity| serials.iter().find(|(p, _)| *p == e).map(|(_, s)| *s);
        let mut slots: Vec<_> =
            world.query::<(&Station, &WorkSlot)>().iter(world).collect();
        slots.sort_by_key(|(s, _)| s.index);
        let in_slots: Vec<String> = slots
            .iter()
            .filter_map(|(s, slot)| {
                slot.part
                    .map(|p| format!("{} {p} (#{})", s.name, serial(p).unwrap_or(0)))
            })
            .collect();
        println!("{side}: in stations {}", in_slots.join(", "));
        let mut loads: Vec<_> = world.query::<&Load>().iter(world).collect();
        loads.sort_by_key(|load| load.parts.len());
        for load in loads.iter().filter(|load| !load.parts.is_empty()) {
            let parts: Vec<String> = load
                .parts
                .iter()
                .map(|c| format!("{} (#{})", c.part, serial(c.part).unwrap_or(0)))
                .collect();
            println!("{side}: on a conveyor {}", parts.join(", "));
        }
    }
    // ANCHOR_END: references

    // ANCHOR: clock
    println!("\nthe clock on the client, frame by frame:");
    let mut values = Vec::new();
    for _ in 0..14 {
        run_for(
            &mut [&mut server, &mut client],
            60.0,
            Duration::from_millis(16),
        );
        let world = client.world_mut();
        let clock = world
            .query_filtered::<&SimClock, With<Remote>>()
            .iter(world)
            .next()
            .map(|c| c.seconds);
        values.push(format!("{:.3}", clock.unwrap_or_default()));
    }
    println!("{}", values.join(" "));
    let world = client.world_mut();
    let remote = world
        .query_filtered::<(), With<Remote>>()
        .iter(world)
        .count();
    println!("entities marked Remote on the client: {remote}");
    // ANCHOR_END: clock
    Ok(())
}
