//! # twin-core: the simulation half of the production-line digital twin
//!
//! This crate is the *model* of the twin (Chapter 27). It contains no
//! rendering, windowing, input or UI code, so the very same plugin runs:
//! - inside the windowed `twin-app` (with `twin-viz` drawing it),
//! - inside the headless `twin-headless` batch runner and BRP server,
//! - inside plain `cargo test` integration tests with `MinimalPlugins`.
//!
//! Required plugins: `MinimalPlugins` (or `DefaultPlugins`) and `StatesPlugin`
//! (part of `DefaultPlugins`).

use bevy::ecs::schedule::SingleThreadedExecutor;
use bevy::prelude::*;

pub mod config;
pub mod control;
pub mod events;
pub mod kpi;
pub mod model;
pub mod sim;

/// Everything a consumer of the twin usually needs.
pub mod prelude {
    pub use crate::config::{LineConfig, StationConfig};
    pub use crate::control::{SimSpeed, SimState};
    pub use crate::events::{
        Alarm, AlarmLog, PartCompleted, PartScrapped, StationFailed, StationRepaired,
    };
    pub use crate::kpi::{HourlyKpis, KpiHistory, LineKpis, Oee};
    pub use crate::model::*;
    pub use crate::sim::{PartSerials, fast_forward};
    pub use crate::{SimSystems, TwinCorePlugin, TwinStartup};
}

use config::LineConfig;
use control::*;
use events::*;
use kpi::*;
use sim::*;

// ANCHOR: sim_sets
/// The phases of one simulation tick, in order. Public so that other
/// plugins can schedule their own systems relative to the simulation.
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SimSystems {
    /// Time accounting for the state each station was in during the tick.
    Account,
    /// Breakdowns and repairs.
    Reliability,
    /// Work on the parts inside the stations.
    Process,
    /// Moving parts between stations and conveyors.
    Transfer,
    /// KPIs and history (read-only with respect to the model).
    Measure,
}

/// Startup set in which the line entities are spawned.
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TwinStartup;
// ANCHOR_END: sim_sets

// ANCHOR: plugin
/// The simulation plugin. Configure it with a `LineConfig`.
#[derive(Default)]
pub struct TwinCorePlugin {
    pub config: LineConfig,
}

impl Plugin for TwinCorePlugin {
    fn build(&self, app: &mut App) {
        // The twin owns the fixed clock: one tick = one simulation step.
        app.insert_resource(Time::<Fixed>::from_seconds(self.config.step_s))
            .insert_resource(self.config.clone())
            .init_resource::<PartSerials>()
            .init_resource::<SimSpeed>()
            .init_resource::<LineKpis>()
            .init_resource::<KpiHistory>()
            .init_resource::<AlarmLog>()
            .add_message::<PartCompleted>()
            .add_message::<PartScrapped>()
            .add_observer(log_failure)
            .add_observer(log_repair);

        // Run control. Registering the state for reflection lets remote
        // clients read `State<SimState>` and write `NextState<SimState>`.
        app.init_state::<SimState>()
            .register_type_mutable_state::<SimState>()
            .add_systems(OnEnter(SimState::Paused), pause_clock)
            .add_systems(OnEnter(SimState::Running), resume_clock)
            .add_systems(PreUpdate, apply_speed.run_if(resource_changed::<SimSpeed>));

        app.add_systems(Startup, config::spawn_line.in_set(TwinStartup));

        // A tick is a short chain of small systems over a handful of
        // entities: far too little work to spread over threads. The
        // single-threaded executor skips the coordination overhead; it made
        // headless runs three to four times faster on the author's machine.
        app.edit_schedule(FixedUpdate, |schedule| {
            schedule.set_executor(SingleThreadedExecutor::new());
        });

        // One simulation tick. The chain makes the order explicit; Bevy
        // inserts sync points between the sets, so commands (spawned and
        // despawned parts, triggered events) are applied between phases.
        app.configure_sets(
            FixedUpdate,
            (
                SimSystems::Account,
                SimSystems::Reliability,
                SimSystems::Process,
                SimSystems::Transfer,
                SimSystems::Measure,
            )
                .chain()
                .run_if(in_state(SimState::Running)),
        )
        .add_systems(
            FixedUpdate,
            (
                account_time.in_set(SimSystems::Account),
                fail_and_repair.in_set(SimSystems::Reliability),
                advance_work.in_set(SimSystems::Process),
                transfer_parts.in_set(SimSystems::Transfer),
                (update_kpis, record_history)
                    .chain()
                    .in_set(SimSystems::Measure),
            ),
        );
    }
}
// ANCHOR_END: plugin
