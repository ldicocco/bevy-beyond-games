//! The fields of a vehicle's safety laser scanner.
//!
//! A safety scanner is configured with fields, areas in front of the
//! vehicle, and reports which of them contain something. In the protective
//! field the vehicle brakes as hard as it can; in the warning field, larger,
//! it slows down. Both grow with speed, because a faster vehicle needs more
//! room to stop: the scanner switches between field sets as the vehicle
//! speeds up and slows down.
//!
//! The functions here take the scanner's hits in the vehicle's own frame
//! (`x` forward from its front edge, `y` to its left), so they serve a 2D
//! floor plan and the 3D twin alike. The simulated fields help to design
//! and test what a vehicle does around them; the safety function of a real
//! vehicle stays in its certified scanner and controller.

use bevy::prelude::*;

use super::Vehicle;

/// The speed limit while something is in the warning field, m/s.
pub const SLOW_M_S: f32 = 0.3;
/// The time from an object entering the field to the brakes acting: a
/// scanner's response time and the controller's, s.
pub const RESPONSE_S: f32 = 0.12;
/// Room left between the stopped vehicle and the object, m.
pub const PROTECTIVE_MARGIN_M: f32 = 0.2;
/// How far the warning field reaches beyond the protective one, at least, m.
pub const WARNING_MARGIN_M: f32 = 1.0;
/// Room on each side of the vehicle, m.
pub const SIDE_MARGIN_M: f32 = 0.1;
/// How long the protective field must be clear before the vehicle drives
/// on, s.
pub const RESTART_AFTER_S: f32 = 1.0;

// ANCHOR: field_set
/// The size of both fields, from the vehicle's front edge.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FieldSet {
    pub protective_m: f32,
    pub warning_m: f32,
    pub half_width_m: f32,
}

impl FieldSet {
    /// The fields for driving at `speed`: the protective field covers the
    /// distance driven during the response time and the emergency stop,
    /// the warning field also a stop at the service brake, so that the
    /// vehicle can slow down before anything enters the protective field.
    pub fn for_speed(vehicle: &Vehicle, speed: f32) -> Self {
        let limits = &vehicle.limits;
        let response = speed * RESPONSE_S;
        let emergency = speed * speed / (2.0 * limits.emergency_brake);
        let protective_m = response + emergency + PROTECTIVE_MARGIN_M;
        let warning_m = protective_m
            + (response + limits.stopping_distance(speed)).max(WARNING_MARGIN_M);
        Self {
            protective_m,
            warning_m,
            half_width_m: vehicle.width_m / 2.0 + SIDE_MARGIN_M,
        }
    }

    /// Which fields a hit at `point` (vehicle frame, from the front edge)
    /// is in: (protective, warning).
    pub fn contains(&self, point: Vec2) -> (bool, bool) {
        let beside = point.y.abs() <= self.half_width_m;
        let ahead = point.x >= 0.0;
        (
            ahead && beside && point.x <= self.protective_m,
            ahead && beside && point.x <= self.warning_m,
        )
    }
}
// ANCHOR_END: field_set

// ANCHOR: field_state
/// What the fields report, and how long the protective field has been
/// clear.
#[derive(Component, Clone, Copy, Debug, PartialEq, Reflect)]
#[reflect(Component)]
pub struct FieldState {
    pub protective: bool,
    pub warning: bool,
    pub clear_s: f32,
    /// The fields' size at the last check, for drawing them.
    pub protective_m: f32,
    pub warning_m: f32,
}

impl Default for FieldState {
    /// A vehicle starts with clear fields.
    fn default() -> Self {
        Self {
            protective: false,
            warning: false,
            clear_s: RESTART_AFTER_S,
            protective_m: 0.0,
            warning_m: 0.0,
        }
    }
}

impl FieldState {
    /// Updates the state from the hits of one sweep. The fields are those of
    /// the vehicle's current speed, but never smaller than those of the
    /// creep speed it drives at with something in the warning field: a
    /// vehicle that stopped for an object does not inch toward it, field
    /// after field. Returns whether the vehicle must brake hard.
    pub fn update(
        &mut self,
        vehicle: &Vehicle,
        speed: f32,
        hits: impl IntoIterator<Item = Vec2>,
        dt: f32,
    ) -> bool {
        let fields = FieldSet::for_speed(vehicle, speed.max(SLOW_M_S));
        let (mut protective, mut warning) = (false, false);
        for point in hits {
            let (p, w) = fields.contains(point);
            protective |= p;
            warning |= w;
        }
        self.clear_s = if protective { 0.0 } else { self.clear_s + dt };
        (self.protective, self.warning) = (protective, warning);
        (self.protective_m, self.warning_m) = (fields.protective_m, fields.warning_m);
        // Brake while something is in the field, and until it has been
        // clear for a moment: the vehicle restarts by itself, as an AGV in
        // automatic mode does.
        self.clear_s < RESTART_AFTER_S
    }
}
// ANCHOR_END: field_state
