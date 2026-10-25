//! Following a route: the controller of a track-guided vehicle.
//!
//! A vehicle that follows tape on the floor is a line follower: it measures
//! how far it is off the line and how far its heading is off the line's,
//! and steers to bring both to zero. Where the track turns, a differential
//! drive stops and turns on the spot. Its speed is the lowest of the
//! segment's limit, what its fields allow, and the speed from which it can
//! still stop where it must: at a corner, at the end of the track it holds,
//! or at the end of its route.

use std::collections::VecDeque;
use std::f32::consts::{PI, TAU};

use bevy::prelude::*;

use super::drive::Drive;
use super::fields::{FieldState, SLOW_M_S};
use super::track::Leg;
use super::{AtNode, FloorPose, Vehicle};

/// How close to the end of a leg counts as there, m.
pub const ARRIVE_M: f32 = 0.005;
/// A turn sharper than this between two legs is a corner: stop and turn on
/// the spot.
pub const CORNER_RAD: f32 = 0.05;
/// Below this heading error, a turn on the spot is done, rad.
pub const TURN_DONE_RAD: f32 = 0.01;
/// The share of the service brake the controller plans with: the drive
/// always has some left, so it can follow the plan to the end.
pub const PLAN_BRAKE_SHARE: f32 = 0.8;
/// Line following: turn rate per radian of heading error, and per meter off
/// the line.
pub const K_HEADING: f32 = 2.0;
pub const K_OFFSET: f32 = 1.5;

// ANCHOR: route
/// The legs a vehicle still has to drive: `legs[0]` is the one it is on.
/// The first `reserved` legs are reserved (`traffic::reserve`).
#[derive(Component, Debug, Default, Clone)]
pub struct Route {
    pub legs: VecDeque<Leg>,
    pub reserved: usize,
    /// Distance driven along routes before the current leg, and along it, m.
    pub driven_m: f32,
    pub along_m: f32,
}

impl Route {
    /// The distance the vehicle has driven along its routes: the position
    /// reservations are measured in.
    pub fn odometer(&self) -> f32 {
        self.driven_m + self.along_m
    }

    /// The odometer reading at the end of leg `i`.
    pub fn distance_to_end_of(&self, i: usize) -> f32 {
        self.driven_m + self.legs.iter().take(i + 1).map(Leg::length).sum::<f32>()
    }

    /// How much reserved track lies ahead of the vehicle, m.
    pub fn reserved_ahead(&self) -> f32 {
        match self.reserved {
            0 => 0.0,
            n => self.distance_to_end_of(n - 1) - self.odometer(),
        }
    }

    /// Starts a new route from where the vehicle stands, at the end of the
    /// last one.
    pub fn start(&mut self, legs: Vec<Leg>) {
        self.driven_m += self.along_m;
        self.along_m = 0.0;
        self.legs = legs.into();
        self.reserved = 0;
    }

    pub fn is_done(&self) -> bool {
        self.legs.is_empty()
    }
}
// ANCHOR_END: route

/// An angle in (-π, π].
pub fn wrap(angle: f32) -> f32 {
    let a = (angle + PI).rem_euclid(TAU) - PI;
    if a <= -PI { a + TAU } else { a }
}

/// Whether the vehicle must stop at the end of leg `i`: the end of its
/// reserved track or of its route, or a corner.
fn stops_after(route: &Route, i: usize) -> bool {
    if i + 1 >= route.reserved || i + 1 >= route.legs.len() {
        return true;
    }
    let turn = wrap(route.legs[i + 1].heading() - route.legs[i].heading());
    turn.abs() > CORNER_RAD
}

/// How far the vehicle can drive before it must stop, along its reserved
/// legs: at the end of the reserved track, at the end of the route, or at
/// the next corner.
fn distance_to_stop(route: &Route) -> f32 {
    if route.reserved == 0 {
        return 0.0;
    }
    let mut distance = route.legs[0].length() - route.along_m;
    let mut i = 0;
    while !stops_after(route, i) {
        i += 1;
        distance += route.legs[i].length();
    }
    distance
}

// ANCHOR: follow
/// Sets every vehicle's drive commands from its route and its fields.
pub fn follow(
    mut vehicles: Query<(
        &Vehicle,
        &FloorPose,
        &mut Route,
        &mut Drive,
        &FieldState,
        Option<&mut AtNode>,
    )>,
) {
    for (vehicle, pose, mut route, mut drive, fields, mut at_node) in &mut vehicles {
        // A leg is done when the vehicle has stopped at its end, if it must
        // stop there, or has passed its end, if it drives on.
        while let Some(leg) = route.legs.front().copied() {
            route.along_m = (pose.at - leg.start).dot(leg.direction());
            let done = if route.reserved == 0 {
                false
            } else if stops_after(&route, 0) {
                route.along_m >= leg.length() - ARRIVE_M && drive.speed == 0.0
            } else {
                route.along_m >= leg.length()
            };
            if done {
                route.driven_m += leg.length();
                route.along_m = 0.0;
                route.legs.pop_front();
                route.reserved -= 1;
                if let Some(at_node) = at_node.as_mut() {
                    at_node.0 = leg.to;
                }
            } else {
                break;
            }
        }
        let Some(leg) = route.legs.front().copied() else {
            (drive.command_speed, drive.command_turn) = (0.0, 0.0);
            continue;
        };
        route.along_m = (pose.at - leg.start).dot(leg.direction());

        let limits = &vehicle.limits;
        let heading_error = wrap(leg.heading() - pose.heading);
        let at_start = route.along_m < 0.05;
        if at_start && heading_error.abs() > TURN_DONE_RAD && drive.speed == 0.0 {
            // A corner: turn on the spot, braking so as to stop at the new
            // heading.
            let rate = (2.0 * limits.turn_accel * heading_error.abs()).sqrt();
            drive.command_speed = 0.0;
            drive.command_turn = heading_error.signum() * rate.min(limits.turn_rate);
            continue;
        }

        // Follow the line: the offset is positive to the left of it.
        let to_vehicle = pose.at - leg.start;
        let offset = leg.direction().perp_dot(to_vehicle);
        drive.command_turn = K_HEADING * heading_error - K_OFFSET * offset;
        let to_stop = distance_to_stop(&route);
        let mut speed = leg
            .speed_m_s
            .min((2.0 * PLAN_BRAKE_SHARE * limits.brake * to_stop.max(0.0)).sqrt());
        if fields.warning {
            speed = speed.min(SLOW_M_S);
        }
        drive.command_speed = speed;
        if speed == 0.0 && drive.speed == 0.0 {
            // Standing still: only a turn on the spot rotates the vehicle,
            // not the line follower's corrections of rounding errors.
            drive.command_turn = 0.0;
        }
    }
}
// ANCHOR_END: follow

// ANCHOR: run_drives
/// One step of every vehicle's drive controller.
pub fn run_drives(time: Res<Time>, mut vehicles: Query<(&Vehicle, &mut Drive)>) {
    let dt = time.delta_secs();
    for (vehicle, mut drive) in &mut vehicles {
        drive.step(&vehicle.limits, dt);
    }
}
// ANCHOR_END: run_drives
