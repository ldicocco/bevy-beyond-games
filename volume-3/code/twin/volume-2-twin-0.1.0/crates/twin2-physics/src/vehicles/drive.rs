//! A vehicle's drive: forward speed and turn rate, within the limits of its
//! data sheet, and the distances those limits imply.
//!
//! A real drive controller follows a speed command closely, but it cannot
//! change speed faster than its motors and brakes allow. `Drive::step` is
//! that controller, one fixed step at a time; the vehicle's body then moves
//! at the speed the drive reached, not at the speed that was commanded.

use bevy::prelude::*;

// ANCHOR: limits
/// The limits of a differential drive: two driven wheels, so the vehicle
/// moves along its heading and turns about its center, on the spot if it
/// must.
#[derive(Clone, Copy, Debug, PartialEq, Reflect)]
pub struct DriveLimits {
    /// Top speed, m/s.
    pub speed: f32,
    /// Acceleration, m/s².
    pub accel: f32,
    /// Service braking, m/s²: what the controller plans with.
    pub brake: f32,
    /// Emergency braking, m/s²: what a protective field triggers.
    pub emergency_brake: f32,
    /// Top turn rate, rad/s, and its acceleration, rad/s².
    pub turn_rate: f32,
    pub turn_accel: f32,
}

impl DriveLimits {
    /// A tote carrier of the kind that serves an assembly line: 1 m/s,
    /// gentle acceleration so that a tote does not slide, a turn on the spot
    /// in about two seconds.
    pub const TOTE_CARRIER: Self = Self {
        speed: 1.0,
        accel: 0.5,
        brake: 0.5,
        emergency_brake: 1.5,
        turn_rate: 1.2,
        turn_accel: 2.0,
    };

    /// The distance the service brake needs to stop from `speed`.
    pub fn stopping_distance(&self, speed: f32) -> f32 {
        speed * speed / (2.0 * self.brake)
    }

    /// The highest speed from which the service brake still stops within
    /// `distance`: the inverse of `stopping_distance`.
    pub fn speed_to_stop_within(&self, distance: f32) -> f32 {
        (2.0 * self.brake * distance.max(0.0)).sqrt()
    }
}
// ANCHOR_END: limits

// ANCHOR: drive
/// What the motors do now. The vehicle's controller sets `command_speed`
/// and `command_turn`; `step` moves `speed` and `turn_rate` toward them.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Reflect)]
#[reflect(Component)]
pub struct Drive {
    /// Forward speed, m/s, and turn rate, rad/s (counterclockwise seen from
    /// above).
    pub speed: f32,
    pub turn_rate: f32,
    pub command_speed: f32,
    pub command_turn: f32,
    /// Brake as hard as the drive can: set by a protective field.
    pub emergency: bool,
}

impl Drive {
    /// One fixed step of the drive controller: approach the commands as fast
    /// as the limits allow. The vehicle drives forward only.
    pub fn step(&mut self, limits: &DriveLimits, dt: f32) {
        let target = if self.emergency {
            0.0
        } else {
            self.command_speed.clamp(0.0, limits.speed)
        };
        let change = if target >= self.speed {
            limits.accel
        } else if self.emergency {
            limits.emergency_brake
        } else {
            limits.brake
        } * dt;
        self.speed += (target - self.speed).clamp(-change, change);

        let turn = self.command_turn.clamp(-limits.turn_rate, limits.turn_rate);
        let change = limits.turn_accel * dt;
        self.turn_rate += (turn - self.turn_rate).clamp(-change, change);
    }
}
// ANCHOR_END: drive
