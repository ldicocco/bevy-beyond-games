// harness: headless
//! A TCP telemetry server that feeds sensor readings into the ECS.
//!
//! A `std::net::TcpListener` on 127.0.0.1 (OS-assigned port) runs on its own
//! thread. Three simulated sensors (also threads) connect to it and send JSON
//! lines. One reader thread per connection parses the lines and pushes them into
//! a *bounded* crossbeam channel. Inside Bevy, a system drains the channel (with a
//! per-frame budget) and turns the readings into messages; another system keeps
//! per-sensor statistics. After all expected readings have arrived, the app exits
//! and an exclusive system shuts the network threads down in an orderly way.
//!
//! Files: `main.rs` (the ECS side) and `net.rs` (the threads).
//!
//! Demonstrates: bridging blocking threads and the ECS with channels, bounded
//! channels and backpressure, external input as messages, graceful shutdown.
//!
//! Run with: `cargo run --example ch13_tcp_telemetry`

use std::collections::HashMap;
use std::net::TcpListener;
use std::sync::atomic::Ordering;
use std::time::Duration;

use bevy::app::ScheduleRunnerPlugin;
use bevy::diagnostic::FrameCount;
use bevy::ecs::schedule::common_conditions::on_message;
use bevy::prelude::*;
use crossbeam_channel::Receiver;

mod net;
use net::{NetEvent, READINGS_PER_SENSOR, SENSOR_COUNT, SensorFleet, TelemetryServer};

/// One line is corrupted on purpose, so one reading never arrives.
const EXPECTED_READINGS: u64 = SENSOR_COUNT * READINGS_PER_SENSOR as u64 - 1;
/// The ECS takes at most this many events per frame from the channel.
const MAX_EVENTS_PER_FRAME: usize = 20;

// ANCHOR: ecs_types
/// The ECS end of the channel.
#[derive(Resource)]
struct TelemetryInbox(Receiver<NetEvent>);

/// A reading that made it into the ECS, addressed to its sensor entity.
#[derive(Message)]
struct ReadingReceived {
    sensor: Entity,
    seq: u32,
    value: f64,
}

/// A line that could not be parsed, addressed to the sensor that sent it.
#[derive(Message)]
struct MalformedLine {
    sensor: Entity,
}

#[derive(Component)]
struct Sensor {
    unit: String,
    limit: f64,
}

/// Running statistics (Welford's algorithm: numerically stable, O(1) memory).
#[derive(Component, Default)]
struct SensorStats {
    count: u64,
    mean: f64,
    m2: f64,
    min: f64,
    max: f64,
    over_limit: u64,
    gaps: u64,
    next_seq: u32,
    malformed: u64,
}

/// Maps sensor names (from the wire) to entities.
#[derive(Resource, Default)]
struct SensorIndex(HashMap<String, Entity>);

#[derive(Resource, Default)]
struct TelemetryTotals {
    readings: u64,
}
// ANCHOR_END: ecs_types

// ANCHOR: main
fn main() -> AppExit {
    // Port 0 asks the operating system for any free port.
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind telemetry port");
    let address = listener.local_addr().expect("local address");
    println!("telemetry server listening on 127.0.0.1 (OS-assigned port)");

    let (server, receiver) = TelemetryServer::start(listener);
    let fleet = SensorFleet::start(address);

    App::new()
        .add_plugins(
            MinimalPlugins
                .set(ScheduleRunnerPlugin::run_loop(Duration::from_millis(5))),
        )
        .add_message::<ReadingReceived>()
        .add_message::<MalformedLine>()
        .insert_resource(server)
        .insert_resource(TelemetryInbox(receiver))
        .insert_resource(fleet)
        .init_resource::<SensorIndex>()
        .init_resource::<TelemetryTotals>()
        .add_systems(PreUpdate, drain_inbox)
        .add_systems(Update, (aggregate_readings, stop_after_quota).chain())
        .add_systems(Last, shutdown_network.run_if(on_message::<AppExit>))
        .run()
}
// ANCHOR_END: main

// ANCHOR: drain
/// Moves events from the channel into the ECS, at most a fixed number per frame.
fn drain_inbox(
    mut commands: Commands,
    inbox: Res<TelemetryInbox>,
    mut index: ResMut<SensorIndex>,
    mut readings: MessageWriter<ReadingReceived>,
    mut malformed: MessageWriter<MalformedLine>,
) {
    for event in inbox.0.try_iter().take(MAX_EVENTS_PER_FRAME) {
        match event {
            NetEvent::SensorOnline {
                sensor,
                unit,
                limit,
            } => {
                let entity = commands
                    .spawn((
                        Name::new(sensor.clone()),
                        Sensor { unit, limit },
                        SensorStats::default(),
                    ))
                    .id();
                // The entity id is valid right away, even though the entity
                // itself only appears when the commands are applied.
                index.0.insert(sensor, entity);
            }
            NetEvent::Reading { sensor, seq, value } => {
                if let Some(&entity) = index.0.get(&sensor) {
                    readings.write(ReadingReceived {
                        sensor: entity,
                        seq,
                        value,
                    });
                }
            }
            NetEvent::Malformed { sensor, error } => {
                println!("malformed line from {sensor}: {error}");
                if let Some(&entity) = index.0.get(&sensor) {
                    malformed.write(MalformedLine { sensor: entity });
                }
            }
        }
    }
}
// ANCHOR_END: drain

// ANCHOR: aggregate
fn aggregate_readings(
    mut readings: MessageReader<ReadingReceived>,
    mut malformed: MessageReader<MalformedLine>,
    mut sensors: Query<(&Sensor, &mut SensorStats)>,
    mut totals: ResMut<TelemetryTotals>,
) {
    for line in malformed.read() {
        if let Ok((_, mut stats)) = sensors.get_mut(line.sensor) {
            stats.malformed += 1;
        }
    }
    for reading in readings.read() {
        let Ok((sensor, mut stats)) = sensors.get_mut(reading.sensor) else {
            continue;
        };
        // Readings skipped before this one (none if it is a repeat or late).
        stats.gaps += u64::from(reading.seq.saturating_sub(stats.next_seq));
        stats.next_seq = stats.next_seq.max(reading.seq + 1);
        if stats.count == 0 {
            (stats.min, stats.max) = (reading.value, reading.value);
        }
        stats.count += 1;
        let delta = reading.value - stats.mean;
        stats.mean += delta / stats.count as f64;
        stats.m2 += delta * (reading.value - stats.mean);
        stats.min = stats.min.min(reading.value);
        stats.max = stats.max.max(reading.value);
        if reading.value > sensor.limit {
            stats.over_limit += 1;
        }
        totals.readings += 1;
    }
}
// ANCHOR_END: aggregate

fn stop_after_quota(
    totals: Res<TelemetryTotals>,
    sensors: Query<(&Name, &Sensor, &SensorStats)>,
    server: Res<TelemetryServer>,
    frame: Res<FrameCount>,
    mut exit: MessageWriter<AppExit>,
) {
    if totals.readings < EXPECTED_READINGS {
        return;
    }
    let mut rows: Vec<_> = sensors.iter().collect();
    rows.sort_by_key(|&(name, _, _)| name);
    println!("received {} readings; per-sensor summary:", totals.readings);
    println!(
        "{:<20} {:>4} {:>8} {:>5} {:>7} {:>7} {:>4} {:>4} {:>4}",
        "sensor", "n", "mean", "std", "min", "max", ">lim", "gaps", "bad"
    );
    for (name, sensor, s) in rows {
        let std_dev = (s.m2 / (s.count.max(2) - 1) as f64).sqrt();
        println!(
            "{:<20} {:>4} {:>8.2} {:>5.2} {:>7.2} {:>7.2} {:>4} {:>4} {:>4}  {}",
            name.as_str(),
            s.count,
            s.mean,
            std_dev,
            s.min,
            s.max,
            s.over_limit,
            s.gaps,
            s.malformed,
            sensor.unit
        );
    }
    println!(
        "timing (varies per run): {} frames, readers waited on a full channel {} times",
        frame.0,
        server.full_channel_waits.load(Ordering::Relaxed)
    );
    exit.write(AppExit::Success);
}

// ANCHOR: shutdown
/// Runs once, in `Last`, in the frame in which `AppExit` was written.
fn shutdown_network(world: &mut World) {
    // 1. Drop the receiving end first: a reader blocked on a full channel
    //    wakes up with an error instead of waiting forever.
    world.remove_resource::<TelemetryInbox>();
    // 2. and 3. Stop accepting, unblock the readers, join all threads.
    let readers = world
        .remove_resource::<TelemetryServer>()
        .map_or(0, TelemetryServer::shutdown);
    let sensors = world
        .remove_resource::<SensorFleet>()
        .map_or(0, SensorFleet::join);
    println!(
        "shutdown complete: acceptor, {readers} reader and {sensors} sensor \
         threads joined"
    );
}
// ANCHOR_END: shutdown

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn readings_are_aggregated_per_sensor() {
        let mut app = App::new();
        app.add_message::<ReadingReceived>()
            .add_message::<MalformedLine>()
            .init_resource::<TelemetryTotals>()
            .add_systems(Update, aggregate_readings);
        let sensor = Sensor {
            unit: "degC".into(),
            limit: 5.0,
        };
        let sensor = app.world_mut().spawn((sensor, SensorStats::default())).id();
        // Reading 2 never arrives; one line could not be parsed.
        for (seq, value) in [(0, 2.0), (1, 4.0), (3, 6.0), (4, 8.0)] {
            let reading = ReadingReceived { sensor, seq, value };
            app.world_mut().write_message(reading);
        }
        app.world_mut().write_message(MalformedLine { sensor });

        app.update();

        let s = app.world().get::<SensorStats>(sensor).unwrap();
        assert_eq!((s.count, s.mean, s.min, s.max), (4, 5.0, 2.0, 8.0));
        // Welford's sum of squared deviations: 9 + 1 + 1 + 9.
        assert_eq!(s.m2, 20.0);
        assert_eq!(
            (s.over_limit, s.gaps, s.next_seq, s.malformed),
            (2, 1, 5, 1)
        );
        assert_eq!(app.world().resource::<TelemetryTotals>().readings, 4);
    }

    #[test]
    fn a_repeated_or_late_reading_is_not_a_gap() {
        let mut app = App::new();
        app.add_message::<ReadingReceived>()
            .add_message::<MalformedLine>()
            .init_resource::<TelemetryTotals>()
            .add_systems(Update, aggregate_readings);
        let sensor = Sensor {
            unit: "mm/s".into(),
            limit: 5.0,
        };
        let sensor = app.world_mut().spawn((sensor, SensorStats::default())).id();
        for seq in [0, 1, 1, 0, 2] {
            let reading = ReadingReceived {
                sensor,
                seq,
                value: 1.0,
            };
            app.world_mut().write_message(reading);
        }

        app.update();

        let s = app.world().get::<SensorStats>(sensor).unwrap();
        assert_eq!((s.count, s.gaps, s.next_seq), (5, 0, 3));
    }

    #[test]
    fn the_inbox_is_drained_with_a_budget_per_frame() {
        let (sender, receiver) = crossbeam_channel::unbounded();
        let mut app = App::new();
        app.add_message::<ReadingReceived>()
            .add_message::<MalformedLine>()
            .insert_resource(TelemetryInbox(receiver))
            .init_resource::<SensorIndex>()
            .add_systems(PreUpdate, drain_inbox);
        let reading = |sensor: &str, seq| NetEvent::Reading {
            sensor: sensor.into(),
            seq,
            value: 180.0,
        };
        let hello = NetEvent::SensorOnline {
            sensor: "oven".into(),
            unit: "degC".into(),
            limit: 183.0,
        };
        sender.send(hello).unwrap();
        // A reading from a sensor that never said hello is dropped.
        sender.send(reading("ghost", 0)).unwrap();
        for seq in 0..30 {
            sender.send(reading("oven", seq)).unwrap();
        }
        let error = "EOF while parsing".into();
        let malformed = NetEvent::Malformed {
            sensor: "oven".into(),
            error,
        };
        sender.send(malformed).unwrap();

        let world = app.world();
        let mut readings = world.resource::<Messages<ReadingReceived>>().get_cursor();
        let mut malformed = world.resource::<Messages<MalformedLine>>().get_cursor();
        let (mut per_frame, mut addressed) = (Vec::new(), Vec::new());
        for _ in 0..3 {
            app.update();
            let world = app.world();
            let before = addressed.len();
            let new = readings.read(world.resource::<Messages<ReadingReceived>>());
            addressed.extend(new.map(|reading| reading.sensor));
            let bad = malformed.read(world.resource::<Messages<MalformedLine>>());
            per_frame.push((addressed.len() - before, bad.count()));
        }
        // 20 events in the first frame: the hello, the stray reading and 18
        // readings. Then the other 12 readings and the malformed line.
        assert_eq!(per_frame, [(18, 0), (12, 1), (0, 0)]);

        let world = app.world();
        let oven = world.resource::<SensorIndex>().0["oven"];
        assert!(addressed.iter().all(|&sensor| sensor == oven));
        assert_eq!(world.get::<Name>(oven).unwrap().as_str(), "oven");
        assert_eq!(world.get::<Sensor>(oven).unwrap().limit, 183.0);
    }
}
