//! Tests of the signal layer, the simulation source and replay, in
//! simulated time (no threads, no network).

use std::time::Duration;

use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use twin2_io::{LinkState, LinkStatus};
use twin2_signals::prelude::*;

const STEP: Duration = Duration::from_millis(100);

/// Samples a test delivers in the next step, as a source would.
#[derive(Resource, Default)]
struct ToDeliver(Vec<Sample>);

fn test_source(mut queue: ResMut<ToDeliver>, mut samples: MessageWriter<Sample>) {
    for sample in queue.0.drain(..) {
        samples.write(sample);
    }
}

/// Everything the layer announced.
#[derive(Resource, Default)]
struct Seen {
    edges: Vec<(bool, f64)>,
    limits: Vec<(Limit, bool)>,
    qualities: Vec<(Quality, f64)>,
    commands: Vec<(CommandState, f64)>,
}

fn app() -> App {
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        SignalsPlugin::default(),
        SimulationSourcePlugin,
        ReplaySourcePlugin,
        RecorderPlugin,
    ))
    .insert_resource(Time::<Fixed>::from_duration(STEP))
    .insert_resource(TimeUpdateStrategy::ManualDuration(STEP))
    .init_resource::<ToDeliver>()
    .init_resource::<Seen>()
    .add_systems(FixedUpdate, test_source.in_set(SignalSystems::Acquire))
    .add_observer(|e: On<Edge>, mut seen: ResMut<Seen>| {
        seen.edges.push((e.rising, e.at_s));
    })
    .add_observer(|e: On<LimitCrossed>, mut seen: ResMut<Seen>| {
        seen.limits.push((e.limit, e.beyond));
    })
    .add_observer(|e: On<QualityChanged>, mut seen: ResMut<Seen>| {
        seen.qualities.push((e.to, e.at_s));
    })
    .add_observer(|e: On<CommandStateChanged>, mut seen: ResMut<Seen>| {
        seen.commands.push((e.to, e.at_s));
    });
    app
}

/// Runs the app until the fixed clock has advanced to `t` seconds.
fn run_until(app: &mut App, t: f64) {
    while now(app) < t - 1e-9 {
        app.update();
    }
}

fn now(app: &App) -> f64 {
    app.world().resource::<Time<Fixed>>().elapsed_secs_f64()
}

fn signal(tag: &str, unit: &str, kind: SignalKind) -> Signal {
    Signal {
        tag: tag.into(),
        kind,
        value: if unit == "bool" {
            ValueKind::Bool
        } else {
            ValueKind::Number
        },
        unit: unit.into(),
        address: format!("addr:{tag}"),
        scale: 1.0,
        offset: 0.0,
        period_s: None,
        timeout_s: None,
        deadband: 0.0,
        low: None,
        high: None,
    }
}

fn spawn(app: &mut App, signal: Signal, source: Entity) -> Entity {
    let reading = Reading::none(signal.value);
    let actuator = signal.is_actuator();
    let mut entity = app.world_mut().spawn((signal, reading, FedBy(source)));
    if actuator {
        entity.insert(ActuatorCommand::default());
    }
    entity.id()
}

fn sample(signal: Entity, value: Value, at_s: f64) -> Sample {
    Sample {
        signal,
        value,
        at_s,
        arrived_s: at_s,
        quality: Quality::Good,
    }
}

fn deliver(app: &mut App, samples: impl IntoIterator<Item = Sample>) {
    app.world_mut()
        .resource_mut::<ToDeliver>()
        .0
        .extend(samples);
    let t = now(app) + STEP.as_secs_f64();
    run_until(app, t);
}

#[test]
fn edges_and_limits_are_detected_per_sample_not_per_step() {
    let mut app = app();
    let source = app.world_mut().spawn_empty().id();
    let barrier = spawn(
        &mut app,
        signal("barrier", "bool", SignalKind::Sensor),
        source,
    );
    let oven = spawn(
        &mut app,
        Signal {
            high: Some(10.0),
            deadband: 1.0,
            ..signal("oven", "degC", SignalKind::Sensor)
        },
        source,
    );
    run_until(&mut app, 0.1);
    // A part interrupts the barrier and clears it within one step.
    let b = |v, t| sample(barrier, Value::Bool(v), t);
    deliver(&mut app, [b(false, 0.11), b(true, 0.13), b(false, 0.17)]);
    // The oven goes over its limit; noise inside the deadband does not clear it.
    let o = |x, t| sample(oven, Value::Number(x), t);
    deliver(
        &mut app,
        [o(9.0, 0.2), o(10.5, 0.21), o(9.5, 0.22), o(8.9, 0.23)],
    );

    let seen = app.world().resource::<Seen>();
    assert_eq!(seen.edges, vec![(true, 0.13), (false, 0.17)]);
    assert_eq!(seen.limits, vec![(Limit::High, true), (Limit::High, false)]);
    let history = app.world().get::<History>(barrier).unwrap();
    assert_eq!(history.points.len(), 3);
}

#[test]
fn a_late_sample_never_replaces_a_newer_one() {
    let mut app = app();
    let source = app.world_mut().spawn_empty().id();
    let temp = spawn(&mut app, signal("temp", "degC", SignalKind::Sensor), source);
    run_until(&mut app, 0.1);
    let t = |x, at| sample(temp, Value::Number(x), at);
    deliver(&mut app, [t(2.0, 0.15), t(1.0, 0.12)]);
    let reading = app.world().get::<Reading>(temp).unwrap();
    assert_eq!((reading.value, reading.at_s), (Value::Number(2.0), 0.15));
}

#[test]
fn a_silent_signal_turns_uncertain_then_bad() {
    let mut app = app();
    let source = app.world_mut().spawn_empty().id();
    let periodic = Signal {
        period_s: Some(0.5),
        ..signal("temp", "degC", SignalKind::Sensor)
    };
    let temp = spawn(&mut app, periodic, source);
    run_until(&mut app, 1.0);
    deliver(&mut app, [sample(temp, Value::Number(20.0), 1.05)]);
    run_until(&mut app, 5.0);
    // Uncertain after more than two periods without an update, bad after
    // more than five, counted from the arrival at 1.05 s.
    let seen = app.world().resource::<Seen>();
    let changes: Vec<_> = seen.qualities.iter().map(|&(q, t)| (q, round(t))).collect();
    assert_eq!(
        changes,
        vec![
            (Quality::Good, 1.05),
            (Quality::Uncertain(Cause::Stale), 2.1),
            (Quality::Bad(Cause::Stale), 3.6),
        ]
    );
}

fn round(t: f64) -> f64 {
    (t * 100.0).round() / 100.0
}

/// A model of an actuator that follows its command at once, unless stuck.
#[derive(Component)]
struct Stuck(bool);

fn follow_commands(mut actuators: Query<(&Actuation, &mut TrueValue, &Stuck)>) {
    for (actuation, mut truth, stuck) in &mut actuators {
        if !stuck.0 {
            truth.0 = actuation.0;
        }
    }
}

#[test]
fn a_command_is_confirmed_by_its_feedback_or_times_out() {
    let mut app = app();
    app.add_systems(FixedUpdate, follow_commands.before(SignalSystems::Acquire));
    let simulation = app.world_mut().spawn(SimulationSource).id();
    let heater = Signal {
        period_s: Some(0.2),
        timeout_s: Some(1.0),
        ..signal("heater", "bool", SignalKind::Actuator)
    };
    let heater = spawn(&mut app, heater, simulation);
    let sim = simulated(7, "heater", Value::Bool(false), Imperfections::IDEAL);
    app.world_mut()
        .entity_mut(heater)
        .insert((sim, Stuck(false)));
    run_until(&mut app, 0.5);

    let set = |app: &mut App, on| {
        let mut command = app.world_mut().get_mut::<ActuatorCommand>(heater).unwrap();
        command.set(Value::Bool(on));
    };
    set(&mut app, true);
    run_until(&mut app, 1.5);
    // The contactor welds: the command to switch off is never confirmed.
    app.world_mut().get_mut::<Stuck>(heater).unwrap().0 = true;
    set(&mut app, false);
    run_until(&mut app, 3.0);

    let states: Vec<_> = app
        .world()
        .resource::<Seen>()
        .commands
        .iter()
        .map(|c| c.0)
        .collect();
    use CommandState::*;
    assert_eq!(states, vec![Sent, Confirmed, Sent, TimedOut]);
}

#[test]
fn feedback_from_before_a_command_does_not_confirm_it() {
    let mut app = app();
    // A source that dispatches nothing: the test sends the command itself.
    let source = app.world_mut().spawn_empty().id();
    let valve = spawn(
        &mut app,
        signal("valve", "bool", SignalKind::Actuator),
        source,
    );
    let t = now(&app);
    deliver(&mut app, [sample(valve, Value::Bool(true), t)]);

    // The valve already reads open, but that reading is older than the command.
    let sent_s = now(&app);
    let mut command = app.world_mut().get_mut::<ActuatorCommand>(valve).unwrap();
    command.set(Value::Bool(true));
    command.state = CommandState::Sent;
    command.sent_s = sent_s;
    run_until(&mut app, sent_s + 0.3);
    let state = |app: &App| app.world().get::<ActuatorCommand>(valve).unwrap().state;
    assert_eq!(state(&app), CommandState::Sent);

    // A reading measured after the command confirms it.
    let t = now(&app);
    deliver(&mut app, [sample(valve, Value::Bool(true), t)]);
    assert_eq!(state(&app), CommandState::Confirmed);
}

#[test]
fn a_replay_feeds_back_what_was_recorded() {
    let mut app = app();
    let simulation = app.world_mut().spawn(SimulationSource).id();
    let periodic = Signal {
        period_s: Some(0.2),
        ..signal("temp", "degC", SignalKind::Sensor)
    };
    let temp = spawn(&mut app, periodic, simulation);
    let noisy = Imperfections {
        noise_sd: 0.5,
        delay_s: 0.3,
        ..Imperfections::IDEAL
    };
    let sim = simulated(7, "temp", Value::Number(20.0), noisy);
    app.world_mut().entity_mut(temp).insert(sim);
    app.world_mut().resource_mut::<Recorder>().active = true;
    run_until(&mut app, 2.0);
    app.world_mut().resource_mut::<Recorder>().active = false;
    let recording = app.world().resource::<Recorder>().recording.clone();
    let original: Vec<HistoryPoint> = app
        .world()
        .get::<History>(temp)
        .unwrap()
        .points
        .iter()
        .copied()
        .collect();

    // Replay the recording from t = 5 s, through a CSV file.
    let mut file = Vec::new();
    recording.write_csv(&mut file).unwrap();
    let recording = Recording::read_csv(file.as_slice()).unwrap();
    run_until(&mut app, 5.0);
    let replay = ReplaySource::new(recording.reader(), 0.0, 5.0);
    let replay = app.world_mut().spawn(replay).id();
    app.world_mut().entity_mut(temp).insert(FedBy(replay));
    run_until(&mut app, 7.5);

    let replayed: Vec<(f64, f64)> = app
        .world()
        .get::<History>(temp)
        .unwrap()
        .points
        .iter()
        .filter(|p| p.at_s > 5.0 && p.quality.is_good())
        .map(|p| (round(p.at_s - 5.0), p.value))
        .collect();
    let expected: Vec<(f64, f64)> = original
        .iter()
        .filter(|p| p.quality.is_good())
        .map(|p| (round(p.at_s), p.value))
        .collect();
    assert!(expected.len() >= 8, "{expected:?}");
    assert_eq!(replayed, expected);
}

#[test]
fn the_index_follows_every_signal() {
    let mut app = app();
    let source = app.world_mut().spawn_empty().id();
    let entity = spawn(&mut app, signal("a", "bool", SignalKind::Sensor), source);
    let index = |app: &App, tag: &str| app.world().resource::<SignalIndex>().tag(tag);
    assert_eq!(index(&app, "a"), Some(entity));
    // `Signal` is immutable: a new value is a new insert, and the hooks see it.
    let renamed = signal("b", "bool", SignalKind::Sensor);
    app.world_mut().entity_mut(entity).insert(renamed);
    assert_eq!((index(&app, "a"), index(&app, "b")), (None, Some(entity)));
    let by_address = app.world().resource::<SignalIndex>().address("addr:b");
    assert_eq!(by_address, Some(entity));
    app.world_mut().entity_mut(entity).despawn();
    assert!(app.world().resource::<SignalIndex>().is_empty());
}

#[test]
fn simulated_noise_depends_on_the_tag_and_nothing_else() {
    let run = |extra_signal: bool| {
        let mut app = app();
        let simulation = app.world_mut().spawn(SimulationSource).id();
        if extra_signal {
            let other = spawn(
                &mut app,
                signal("other", "degC", SignalKind::Sensor),
                simulation,
            );
            let noisy = Imperfections {
                noise_sd: 1.0,
                ..Imperfections::IDEAL
            };
            let sim = simulated(7, "other", Value::Number(0.0), noisy);
            app.world_mut().entity_mut(other).insert(sim);
        }
        let periodic = Signal {
            period_s: Some(0.1),
            ..signal("temp", "degC", SignalKind::Sensor)
        };
        let temp = spawn(&mut app, periodic, simulation);
        let noisy = Imperfections {
            noise_sd: 0.5,
            dropout: 0.1,
            ..Imperfections::IDEAL
        };
        let sim = simulated(7, "temp", Value::Number(20.0), noisy);
        app.world_mut().entity_mut(temp).insert(sim);
        run_until(&mut app, 3.0);
        let history = app.world().get::<History>(temp).unwrap();
        history.points.iter().map(|p| p.value).collect::<Vec<_>>()
    };
    assert_eq!(run(false), run(true));
}

#[test]
fn a_low_limit_clears_only_past_its_deadband() {
    let mut app = app();
    let source = app.world_mut().spawn_empty().id();
    let pressure = Signal {
        low: Some(2.0),
        deadband: 0.5,
        ..signal("pressure", "bar", SignalKind::Sensor)
    };
    let pressure = spawn(&mut app, pressure, source);
    run_until(&mut app, 0.1);
    let p = |x, t| sample(pressure, Value::Number(x), t);
    deliver(
        &mut app,
        [p(2.5, 0.11), p(1.9, 0.12), p(2.4, 0.13), p(2.6, 0.14)],
    );
    let seen = app.world().resource::<Seen>();
    assert_eq!(seen.limits, vec![(Limit::Low, true), (Limit::Low, false)]);
}

/// The plant's side of a sensor: it writes the true value every step.
#[derive(Component)]
struct Plant(Value);

fn plant(mut sensors: Query<(&Plant, &mut TrueValue)>) {
    for (plant, mut truth) in &mut sensors {
        truth.0 = plant.0;
    }
}

#[test]
fn a_stuck_sensor_reports_its_value_until_it_is_repaired() {
    let mut app = app();
    app.add_systems(FixedUpdate, plant.before(SignalSystems::Acquire));
    let simulation = app.world_mut().spawn(SimulationSource).id();
    let barrier = spawn(
        &mut app,
        signal("barrier", "bool", SignalKind::Sensor),
        simulation,
    );
    let sim = simulated(7, "barrier", Value::Bool(false), Imperfections::IDEAL);
    let open = Value::Bool(false);
    app.world_mut()
        .entity_mut(barrier)
        .insert((sim, Plant(open)));
    let value = |app: &App| app.world().get::<Reading>(barrier).unwrap().value;
    run_until(&mut app, 0.3);
    assert_eq!(value(&app), open);

    // A barrier knocked out of line: it reports interrupted, whatever the plant.
    let stuck = Value::Bool(true);
    app.world_mut().entity_mut(barrier).insert(StuckAt(stuck));
    run_until(&mut app, 0.6);
    assert_eq!(value(&app), stuck);
    app.world_mut().entity_mut(barrier).remove::<StuckAt>();
    run_until(&mut app, 0.9);
    assert_eq!(value(&app), open);
    assert_eq!(app.world().resource::<Seen>().edges.len(), 2);
}

#[test]
fn commands_to_a_replayed_actuator_are_logged_and_fail() {
    let mut app = app();
    let replay = ReplaySource::new(Recording::default().reader(), 0.0, 0.0);
    let replay = app.world_mut().spawn(replay).id();
    let heater = Signal {
        timeout_s: Some(1.0),
        ..signal("heater", "bool", SignalKind::Actuator)
    };
    let heater = spawn(&mut app, heater, replay);
    run_until(&mut app, 0.2);
    let mut command = app.world_mut().get_mut::<ActuatorCommand>(heater).unwrap();
    command.set(Value::Bool(true));
    run_until(&mut app, 0.4);

    let state = app.world().get::<ActuatorCommand>(heater).unwrap().state;
    assert_eq!(state, CommandState::Failed(Failure::Replay));
    let log = &app.world().get::<ReplaySource>(replay).unwrap().command_log;
    let logged: Vec<_> = log.iter().map(|c| (c.tag.as_str(), c.value)).collect();
    assert_eq!(logged, [("heater", Value::Bool(true))]);
}

#[test]
fn a_sample_of_the_wrong_kind_is_ignored() {
    let mut app = app();
    let source = app.world_mut().spawn_empty().id();
    let temp = spawn(&mut app, signal("temp", "degC", SignalKind::Sensor), source);
    run_until(&mut app, 0.1);
    deliver(&mut app, [sample(temp, Value::Bool(true), 0.15)]);
    assert!(!app.world().get::<Reading>(temp).unwrap().has_value());
}

#[test]
fn a_link_that_is_down_lowers_the_quality_until_a_new_sample() {
    let mut app = app();
    // A link as `twin2-io` keeps it, without a driver behind it.
    let link = app.world_mut().spawn(LinkStatus::default()).id();
    let periodic = Signal {
        period_s: Some(0.5),
        ..signal("temp", "degC", SignalKind::Sensor)
    };
    let temp = spawn(&mut app, periodic, link);
    let set_link = |app: &mut App, state| {
        app.world_mut().get_mut::<LinkStatus>(link).unwrap().state = state;
    };
    set_link(&mut app, LinkState::Connected);
    run_until(&mut app, 0.1);
    deliver(&mut app, [sample(temp, Value::Number(20.0), 0.15)]);
    set_link(&mut app, LinkState::Reconnecting);
    // Silent for more than two periods as well: the link's cause came first.
    run_until(&mut app, 2.0);
    set_link(&mut app, LinkState::Lost);
    run_until(&mut app, 4.0);
    // Back, but no new value yet: the reading stays bad until one arrives.
    set_link(&mut app, LinkState::Connected);
    run_until(&mut app, 4.5);
    deliver(&mut app, [sample(temp, Value::Number(21.0), 4.55)]);

    let seen = app.world().resource::<Seen>();
    let changes: Vec<_> = seen.qualities.iter().map(|&(q, t)| (q, round(t))).collect();
    assert_eq!(
        changes,
        vec![
            (Quality::Good, 0.15),
            (Quality::Uncertain(Cause::LinkDown), 0.3),
            (Quality::Bad(Cause::LinkLost), 2.1),
            (Quality::Good, 4.55),
        ]
    );
}

#[test]
fn a_replay_skips_what_its_source_does_not_feed() {
    let mut app = app();
    let recorded = |tag: &str| RecordedSample {
        tag: tag.into(),
        value: Value::Number(1.0),
        at_s: 0.1,
        arrived_s: 0.1,
        quality: Quality::Good,
    };
    let recording = Recording {
        samples: vec![recorded("fed"), recorded("elsewhere"), recorded("unknown")],
    };
    let replay = ReplaySource::new(recording.reader(), 0.0, 0.0);
    let replay = app.world_mut().spawn(replay).id();
    let other = app.world_mut().spawn_empty().id();
    let fed = spawn(&mut app, signal("fed", "degC", SignalKind::Sensor), replay);
    let elsewhere = spawn(
        &mut app,
        signal("elsewhere", "degC", SignalKind::Sensor),
        other,
    );
    run_until(&mut app, 0.5);

    let source = app.world().get::<ReplaySource>(replay).unwrap();
    assert_eq!((source.delivered, source.skipped), (1, 2));
    assert!(source.is_finished());
    let has_value = |entity| app.world().get::<Reading>(entity).unwrap().has_value();
    assert!(has_value(fed) && !has_value(elsewhere));
}

#[test]
fn the_recorder_keeps_samples_only_while_active() {
    let mut app = app();
    let source = app.world_mut().spawn_empty().id();
    let temp = spawn(&mut app, signal("temp", "degC", SignalKind::Sensor), source);
    run_until(&mut app, 0.1);
    deliver(&mut app, [sample(temp, Value::Number(1.0), 0.15)]);
    app.world_mut().resource_mut::<Recorder>().active = true;
    deliver(&mut app, [sample(temp, Value::Number(2.0), 0.25)]);

    let recording = &app.world().resource::<Recorder>().recording;
    let kept: Vec<_> = recording
        .samples
        .iter()
        .map(|s| (s.tag.as_str(), s.value))
        .collect();
    assert_eq!(kept, [("temp", Value::Number(2.0))]);
}

#[test]
fn a_signal_without_a_period_reports_only_changes() {
    let mut app = app();
    app.add_systems(FixedUpdate, plant.before(SignalSystems::Acquire));
    let simulation = app.world_mut().spawn(SimulationSource).id();
    let barrier = spawn(
        &mut app,
        signal("barrier", "bool", SignalKind::Sensor),
        simulation,
    );
    let sim = simulated(7, "barrier", Value::Bool(false), Imperfections::IDEAL);
    app.world_mut()
        .entity_mut(barrier)
        .insert((sim, Plant(Value::Bool(false))));
    run_until(&mut app, 1.0);
    app.world_mut().get_mut::<Plant>(barrier).unwrap().0 = Value::Bool(true);
    run_until(&mut app, 2.0);

    // Measured every step, reported twice: the first value and the change.
    let history = app.world().get::<History>(barrier).unwrap();
    let values: Vec<f64> = history.points.iter().map(|p| p.value).collect();
    assert_eq!(values, [0.0, 1.0]);
    let sim = app.world().get::<SimulatedSignal>(barrier).unwrap();
    assert!(sim.measured > 10, "{}", sim.measured);
}

#[test]
fn a_delayed_sample_keeps_the_time_it_was_measured() {
    let mut app = app();
    app.add_systems(FixedUpdate, plant.before(SignalSystems::Acquire));
    let simulation = app.world_mut().spawn(SimulationSource).id();
    let periodic = Signal {
        period_s: Some(0.5),
        ..signal("temp", "degC", SignalKind::Sensor)
    };
    let temp = spawn(&mut app, periodic, simulation);
    let late = Imperfections {
        delay_s: 0.3,
        ..Imperfections::IDEAL
    };
    let sim = simulated(7, "temp", Value::Number(20.0), late);
    app.world_mut()
        .entity_mut(temp)
        .insert((sim, Plant(Value::Number(20.0))));
    run_until(&mut app, 2.0);

    let reading = app.world().get::<Reading>(temp).unwrap();
    assert!(reading.quality.is_good());
    assert_eq!(round(reading.arrived_s - reading.at_s), 0.3);
}
