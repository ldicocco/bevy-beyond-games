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

use bevy::prelude::*;
use bevy::world_serialization::WorldFilter;

use crate::control::{LineRun, RunState, SimClock};
use crate::decisions::{RuleVersions, StationRules};
use crate::events::AlarmLog;
use crate::kpi::{KpiHistory, LineKpis};
use crate::model::*;
use crate::random::{CycleTimeRng, FailureRng, OrdersRng, QualityRng, RepairRng};
use crate::sim::PartSerials;

// ANCHOR: saved_components
/// The components of the model's entities that a scenario saves: the line,
/// its stations with their random streams, the conveyors and the parts.
pub fn saved_components() -> WorldFilter {
    WorldFilter::deny_all()
        .allow::<Name>()
        // The line entity.
        .allow::<ProductionLine>()
        .allow::<RunState>()
        .allow::<SimClock>()
        .allow::<LineRun>()
        .allow::<LineStations>()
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
        // Conveyors and parts.
        .allow::<Conveyor>()
        .allow::<FromStation>()
        .allow::<ToStation>()
        .allow::<Part>()
}

/// The line-wide resources a scenario saves: the run's measurements and the
/// serial numbers handed out so far.
pub fn saved_resources() -> WorldFilter {
    WorldFilter::deny_all()
        .allow::<LineKpis>()
        .allow::<KpiHistory>()
        .allow::<AlarmLog>()
        .allow::<PartSerials>()
}
// ANCHOR_END: saved_components
