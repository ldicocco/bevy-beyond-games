//! The entity model of the twin: lines, stations, conveyors and parts.
//!
//! Everything here is plain data. There is no behavior in these types beyond
//! small helpers; the behavior lives in systems (`sim.rs`, `kpi.rs`). Every
//! type derives `Reflect` so that the Bevy Remote Protocol, snapshots and
//! inspectors can read it by name, without knowing the Rust type, and a
//! scenario can save it (Volume 2, Chapter 3). Every saved type has a fixed
//! type path, `twin::...`, so that moving it to another module does not
//! break the scenario files that name it.

use std::collections::VecDeque;

use bevy::ecs::component::Mutable;
use bevy::ecs::entity::MapEntities;
use bevy::prelude::*;

use crate::control::SimSpeed;
use crate::events::AlarmLog;
use crate::kpi::{KpiHistory, LineKpis};
use crate::sim::PartSerials;

// ANCHOR: line_relationship
// ANCHOR: line_entity
/// Marker for the entity that represents a whole production line.
/// Its human-readable name is stored in Bevy's `Name` component.
///
/// Since refactoring 10, the line-wide state lives on this entity too: the
/// KPIs and their history, the alarm log, the part serials and the speed,
/// next to the run state and the clock. A new line starts with fresh
/// values of all of them.
#[derive(Component, Reflect, Debug, Default, Clone)]
#[reflect(Component)]
#[type_path = "twin"]
#[require(LineKpis, KpiHistory, AlarmLog, PartSerials, SimSpeed)]
pub struct ProductionLine;

/// The component `T` of the line entity, for code that holds the world:
/// tests, batch runners, commands. Panics if there is no line, as
/// `World::resource` panics without its resource.
pub fn line_state<T: Component>(world: &World) -> &T {
    world
        .try_query_filtered::<&T, With<ProductionLine>>()
        .and_then(|mut lines| lines.single(world).ok())
        .unwrap_or_else(|| panic!("no line with a {}", std::any::type_name::<T>()))
}
// ANCHOR_END: line_entity

/// The same, to change it.
pub fn line_state_mut<T: Component<Mutability = Mutable>>(
    world: &mut World,
) -> Mut<'_, T> {
    let mut lines = world.query_filtered::<&mut T, With<ProductionLine>>();
    lines
        .single_mut(world)
        .unwrap_or_else(|_| panic!("no line with a {}", std::any::type_name::<T>()))
}

/// Relationship (the "foreign key"): this station belongs to that line.
#[derive(Component, Reflect, Debug)]
#[reflect(Component)]
#[type_path = "twin"]
#[relationship(relationship_target = LineStations)]
pub struct StationOf(pub Entity);

/// The reverse side, maintained by Bevy: all stations of a line, in the
/// order they were added (which is the order of the process steps).
/// `linked_spawn` despawns the stations together with the line.
#[derive(Component, Reflect, Debug)]
#[reflect(Component)]
#[type_path = "twin"]
#[relationship_target(relationship = StationOf, linked_spawn)]
pub struct LineStations(Vec<Entity>);
// ANCHOR_END: line_relationship

// ANCHOR: station
/// A processing station (a machine plus its operator).
#[derive(Component, Reflect, Debug, Clone)]
#[reflect(Component)]
#[type_path = "twin"]
#[require(StationStatus, WorkSlot, StationStats, Reliability)]
pub struct Station {
    /// Position of the station in the process, starting at 0.
    pub index: usize,
}

/// What a station is doing right now. Exactly one state at a time, so an
/// enum component is the natural model (one column, no archetype moves).
#[derive(Component, Reflect, Debug, Default, Clone, Copy, PartialEq, Eq, Hash)]
#[reflect(Component)]
#[type_path = "twin"]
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
    /// Stopped for preventive maintenance, decided by a controller (Volume
    /// 2, Chapter 4). Planned, so it does not count against availability.
    Maintenance,
}

/// The engineering parameters of a station (all durations in seconds of
/// simulated time).
#[derive(Component, Reflect, Debug, Clone, PartialEq)]
#[reflect(Component)]
#[type_path = "twin"]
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
    /// How failures depend on age (Volume 2, Chapter 4): 1 for Volume 1's
    /// exponential failures, which come at a constant rate whatever the age;
    /// above 1, operating lives drawn from a Weibull distribution with the
    /// same mean (`mtbf_s`), so an older station fails more readily and
    /// preventive maintenance can pay. Older scenario files load as 1.
    #[reflect(default = "exponential_failures")]
    pub wear_shape: f32,
    /// How long a preventive service takes. Older files load as 30 minutes.
    #[reflect(default = "half_an_hour")]
    pub service_s: f32,
}

fn exponential_failures() -> f32 {
    1.0
}

fn half_an_hour() -> f32 {
    1800.0
}

/// The part a station is holding, if any, and the work left on it.
#[derive(Component, Reflect, Debug, Default, Clone)]
#[reflect(Component)]
#[type_path = "twin"]
pub struct WorkSlot {
    /// Mapped when entity ids change, as they do when a scenario is loaded
    /// (refactoring 5 of the plan of this series).
    #[entities]
    pub part: Option<Entity>,
    pub remaining_s: f32,
}

/// Failure bookkeeping: failures are *operation dependent*, so the clock
/// to the next failure only runs while the station is working.
#[derive(Component, Reflect, Debug, Default, Clone)]
#[reflect(Component)]
#[type_path = "twin"]
pub struct Reliability {
    pub until_failure_s: f32,
    /// Repair or service time left while `Down` or in `Maintenance`.
    pub repair_left_s: f32,
    /// Operating time since the station was last as good as new (repaired
    /// or serviced): the age that wear depends on.
    #[reflect(default)]
    pub operating_s: f64,
    /// Operating time since the station last asked whether to stop for
    /// service (it asks once per operating hour).
    #[reflect(default)]
    pub since_service_question_s: f64,
}
// ANCHOR_END: station

// ANCHOR: placement
/// Where a station stands in the hall (refactoring 3 of the plan of this
/// series): the center of its footprint on the floor and its size, in
/// meters, with `x` along the hall, `y` up and `z` across it. It comes from
/// the line's layout. The discrete simulation never reads it; the 3D view
/// and, in the physical mode, the physics place the station from it.
#[derive(Component, Reflect, Debug, Clone, Copy, PartialEq)]
#[reflect(Component)]
#[type_path = "twin"]
pub struct Placement {
    /// The center of the footprint, at floor level (`y` = 0).
    pub floor: Vec3,
    /// Width (along `x`), height and depth (along `z`).
    pub size: Vec3,
}
// ANCHOR_END: placement

/// Per-station accumulators, the raw material of every station KPI.
#[derive(Component, Reflect, Debug, Default, Clone)]
#[reflect(Component)]
#[type_path = "twin"]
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
    /// Time in planned maintenance, and how many services (Volume 2,
    /// Chapter 4). Older scenario files load as zero.
    #[reflect(default)]
    pub maintenance_s: f64,
    #[reflect(default)]
    pub services: u32,
}

// ANCHOR: conveyor
// ANCHOR: seam
/// A conveyor (buffer) between two stations: the parts on it, in the order
/// they got on, with a capacity and a transit time. Moving a part is a
/// cheap, immediate mutation of this component (no archetype change).
///
/// Since Volume 2, Chapter 8 the conveyor is a seam (refactoring 2 of the
/// plan of this series): stations put parts on its entry and take them from
/// its arrival end, and its [`Transport`] decides when a part reaches that
/// end and whether the entry is clear.
#[derive(Component, Reflect, Debug, Clone)]
#[reflect(Component)]
#[type_path = "twin"]
#[require(Transport)]
pub struct Conveyor {
    pub capacity: usize,
    pub transit_s: f32,
    /// Front = oldest part (the next one to leave). Mapped through
    /// `Carried`'s `MapEntities` when a scenario is loaded.
    #[entities]
    pub load: VecDeque<Carried>,
    /// Set by the transport while a part still covers the entry, so that
    /// the next one cannot be put on top of it. The discrete transport
    /// never sets it. Older scenario files load as clear.
    #[reflect(default)]
    pub entry_blocked: bool,
}

/// A part riding on a conveyor, the simulated time it got on, and the time
/// the transport found it at the arrival end.
#[derive(Reflect, MapEntities, Debug, Clone, Copy)]
#[type_path = "twin"]
pub struct Carried {
    #[entities]
    pub part: Entity,
    pub entered_at: f64,
    /// `None` while the part is on its way. Older scenario files load
    /// without it, and the transport decides again.
    #[reflect(default)]
    pub arrived_at: Option<f64>,
}

/// Which transport model moves the parts of a conveyor and decides when
/// they arrive (Volume 2, Chapter 8). Not saved: the plugins of the process
/// that loads a scenario decide again.
#[derive(Component, Reflect, Debug, Default, Clone, Copy, PartialEq, Eq)]
#[reflect(Component, Default)]
#[type_path = "twin"]
pub enum Transport {
    /// Volume 1's model: a part arrives when its transit time is over.
    #[default]
    Discrete,
    /// Another plugin moves the parts as bodies and decides when they
    /// arrive: the physical mode (`twin2-physics`).
    Physical,
}
// ANCHOR_END: seam

// ANCHOR: seam_methods
impl Conveyor {
    /// Whether a station may put a part on the entry now.
    pub fn has_room(&self) -> bool {
        self.load.len() < self.capacity && !self.entry_blocked
    }

    /// Puts `part` on the entry at `now`.
    pub fn put_on(&mut self, part: Entity, now: f64) {
        self.load.push_back(Carried {
            part,
            entered_at: now,
            arrived_at: None,
        });
    }

    /// The parts at the arrival end, in the order they got on.
    pub fn arrived(&self) -> impl Iterator<Item = &Carried> {
        self.load
            .iter()
            .filter(|carried| carried.arrived_at.is_some())
    }

    /// Removes and returns the first part at the arrival end, if any.
    pub fn pop_arrived(&mut self) -> Option<Entity> {
        let index = self.load.iter().position(|c| c.arrived_at.is_some())?;
        self.load.remove(index).map(|carried| carried.part)
    }
}
// ANCHOR_END: seam_methods

impl Conveyor {
    /// Removes `part` from the belt, wherever it is, and returns whether it
    /// was there. A station takes any part that has arrived (Volume 2,
    /// Chapter 4): the end of a belt is a small buffer.
    pub fn take(&mut self, part: Entity) -> bool {
        let index = self.load.iter().position(|carried| carried.part == part);
        index.and_then(|index| self.load.remove(index)).is_some()
    }

    // ANCHOR: arrive_after_transit
    /// The discrete transport: every part whose transit time has elapsed
    /// at `now` has arrived, at the moment it elapsed. Parts get on in
    /// order and travel equally long, so they arrive in order.
    pub fn arrive_after_transit(&mut self, now: f64) {
        let transit = f64::from(self.transit_s);
        for carried in &mut self.load {
            if carried.arrived_at.is_none() && now - carried.entered_at >= transit {
                carried.arrived_at = Some(carried.entered_at + transit);
            }
        }
    }
    // ANCHOR_END: arrive_after_transit
}

// ANCHOR: line_exit
/// On the last station of a line whose finished parts go somewhere that can
/// refuse them (Volume 2, Chapter 9: the physical mode's robot cell): while
/// `blocked`, the station keeps its finished part (status `Blocked`), as it
/// would in front of a full conveyor. A line without it hands every
/// finished part off, as in Volume 1. Not saved: the plugins of the
/// process that loads a scenario decide again.
#[derive(Component, Reflect, Debug, Default, Clone, Copy, PartialEq, Eq)]
#[reflect(Component, Default)]
#[type_path = "twin"]
pub struct LineExit {
    pub blocked: bool,
}
// ANCHOR_END: line_exit

/// Relationship on a conveyor: the station that loads it.
#[derive(Component, Reflect, Debug)]
#[reflect(Component)]
#[type_path = "twin"]
#[relationship(relationship_target = Outfeed)]
pub struct FromStation(pub Entity);

/// Relationship on a conveyor: the station it delivers to.
#[derive(Component, Reflect, Debug)]
#[reflect(Component)]
#[type_path = "twin"]
#[relationship(relationship_target = Infeed)]
pub struct ToStation(pub Entity);

/// On a station: the conveyor it unloads onto (one-to-one, kept by Bevy).
/// The last station of a line has none: its parts leave the line.
#[derive(Component, Reflect, Debug)]
#[reflect(Component)]
#[type_path = "twin"]
#[relationship_target(relationship = FromStation, linked_spawn)]
pub struct Outfeed(Entity);

/// On a station: the conveyor it takes parts from (one-to-one, kept by
/// Bevy). The first station has none: raw material is always available.
#[derive(Component, Reflect, Debug)]
#[reflect(Component)]
#[type_path = "twin"]
#[relationship_target(relationship = ToStation)]
pub struct Infeed(Entity);
// ANCHOR_END: conveyor

impl Outfeed {
    /// The conveyor the station unloads onto.
    pub fn conveyor(&self) -> Entity {
        self.0
    }
}

impl Infeed {
    /// The conveyor the station takes its parts from.
    pub fn conveyor(&self) -> Entity {
        self.0
    }
}

/// A work piece. Parts are entities so that other plugins (visualization,
/// tracing, remote inspection) can attach their own components to them.
#[derive(Component, Reflect, Debug, Clone)]
#[reflect(Component)]
#[type_path = "twin"]
pub struct Part {
    pub serial: u64,
    /// Simulated time at which the part entered the line.
    pub released_at: f64,
    /// When the part is due, if the line gives parts due dates (Volume 2,
    /// Chapter 4). Older scenario files load without one.
    #[reflect(default)]
    pub due_at: Option<f64>,
}
