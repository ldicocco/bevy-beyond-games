//! Ten minutes of Chapter 6's cell, recorded: the plant, its controller and
//! its imperfect sensors, with two faults along the way.
//!
//! - 120 s to 126 s: the oven's temperature transmitter goes silent.
//! - 300 s: the heater's contactor welds shut; a command to switch the
//!   heater off times out, the oven overheats, and the controller stops the
//!   belt.
//! - 340 s: maintenance replaces the contactor.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::Duration;

use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use ch06_signals::cell::{CellPlant, CellPlugin, CellSignals, RUN_SEED, STEP_S};
use twin2_recording::prelude::*;
use twin2_signals::prelude::*;

// ANCHOR: timeline
/// How long the scenario runs, and when things happen (simulated seconds).
pub const DURATION_S: f64 = 600.0;
pub const SILENT_FROM_S: f64 = 120.0;
pub const SILENT_UNTIL_S: f64 = 126.0;
pub const WELD_AT_S: f64 = 300.0;
pub const REPAIR_AT_S: f64 = 340.0;
// ANCHOR_END: timeline

/// The cell's tag map is Chapter 6's file, loaded from that crate's assets.
pub const CELL_ASSETS: &str = "../ch06-signals/assets";

/// Where the scenario records to.
#[derive(Resource, Clone)]
pub struct RecordTo(pub PathBuf);

/// Something the scenario did, for programs that tell the story.
#[derive(Event, Clone, Debug)]
pub struct Happened {
    pub at_s: f64,
    pub what: String,
}

// ANCHOR: record_app
/// The cell of Chapter 6, recorded into `path` from its first step. Every
/// update advances the simulation by one step of 50 ms.
pub fn record_app(path: PathBuf) -> App {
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
        McapRecorderPlugin,
        CellPlugin,
    ))
    .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f64(
        STEP_S,
    )))
    .insert_resource(RecordTo(path))
    .add_systems(
        FixedPreUpdate,
        (start_recorder, script).run_if(resource_exists::<CellSignals>),
    );
    app
}
// ANCHOR_END: record_app

// ANCHOR: start_recorder
/// At the first step, once the cell's signals exist: start the recorder,
/// with what a reader of the file will need to know.
fn start_recorder(
    mut started: Local<bool>,
    target: Res<RecordTo>,
    time: Res<Time>,
    mut commands: Commands,
) {
    if std::mem::replace(&mut *started, true) {
        return;
    }
    let info = BTreeMap::from([
        ("application".to_string(), "ch17_record".to_string()),
        ("version".to_string(), env!("CARGO_PKG_VERSION").to_string()),
        (
            "plant".to_string(),
            "Chapter 6's cell (cell.tags.csv)".to_string(),
        ),
        ("run_seed".to_string(), RUN_SEED.to_string()),
        ("step_s".to_string(), STEP_S.to_string()),
    ]);
    commands.queue(StartRecording {
        path: target.0.clone(),
        info,
        settings: RecorderSettings::default(),
    });
    commands.trigger(Happened {
        at_s: time.elapsed_secs_f64(),
        what: "recorder started".into(),
    });
}
// ANCHOR_END: start_recorder

// ANCHOR: script
/// The faults, at the start of their step (as in Chapter 6's `script`).
fn script(
    time: Res<Time>,
    signals: Res<CellSignals>,
    mut plant: Single<&mut CellPlant>,
    mut sims: Query<&mut SimulatedSignal>,
    mut commands: Commands,
) -> Result {
    let now = time.elapsed_secs_f64();
    let reached = |t: f64| now + 1e-9 >= t && now - time.delta_secs_f64() + 1e-9 < t;
    let mut happened = |what: &str| {
        commands.trigger(Happened {
            at_s: now,
            what: what.into(),
        })
    };
    let mut transmitter = sims.get_mut(signals.oven_temp)?;
    if reached(SILENT_FROM_S) {
        transmitter.imperfections.dropout = 1.0;
        happened("fault: the temperature transmitter goes silent");
    }
    if reached(SILENT_UNTIL_S) {
        transmitter.imperfections.dropout = 0.02;
        happened("the transmitter is back");
    }
    if reached(WELD_AT_S) {
        plant.welded = true;
        happened("fault: the heater's contactor welds shut");
    }
    if reached(REPAIR_AT_S) {
        plant.welded = false;
        happened("repair: the contactor is replaced");
    }
    Ok(())
}
// ANCHOR_END: script

/// Runs a recording app to the end of the scenario and finishes the file.
pub fn run_to_end(app: &mut App) -> Result<RecordingStats> {
    app.finish();
    app.cleanup();
    while app
        .world()
        .get_resource::<SignalClock>()
        .is_none_or(|clock| clock.now_s < DURATION_S - 1e-9)
    {
        app.update();
    }
    Ok(stop_recording(app.world_mut())?)
}
