//! Transports: what moves parts along the conveyors (Volume 2, Chapter 8;
//! refactorings 2 and 4 of the plan of this series).
//!
//! Volume 1's `transfer_parts` did two jobs: it handed parts between
//! stations and conveyors, and it decided when a part had crossed a
//! conveyor. Version 2 separates them. Stations put parts on a conveyor's
//! entry and take them from its arrival end (`sim::transfer_parts`); a
//! transport decides, in the set `SimSystems::Transport`, which parts are at
//! that end and whether the entry is clear. The [`Transport`] component on
//! each conveyor says which one does it:
//!
//! - the discrete transport, here: Volume 1's FIFO with a transit time;
//! - the physical transport of `twin2-physics`: belts and bodies in Avian.
//!
//! Where a belt runs comes from the layout ([`belt_path`]), and so does
//! where the discrete transport shows its parts ([`discrete_positions`]):
//! every view computes them the same way, from the conveyor's load and the
//! clock. In the physical mode, Avian moves the parts' transforms itself.

use bevy::prelude::*;

use crate::control::SimClock;
use crate::model::*;

/// The height of a belt's top surface above the floor, in meters.
pub const BELT_TOP_M: f32 = 0.66;

// ANCHOR: belt_path
/// Where a belt runs: from the edge of the station that loads it to the
/// edge of the station it delivers to, along its top surface.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BeltPath {
    pub start: Vec3,
    pub end: Vec3,
}

impl BeltPath {
    pub fn length(&self) -> f32 {
        self.start.distance(self.end)
    }

    /// The unit vector in the direction of travel.
    pub fn direction(&self) -> Vec3 {
        (self.end - self.start).normalize_or(Vec3::X)
    }

    /// The point `along` meters from the start.
    pub fn at(&self, along: f32) -> Vec3 {
        self.start + self.direction() * along
    }
}

/// The belt between two stations, from the layout.
pub fn belt_path(from: &Placement, to: &Placement) -> BeltPath {
    let direction = (to.floor - from.floor).normalize_or(Vec3::X);
    let top = Vec3::Y * BELT_TOP_M;
    BeltPath {
        start: from.floor + direction * from.size.x / 2.0 + top,
        end: to.floor - direction * to.size.x / 2.0 + top,
    }
}
// ANCHOR_END: belt_path

// ANCHOR: discrete_transport
/// The discrete transport, in `SimSystems::Transport`: on every conveyor
/// it moves, parts arrive when their transit time is over.
pub(crate) fn arrive_after_transit(
    clock: Single<&SimClock>,
    mut conveyors: Query<(&Transport, &mut Conveyor)>,
) {
    let now = clock.now_s;
    for (transport, mut conveyor) in &mut conveyors {
        if *transport != Transport::Discrete {
            continue;
        }
        // Only touch the component (and its change tick) when a part
        // arrives in this tick.
        let transit = f64::from(conveyor.transit_s);
        let due = conveyor
            .load
            .iter()
            .any(|c| c.arrived_at.is_none() && now - c.entered_at >= transit);
        if due {
            conveyor.arrive_after_transit(now);
        }
    }
}
// ANCHOR_END: discrete_transport

// ANCHOR: discrete_positions
/// Where the discrete transport shows the parts of `conveyor` at `now`: the
/// center of each part (a box of size `part`, its length along `x`),
/// sliding from the start of the belt to its end during the transit time,
/// and queued at the end one slot (a `capacity`-th of the belt) apart.
/// Volume 1's view computed this; now every view gets the same answer from
/// the model.
pub fn discrete_positions<'a>(
    conveyor: &'a Conveyor,
    path: BeltPath,
    part: Vec3,
    now: f64,
) -> impl Iterator<Item = (Entity, Vec3)> + 'a {
    let travel = (path.length() - part.x).max(0.0);
    let slot = 1.0 / conveyor.capacity.max(1) as f32;
    let transit = f64::from(conveyor.transit_s);
    conveyor
        .load
        .iter()
        .enumerate()
        .map(move |(queue_position, carried)| {
            let elapsed = (now - carried.entered_at) / transit;
            let along = (elapsed.clamp(0.0, 1.0) as f32)
                .min(1.0 - queue_position as f32 * slot);
            let center = path.at(part.x / 2.0 + along * travel);
            (carried.part, center + Vec3::Y * part.y / 2.0)
        })
}
// ANCHOR_END: discrete_positions
