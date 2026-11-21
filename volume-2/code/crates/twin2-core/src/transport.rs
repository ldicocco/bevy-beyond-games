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

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;

    use super::*;

    fn placement(x: f32) -> Placement {
        Placement {
            floor: Vec3::new(x, 0.0, 0.0),
            size: Vec3::new(2.0, 1.8, 2.0),
        }
    }

    #[test]
    fn a_belt_runs_from_edge_to_edge_on_its_top_surface() {
        let path = belt_path(&placement(0.0), &placement(7.0));
        assert_eq!(path.start, Vec3::new(1.0, BELT_TOP_M, 0.0));
        assert_eq!(path.end, Vec3::new(6.0, BELT_TOP_M, 0.0));
        assert_eq!(path.length(), 5.0);
        assert_eq!(path.direction(), Vec3::X);
        assert_eq!(path.at(2.0), Vec3::new(3.0, BELT_TOP_M, 0.0));
        // A belt of no length still has a direction.
        let none = BeltPath {
            start: Vec3::ZERO,
            end: Vec3::ZERO,
        };
        assert_eq!(none.direction(), Vec3::X);
    }

    #[test]
    fn discrete_parts_slide_along_and_queue_at_the_end() {
        let mut world = World::new();
        let [a, b, c] = [(); 3].map(|_| world.spawn_empty().id());
        let carried = |part, entered_at| Carried {
            part,
            entered_at,
            arrived_at: None,
        };
        let conveyor = Conveyor {
            capacity: 4,
            transit_s: 10.0,
            load: VecDeque::from([carried(a, 0.0), carried(b, 0.0), carried(c, 15.0)]),
            entry_blocked: false,
        };
        let path = BeltPath {
            start: Vec3::ZERO,
            end: Vec3::new(9.0, 0.0, 0.0),
        };
        let part = Vec3::new(1.0, 0.4, 1.0);
        let at: Vec<(Entity, Vec3)> =
            discrete_positions(&conveyor, path, part, 20.0).collect();
        let lift = Vec3::Y * 0.2;
        // The first part at the end of its travel (8 m from half a part in),
        // the second one slot (a quarter of the travel) behind it, the third
        // halfway.
        assert_eq!(at[0], (a, Vec3::new(8.5, 0.0, 0.0) + lift));
        assert_eq!(at[1], (b, Vec3::new(6.5, 0.0, 0.0) + lift));
        assert_eq!(at[2], (c, Vec3::new(4.5, 0.0, 0.0) + lift));
    }
}
