//! Traffic: vehicles reserve the track before they enter it.
//!
//! The floor is divided into zones, the nodes and the lanes between them.
//! A vehicle enters a zone only when it holds it, and holds it until its
//! whole body has left. Two vehicles therefore never meet on a lane or at a
//! junction; what remains is to avoid waiting for each other forever.

use std::collections::BTreeMap;

use bevy::prelude::*;

use super::follow::Route;
use super::{Vehicle, VehicleStats};

// ANCHOR: zone
/// A piece of floor that one vehicle at a time may occupy.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Zone {
    /// A node and the floor around it: a vehicle turning on the spot there
    /// sweeps a circle.
    Node(Entity),
    /// The floor between two nodes, whichever way a vehicle drives it: the
    /// two segments of a lane used both ways are one zone.
    Lane(Entity, Entity),
}

impl Zone {
    pub fn lane(a: Entity, b: Entity) -> Self {
        if a < b {
            Zone::Lane(a, b)
        } else {
            Zone::Lane(b, a)
        }
    }
}
// ANCHOR_END: zone

// ANCHOR: policy
/// How far ahead a vehicle reserves.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ReservePolicy {
    /// The next segment and the node at its end, one at a time.
    NextSegment,
    /// Every zone up to the next node where it may wait, all at once or
    /// none: a block, as on a railway.
    #[default]
    ToWaitingPoint,
}
// ANCHOR_END: policy

/// Who holds which zone, and how long vehicles waited for each.
#[derive(Resource, Debug, Default)]
pub struct Reservations {
    pub held: BTreeMap<Zone, Entity>,
    /// Seconds vehicles spent waiting for each zone.
    pub waited_s: BTreeMap<Zone, f64>,
}

/// On a vehicle: the zones it holds, each with the route distance of its far
/// end. A zone is released when the vehicle's center is a body length (and
/// a margin) past that point: then no part of the vehicle is in it.
#[derive(Component, Debug, Default)]
pub struct Holds(pub Vec<(Zone, f32)>);

/// On a vehicle that cannot reserve: what it waits for, and since when.
#[derive(Component, Debug, Default, Clone, Copy, PartialEq)]
pub struct WaitingFor {
    pub zone: Option<Zone>,
    pub holder: Option<Entity>,
}

/// How far past a zone a vehicle's center must be before it releases it,
/// beyond its own length, m.
pub const RELEASE_MARGIN_M: f32 = 0.2;

// ANCHOR: zones_of
/// The zones a leg needs: its lane and the node at its end.
fn zones_of(leg: &super::track::Leg) -> [Zone; 2] {
    [Zone::lane(leg.from, leg.to), Zone::Node(leg.to)]
}
// ANCHOR_END: zones_of

/// How much track a vehicle keeps reserved ahead of it beyond its stopping
/// distance at top speed, m: it asks for the next block when the end of its
/// reserved track comes this close.
pub const LOOKAHEAD_MARGIN_M: f32 = 1.0;

// ANCHOR: reserve
/// Reserves the track ahead of every vehicle that comes near the end of its
/// reserved track, in a fixed order (by name), so that two vehicles asking
/// for the same zone in the same step always resolve the same way.
pub fn reserve(
    policy: Res<ReservePolicy>,
    time: Res<Time>,
    mut reservations: ResMut<Reservations>,
    mut vehicles: Query<(
        Entity,
        &Name,
        &Vehicle,
        &mut Route,
        &mut Holds,
        &mut WaitingFor,
        &mut VehicleStats,
    )>,
) {
    let mut order: Vec<_> = vehicles.iter_mut().collect();
    order.sort_by(|a, b| a.1.cmp(b.1));
    for (vehicle, _, spec, mut route, mut holds, mut waiting, mut stats) in order {
        *waiting = WaitingFor::default();
        let lookahead =
            spec.limits.stopping_distance(spec.limits.speed) + LOOKAHEAD_MARGIN_M;
        while route.reserved < route.legs.len() && route.reserved_ahead() < lookahead {
            // The block: the next leg, or every leg up to a waiting point.
            let first = route.reserved;
            let mut last = first;
            if *policy == ReservePolicy::ToWaitingPoint {
                while !route.legs[last].waits_at_end && last + 1 < route.legs.len() {
                    last += 1;
                }
            }
            let zones: Vec<(Zone, f32)> = (first..=last)
                .flat_map(|i| {
                    let end = route.distance_to_end_of(i);
                    zones_of(&route.legs[i]).map(|zone| (zone, end))
                })
                .collect();
            let blocked = zones.iter().find_map(|(zone, _)| {
                let holder = *reservations.held.get(zone)?;
                (holder != vehicle).then_some((*zone, holder))
            });
            if let Some((zone, holder)) = blocked {
                // Only the vehicle that is already standing at the end of
                // its reserved track is waiting; one still driving is not.
                if route.reserved == 0 {
                    let dt = time.delta_secs_f64();
                    *reservations.waited_s.entry(zone).or_default() += dt;
                    stats.waiting_s += dt;
                }
                *waiting = WaitingFor {
                    zone: Some(zone),
                    holder: Some(holder),
                };
                break;
            }
            for (zone, end) in zones {
                reservations.held.insert(zone, vehicle);
                match holds.0.iter_mut().find(|(held, _)| *held == zone) {
                    Some((_, held_end)) => *held_end = held_end.max(end),
                    None => holds.0.push((zone, end)),
                }
            }
            route.reserved = last + 1;
        }
    }
}
// ANCHOR_END: reserve

// ANCHOR: release
/// Releases the zones every vehicle has completely left.
pub fn release(
    mut reservations: ResMut<Reservations>,
    mut vehicles: Query<(Entity, &Vehicle, &Route, &mut Holds)>,
) {
    for (entity, vehicle, route, mut holds) in &mut vehicles {
        let clear = vehicle.length_m + RELEASE_MARGIN_M;
        let at = route.odometer();
        holds.0.retain(|&(zone, end)| {
            let keep = at < end + clear;
            if !keep && reservations.held.get(&zone) == Some(&entity) {
                reservations.held.remove(&zone);
            }
            keep
        });
    }
}
// ANCHOR_END: release

// ANCHOR: deadlock
/// The vehicles that wait for each other in a circle, if any: a cycle in
/// the wait-for graph, where every waiting vehicle points to the holder of
/// the zone it needs. Each vehicle waits for at most one other, so
/// following the pointers from each vehicle finds every cycle.
pub fn deadlocked(waits: &BTreeMap<Entity, Entity>) -> Option<Vec<Entity>> {
    for &start in waits.keys() {
        let mut path = vec![start];
        let mut at = start;
        while let Some(&next) = waits.get(&at) {
            if let Some(i) = path.iter().position(|&v| v == next) {
                return Some(path[i..].to_vec());
            }
            path.push(next);
            at = next;
        }
    }
    None
}
// ANCHOR_END: deadlock
