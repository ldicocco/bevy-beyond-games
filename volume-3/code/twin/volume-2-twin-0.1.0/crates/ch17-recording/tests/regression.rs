//! A regression test from a recording. The fixture holds 80 seconds of the
//! cell around a welded contactor (`ch17_trim` cut it from the ten-minute
//! recording). The test runs Chapter 6's cell with every signal fed by a
//! replay of the fixture, so that its controller sees exactly what the
//! controller saw in the recorded run, and checks that it decides the same:
//! the same commands, with the same values, at the same moments.

use std::time::Duration;

use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use ch06_signals::cell::{CellPlugin, CellSignals, STEP_S};
use ch17_recording::scenario::CELL_ASSETS;
use twin2_recording::prelude::*;
use twin2_signals::prelude::*;

// ANCHOR: fixture
/// Small recordings live next to the tests that use them.
const FIXTURE: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/fixtures/weld-280-360.mcap"
);

/// A replay starts with the controller in its initial state, not in the
/// state it had at 280 s in the plant. Its first decisions may differ;
/// after a warm-up, its state follows from the inputs alone.
const WARM_UP_S: f64 = 20.0;
// ANCHOR_END: fixture

/// The recording replayed, and when it starts.
#[derive(Resource)]
struct Fixture {
    recording: McapRecording,
    from_s: f64,
}

// ANCHOR: switch
/// At the first step, before anything is measured: every signal of the cell
/// is fed by the replay instead of the simulation. The plant still runs,
/// but nobody reads its sensors, and nothing reaches its actuators.
fn replay_fixture(
    mut done: Local<bool>,
    fixture: Res<Fixture>,
    signals: Res<CellSignals>,
    clock: Res<Time>,
    mut commands: Commands,
) -> Result {
    if std::mem::replace(&mut *done, true) {
        return Ok(());
    }
    let selection = Selection::from(fixture.from_s);
    let reader = fixture.recording.reader(&selection)?;
    let now = clock.elapsed_secs_f64();
    let replay = ReplaySource::new(reader, fixture.from_s, now);
    let source = commands.spawn((Name::new("replay"), replay)).id();
    for signal in signals.all() {
        commands.entity(signal).insert(FedBy(source));
    }
    Ok(())
}
// ANCHOR_END: switch

/// A command as the test compares it: tag, value, recording time.
type Decision = (String, Value, f64);

#[test]
fn the_controller_still_handles_a_welded_contactor() {
    // ANCHOR: test
    let recording = McapRecording::open(FIXTURE).unwrap();
    let from_s: f64 = recording.info()["trimmed_from_s"].parse().unwrap();
    let to_s: f64 = recording.info()["trimmed_to_s"].parse().unwrap();
    // What the recorded run decided: every command when it went out.
    let recorded: Vec<Decision> =
        (recording.command_events(&Selection::all()).unwrap())
            .into_iter()
            .filter(|c| c.to.0 == CommandState::Sent)
            .map(|c| (c.tag, c.value.unwrap(), c.at_s))
            .collect();

    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        AssetPlugin {
            file_path: CELL_ASSETS.into(),
            ..default()
        },
        TagMapPlugin,
    ))
    .add_plugins((
        SignalsPlugin::default(),
        SimulationSourcePlugin,
        ReplaySourcePlugin,
        CellPlugin,
    ))
    .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f64(
        STEP_S,
    )))
    .insert_resource(Fixture { recording, from_s })
    .add_systems(
        FixedPreUpdate,
        replay_fixture.run_if(resource_exists::<CellSignals>),
    );
    app.finish();
    app.cleanup();
    let replay_time = |app: &mut App| {
        let mut sources = app.world_mut().query::<&ReplaySource>();
        let offset = sources.single(app.world()).ok().map(|s| s.offset_s);
        offset.map(|o| app.world().resource::<SignalClock>().now_s - o)
    };
    while replay_time(&mut app).is_none_or(|t| t < to_s - 1e-9) {
        app.update();
    }

    // What the controller decided this time: the replay logged it.
    let mut sources = app.world_mut().query::<&ReplaySource>();
    let replay = sources.single(app.world()).unwrap();
    let replayed: Vec<Decision> = (replay.command_log.iter())
        .map(|c| (c.tag.clone(), c.value, c.at_s - replay.offset_s))
        .collect();
    let after_warm_up = |decisions: &[Decision]| -> Vec<(String, Value, String)> {
        (decisions.iter())
            .filter(|(_, _, t)| *t >= from_s + WARM_UP_S && *t < to_s)
            .map(|(tag, value, t)| (tag.clone(), *value, format!("{t:.2}")))
            .collect()
    };
    assert_eq!(after_warm_up(&replayed), after_warm_up(&recorded));
    // ANCHOR_END: test
    // The window holds the fault: the heater switched off (and timed out)
    // and the belt stopped for the over-temperature, then restarted.
    let decided = after_warm_up(&recorded);
    let belt: Vec<_> = (decided.iter())
        .filter(|(tag, ..)| tag == "cell.belt_drive")
        .map(|(_, value, t)| (value.to_string(), t.as_str()))
        .collect();
    assert_eq!(belt, [("0".into(), "307.50"), ("0.5".into(), "344.50")]);
}
