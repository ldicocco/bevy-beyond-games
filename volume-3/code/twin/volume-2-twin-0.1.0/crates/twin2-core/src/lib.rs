//! # twin2-core: the simulation half of the production-line digital twin
//!
//! Version 2 of the twin starts from a copy of Volume 1's `twin-core` at the
//! git tag `volume-1-twin`. The chapters of this volume change it piece by
//! piece, and Chapter 20 lists every change.
//!
//! This crate is the *model* of the twin (Volume 1, Chapter 27). It contains no
//! rendering, windowing, input or UI code, so the very same plugin runs:
//! - inside the windowed `twin2-app` (with `twin2-viz` drawing it),
//! - inside the headless `twin2-headless` batch runner and BRP server,
//! - inside plain `cargo test` integration tests with `MinimalPlugins`.
//!
//! Required plugins: `MinimalPlugins` (or `DefaultPlugins`) and `StatesPlugin`
//! (part of `DefaultPlugins`).
//!
//! `TwinCorePlugin` adds two plugins (refactoring 1 of the plan of this
//! series): `TwinModelPlugin`, the types, resources and messages of the
//! model, and `TwinSimPlugin`, everything that runs. A tool that only loads,
//! inspects or saves scenarios needs the first alone.
//!
//! Two ways to start, chosen with `TwinCorePlugin::config`:
//! - with a `LineConfig` (tests, tools that build the line in code): the app
//!   is in `AppState::Ready` from the first frame;
//! - without one: the app starts in `AppState::Loading`, and another plugin
//!   (`twin2-scenarios` loads the configuration files) inserts the
//!   `LineConfig` and moves the app on to `Ready` or `Failed`.

use bevy::ecs::schedule::{ScheduleLabel, SingleThreadedExecutor};
use bevy::prelude::*;
use bevy_rand::prelude::EntropyPlugin;

pub mod cell;
pub mod config;
pub mod control;
pub mod decisions;
pub mod delivery;
pub mod events;
pub mod kpi;
pub mod model;
pub mod random;
pub mod saved;
pub mod signals;
pub mod sim;
pub mod transport;

/// Everything a consumer of the twin usually needs.
pub mod prelude {
    pub use crate::cell::{CellConfig, CellRng, DiscreteCell};
    pub use crate::config::{
        BuiltLine, CellControl, ConveyorConfig, LineChange, LineConfig,
        LineReconfigured, RebuildLine, SignalProgram, StationConfig, line_clock,
    };
    pub use crate::control::{
        AppState, LineRun, LoadScenario, RunState, SaveScenario, ScenarioStatus,
        SimClock, SimSpeed, SimState,
    };
    pub use crate::decisions::{
        Controller, Controllers, Dispatch, DispatchDecision, Question, RuleRef,
        RuleVersion, RuleVersions, Service, ServiceDecision, StationRules, WaitingPart,
        ask,
    };
    pub use crate::delivery::{DiscreteDelivery, ToteDock, VehiclesConfig};
    pub use crate::events::{
        Alarm, AlarmLog, PartCompleted, PartScrapped, StationFailed, StationRepaired,
        StationServiced,
    };
    pub use crate::kpi::{HourlyKpis, KpiHistory, LineKpis, Oee, run_time_s};
    pub use crate::model::*;
    pub use crate::random::{
        ChaCha8Rng, CycleTimeRng, FailureRng, OrdersRng, QualityRng, RepairRng,
        StationStreams, stream_rng, stream_seed,
    };
    pub use crate::saved::{SavedExtras, saved_components, saved_components_with};
    pub use crate::signals::{
        InfeedSignals, ProcessValue, SignalControllers, StationSignals,
        TwinSignalsPlugin, TwinSignalsSync, TwinSources, station_prefix, twin_tag_map,
    };
    pub use crate::sim::{PartSerials, fast_forward};
    pub use crate::transport::{BELT_TOP_M, BeltPath, belt_path, discrete_positions};
    pub use crate::{
        SimSystems, TwinCorePlugin, TwinModelPlugin, TwinSimPlugin, TwinStartup,
    };
}

use config::{LineConfig, LineReconfigured};
use control::*;
use events::*;
use kpi::*;
use random::{ChaCha8Rng, global_seed};
use sim::*;

// ANCHOR: sim_sets
/// The phases of one simulation tick, in order. Public so that other
/// plugins can schedule their own systems relative to the simulation.
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SimSystems {
    /// The model's clock (`SimClock`) advances by one step.
    Clock,
    /// Time accounting for the state each station was in during the tick.
    Account,
    /// Breakdowns and repairs.
    Reliability,
    /// Work on the parts inside the stations.
    Process,
    /// The transports decide which parts have reached the arrival ends of
    /// their conveyors, and whether the entries are clear (Volume 2,
    /// Chapter 8).
    Transport,
    /// Moving parts between stations and conveyors.
    Transfer,
    /// KPIs and history (read-only with respect to the model).
    Measure,
}

/// The set in `OnEnter(AppState::Ready)` in which the line is spawned.
/// Order systems that need the line `.after(TwinStartup)` in that schedule.
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TwinStartup;
// ANCHOR_END: sim_sets

// ANCHOR: plugin
/// The twin's core: the model and its simulation.
pub struct TwinCorePlugin {
    /// `Some`: start `Ready`, with this line. `None` (the default): start in
    /// `AppState::Loading` and wait for another plugin to provide the line.
    pub config: Option<LineConfig>,
    /// The speed the first line runs at (`SimSpeed`); 1.0, real time, by
    /// default. Later lines keep the speed of the line they replace.
    pub speed: f64,
}

impl Default for TwinCorePlugin {
    fn default() -> Self {
        Self {
            config: None,
            speed: 1.0,
        }
    }
}

impl TwinCorePlugin {
    /// Starts `Ready`, with this line.
    pub fn with_config(mut self, config: LineConfig) -> Self {
        self.config = Some(config);
        self
    }

    /// The first line runs at this speed.
    pub fn with_speed(mut self, speed: f64) -> Self {
        self.speed = speed;
        self
    }
}

impl Plugin for TwinCorePlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(control::StartSpeed(self.speed));
        match &self.config {
            Some(config) => {
                // The twin owns the fixed clock: one tick = one simulation
                // step. (`spawn_line` sets it again from the configuration.)
                app.insert_resource(Time::<Fixed>::from_seconds(config.step_s))
                    .insert_resource(config.clone())
                    .insert_state(AppState::Ready);
            }
            None => {
                app.init_state::<AppState>();
            }
        }
        // The sensors and actuators of every station (Volume 2, Chapter 6).
        app.add_plugins((TwinModelPlugin, TwinSimPlugin, signals::TwinSignalsPlugin));
    }
}
// ANCHOR_END: plugin

// ANCHOR: model_plugin
/// The model: its types, its resources and its messages, and nothing that
/// runs. Enough to load, inspect and save a scenario (refactoring 1).
pub struct TwinModelPlugin;

impl Plugin for TwinModelPlugin {
    fn build(&self, app: &mut App) {
        // Random streams (Volume 2, Chapter 2): registers `ChaCha8Rng` for
        // reflection and serialization, and spawns the global generator,
        // which `spawn_line` reseeds from the run seed for every run.
        if !app.is_plugin_added::<EntropyPlugin<ChaCha8Rng>>() {
            let seed = app
                .world()
                .get_resource::<LineConfig>()
                .map_or(0, |c| c.seed);
            app.add_plugins(EntropyPlugin::<ChaCha8Rng>::with_seed(global_seed(seed)));
        }
        // The line-wide state is on the line entity (refactoring 10): the
        // line requires it, and a scenario saves it with the line.
        app.init_resource::<ScenarioStatus>()
            .register_type::<model::Transport>()
            .register_type::<model::LineExit>()
            .register_type::<(cell::DiscreteCell, cell::CellRng)>()
            .register_type::<(delivery::ToteDock, delivery::DiscreteDelivery)>()
            // Nobody decides until a controller is registered (Chapter 4).
            .init_resource::<decisions::Controllers>()
            .add_message::<PartCompleted>()
            .add_message::<PartScrapped>()
            .add_message::<LineReconfigured>();
    }
}
// ANCHOR_END: model_plugin

// ANCHOR: sim_plugin
/// The simulation: run control, building the line and following its
/// configuration, and the tick. Requires `TwinModelPlugin` and an `AppState`
/// (`TwinCorePlugin` provides both).
pub struct TwinSimPlugin;

impl Plugin for TwinSimPlugin {
    fn build(&self, app: &mut App) {
        app.add_observer(log_failure)
            .add_observer(log_repair)
            .add_observer(log_service);

        // Run control. Remote clients read both states through reflection;
        // they pause the twin by writing the line's `RunState`.
        app.add_sub_state::<SimState>()
            .register_type_state::<AppState>()
            .register_type_state::<SimState>()
            .add_systems(OnEnter(AppState::Loading), pause_clock)
            .add_systems(OnEnter(SimState::Paused), pause_clock)
            .add_systems(OnEnter(SimState::Running), resume_clock)
            .add_systems(
                PreUpdate,
                (
                    apply_speed,
                    follow_run_state.run_if(in_state(AppState::Ready)),
                ),
            );

        // The line exists while the app is `Ready`, and follows `LineConfig`.
        app.add_systems(
            OnEnter(AppState::Ready),
            config::spawn_line.in_set(TwinStartup),
        )
        .add_systems(
            Update,
            config::follow_line_config.run_if(
                in_state(AppState::Ready)
                    .and_then(resource_exists_and_changed::<LineConfig>),
            ),
        );

        // ANCHOR: fixed_executors
        // A tick is a short chain of small systems over a handful of
        // entities: far too little work to spread over threads. The
        // single-threaded executor skips the coordination overhead; it made
        // headless runs three to four times faster on the author's machine.
        // The other four fixed schedules run as often. In the discrete mode
        // they hold only a few of Bevy's own systems (`FixedPostUpdate` one
        // that tells the message queues a fixed step ran), and on the default
        // executor they cost more than the tick (Volume 2, Chapter 20), so
        // they get it too.
        for schedule in [
            FixedFirst.intern(),
            FixedPreUpdate.intern(),
            FixedUpdate.intern(),
            FixedPostUpdate.intern(),
            FixedLast.intern(),
        ] {
            app.edit_schedule(schedule, |schedule| {
                schedule.set_executor(SingleThreadedExecutor::new());
            });
        }
        // ANCHOR_END: fixed_executors

        // One simulation tick. The chain makes the order explicit; Bevy
        // inserts sync points between the sets, so commands (spawned and
        // despawned parts, triggered events) are applied between phases.
        // Only ticks that run the simulation advance the model's clock.
        app.configure_sets(
            FixedUpdate,
            (
                SimSystems::Clock,
                SimSystems::Account,
                SimSystems::Reliability,
                SimSystems::Process,
                SimSystems::Transport,
                SimSystems::Transfer,
                SimSystems::Measure,
            )
                .chain()
                .run_if(in_state(SimState::Running)),
        )
        .add_systems(
            FixedUpdate,
            (
                advance_clock.in_set(SimSystems::Clock),
                account_time.in_set(SimSystems::Account),
                // The second decision point follows the failures (Chapter 4).
                (fail_and_repair, ask_service)
                    .chain()
                    .in_set(SimSystems::Reliability),
                advance_work.in_set(SimSystems::Process),
                // The discrete transport; the physical one is
                // `twin2-physics`'s (Volume 2, Chapter 8).
                transport::arrive_after_transit.in_set(SimSystems::Transport),
                transfer_parts.in_set(SimSystems::Transfer),
                (update_kpis, record_history)
                    .chain()
                    .in_set(SimSystems::Measure),
                // The cell after the line, in the discrete mode (Chapter 11),
                // and the vehicles that take the totes away (Chapter 12).
                (cell::run_discrete_cells, delivery::run_discrete_delivery)
                    .chain()
                    .after(SimSystems::Transfer)
                    .before(SimSystems::Measure)
                    .run_if(in_state(SimState::Running)),
            ),
        );
    }
}
// ANCHOR_END: sim_plugin
