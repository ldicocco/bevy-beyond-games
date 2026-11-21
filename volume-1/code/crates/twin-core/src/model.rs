//! The entity model of the twin: lines, stations, conveyors and parts.
//!
//! Everything here is plain data. There is no behavior in these types beyond
//! small helpers; the behavior lives in systems (`sim.rs`, `kpi.rs`). Every
//! type derives `Reflect` so that the Bevy Remote Protocol, snapshots and
//! inspectors can read it by name, without knowing the Rust type.

use std::collections::VecDeque;

use bevy::prelude::*;
use chacha20::ChaCha8Rng;

// ANCHOR: line_relationship
/// Marker for the entity that represents a whole production line.
/// Its human-readable name is stored in Bevy's `Name` component.
#[derive(Component, Reflect, Debug, Default, Clone)]
#[reflect(Component)]
pub struct ProductionLine;

/// Relationship (the "foreign key"): this station belongs to that line.
#[derive(Component, Reflect, Debug)]
#[reflect(Component)]
#[relationship(relationship_target = LineStations)]
pub struct StationOf(pub Entity);

/// The reverse side, maintained by Bevy: all stations of a line, in the
/// order they were added (which is the order of the process steps).
/// `linked_spawn` despawns the stations together with the line.
#[derive(Component, Reflect, Debug)]
#[reflect(Component)]
#[relationship_target(relationship = StationOf, linked_spawn)]
pub struct LineStations(Vec<Entity>);
// ANCHOR_END: line_relationship

// ANCHOR: station
/// A processing station (a machine plus its operator).
#[derive(Component, Reflect, Debug, Clone)]
#[reflect(Component)]
#[require(StationStatus, WorkSlot, StationStats, Reliability)]
pub struct Station {
    /// Position of the station in the process, starting at 0.
    pub index: usize,
}

/// What a station is doing right now. Exactly one state at a time, so an
/// enum component is the natural model (one column, no archetype moves).
#[derive(Component, Reflect, Debug, Default, Clone, Copy, PartialEq, Eq, Hash)]
#[reflect(Component)]
pub enum StationStatus {
    /// Waiting for a part to arrive.
    #[default]
    Starved,
    /// Processing a part.
    Working,
    /// Holding a finished part because the next conveyor is full.
    Blocked,
    /// Broken down and under repair.
    Down,
}

/// The engineering parameters of a station (all durations in seconds of
/// simulated time).
#[derive(Component, Reflect, Debug, Clone)]
#[reflect(Component)]
pub struct StationParams {
    /// Mean processing time per part.
    pub mean_cycle_s: f32,
    /// Coefficient of variation (std. deviation / mean) of processing time.
    pub cycle_cv: f32,
    /// The design ("nameplate") cycle time, used for OEE performance.
    pub ideal_cycle_s: f32,
    /// Mean operating time between failures.
    pub mtbf_s: f32,
    /// Mean time to repair.
    pub mttr_s: f32,
    /// Probability that a processed part is found defective and scrapped.
    pub scrap_rate: f32,
}

/// The part a station is holding, if any, and the work left on it.
#[derive(Component, Reflect, Debug, Default, Clone)]
#[reflect(Component)]
pub struct WorkSlot {
    pub part: Option<Entity>,
    pub remaining_s: f32,
}

/// Failure bookkeeping: failures are *operation dependent*, so the clock
/// to the next failure only runs while the station is working.
#[derive(Component, Reflect, Debug, Default, Clone)]
#[reflect(Component)]
pub struct Reliability {
    pub until_failure_s: f32,
    pub repair_left_s: f32,
}

/// Each station owns its random number stream. Results then do not depend
/// on the order in which systems or queries visit stations.
#[derive(Component)]
pub struct StationRng(pub ChaCha8Rng);
// ANCHOR_END: station

/// Per-station accumulators, the raw material of every station KPI.
#[derive(Component, Reflect, Debug, Default, Clone)]
#[reflect(Component)]
pub struct StationStats {
    pub starved_s: f64,
    pub working_s: f64,
    pub blocked_s: f64,
    pub down_s: f64,
    /// Parts finished without defects.
    pub good: u32,
    /// Parts finished and scrapped by the quality check.
    pub scrapped: u32,
    pub failures: u32,
}

// ANCHOR: conveyor
/// A conveyor (buffer) between two stations: a FIFO with a capacity and a
/// transit time. The parts on it are kept in order inside the component,
/// so moving a part is a cheap, immediate mutation (no archetype change).
#[derive(Component, Reflect, Debug, Clone)]
#[reflect(Component)]
pub struct Conveyor {
    pub capacity: usize,
    pub transit_s: f32,
    /// Front = oldest part (the next one to leave).
    pub load: VecDeque<Carried>,
}

/// A part riding on a conveyor and the simulated time it got on.
#[derive(Reflect, Debug, Clone, Copy)]
pub struct Carried {
    pub part: Entity,
    pub entered_at: f64,
}

impl Conveyor {
    pub fn has_room(&self) -> bool {
        self.load.len() < self.capacity
    }

    /// Removes and returns the front part if it has reached the end.
    pub fn pop_arrived(&mut self, now: f64) -> Option<Entity> {
        let front = self.load.front()?;
        if now - front.entered_at >= f64::from(self.transit_s) {
            self.load.pop_front().map(|carried| carried.part)
        } else {
            None
        }
    }
}

/// Relationship on a conveyor: the station that loads it.
#[derive(Component, Reflect, Debug)]
#[reflect(Component)]
#[relationship(relationship_target = Outfeed)]
pub struct FromStation(pub Entity);

/// Relationship on a conveyor: the station it delivers to.
#[derive(Component, Reflect, Debug)]
#[reflect(Component)]
#[relationship(relationship_target = Infeed)]
pub struct ToStation(pub Entity);

/// On a station: the conveyor it unloads onto (one-to-one, kept by Bevy).
/// The last station of a line has none: its parts leave the line.
#[derive(Component, Reflect, Debug)]
#[reflect(Component)]
#[relationship_target(relationship = FromStation, linked_spawn)]
pub struct Outfeed(Entity);

/// On a station: the conveyor it takes parts from (one-to-one, kept by
/// Bevy). The first station has none: raw material is always available.
#[derive(Component, Reflect, Debug)]
#[reflect(Component)]
#[relationship_target(relationship = ToStation)]
pub struct Infeed(Entity);
// ANCHOR_END: conveyor

impl Outfeed {
    /// The conveyor this station unloads onto.
    pub fn conveyor(&self) -> Entity {
        self.0
    }
}

impl Infeed {
    /// The conveyor this station takes its parts from.
    pub fn conveyor(&self) -> Entity {
        self.0
    }
}

/// A work piece. Parts are entities so that other plugins (visualization,
/// tracing, remote inspection) can attach their own components to them.
#[derive(Component, Reflect, Debug, Clone)]
#[reflect(Component)]
pub struct Part {
    pub serial: u64,
    /// Simulated time at which the part entered the line.
    pub released_at: f64,
}
