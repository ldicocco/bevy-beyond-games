//! What a saved scenario contains (Volume 2, Chapter 3).
//!
//! The model knows which of its types are state, so it owns the lists. They
//! are allow-lists: a view that decorates the model's entities with meshes,
//! transforms, picking observers or anything else adds nothing to a file,
//! however many components it adds. `twin2-scenarios` hands the lists to
//! `moonshine-save`; this crate does not depend on it.
//!
//! Not on the lists, on purpose: `RngSeed` (a loaded seed would restart its
//! stream) and the global generator (it has no place on the line), the
//! application state (it belongs to the process) and `SimSpeed` (how fast
//! this process runs the twin, not part of the twin's state).
//!
//! Since refactoring 10 (the scenario format 2 of `twin2-scenarios`), the
//! line-wide state is on the line entity, so there are no resources to save:
//! a file holds entities and its header.

use std::any::TypeId;

use bevy::prelude::*;
use bevy::world_serialization::WorldFilter;

use crate::cell::{CellRng, DiscreteCell};
use crate::control::{LineRun, RunState, SimClock};
use crate::decisions::{RuleVersions, StationRules};
use crate::events::AlarmLog;
use crate::kpi::{KpiHistory, LineKpis};
use crate::model::*;
use crate::random::{CycleTimeRng, FailureRng, OrdersRng, QualityRng, RepairRng};
use crate::sim::PartSerials;

// ANCHOR: saved_components
/// The components of the model's entities that a scenario saves: the line
/// with its measurements, its stations with their random streams, the
/// conveyors and the parts.
pub fn saved_components() -> WorldFilter {
    WorldFilter::deny_all()
        .allow::<Name>()
        // The line entity: its run, its clock, and since refactoring 10 the
        // run's measurements and the serial numbers handed out so far.
        .allow::<ProductionLine>()
        .allow::<RunState>()
        .allow::<SimClock>()
        .allow::<LineRun>()
        .allow::<LineStations>()
        .allow::<LineKpis>()
        .allow::<KpiHistory>()
        .allow::<AlarmLog>()
        .allow::<PartSerials>()
        // Which rule files the run used, in which versions (Chapter 4).
        .allow::<RuleVersions>()
        // Stations, with their four streams.
        .allow::<Station>()
        .allow::<StationOf>()
        .allow::<StationParams>()
        .allow::<StationStatus>()
        .allow::<WorkSlot>()
        .allow::<Reliability>()
        .allow::<StationStats>()
        .allow::<Placement>()
        .allow::<Outfeed>()
        .allow::<Infeed>()
        .allow::<CycleTimeRng>()
        .allow::<QualityRng>()
        .allow::<FailureRng>()
        .allow::<RepairRng>()
        // The rules that decide for each station, and the first station's
        // due dates (Chapter 4).
        .allow::<StationRules>()
        .allow::<OrdersRng>()
        // The cell after the line, in the discrete mode (Chapter 11).
        .allow::<DiscreteCell>()
        .allow::<CellRng>()
        // Conveyors and parts.
        .allow::<Conveyor>()
        .allow::<FromStation>()
        .allow::<ToStation>()
        .allow::<Part>()
}
// ANCHOR_END: saved_components

// ANCHOR: saved_extras
/// Components that plugins outside the core add to a scenario: the
/// physical mode saves where its bodies are and how fast they move (Volume
/// 2, Chapter 11). The core does not know their types; it keeps their ids.
#[derive(Resource, Debug, Default, Clone)]
pub struct SavedExtras {
    components: Vec<TypeId>,
}

impl SavedExtras {
    /// Saves `T` too, on the model's entities that have it.
    pub fn allow<T: Component>(&mut self) -> &mut Self {
        let id = TypeId::of::<T>();
        if !self.components.contains(&id) {
            self.components.push(id);
        }
        self
    }
}

/// The components a scenario saves: the model's, and the extras that
/// plugins asked for.
pub fn saved_components_with(extras: Option<&SavedExtras>) -> WorldFilter {
    extras
        .into_iter()
        .flat_map(|extras| extras.components.iter())
        .fold(saved_components(), |filter, id| filter.allow_by_id(*id))
}
// ANCHOR_END: saved_extras
