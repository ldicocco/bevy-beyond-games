//! Totes and vehicles at the end of the line (Volume 2, Chapter 12).
//!
//! With a `[vehicles]` table in the line file, finished parts no longer
//! vanish once packed: they go into totes at a dock after the line, and
//! vehicles carry full totes to a warehouse. The dock has a few places for
//! totes; one is being filled, the others hold full totes until a vehicle
//! takes them. When every place holds a full tote, nothing more can be
//! packed, and the line backs up: in the physical mode through the robot
//! cell and its exit belt, in the discrete mode through the cell's buffer,
//! or straight to the last station without a cell.
//!
//! The physical mode drives real vehicles on a track network
//! (`twin2-physics`). The discrete mode models each vehicle as a server: a
//! vehicle sent for a tote takes it from the dock `pickup_s` later and is
//! free again `round_trip_s` after it was sent. Both times are measured in
//! the physical mode, which reports them.

use std::collections::VecDeque;

use bevy::prelude::*;

use crate::cell::DiscreteCell;
use crate::config::LineConfig;
use crate::control::SimClock;
use crate::events::PartCompleted;
use crate::model::{LineExit, ProductionLine};

// ANCHOR: vehicles_config
/// The vehicles that take totes from the line's end to the warehouse.
#[derive(Reflect, Debug, Clone, Copy, PartialEq)]
pub struct VehiclesConfig {
    /// How many vehicles serve the line.
    pub fleet: u32,
    /// Parts a tote holds.
    pub tote_capacity: u32,
    /// Places for totes at the dock: one tote is filled while the others,
    /// full, wait for a vehicle.
    pub dock_places: u32,
    /// How far the warehouse is from the dock, in meters: the physical mode
    /// lays its track from it.
    pub distance_m: f32,
    /// Seconds to move a tote onto or off a vehicle.
    pub transfer_s: f32,
    /// The discrete mode's trip: seconds from a vehicle being sent until it
    /// takes the tote from the dock, and until it is free again.
    pub pickup_s: f32,
    pub round_trip_s: f32,
}
// ANCHOR_END: vehicles_config

// ANCHOR: tote_dock
/// On the line's last station, with vehicles: the dock and its totes.
#[derive(Component, Reflect, Debug, Default, Clone, PartialEq)]
#[reflect(Component)]
#[type_path = "twin"]
#[require(LineExit)]
pub struct ToteDock {
    /// Parts in the tote being filled, and since when it is full, if it is.
    pub filling: u32,
    pub filled_at_s: Option<f64>,
    /// The other full totes at the dock: since when each is full.
    pub full: VecDeque<f64>,
    /// Totes filled, taken by a vehicle, and delivered to the warehouse.
    pub totes: u32,
    pub taken: u32,
    pub delivered: u32,
    /// Seconds the taken totes waited, full, for a vehicle, in all.
    pub waited_s: f64,
    /// Trips measured in the physical mode: their number, and the seconds
    /// from sending a vehicle until it took the tote and until it was free
    /// again, in all.
    pub trips: u32,
    pub pickup_s: f64,
    pub round_trip_s: f64,
}

impl ToteDock {
    /// Whether the packers can put a part in a tote now.
    pub fn has_room(&self, config: &VehiclesConfig) -> bool {
        self.filling < config.tote_capacity
    }

    /// Full totes at the dock.
    pub fn ready(&self) -> u32 {
        self.full.len() as u32 + u32::from(self.filled_at_s.is_some())
    }

    /// One part into the tote being filled.
    pub fn pack(&mut self, config: &VehiclesConfig, now: f64) {
        self.filling += 1;
        if self.filling == config.tote_capacity {
            self.filled_at_s = Some(now);
            self.totes += 1;
        }
        self.settle(config);
    }

    /// A vehicle takes the tote that has waited longest.
    pub fn take(&mut self, config: &VehiclesConfig, now: f64) {
        let since = match self.full.pop_front() {
            Some(since) => since,
            None => {
                let Some(since) = self.filled_at_s.take() else {
                    return;
                };
                self.filling = 0;
                since
            }
        };
        self.taken += 1;
        self.waited_s += now - since;
        self.settle(config);
    }

    /// A full tote makes way for an empty one while there is a free place.
    fn settle(&mut self, config: &VehiclesConfig) {
        let free = (self.full.len() as u32 + 1) < config.dock_places;
        if let (Some(since), true) = (self.filled_at_s, free) {
            self.full.push_back(since);
            self.filled_at_s = None;
            self.filling = 0;
        }
    }
}
// ANCHOR_END: tote_dock

/// On the line's last station, in the discrete mode: the vehicles as
/// servers.
#[derive(Component, Reflect, Debug, Default, Clone, PartialEq)]
#[reflect(Component)]
#[type_path = "twin"]
pub struct DiscreteDelivery {
    /// When each busy vehicle is free again.
    pub busy_until_s: Vec<f64>,
    /// When the vehicles on their way will take their totes.
    pub pickups: VecDeque<f64>,
}

// ANCHOR: run_discrete_delivery
/// After the tick's transfers and the cell: without a cell, completed parts
/// go into the tote; free vehicles are sent for full totes that no vehicle
/// is on its way to; a vehicle takes its tote `pickup_s` after it was sent
/// and is free `round_trip_s` after; without a cell, the last station is
/// blocked while there is no room in a tote.
pub(crate) fn run_discrete_delivery(
    config: Res<LineConfig>,
    line: Single<&SimClock, With<ProductionLine>>,
    mut completed: MessageReader<PartCompleted>,
    mut docks: Query<(
        &mut ToteDock,
        &mut DiscreteDelivery,
        &mut LineExit,
        Has<DiscreteCell>,
    )>,
) {
    let arrived = completed.read().count();
    let Some(params) = config.vehicles else {
        return;
    };
    let now = line.now_s;
    for (mut dock, mut delivery, mut exit, has_cell) in &mut docks {
        if !has_cell {
            for _ in 0..arrived {
                dock.pack(&params, now);
            }
        }
        while delivery.pickups.front().is_some_and(|at| *at <= now) {
            delivery.pickups.pop_front();
            dock.take(&params, now);
        }
        let before = delivery.busy_until_s.len();
        delivery.busy_until_s.retain(|until| *until > now);
        dock.delivered += (before - delivery.busy_until_s.len()) as u32;
        while (delivery.busy_until_s.len() as u32) < params.fleet
            && dock.ready() > delivery.pickups.len() as u32
        {
            delivery.pickups.push_back(now + f64::from(params.pickup_s));
            delivery
                .busy_until_s
                .push(now + f64::from(params.round_trip_s));
        }
        if !has_cell {
            let blocked = !dock.has_room(&params);
            if exit.blocked != blocked {
                exit.blocked = blocked;
            }
        }
    }
}
// ANCHOR_END: run_discrete_delivery
