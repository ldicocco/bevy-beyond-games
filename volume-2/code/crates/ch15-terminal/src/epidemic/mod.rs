//! Volume 1's agent-based SIR epidemic (Volume 1, Chapter 11), as a library
//! that both programs of this chapter use.
//!
//! The model, dynamics and metrics are copied from Volume 1's
//! `ch11_epidemic` example. Volume 1 added the systems of a simulated day to
//! `Update`, so one `app.update()` was one day; here they run in a schedule
//! of their own, `SimDay`, and the program decides when to run it.

use bevy::ecs::schedule::ScheduleLabel;
use bevy::prelude::*;

pub mod dynamics;
pub mod metrics;
pub mod model;

pub use metrics::{DailyCounts, Summary, TimeSeries};
pub use model::{Mobility, SimParams};

// ANCHOR: sim_day
/// One simulated day: the model's dynamics and metrics, in order.
///
/// Nothing runs this schedule by itself. A batch program runs it once per
/// update (`OneDayPerUpdate`); a dashboard runs it zero, one or many times
/// per update, depending on its pace.
#[derive(ScheduleLabel, Clone, Debug, PartialEq, Eq, Hash)]
pub struct SimDay;

/// Runs one simulated day, unless the epidemic is already over.
/// Returns whether a day was simulated.
pub fn run_day(world: &mut World) -> bool {
    if is_over(world) {
        return false;
    }
    world.run_schedule(SimDay);
    true
}

/// Whether the run has ended: nobody is infected, or the day limit is reached.
pub fn is_over(world: &World) -> bool {
    let max_days = world.resource::<SimParams>().max_days;
    world.resource::<TimeSeries>().is_over(max_days)
}
// ANCHOR_END: sim_day

/// The model, its dynamics and its metrics: everything except a driver.
pub struct EpidemicPlugin {
    pub params: SimParams,
}

impl Plugin for EpidemicPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((
            model::ModelPlugin {
                params: self.params.clone(),
            },
            dynamics::DynamicsPlugin,
            metrics::MetricsPlugin,
        ));
    }
}

// ANCHOR: one_day_per_update
/// The batch driver: one simulated day per `app.update()`, as in Volume 1,
/// and `AppExit::Success` in the update that simulates the last day.
pub struct OneDayPerUpdate;

impl Plugin for OneDayPerUpdate {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, one_day);
    }
}

/// Simulates one day and writes `AppExit::Success` once the run is over.
pub fn one_day(world: &mut World) {
    run_day(world);
    if is_over(world) {
        world.write_message(AppExit::Success);
    }
}
// ANCHOR_END: one_day_per_update

/// Volume 1's parameters for the epidemic (Volume 1, Chapter 11).
pub fn volume_1_params(
    mobility: Mobility,
    infection_probability: f64,
    seed: u64,
) -> SimParams {
    SimParams {
        seed,
        grid_width: 100,
        grid_height: 100,
        population: 10_000,
        initial_infected: 20,
        infection_probability,
        mean_infectious_days: 8.0,
        mobility,
        max_days: 730,
    }
}
