//! Run control: the application's loading state, whether the twin runs, and
//! its speed.
//!
//! Version 2 separates two questions that Volume 1 answered with one state:
//! - `AppState` says whether *this process* has a valid configuration
//!   (Volume 2, Chapter 1). It belongs to the process: it is never saved and
//!   never shared with other processes.
//! - `RunState`, a component on the line entity, says whether *the twin*
//!   runs. It is data, saved with a scenario and visible to remote clients.
//!   Buttons, keys, scripts and BRP clients write it.
//!
//! `SimState`, Volume 1's state, stays as a sub-state of `AppState::Ready`
//! that follows `RunState`, so run conditions such as
//! `in_state(SimState::Running)` and `OnEnter(SimState::Paused)` keep working
//! (decision 31 of the plan of this series).

use std::time::Duration;

use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;

use crate::model::ProductionLine;

// ANCHOR: app_state
/// What the process is doing about its configuration.
#[derive(States, Reflect, Debug, Default, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AppState {
    /// Waiting for the configuration (`twin2-scenarios` loads it from files).
    #[default]
    Loading,
    /// The configuration is valid and the line exists.
    Ready,
    /// The configuration could not be loaded or is invalid.
    Failed,
}

/// Whether the simulation advances. Exists only while the app is `Ready`,
/// and follows the line's `RunState`: never set it directly.
#[derive(SubStates, Reflect, Debug, Default, Clone, Copy, PartialEq, Eq, Hash)]
#[source(AppState = AppState::Ready)]
pub enum SimState {
    #[default]
    Running,
    Paused,
}
// ANCHOR_END: app_state

// ANCHOR: run_state
/// On the line entity: whether the twin runs. This is what a pause button,
/// a key, a script or a remote client writes.
#[derive(Component, Reflect, Debug, Default, Clone, Copy, PartialEq, Eq, Hash)]
#[reflect(Component)]
#[type_path = "twin"]
pub enum RunState {
    #[default]
    Running,
    Paused,
}

/// On the line entity: which run of this process the line belongs to, and
/// the simulated time at which it started. A rebuilt line starts a new run.
#[derive(Component, Reflect, Debug, Clone, Copy, PartialEq)]
#[reflect(Component)]
#[type_path = "twin"]
pub struct LineRun {
    pub number: u32,
    pub started_at_s: f64,
}

/// Keeps `SimState` in step with the line's `RunState`. Runs in `PreUpdate`,
/// so a change written during frame N takes effect in the state transition
/// of frame N + 1, as a write to `NextState` did in Volume 1.
pub(crate) fn follow_run_state(
    lines: Query<&RunState, (With<ProductionLine>, Changed<RunState>)>,
    mut next: ResMut<NextState<SimState>>,
) {
    for run_state in &lines {
        next.set_if_different(match run_state {
            RunState::Running => SimState::Running,
            RunState::Paused => SimState::Paused,
        });
    }
}
// ANCHOR_END: run_state

// ANCHOR: sim_clock
/// On the line entity: the twin's simulated time, in seconds (Volume 2,
/// Chapter 3). Bevy's `Time<Fixed>` belongs to the process: it starts at
/// zero in every process, cannot be set back, and keeps counting while a
/// paused line skips its ticks. It says how long a tick is; this clock says
/// what time it is. It advances only in ticks that run the simulation, and a
/// scenario saves it with the line.
#[derive(Component, Reflect, Debug, Default, Clone, Copy, PartialEq)]
#[reflect(Component, Default)]
#[type_path = "twin"]
pub struct SimClock {
    pub now_s: f64,
}

/// The first system of every tick (`SimSystems::Clock`), so every other
/// system of the tick reads the time at its end, as it read
/// `Time<Fixed>::elapsed` before.
pub(crate) fn advance_clock(time: Res<Time>, mut clocks: Query<&mut SimClock>) {
    for mut clock in &mut clocks {
        clock.now_s += time.delta_secs_f64();
    }
}
// ANCHOR_END: sim_clock

// ANCHOR: scenario_requests
/// A request to save the twin's state as a scenario (Volume 2, Chapter 3).
/// Like `RunState`, it is the same for every front end: a button, a key, a
/// script or a remote client (`world.trigger_event` over BRP) triggers it.
/// `twin2-scenarios` performs it; without its plugin, nothing happens.
#[derive(Event, Reflect, Debug, Default, Clone, PartialEq)]
#[reflect(Event, Default)]
#[type_path = "twin"]
pub struct SaveScenario {
    /// The file's name in the scenario folder, without `.scn.ron`; empty:
    /// a name from the run and its time.
    pub name: String,
    pub note: String,
}

/// A request to load a scenario from the scenario folder.
#[derive(Event, Reflect, Debug, Default, Clone, PartialEq)]
#[reflect(Event, Default)]
#[type_path = "twin"]
pub struct LoadScenario {
    /// The file's name, without `.scn.ron`; empty: the newest file.
    pub name: String,
}

/// What became of the last save or load request, for dashboards and remote
/// clients.
#[derive(Resource, Reflect, Debug, Default, Clone, PartialEq)]
#[reflect(Resource)]
#[type_path = "twin"]
pub struct ScenarioStatus {
    pub ok: bool,
    pub message: String,
}
// ANCHOR_END: scenario_requests

// ANCHOR: sim_speed
/// On the line entity: simulated seconds per real second (1.0 = real
/// time). Like `RunState`, a button, a key, a script or a remote client
/// writes it. Unlike `RunState`, it is how fast this process runs the twin,
/// not part of the twin's state: a scenario does not save it, and a rebuilt
/// or loaded line keeps the speed of the line it replaces.
#[derive(Component, Reflect, Debug, Clone, Copy, PartialEq)]
#[reflect(Component, Default)]
#[type_path = "twin"]
pub struct SimSpeed(pub f64);
// ANCHOR_END: sim_speed

impl Default for SimSpeed {
    fn default() -> Self {
        Self(1.0)
    }
}

/// Stops the virtual clock: no fixed steps accumulate and the simulated
/// time (the basis of every KPI) stands still. Runs on entering
/// `SimState::Paused`, and on entering `AppState::Loading`, so that a run
/// starts at the same simulated time however long loading took.
pub(crate) fn pause_clock(mut time: ResMut<Time<Virtual>>) {
    time.pause();
}

pub(crate) fn resume_clock(mut time: ResMut<Time<Virtual>>) {
    time.unpause();
}

/// The speed the first line starts at (`TwinCorePlugin::speed`).
#[derive(Resource, Debug, Clone, Copy)]
pub(crate) struct StartSpeed(pub f64);

// ANCHOR: apply_speed
/// Applies the line's `SimSpeed` to the virtual clock whenever it changes,
/// and when a new line appears (an added component counts as changed).
pub(crate) fn apply_speed(
    speed: Single<&SimSpeed, (With<ProductionLine>, Changed<SimSpeed>)>,
    strategy: Res<TimeUpdateStrategy>,
    mut time: ResMut<Time<Virtual>>,
) {
    time.set_relative_speed_f64(speed.0);
    // `Time<Virtual>` clamps every frame's *scaled* delta to `max_delta`
    // (250 ms by default). At 60 fps that silently caps the speed at about
    // 15x, so the cap has to grow with the speed. When time is driven
    // manually (tests, batch runs), the driver owns `max_delta` instead.
    if matches!(*strategy, TimeUpdateStrategy::Automatic) {
        time.set_max_delta(Duration::from_secs_f64(0.25 * speed.0.max(1.0)));
    }
}
// ANCHOR_END: apply_speed
