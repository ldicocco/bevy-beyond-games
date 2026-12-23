// harness: headless
//! Operating modes of a quality-control instrument, modeled with states.
//!
//! A spectrometer at the end of the production line goes through
//! Idle -> Calibrating -> Acquiring <-> Paused -> Report -> Idle. While it
//! acquires, a sub-state selects the acquisition mode, and a computed state
//! `Busy` (the sample door must stay locked) is derived from the main state.
//! An operator script drives the instrument; the app exits by itself.
//!
//! Demonstrates: `States`, `init_state`, `NextState::set`/`set_if_different`,
//! `OnEnter`/`OnExit`/`OnTransition`, `in_state`, `state_changed`,
//! `SubStates`, `ComputedStates`, `StateTransitionEvent`, `DespawnOnExit`,
//! `StatesPlugin` with `MinimalPlugins`.
//!
//! Run with: `cargo run --example ch10_instrument_modes`

use std::fmt::Display;

use bevy::diagnostic::FrameCount;
use bevy::prelude::*;
use bevy::state::app::StatesPlugin;

// ANCHOR: states
/// The main operating mode of the instrument.
#[derive(States, Default, Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum Instrument {
    #[default]
    Idle,
    Calibrating,
    Acquiring,
    Paused,
    Report,
}

/// Only exists while a measurement run is in progress (acquiring or paused).
/// It can be changed freely while it exists, and keeps its value across a pause.
#[derive(SubStates, Default, Clone, Copy, PartialEq, Eq, Hash, Debug)]
#[source(Instrument = Instrument::Acquiring | Instrument::Paused)]
enum AcquisitionMode {
    #[default]
    Survey,
    Fine,
}

/// Derived, never set by hand: the sample door must stay locked.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
struct Busy;

impl ComputedStates for Busy {
    type SourceStates = Instrument;

    // Acquiring -> Paused recomputes `Some(Busy)` again; don't treat that
    // as leaving and re-entering `Busy`.
    const ALLOW_SAME_STATE_TRANSITIONS: bool = false;

    fn compute(instrument: Instrument) -> Option<Self> {
        match instrument {
            Instrument::Calibrating | Instrument::Acquiring | Instrument::Paused => {
                Some(Busy)
            }
            Instrument::Idle | Instrument::Report => None,
        }
    }
}
// ANCHOR_END: states

#[derive(Component)]
struct ReferenceStandard;

#[derive(Component)]
struct DoorInterlock;

#[derive(Resource, Default)]
struct Calibration {
    scans_left: u32,
}

#[derive(Resource, Default)]
struct Measurements {
    runs_completed: u32,
    survey: Vec<f64>,
    fine: Vec<f64>,
}

fn log(frame: &FrameCount, schedule: &str, message: impl Display) {
    println!("[{:>2}] {schedule:<26} {message}", frame.0);
}

// ANCHOR: operator
/// What the operator does, and at which frame.
#[derive(Clone, Copy, Debug)]
enum Action {
    Start,
    Recalibrate,
    FineMode,
    Pause,
    PauseAgain,
    Resume,
    Stop,
}

const SCRIPT: &[(u32, Action)] = &[
    (1, Action::Start),
    (3, Action::Recalibrate),
    (9, Action::FineMode),
    (11, Action::Pause),
    (13, Action::PauseAgain),
    (15, Action::Resume),
    (18, Action::Stop),
];

fn operator(
    frame: Res<FrameCount>,
    mut instrument: ResMut<NextState<Instrument>>,
    mut mode: ResMut<NextState<AcquisitionMode>>,
) {
    for &(_, action) in SCRIPT.iter().filter(|(at, _)| *at == frame.0) {
        log(&frame, "Update", format!("operator: {action:?}"));
        match action {
            Action::Start => instrument.set(Instrument::Calibrating),
            // `set` to the current state is an identity transition:
            // OnExit and OnEnter run again, restarting the calibration.
            Action::Recalibrate => instrument.set(Instrument::Calibrating),
            Action::FineMode => mode.set(AcquisitionMode::Fine),
            Action::Pause => instrument.set(Instrument::Paused),
            // Pressing Pause twice must not run the Paused schedules twice.
            Action::PauseAgain => instrument.set_if_different(Instrument::Paused),
            Action::Resume => instrument.set(Instrument::Acquiring),
            Action::Stop => instrument.set(Instrument::Report),
        }
    }
}
// ANCHOR_END: operator

// ANCHOR: calibration
fn start_calibration(
    frame: Res<FrameCount>,
    mut calibration: ResMut<Calibration>,
    mut commands: Commands,
) {
    calibration.scans_left = 3;
    // Despawned automatically when we leave Calibrating, however we leave it.
    commands.spawn((ReferenceStandard, DespawnOnExit(Instrument::Calibrating)));
    log(
        &frame,
        "OnEnter(Calibrating)",
        "reference standard inserted",
    );
}

fn calibrate(
    frame: Res<FrameCount>,
    mut calibration: ResMut<Calibration>,
    mut next: ResMut<NextState<Instrument>>,
) {
    calibration.scans_left -= 1;
    let message = format!("calibrating, scans left: {}", calibration.scans_left);
    log(&frame, "Update", message);
    if calibration.scans_left == 0 {
        next.set(Instrument::Acquiring);
    }
}
// ANCHOR_END: calibration

// ANCHOR: run_lifecycle
fn begin_run(frame: Res<FrameCount>, mut data: ResMut<Measurements>) {
    data.survey.clear();
    data.fine.clear();
    log(
        &frame,
        "OnTransition(Cal.->Acq.)",
        "new run, buffers cleared",
    );
}

fn resume_run(frame: Res<FrameCount>) {
    log(&frame, "OnTransition(Paused->Acq.)", "resumed, data kept");
}

fn pause_run(frame: Res<FrameCount>) {
    log(&frame, "OnEnter(Paused)", "acquisition halted");
}
// ANCHOR_END: run_lifecycle

// ANCHOR: acquisition
/// A deterministic stand-in for the detector signal.
fn absorbance(frame: u32, i: u32) -> f64 {
    1.0 + 0.05 * (f64::from(frame * 4 + i) * 0.7).sin()
}

fn acquire_survey(frame: Res<FrameCount>, mut data: ResMut<Measurements>) {
    data.survey.push(absorbance(frame.0, 0)); // one coarse spectrum per scan
}

fn acquire_fine(frame: Res<FrameCount>, mut data: ResMut<Measurements>) {
    // Four fine spectra per scan.
    data.fine.extend((0..4).map(|i| absorbance(frame.0, i)));
}
// ANCHOR_END: acquisition

// ANCHOR: busy
fn lock_door(frame: Res<FrameCount>, mut commands: Commands) {
    // DespawnOnExit also works with computed states.
    commands.spawn((DoorInterlock, DespawnOnExit(Busy)));
    log(&frame, "OnEnter(Busy)", "sample door locked");
}

fn unlock_door(frame: Res<FrameCount>) {
    log(&frame, "OnExit(Busy)", "sample door unlocked");
}
// ANCHOR_END: busy

// ANCHOR: report
fn write_report(
    frame: Res<FrameCount>,
    mut data: ResMut<Measurements>,
    mut next: ResMut<NextState<Instrument>>,
) {
    let count = data.survey.len() + data.fine.len();
    let mean = data.survey.iter().chain(&data.fine).sum::<f64>() / count as f64;
    log(
        &frame,
        "OnEnter(Report)",
        format!(
            "{count} spectra ({} survey, {} fine), mean {mean:.4}",
            data.survey.len(),
            data.fine.len()
        ),
    );
    data.runs_completed += 1;
    next.set(Instrument::Idle);
}

fn enter_idle(
    frame: Res<FrameCount>,
    data: Res<Measurements>,
    mut exit: MessageWriter<AppExit>,
) {
    log(&frame, "OnEnter(Idle)", "ready");
    if data.runs_completed > 0 {
        exit.write(AppExit::Success);
    }
}
// ANCHOR_END: report

// ANCHOR: observability
/// Sub-states appear and disappear: the transition message shows `None`.
fn log_mode_transitions(
    frame: Res<FrameCount>,
    mut transitions: MessageReader<StateTransitionEvent<AcquisitionMode>>,
) {
    for t in transitions.read() {
        // At startup, a message records that the sub-state does not exist yet.
        if t.exited.is_none() && t.entered.is_none() {
            continue;
        }
        // Messages are also written when the value did not change.
        let note = if t.exited == t.entered {
            " (unchanged)"
        } else {
            ""
        };
        let message =
            format!("AcquisitionMode {:?} -> {:?}{note}", t.exited, t.entered);
        log(&frame, "Update", message);
    }
}

/// Runs only in frames where `State<Instrument>` changed.
fn audit_scoped_entities(
    frame: Res<FrameCount>,
    state: Res<State<Instrument>>,
    references: Query<(), With<ReferenceStandard>>,
    interlocks: Query<(), With<DoorInterlock>>,
) {
    let message = format!(
        "now {:?}: {} reference standard, {} interlock",
        state.get(),
        references.iter().count(),
        interlocks.iter().count()
    );
    log(&frame, "Update", message);
}
// ANCHOR_END: observability

fn main() {
    // ANCHOR: app
    App::new()
        // MinimalPlugins has no StatesPlugin: add it, or init_state panics.
        .add_plugins((MinimalPlugins, StatesPlugin))
        .init_state::<Instrument>()
        .add_sub_state::<AcquisitionMode>()
        .add_computed_state::<Busy>()
        .init_resource::<Calibration>()
        .init_resource::<Measurements>()
        // Transition schedules
        .add_systems(OnEnter(Instrument::Idle), enter_idle)
        .add_systems(OnEnter(Instrument::Calibrating), start_calibration)
        .add_systems(
            OnTransition {
                exited: Instrument::Calibrating,
                entered: Instrument::Acquiring,
            },
            begin_run,
        )
        .add_systems(
            OnTransition {
                exited: Instrument::Paused,
                entered: Instrument::Acquiring,
            },
            resume_run,
        )
        .add_systems(OnEnter(Instrument::Paused), pause_run)
        .add_systems(OnEnter(Instrument::Report), write_report)
        .add_systems(OnEnter(Busy), lock_door)
        .add_systems(OnExit(Busy), unlock_door)
        // Per-frame systems, gated by state
        .add_systems(
            Update,
            (
                operator,
                calibrate.run_if(in_state(Instrument::Calibrating)),
                acquire_survey.run_if(
                    in_state(Instrument::Acquiring)
                        .and_then(in_state(AcquisitionMode::Survey)),
                ),
                acquire_fine.run_if(
                    in_state(Instrument::Acquiring)
                        .and_then(in_state(AcquisitionMode::Fine)),
                ),
                log_mode_transitions,
                audit_scoped_entities.run_if(state_changed::<Instrument>),
            )
                .chain(),
        )
        .run();
    // ANCHOR_END: app
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The main state, the sub-state if it exists, and whether `Busy` exists.
    fn states(app: &App) -> (Instrument, Option<AcquisitionMode>, bool) {
        let world = app.world();
        (
            *world.resource::<State<Instrument>>().get(),
            world
                .get_resource::<State<AcquisitionMode>>()
                .map(|mode| *mode.get()),
            world.contains_resource::<State<Busy>>(),
        )
    }

    fn go_to(app: &mut App, instrument: Instrument) {
        app.world_mut()
            .resource_mut::<NextState<Instrument>>()
            .set(instrument);
        app.update();
    }

    #[test]
    fn sub_state_and_computed_state_follow_the_main_state() {
        let mut app = App::new();
        app.add_plugins(StatesPlugin)
            .init_state::<Instrument>()
            .add_sub_state::<AcquisitionMode>()
            .add_computed_state::<Busy>();
        app.update();
        assert_eq!(states(&app), (Instrument::Idle, None, false));

        go_to(&mut app, Instrument::Calibrating);
        assert_eq!(states(&app), (Instrument::Calibrating, None, true));

        go_to(&mut app, Instrument::Acquiring);
        let survey = Some(AcquisitionMode::Survey);
        assert_eq!(states(&app), (Instrument::Acquiring, survey, true));

        // The sub-state keeps its value across a pause.
        app.world_mut()
            .resource_mut::<NextState<AcquisitionMode>>()
            .set(AcquisitionMode::Fine);
        app.update();
        go_to(&mut app, Instrument::Paused);
        let fine = Some(AcquisitionMode::Fine);
        assert_eq!(states(&app), (Instrument::Paused, fine, true));

        go_to(&mut app, Instrument::Report);
        assert_eq!(states(&app), (Instrument::Report, None, false));
    }

    #[test]
    fn recalibrating_restarts_the_scans_with_one_reference_standard() {
        let mut app = App::new();
        app.add_plugins(StatesPlugin)
            .init_resource::<FrameCount>()
            .init_resource::<Calibration>()
            .init_state::<Instrument>()
            .add_systems(OnEnter(Instrument::Calibrating), start_calibration)
            .add_systems(Update, calibrate.run_if(in_state(Instrument::Calibrating)));
        let standards = |app: &mut App| {
            let world = app.world_mut();
            let mut query = world.query_filtered::<(), With<ReferenceStandard>>();
            query.iter(world).count()
        };
        let scans_left = |app: &App| app.world().resource::<Calibration>().scans_left;
        app.update();

        // Entering Calibrating inserts a standard; the first scan follows.
        go_to(&mut app, Instrument::Calibrating);
        assert_eq!((scans_left(&app), standards(&mut app)), (2, 1));
        // The identity transition exits and enters again: a fresh standard and
        // a restarted count, not a second standard.
        go_to(&mut app, Instrument::Calibrating);
        assert_eq!((scans_left(&app), standards(&mut app)), (2, 1));

        // Two more scans, then the transition to Acquiring removes the standard.
        for _ in 0..3 {
            app.update();
        }
        let state = *app.world().resource::<State<Instrument>>().get();
        assert_eq!((state, standards(&mut app)), (Instrument::Acquiring, 0));
    }
}
