// harness: headless
//! A telemetry gateway that keeps running when things go wrong.
//!
//! Demonstrates: systems returning `Result`, `BevyError`, `.context()` and
//! `.with_context()`, severities and `ensure!`, a custom fallback error handler
//! (`App::set_error_handler`), panics converted into errors, failing commands
//! and `queue_handled`, fallible system parameters (`Res`, `If`) and
//! per-system error handling with `pipe`.
//!
//! Run with: `cargo run --example ch14_error_handling`

use std::any::Any;
use std::sync::atomic::{AtomicUsize, Ordering};

use bevy::ecs::ensure;
use bevy::ecs::error::ErrorContext;
use bevy::prelude::*;

// ANCHOR: telemetry
/// Telemetry received in each frame, as `sensor:value` lines.
const TELEMETRY: [&[&str]; 5] = [
    &["press:81.5", "oven:182.0"],
    &["press:82.0", "oven:18x.5"], // a corrupted value
    &["press:83.1", "oven:241.0"], // above the oven's limit
    &["press:83.4", "oven:184.2"], // the shift changes on this frame
    &["press:83.9", "oven:185.0"],
];
// ANCHOR_END: telemetry

#[derive(Component)]
struct Sensor {
    name: &'static str,
    value: f32,
    limit: f32,
}

#[derive(Component)]
struct Escalated;

#[derive(Resource, Default)]
struct Frame(usize);

/// Never inserted: a system that requires it cannot run.
#[derive(Resource)]
struct CalibrationTable;

#[derive(Resource, Default)]
struct Shift {
    parts: u32,
    parts_per_minute: u32,
}

#[derive(Resource)]
struct ShiftReport {
    parts: u32,
}

/// Holds the id of a maintenance ticket entity, even after it is despawned.
#[derive(Resource)]
struct Maintenance {
    ticket: Entity,
}

// ANCHOR: main
fn main() {
    // Panics still run the panic hook before Bevy catches them; keep it short.
    std::panic::set_hook(Box::new(|info| {
        let message = info.payload_as_str().unwrap_or("<non-string payload>");
        println!("  panic hook: {message}");
    }));

    App::new()
        // Must come first: it applies to every (sub-)app, present and future.
        .set_error_handler(log_and_continue)
        .add_plugins(MinimalPlugins)
        .init_resource::<Frame>()
        .init_resource::<Shift>()
        .add_systems(Startup, (spawn_line, load_calibration))
        .add_systems(
            Update,
            (
                next_frame,
                ingest_telemetry,
                show_readings,
                check_limits.pipe(raise_alarm),
                count_production,
                close_ticket,
                escalate_ticket,
                publish_shift_report,
                finish,
            )
                .chain(),
        )
        .run();
}
// ANCHOR_END: main

// ANCHOR: handler
/// Number of handled errors per severity (indexed by `Severity as usize`).
static HANDLED: [AtomicUsize; 7] = [const { AtomicUsize::new(0) }; 7];

/// Fallback error handler: report every error, never crash.
fn log_and_continue(mut error: BevyError, context: ErrorContext) {
    let severity = error.severity();
    HANDLED[severity as usize].fetch_add(1, Ordering::Relaxed);
    if severity == Severity::Ignore {
        return;
    }
    // Bevy's messages often continue with hints on further lines; one line is
    // enough here. A caught panic arrives as a `Severity::Panic` error that
    // carries the original panic payload (usually the panic message).
    let mut detail = first_line(&error);
    if let Some(payload) = error.take_payload() {
        detail = format!("{detail} ({})", payload_message(payload.as_ref()));
    }
    println!(
        "  [{severity:?}] {} `{}`: {detail}",
        context.kind(),
        context.name().shortname()
    );
}

fn first_line(error: &BevyError) -> String {
    error
        .to_string()
        .lines()
        .next()
        .unwrap_or_default()
        .to_owned()
}

fn payload_message(payload: &(dyn Any + Send)) -> &str {
    if let Some(message) = payload.downcast_ref::<&str>() {
        message
    } else if let Some(message) = payload.downcast_ref::<String>() {
        message
    } else {
        "<non-string payload>"
    }
}
// ANCHOR_END: handler

fn spawn_line(mut commands: Commands) {
    commands.spawn(Sensor {
        name: "press",
        value: 0.0,
        limit: 95.0,
    });
    commands.spawn(Sensor {
        name: "oven",
        value: 0.0,
        limit: 220.0,
    });
    let ticket = commands.spawn(Name::new("ticket: oven door seal")).id();
    commands.insert_resource(Maintenance { ticket });
}

// ANCHOR: invalid_param
/// `Res<T>` must exist: if it does not, the system fails validation and the
/// error goes to the fallback handler.
fn load_calibration(_table: Res<CalibrationTable>) {
    unreachable!("the calibration table is never inserted");
}
// ANCHOR_END: invalid_param

fn next_frame(mut frame: ResMut<Frame>) {
    frame.0 += 1;
    println!("frame {}", frame.0);
}

fn show_readings(sensors: Query<&Sensor>) {
    let readings: Vec<String> = sensors
        .iter()
        .map(|sensor| format!("{}={:.1}", sensor.name, sensor.value))
        .collect();
    println!("  readings: {}", readings.join(" "));
}

// ANCHOR: ingest
/// Parses this frame's telemetry. The `?` operator returns the first error.
fn ingest_telemetry(frame: Res<Frame>, mut sensors: Query<&mut Sensor>) -> Result {
    for line in TELEMETRY[frame.0 - 1] {
        let (name, raw) = line
            .split_once(':')
            .context("telemetry line without a ':' separator")?;
        let value: f32 = raw
            .parse()
            .with_context(|| format!("sensor `{name}` sent {raw:?}"))
            // Corrupted packets happen; they are worth a warning, not a crash.
            .with_severity(Severity::Warning)?;
        let mut sensor = sensors
            .iter_mut()
            .find(|sensor| sensor.name == name)
            .with_context(|| format!("unknown sensor `{name}`"))?;
        sensor.value = value;
    }
    Ok(())
}
// ANCHOR_END: ingest

// ANCHOR: limits
/// Fails with `Severity::Error` when a sensor is above its limit.
fn check_limits(sensors: Query<&Sensor>) -> Result {
    for sensor in &sensors {
        ensure!(
            sensor.value <= sensor.limit,
            Severity::Error,
            "`{}` reads {:.1}, limit is {:.1}",
            sensor.name,
            sensor.value,
            sensor.limit
        );
    }
    Ok(())
}

/// Receives `check_limits`' result: errors handled here never reach the
/// fallback handler.
fn raise_alarm(In(result): In<Result>, mut alarms: Local<u32>) {
    if let Err(error) = result {
        *alarms += 1;
        println!("  ALARM #{}: {}", *alarms, first_line(&error));
    }
}
// ANCHOR_END: limits

// ANCHOR: panic
/// Twelve parts per frame ("minute"); a new shift starts every four frames.
fn count_production(frame: Res<Frame>, mut shift: ResMut<Shift>) {
    shift.parts += 12;
    let minute_in_shift = (frame.0 % 4) as u32;
    // BUG: on the first minute of a new shift this divides by zero and panics.
    shift.parts_per_minute = shift.parts / minute_in_shift;
}
// ANCHOR_END: panic

// ANCHOR: commands
fn close_ticket(
    frame: Res<Frame>,
    maintenance: Res<Maintenance>,
    mut commands: Commands,
) {
    if frame.0 == 2 {
        commands.entity(maintenance.ticket).despawn();
        println!("  maintenance ticket closed");
    }
}

/// Uses an entity id that went stale one frame earlier.
fn escalate_ticket(
    frame: Res<Frame>,
    maintenance: Res<Maintenance>,
    mut commands: Commands,
) {
    if frame.0 != 3 {
        return;
    }
    // Fails when applied; the error goes to the fallback handler.
    commands.entity(maintenance.ticket).insert(Escalated);
    // Same command, but this one brings its own error handler.
    commands.entity(maintenance.ticket).queue_handled(
        |mut ticket: EntityWorldMut| {
            ticket.insert(Escalated);
        },
        |error, context| {
            let name = context.name();
            println!(
                "  queue_handled: `{}`: {}",
                name.shortname(),
                first_line(&error)
            );
        },
    );
    // And this one silently does nothing if the entity is gone.
    commands.entity(maintenance.ticket).try_insert(Escalated);
}
// ANCHOR_END: commands

// ANCHOR: if_param
/// `If<...>` skips the system (no error) while the resource is missing.
fn publish_shift_report(report: If<Res<ShiftReport>>) {
    println!("  shift report: {} parts", report.parts);
}
// ANCHOR_END: if_param

fn finish(
    frame: Res<Frame>,
    shift: Res<Shift>,
    mut commands: Commands,
    mut exit: MessageWriter<AppExit>,
) {
    if frame.0 == 4 {
        // The panic left `Shift` half-updated: `parts` grew, the rate did not.
        commands.insert_resource(ShiftReport { parts: shift.parts });
    }
    if frame.0 == TELEMETRY.len() {
        let count =
            |severity: Severity| HANDLED[severity as usize].load(Ordering::Relaxed);
        println!(
            "done; the fallback handler saw {} warning(s) and {} panic-level error(s)",
            count(Severity::Warning),
            count(Severity::Panic)
        );
        exit.write(AppExit::Success);
    }
}

#[cfg(test)]
mod tests {
    use bevy::ecs::system::RunSystemOnce;

    use super::*;

    /// The line of `spawn_line`, about to ingest the telemetry of `frame`.
    fn world_at_frame(frame: usize) -> World {
        let mut world = World::new();
        world.insert_resource(Frame(frame));
        world.run_system_once(spawn_line).unwrap();
        world
    }

    fn value(world: &mut World, name: &str) -> f32 {
        let mut sensors = world.query::<&Sensor>();
        sensors.iter(world).find(|s| s.name == name).unwrap().value
    }

    #[test]
    fn telemetry_updates_the_sensors() {
        let mut world = world_at_frame(1);
        let outcome: Result = world.run_system_once(ingest_telemetry).unwrap();
        outcome.unwrap();
        assert_eq!(value(&mut world, "press"), 81.5);
        assert_eq!(value(&mut world, "oven"), 182.0);
    }

    #[test]
    fn corrupted_value_is_a_warning_with_context() {
        let mut world = world_at_frame(2);
        let outcome: Result = world.run_system_once(ingest_telemetry).unwrap();
        let error = outcome.unwrap_err();
        assert_eq!(error.severity(), Severity::Warning);
        let expected = r#"sensor `oven` sent "18x.5": invalid float literal"#;
        assert_eq!(first_line(&error), expected);
        // The line before the corrupted one was applied, the oven kept its value.
        assert_eq!(value(&mut world, "press"), 82.0);
        assert_eq!(value(&mut world, "oven"), 0.0);
    }

    #[test]
    fn reading_above_the_limit_is_an_error() {
        let mut world = world_at_frame(3);
        let ingested: Result = world.run_system_once(ingest_telemetry).unwrap();
        ingested.unwrap();
        let checked: Result = world.run_system_once(check_limits).unwrap();
        let error = checked.unwrap_err();
        assert_eq!(error.severity(), Severity::Error);
        assert_eq!(first_line(&error), "`oven` reads 241.0, limit is 220.0");
    }

    #[test]
    fn panic_payloads_are_str_or_string() {
        assert_eq!(payload_message(&"literal"), "literal");
        assert_eq!(payload_message(&String::from("formatted")), "formatted");
        assert_eq!(payload_message(&42), "<non-string payload>");
    }
}
