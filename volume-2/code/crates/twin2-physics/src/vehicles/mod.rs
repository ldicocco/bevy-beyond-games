//! Vehicles (Volume 2, Chapter 12): automated guided vehicles on a track
//! network.
//!
//! - `drive`: a differential drive within the limits of its data sheet.
//! - `track`: the network as node and segment entities, and a `petgraph`
//!   cache for routing.
//! - `traffic`: zones, reservations and deadlocks.
//! - `follow`: the controller that drives a route.
//! - `fields`: the safety scanner's protective and warning fields.
//! - `jobs`: totes to carry, a dispatcher, and the trip from pickup to
//!   drop dock.
//! - `body`: the vehicle as an Avian 3D body, with a scanner from
//!   `sensing`.
//!
//! Everything but `body` works on the floor plan, a 2D plane in meters, and
//! knows nothing of Avian: the chapter's 2D fleet study puts the same
//! vehicles on `avian2d` bodies with an adapter of its own.

use bevy::prelude::*;

pub mod body;
pub mod drive;
pub mod fields;
pub mod follow;
pub mod jobs;
pub mod track;
pub mod traffic;

use drive::{Drive, DriveLimits};
use fields::FieldState;
use follow::Route;
use track::{TrackGraph, rebuild_track_graph};
use traffic::{Holds, Reservations, ReservePolicy, WaitingFor, Zone};

// ANCHOR: vehicle
/// A vehicle: its drive's limits and its footprint. The rest of its state
/// comes with it.
#[derive(Component, Clone, Copy, Debug, PartialEq, Reflect)]
#[reflect(Component)]
#[require(FloorPose, Drive, Route, Holds, WaitingFor, FieldState, VehicleStats)]
pub struct Vehicle {
    pub limits: DriveLimits,
    /// Length along its heading and width, m.
    pub length_m: f32,
    pub width_m: f32,
}

impl Vehicle {
    /// A tote carrier: 1.0 m by 0.6 m, `DriveLimits::TOTE_CARRIER`.
    pub const TOTE_CARRIER: Self = Self {
        limits: DriveLimits::TOTE_CARRIER,
        length_m: 1.0,
        width_m: 0.6,
    };
}

/// Where a vehicle is on the floor plan, and its heading, counterclockwise
/// from the floor's `x`, in radians. Read from its body before the
/// vehicle's systems run.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Reflect)]
#[reflect(Component)]
pub struct FloorPose {
    pub at: Vec2,
    pub heading: f32,
}
// ANCHOR_END: vehicle

/// What a vehicle did with its time.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Reflect)]
#[reflect(Component)]
pub struct VehicleStats {
    /// Waiting for a reservation, with nothing reserved ahead.
    pub waiting_s: f64,
    /// Braking or stopped for its protective field, and slowed by its
    /// warning field.
    pub stopped_s: f64,
    pub slowed_s: f64,
    /// Driving or turning: the drive moved. Of that, turning on the spot.
    pub moving_s: f64,
    pub turning_s: f64,
}

/// The node a vehicle stands at, or last passed.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct AtNode(pub Entity);

// ANCHOR: sets
/// The vehicles' systems, in `FixedUpdate`: the body reports where the
/// vehicle is and what its scanner sees (`Sense`), the vehicles reserve
/// track and decide their drive commands (`Plan`), and the body is moved
/// (`Act`). The physics step follows in `FixedPostUpdate`.
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum VehicleSystems {
    Sense,
    Plan,
    Act,
}
// ANCHOR_END: sets

// ANCHOR: plugin
/// The vehicles' logic, without bodies: add `body::VehicleBodyPlugin` for
/// Avian 3D bodies, or an adapter of your own.
#[derive(Default)]
pub struct VehiclesPlugin {
    pub policy: ReservePolicy,
}

impl Plugin for VehiclesPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<TrackGraph>()
            .init_resource::<Reservations>()
            .insert_resource(self.policy)
            .configure_sets(
                FixedUpdate,
                (
                    VehicleSystems::Sense,
                    VehicleSystems::Plan,
                    VehicleSystems::Act,
                )
                    .chain(),
            )
            .add_systems(
                FixedUpdate,
                (
                    rebuild_track_graph,
                    claim_new_holds,
                    traffic::release,
                    traffic::reserve,
                    follow::follow,
                    follow::run_drives,
                    count_time,
                )
                    .chain()
                    .in_set(VehicleSystems::Plan),
            );
    }
}
// ANCHOR_END: plugin

/// A vehicle placed on the network holds the node it stands at.
fn claim_new_holds(
    mut reservations: ResMut<Reservations>,
    vehicles: Query<(Entity, &Holds), Added<Holds>>,
) {
    for (vehicle, holds) in &vehicles {
        for &(zone, _) in &holds.0 {
            reservations.held.insert(zone, vehicle);
        }
    }
}

fn count_time(
    time: Res<Time>,
    mut vehicles: Query<(&Drive, &FieldState, &mut VehicleStats)>,
) {
    let dt = time.delta_secs_f64();
    for (drive, fields, mut stats) in &mut vehicles {
        if drive.emergency {
            stats.stopped_s += dt;
        } else if fields.warning {
            stats.slowed_s += dt;
        }
        if drive.speed > 0.0 || drive.turn_rate != 0.0 {
            stats.moving_s += dt;
        }
        if drive.speed == 0.0 && drive.turn_rate != 0.0 {
            stats.turning_s += dt;
        }
    }
}

// ANCHOR: parked
/// What a vehicle standing at `node` needs besides its body: its name, the
/// node, and the hold on it.
pub fn parked_at(
    name: impl Into<String>,
    vehicle: Vehicle,
    node: Entity,
) -> impl Bundle {
    (
        Name::new(name.into()),
        vehicle,
        AtNode(node),
        Holds(vec![(Zone::Node(node), 0.0)]),
    )
}

/// Sends a vehicle to `goal`, standing or driving. A vehicle on its way
/// somewhere keeps the track it has reserved, which it may already be on,
/// and goes on from the end of it. Returns the travel time from there at the
/// speed limits, or `None` if there is no way.
pub fn send_to(
    graph: &TrackGraph,
    route: &mut Route,
    at: &AtNode,
    goal: Entity,
) -> Option<f32> {
    let from = commit_point(route, at);
    let (time_s, legs) = graph.route(from, goal)?;
    if route.reserved == 0 {
        route.start(legs);
    } else {
        route.legs.truncate(route.reserved);
        route.legs.extend(legs);
    }
    Some(time_s)
}

/// Where a new route for this vehicle would start: the end of the track it
/// has reserved, or the node it stands at.
pub fn commit_point(route: &Route, at: &AtNode) -> Entity {
    match route.reserved {
        0 => at.0,
        n => route.legs[n - 1].to,
    }
}
// ANCHOR_END: parked
