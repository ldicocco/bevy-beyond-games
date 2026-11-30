// harness: headless
//! A belt through a curing oven, with four sensors and two actuators as
//! entities of the signal layer (`twin2-signals`).
//!
//! The simulation feeds the signals for a minute of simulated time: readings
//! with the device's time and a quality, a temperature transmitter that is
//! noisy and half a second late, commands that wait for their feedback. At
//! 40 s the heater's contactor welds shut, so a command to switch it off
//! times out and the oven crosses its limit; at 50 s the transmitter goes
//! silent and its reading turns uncertain, then bad. At 60 s every signal
//! switches to a replay of the first thirty seconds, which the recorder kept:
//! the controller keeps running, and its commands go to a log.
//!
//! Demonstrates: `SignalsPlugin` and its system sets, the tag map as an
//! asset, the simulation and replay sources, `FedBy` as the source switch,
//! imperfections, staleness, edges, limits and command states as events.
//!
//! Run with: `cargo run -p ch06-signals --example ch06_signals`

use std::time::Duration;

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use ch06_signals::cell::{CellPlant, CellPlugin, CellSignals, STEP_S};
use ch06_signals::describe;
use twin2_signals::prelude::*;

const RECORD_UNTIL_S: f64 = 30.0;
const WELD_AT_S: f64 = 40.0;
const SILENCE_AT_S: f64 = 50.0;
const REPLAY_AT_S: f64 = 60.0;
const END_S: f64 = 90.0;
/// Moments at which the program prints the oven and the drive.
const SNAPSHOTS_S: [f64; 2] = [12.5, REPLAY_AT_S + 12.5];

// ANCHOR: main
fn main() {
    App::new()
        .add_plugins((MinimalPlugins, AssetPlugin::default(), TagMapPlugin))
        .add_plugins((
            SignalsPlugin::default(),
            SimulationSourcePlugin,
            ReplaySourcePlugin,
            RecorderPlugin,
            CellPlugin,
        ))
        // Every update advances the clock by exactly one step.
        .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f64(
            STEP_S,
        )))
        .add_systems(Startup, |mut recorder: ResMut<Recorder>| {
            recorder.active = true
        })
        // The scenario acts at the start of a step, before the plant moves;
        // snapshots are taken at its end, when the step's signals are final.
        .add_systems(
            FixedPreUpdate,
            script.run_if(resource_exists::<CellSignals>),
        )
        .add_systems(
            FixedUpdate,
            snapshot
                .in_set(SignalSystems::Publish)
                .run_if(resource_exists::<CellSignals>),
        )
        .add_observer(print_commands)
        .add_observer(print_edges)
        .add_observer(print_limits)
        .add_observer(print_quality)
        .run();
}
// ANCHOR_END: main

/// Whether simulated time `t` falls in the current step.
fn reached(time: &Time, t: f64) -> bool {
    let now = time.elapsed_secs_f64();
    now + 1e-9 >= t && now - time.delta_secs_f64() + 1e-9 < t
}

// ANCHOR: script
/// The cell the scenario acts on: its signals, its plant and its simulation.
#[derive(SystemParam)]
struct Cell<'w, 's> {
    signals: Res<'w, CellSignals>,
    plant: Single<'w, 's, &'static mut CellPlant>,
    sims: Query<'w, 's, &'static mut SimulatedSignal>,
}

/// The scenario: the recorder, two faults, the switch to replay, the end.
fn script(
    time: Res<Time>,
    cell: Cell,
    mut recorder: ResMut<Recorder>,
    replays: Query<&ReplaySource>,
    mut commands: Commands,
    mut exit: MessageWriter<AppExit>,
) -> Result {
    let Cell {
        signals,
        mut plant,
        mut sims,
    } = cell;
    let now = time.elapsed_secs_f64();
    if reached(&time, STEP_S) {
        println!(
            "{now:6.2}  cell: 6 signals from cell.tags.csv, fed by the simulation"
        );
    }
    if reached(&time, RECORD_UNTIL_S) {
        recorder.active = false;
        let samples = recorder.recording.samples.len();
        println!("{now:6.2}  recorder: {samples} samples kept");
    }
    if reached(&time, WELD_AT_S) {
        plant.welded = true;
        println!("{now:6.2}  fault: the heater's contactor welds shut");
    }
    if reached(&time, SILENCE_AT_S) {
        sims.get_mut(signals.oven_temp)?.imperfections.dropout = 1.0;
        println!("{now:6.2}  fault: the temperature transmitter goes silent");
    }
    // ANCHOR: switch
    if reached(&time, REPLAY_AT_S) {
        let recording = std::mem::take(&mut recorder.recording);
        // Recording time 0 falls on application time `now`.
        let replay = ReplaySource::new(recording.reader(), 0.0, now);
        let source = commands.spawn((Name::new("replay"), replay)).id();
        for signal in signals.all() {
            commands.entity(signal).insert(FedBy(source));
        }
        println!("{now:6.2}  switch: every signal now fed by the replay of 0-30 s");
    }
    // ANCHOR_END: switch
    if reached(&time, END_S) {
        let replay = replays.single()?;
        println!(
            "{now:6.2}  replay finished: {}, {} samples delivered, {} commands logged, the first 3:",
            replay.is_finished(),
            replay.delivered,
            replay.command_log.len()
        );
        for logged in replay.command_log.iter().take(3) {
            println!(
                "          {:6.2}  {} = {}",
                logged.at_s, logged.tag, logged.value
            );
        }
        exit.write(AppExit::Success);
    }
    Ok(())
}
// ANCHOR_END: script

/// The oven and the drive, at the same moment of the original run and of
/// its replay.
fn snapshot(
    time: Res<Time>,
    signals: Res<CellSignals>,
    described: Query<(&Signal, &Reading)>,
) {
    let now = time.elapsed_secs_f64();
    if SNAPSHOTS_S.iter().any(|&t| reached(&time, t)) {
        for entity in [signals.oven_temp, signals.belt_drive] {
            if let Ok((signal, reading)) = described.get(entity) {
                println!("{now:6.2}  {}", describe(signal, reading));
            }
        }
    }
}

// ANCHOR: observers
/// Command states: all of them at the start and around the faults; the
/// thermostat's routine cycles in between, and logged replays, are left out.
fn print_commands(
    changed: On<CommandStateChanged>,
    actuators: Query<(&Signal, &ActuatorCommand)>,
) {
    let Ok((signal, command)) = actuators.get(changed.entity) else {
        return;
    };
    let t = changed.at_s;
    let eventful = t < 2.0 || (WELD_AT_S..REPLAY_AT_S).contains(&t);
    if !eventful || changed.to == CommandState::Failed(Failure::Replay) {
        return;
    }
    let value = command.value.map_or_default(|v| v.to_string());
    println!(
        "{t:6.2}  {} := {value}: {} -> {}",
        signal.tag, changed.from, changed.to
    );
}

/// The first two edges of each barrier: the first part passing the cell.
fn print_edges(edge: On<Edge>, signals: Query<&Signal>, mut seen: Local<Vec<Entity>>) {
    let Ok(signal) = signals.get(edge.entity) else {
        return;
    };
    let earlier = seen.iter().filter(|&&e| e == edge.entity).count();
    if !signal.tag.ends_with("_barrier") || earlier >= 2 {
        return;
    }
    seen.push(edge.entity);
    let direction = if edge.rising { "rising" } else { "falling" };
    println!("{:6.2}  {}: {direction} edge", edge.at_s, signal.tag);
}

/// Limits crossed, in both directions, with the time the value was true.
fn print_limits(crossed: On<LimitCrossed>, time: Res<Time>, signals: Query<&Signal>) {
    let tag = signals.get(crossed.entity).map_or("?", |s| s.tag.as_str());
    let (limit, beyond) = match (crossed.limit, crossed.beyond) {
        (Limit::High, true) => ("high", "above"),
        (Limit::High, false) => ("high", "back below"),
        (Limit::Low, true) => ("low", "below"),
        (Limit::Low, false) => ("low", "back above"),
    };
    println!(
        "{:6.2}  {tag}: {beyond} its {limit} limit ({:.1} at {:.2} s)",
        time.elapsed_secs_f64(),
        crossed.value,
        crossed.at_s
    );
}

/// Quality changes after the first value.
fn print_quality(changed: On<QualityChanged>, signals: Query<&Signal>) {
    if changed.from == Quality::Bad(Cause::NoValue) {
        return;
    }
    let tag = signals.get(changed.entity).map_or("?", |s| s.tag.as_str());
    println!(
        "{:6.2}  {tag}: {} -> {}",
        changed.at_s, changed.from, changed.to
    );
}
// ANCHOR_END: observers
