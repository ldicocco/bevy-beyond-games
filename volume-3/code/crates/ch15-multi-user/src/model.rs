//! The line's model: the types that both the authority and its clients know.
//!
//! A short line of four stations joined by three conveyors, in the shape of
//! Volume 2's twin: line-wide state on the line entity, stations related to
//! it, parts carried by conveyors in a queue, alarms as entities. Nothing in
//! this module runs the line (that is `sim.rs`, on the server only), and
//! nothing here knows about networking: the replication rules are in
//! `net_replicon.rs` (`replication_rules`), which lightyear uses too.

use std::collections::VecDeque;

use bevy::ecs::entity::MapEntities;
use bevy::prelude::*;
use serde::{Deserialize, Serialize};

// ANCHOR: line
/// The line entity. Its other components hold the line-wide state that
/// Volume 1 kept in resources: replication works on entities, so a client
/// mirrors these with the rest of the world.
#[derive(Component, Serialize, Deserialize, Clone, Debug)]
#[require(RunState, SimSpeed, SimClock, LineKpis, LineControl, ModelEntity)]
pub struct Line {
    pub name: String,
}

/// Whether the line runs. Written by operator commands, never by a view.
#[derive(Component, Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq)]
pub enum RunState {
    #[default]
    Running,
    Paused,
}

/// How many seconds of line time pass per second of wall time.
#[derive(Component, Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct SimSpeed(pub f32);

impl Default for SimSpeed {
    fn default() -> Self {
        Self(1.0)
    }
}

/// The line's own clock, in seconds of line time.
#[derive(Component, Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq)]
pub struct SimClock {
    pub seconds: f64,
}

/// Parts finished. Rates are not stored: a view computes them from this and
/// the clock, as a client can.
#[derive(Component, Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq)]
pub struct LineKpis {
    pub produced: u32,
}

/// Who controls the line: one operator at a time may run it.
#[derive(Component, Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct LineControl {
    pub holder: Option<String>,
}
// ANCHOR_END: line

// ANCHOR: station
/// A station of the line, related to the line entity with `StationOf`.
#[derive(Component, Serialize, Deserialize, Clone, Debug)]
#[require(StationStatus, WorkSlot, StationStats, ModelEntity)]
pub struct Station {
    pub name: String,
    /// The station's place along the line, from 0.
    pub index: u8,
    /// The nominal cycle time, which an engineer may change.
    pub cycle_s: f32,
}

#[derive(Component, Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
#[relationship(relationship_target = Stations)]
pub struct StationOf(pub Entity);

#[derive(Component, Debug)]
#[relationship_target(relationship = StationOf)]
pub struct Stations(Vec<Entity>);

impl Stations {
    pub fn entities(&self) -> &[Entity] {
        &self.0
    }
}

#[derive(Component, Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq)]
pub enum StationStatus {
    #[default]
    Starved,
    Working {
        until_s: f64,
    },
    Blocked,
    Faulted,
}

/// The part a station is working on. A plain `Entity` field: replication
/// maps it to the client's own entity through `#[entities]`.
#[derive(Component, Serialize, Deserialize, Clone, Copy, Debug, Default)]
pub struct WorkSlot {
    #[entities]
    pub part: Option<Entity>,
}

#[derive(Component, Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq)]
pub struct StationStats {
    pub completed: u32,
}
// ANCHOR_END: station

// ANCHOR: conveyor
/// A conveyor between two stations.
#[derive(Component, Serialize, Deserialize, Clone, Copy, Debug)]
#[require(Load, ModelEntity)]
pub struct Conveyor {
    #[entities]
    pub from: Entity,
    #[entities]
    pub to: Entity,
    pub transit_s: f32,
    pub capacity: u8,
}

/// The parts on a conveyor, oldest first. Each names its part entity, so
/// the queue needs mapping too: `VecDeque<T>` maps its items when `T`
/// implements `MapEntities`.
#[derive(Component, Serialize, Deserialize, Clone, Debug, Default)]
pub struct Load {
    #[entities]
    pub parts: VecDeque<Carried>,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, MapEntities)]
pub struct Carried {
    #[entities]
    pub part: Entity,
    /// When the part got on, in line time: with the clock and the transit
    /// time, this is enough to place it on the belt.
    pub entered_s: f64,
}
// ANCHOR_END: conveyor

// ANCHOR: part_alarm
/// A workpiece. Its position is not part of the model: a view computes it
/// from the conveyor's load and the clock (Volume 2, decision 20).
#[derive(Component, Serialize, Deserialize, Clone, Copy, Debug)]
#[require(ModelEntity)]
pub struct Part {
    pub serial: u32,
}

/// An alarm, alive until its station is reset.
#[derive(Component, Serialize, Deserialize, Clone, Debug)]
#[require(ModelEntity)]
pub struct Alarm {
    #[entities]
    pub station: Entity,
    pub text: String,
    pub raised_s: f64,
}

/// Inserted on an alarm when an operator acknowledges it.
#[derive(Component, Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Acknowledged {
    pub by: String,
}
// ANCHOR_END: part_alarm

/// A marker every model entity requires, so that a server adapter can mark
/// them for replication in one observer, whatever crate replicates them.
#[derive(Component, Default, Clone, Copy, Debug)]
pub struct ModelEntity;

/// Where a part is along a conveyor, from 0 (just entered) to 1 (arrived),
/// computed from the clock: what a view, a client or the server all do.
pub fn progress(carried: &Carried, conveyor: &Conveyor, clock: f64) -> f32 {
    let elapsed = (clock - carried.entered_s) as f32;
    (elapsed / conveyor.transit_s).clamp(0.0, 1.0)
}

/// The line of this chapter: its name and stations.
pub const STATIONS: [(&str, f32); 4] = [
    ("Saw", 4.0),
    ("Mill", 6.0),
    ("Drill", 5.0),
    ("Inspect", 3.0),
];
pub const TRANSIT_S: f32 = 5.0;
pub const CONVEYOR_CAPACITY: u8 = 4;

/// Spawns the line with its stations and conveyors: on the server only.
/// Clients get the same entities through replication.
pub fn spawn_line(commands: &mut Commands) -> Entity {
    let line = commands
        .spawn(Line {
            name: "Line 1".into(),
        })
        .id();
    let stations: Vec<Entity> = STATIONS
        .iter()
        .enumerate()
        .map(|(index, (name, cycle_s))| {
            commands
                .spawn((
                    Station {
                        name: (*name).into(),
                        index: index as u8,
                        cycle_s: *cycle_s,
                    },
                    StationOf(line),
                ))
                .id()
        })
        .collect();
    for pair in stations.windows(2) {
        commands.spawn(Conveyor {
            from: pair[0],
            to: pair[1],
            transit_s: TRANSIT_S,
            capacity: CONVEYOR_CAPACITY,
        });
    }
    line
}
