// harness: headless
//! An alarm system for a production line, built from messages, events and observers.
//!
//! Sensors publish readings as buffered messages. A threshold checker turns
//! dangerous readings into `AlarmRaised` entity events targeted at the machine.
//! Observers on the machine record the alarm; critical alarms propagate up the
//! `ChildOf` hierarchy to the line, whose observer stops the line. Lifecycle
//! observers keep an index of active alarms, and a component hook announces
//! cleared alarms with a message.
//!
//! Demonstrates: `Message`, `MessageWriter`/`MessageMutator`/`MessageReader`,
//! message lifetime, `EntityEvent` with propagation, global and entity
//! observers, observer run conditions, `On<Add<T>>`/`On<Remove<T>>`, and a
//! component hook writing a message.
//!
//! Run with: `cargo run --example ch07_alarm_system`

use std::{collections::BTreeSet, time::Duration};

use bevy::{
    ecs::{lifecycle::HookContext, world::DeferredWorld},
    prelude::*,
    time::TimeUpdateStrategy,
};

/// Each update is one tick; the clock advances 100 ms per tick.
const TICK: Duration = Duration::from_millis(100);
const LAST_TICK: u32 = 60;

// ANCHOR: messages
/// A raw temperature sample. Many per tick: a good fit for a message.
#[derive(Message, Clone, Copy)]
struct SensorReading {
    machine: Entity,
    celsius: f32,
}

/// Written by a component hook when an alarm disappears.
#[derive(Message)]
struct AlarmCleared {
    machine: Entity,
}
// ANCHOR_END: messages

// ANCHOR: event
#[derive(Clone, Copy, Debug, PartialEq, PartialOrd)]
enum Severity {
    Warning,
    Critical,
}

/// Raised on a machine. With `propagate`, observers can let it bubble up the
/// `ChildOf` hierarchy (machine -> line).
#[derive(EntityEvent, Clone)]
#[entity_event(propagate)]
struct AlarmRaised {
    entity: Entity,
    severity: Severity,
    celsius: f32,
}
// ANCHOR_END: event

// ANCHOR: components
#[derive(Component)]
struct Line;

#[derive(Component)]
struct Machine {
    /// Calibration error of the machine's sensor, removed by `MessageMutator`.
    sensor_offset: f32,
    warn_above: f32,
    trip_above: f32,
}

/// Present while a machine has an unresolved alarm. The hook fires when the
/// component goes away, however that happens (remove, despawn, ...).
#[derive(Component)]
#[component(on_remove = announce_cleared)]
struct ActiveAlarm {
    severity: Severity,
}

/// Present while the line is stopped.
#[derive(Component)]
struct LineStopped;
// ANCHOR_END: components

// ANCHOR: resources
/// Index of machines with an active alarm, maintained by lifecycle observers.
#[derive(Resource, Default)]
struct ActiveAlarmIndex(BTreeSet<Entity>);

#[derive(Resource)]
struct PagingPolicy {
    enabled: bool,
}

#[derive(Resource, Default)]
struct TickCount(u32);

#[derive(Resource, Default)]
struct HistorianStats {
    written: u32,
    seen: u32,
}
// ANCHOR_END: resources

// ANCHOR: main
fn main() {
    App::new()
        .add_plugins(MinimalPlugins)
        .insert_resource(TimeUpdateStrategy::ManualDuration(TICK))
        .add_message::<SensorReading>()
        .add_message::<AlarmCleared>()
        .init_resource::<ActiveAlarmIndex>()
        .init_resource::<TickCount>()
        .init_resource::<HistorianStats>()
        .insert_resource(PagingPolicy { enabled: true })
        // Global observers: they run for every `AlarmRaised`, wherever it is.
        .add_observer(audit_log)
        .add_observer(page_engineer.run_if(|policy: Res<PagingPolicy>| policy.enabled))
        // Lifecycle observers for the alarm index.
        .add_observer(index_alarm)
        .add_observer(unindex_alarm)
        .add_systems(Startup, spawn_line)
        .add_systems(
            Update,
            (
                sample_sensors,
                correct_offsets,
                check_thresholds,
                report_cleared,
                restart_line,
                slow_historian.run_if(|tick: Res<TickCount>| tick.0.is_multiple_of(4)),
                stop_after_last_tick,
            )
                .chain(),
        )
        .run();
}
// ANCHOR_END: main

// ANCHOR: spawn
fn spawn_line(mut commands: Commands) {
    let line = commands
        .spawn((Name::new("line-1"), Line))
        .observe(stop_line)
        .id();
    let machines = [
        ("press", -1.5, 46.0, 60.0),
        ("welder", 0.0, 80.0, 95.0),
        ("oven", 0.0, 200.0, 230.0),
    ];
    for (name, sensor_offset, warn_above, trip_above) in machines {
        commands
            .spawn((
                Name::new(name),
                Machine {
                    sensor_offset,
                    warn_above,
                    trip_above,
                },
                ChildOf(line),
            ))
            // An entity observer: runs only for events targeting this machine.
            .observe(record_alarm);
    }
}
// ANCHOR_END: spawn

// ANCHOR: sample
/// Simulated process temperatures. The welder overheats around tick 20-38;
/// the oven has a short excursion around tick 45.
fn true_temperature(machine: &str, tick: u32) -> f32 {
    let t = tick as f32;
    match machine {
        "press" => 45.0,
        "welder" if (10..30).contains(&tick) => 60.0 + (t - 10.0) * 2.0,
        "welder" if tick >= 30 => (100.0 - (t - 30.0) * 3.0).max(60.0),
        "welder" => 60.0,
        "oven" if (44..48).contains(&tick) => 205.0,
        _ => 180.0,
    }
}

fn sample_sensors(
    mut tick: ResMut<TickCount>,
    machines: Query<(Entity, &Name, &Machine)>,
    mut readings: MessageWriter<SensorReading>,
    mut stats: ResMut<HistorianStats>,
) {
    tick.0 += 1;
    for (entity, name, machine) in &machines {
        // The sensor reports the true value plus its calibration error.
        let celsius = true_temperature(name.as_str(), tick.0) - machine.sensor_offset;
        readings.write(SensorReading {
            machine: entity,
            celsius,
        });
        stats.written += 1;
    }
}
// ANCHOR_END: sample

// ANCHOR: correct
/// Fixes the known calibration error in place, before anyone reads it.
fn correct_offsets(
    mut readings: MessageMutator<SensorReading>,
    machines: Query<&Machine>,
) {
    for reading in readings.read() {
        if let Ok(machine) = machines.get(reading.machine) {
            reading.celsius += machine.sensor_offset;
        }
    }
}
// ANCHOR_END: correct

// ANCHOR: check
/// Turns readings into alarm events (escalation) and clears recovered alarms.
fn check_thresholds(
    mut readings: MessageReader<SensorReading>,
    machines: Query<(&Machine, Option<&ActiveAlarm>)>,
    mut commands: Commands,
) {
    for reading in readings.read() {
        let Ok((machine, active)) = machines.get(reading.machine) else {
            continue;
        };
        let severity = if reading.celsius > machine.trip_above {
            Some(Severity::Critical)
        } else if reading.celsius > machine.warn_above {
            Some(Severity::Warning)
        } else {
            None
        };
        let current = active.map(|alarm| alarm.severity);
        match severity {
            // Escalation: no alarm yet, or a more severe one.
            Some(new) if current.is_none_or(|old| new > old) => {
                commands.trigger(AlarmRaised {
                    entity: reading.machine,
                    severity: new,
                    celsius: reading.celsius,
                });
            }
            // Recovered with 5 degrees of hysteresis.
            None if current.is_some() && reading.celsius < machine.warn_above - 5.0 => {
                commands.entity(reading.machine).remove::<ActiveAlarm>();
            }
            _ => {}
        }
    }
}
// ANCHOR_END: check

// ANCHOR: observers
/// Entity observer on each machine: records the alarm, and lets critical
/// alarms continue up the hierarchy.
fn record_alarm(mut event: On<AlarmRaised>, mut commands: Commands) {
    let severity = event.severity;
    commands
        .entity(event.entity)
        .insert(ActiveAlarm { severity });
    event.propagate(severity == Severity::Critical);
}

/// Entity observer on the line: only reached by propagated (critical) alarms.
fn stop_line(event: On<AlarmRaised>, names: Query<&Name>, mut commands: Commands) {
    let culprit = names
        .get(event.original_event_target())
        .map_or("?", Name::as_str);
    println!(
        "      {} STOPPED by critical alarm on {culprit}",
        names.get(event.entity).map_or("?", Name::as_str)
    );
    commands.entity(event.entity).insert(LineStopped);
}

/// Global observer. With propagation it runs once per hop: `event.entity` is
/// the current hop, `original_event_target()` the entity first targeted.
fn audit_log(event: On<AlarmRaised>, names: Query<&Name>, tick: Res<TickCount>) {
    let name = names.get(event.entity).map_or("?", Name::as_str);
    if event.entity == event.original_event_target() {
        println!(
            "[t{:02}] ALARM {:?} on {name}: {:.1} C",
            tick.0, event.severity, event.celsius
        );
    } else {
        println!("      alarm propagated to {name}");
    }
}

/// Global observer with a run condition.
fn page_engineer(event: On<AlarmRaised>, names: Query<&Name>) {
    if event.severity == Severity::Critical
        && event.entity == event.original_event_target()
    {
        let name = names.get(event.entity).map_or("?", Name::as_str);
        println!("      paging on-call engineer about {name}");
    }
}
// ANCHOR_END: observers

// ANCHOR: lifecycle
/// Runs whenever `ActiveAlarm` is added to an entity that did not have it.
fn index_alarm(
    event: On<Add<ActiveAlarm>>,
    mut index: ResMut<ActiveAlarmIndex>,
    tick: Res<TickCount>,
) {
    index.0.insert(event.entity);
    println!("[t{:02}] alarm index: {} active", tick.0, index.0.len());
}

/// Runs whenever `ActiveAlarm` is removed (or its entity despawned).
fn unindex_alarm(
    event: On<Remove<ActiveAlarm>>,
    mut index: ResMut<ActiveAlarmIndex>,
    tick: Res<TickCount>,
) {
    index.0.remove(&event.entity);
    println!("[t{:02}] alarm index: {} active", tick.0, index.0.len());
}

/// Component hook (`on_remove`), part of `ActiveAlarm` itself.
fn announce_cleared(mut world: DeferredWorld, context: HookContext) {
    world.write_message(AlarmCleared {
        machine: context.entity,
    });
}
// ANCHOR_END: lifecycle

// ANCHOR: followup
fn report_cleared(
    mut cleared: MessageReader<AlarmCleared>,
    names: Query<&Name>,
    tick: Res<TickCount>,
) {
    for message in cleared.read() {
        let name = names.get(message.machine).map_or("?", Name::as_str);
        println!("[t{:02}] alarm on {name} cleared", tick.0);
    }
}

fn restart_line(
    index: Res<ActiveAlarmIndex>,
    stopped: Query<(Entity, &Name), With<LineStopped>>,
    tick: Res<TickCount>,
    mut commands: Commands,
) {
    if !index.0.is_empty() {
        return;
    }
    for (line, name) in &stopped {
        println!("[t{:02}] {name} restarted", tick.0);
        commands.entity(line).remove::<LineStopped>();
    }
}

/// Reads only every fourth tick: it misses what the double buffer dropped.
fn slow_historian(
    mut readings: MessageReader<SensorReading>,
    mut stats: ResMut<HistorianStats>,
) {
    stats.seen += readings.read().count() as u32;
}

fn stop_after_last_tick(
    tick: Res<TickCount>,
    stats: Res<HistorianStats>,
    mut exit: MessageWriter<AppExit>,
) {
    if tick.0 == LAST_TICK {
        println!(
            "historian (reads every 4th tick) saw {} of {} readings",
            stats.seen, stats.written
        );
        exit.write(AppExit::Success);
    }
}
// ANCHOR_END: followup

#[cfg(test)]
mod tests {
    use bevy::ecs::system::RunSystemOnce;

    use super::*;

    /// The observers and the threshold check of `main`, with one line and one
    /// machine that warns above 80 C and trips above 95 C.
    fn alarm_app() -> (App, Entity, Entity) {
        let mut app = App::new();
        app.add_message::<SensorReading>()
            .add_message::<AlarmCleared>()
            .init_resource::<ActiveAlarmIndex>()
            .init_resource::<TickCount>()
            .add_observer(audit_log)
            .add_observer(index_alarm)
            .add_observer(unindex_alarm)
            .add_systems(Update, check_thresholds);
        let world = app.world_mut();
        let line = world
            .spawn((Name::new("line"), Line))
            .observe(stop_line)
            .id();
        let machine = world
            .spawn((
                Name::new("welder"),
                Machine {
                    sensor_offset: 0.0,
                    warn_above: 80.0,
                    trip_above: 95.0,
                },
                ChildOf(line),
            ))
            .observe(record_alarm)
            .id();
        (app, line, machine)
    }

    /// Feeds one reading through `check_thresholds` and its observers.
    fn read(app: &mut App, machine: Entity, celsius: f32) -> Option<Severity> {
        app.world_mut()
            .write_message(SensorReading { machine, celsius });
        app.update();
        let alarm = app.world().get::<ActiveAlarm>(machine);
        alarm.map(|alarm| alarm.severity)
    }

    #[test]
    fn alarms_escalate_and_clear_with_hysteresis() {
        let (mut app, _, machine) = alarm_app();
        assert_eq!(read(&mut app, machine, 70.0), None);
        assert_eq!(read(&mut app, machine, 85.0), Some(Severity::Warning));
        assert_eq!(read(&mut app, machine, 99.0), Some(Severity::Critical));
        // No de-escalation, and no clearing inside the 5-degree band.
        assert_eq!(read(&mut app, machine, 85.0), Some(Severity::Critical));
        assert_eq!(read(&mut app, machine, 77.0), Some(Severity::Critical));
        assert_eq!(read(&mut app, machine, 74.0), None);
    }

    #[test]
    fn only_critical_alarms_reach_and_stop_the_line() {
        let (mut app, line, machine) = alarm_app();
        read(&mut app, machine, 85.0);
        assert!(!app.world().entity(line).contains::<LineStopped>());
        read(&mut app, machine, 99.0);
        assert!(app.world().entity(line).contains::<LineStopped>());
    }

    #[test]
    fn clearing_an_alarm_updates_the_index_and_writes_a_message() {
        let (mut app, _, machine) = alarm_app();
        read(&mut app, machine, 85.0);
        let index = &app.world().resource::<ActiveAlarmIndex>().0;
        assert!(index.contains(&machine));

        app.world_mut().entity_mut(machine).remove::<ActiveAlarm>();
        assert!(app.world().resource::<ActiveAlarmIndex>().0.is_empty());
        let cleared = app.world().resource::<Messages<AlarmCleared>>();
        let machines: Vec<Entity> = cleared
            .iter_current_update_messages()
            .map(|message| message.machine)
            .collect();
        assert_eq!(machines, [machine]);
    }

    #[test]
    fn known_sensor_offsets_are_corrected_in_place() {
        let mut world = World::new();
        world.init_resource::<Messages<SensorReading>>();
        let press = world
            .spawn(Machine {
                sensor_offset: -1.5,
                warn_above: 46.0,
                trip_above: 60.0,
            })
            .id();
        let unknown = world.spawn_empty().id();
        // The press's sensor reads 1.5 C too high; nothing is known about the other.
        for (machine, celsius) in [(press, 46.5), (unknown, 10.0)] {
            world.write_message(SensorReading { machine, celsius });
        }
        world.run_system_once(correct_offsets).unwrap();

        let readings = world.resource::<Messages<SensorReading>>();
        let corrected: Vec<f32> = readings
            .iter_current_update_messages()
            .map(|reading| reading.celsius)
            .collect();
        assert_eq!(corrected, [45.0, 10.0]);
    }
}
