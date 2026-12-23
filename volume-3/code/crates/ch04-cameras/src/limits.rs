//! Zoom limits in the controller's unit, the size of a pixel, and a pitch
//! limit that the controller does not have.

use bevy::camera_controller::pan_orbit_camera::prelude::*;
use bevy::math::DVec3;
use bevy::prelude::*;

use crate::input::OrbitPivot;
use momentum::Velocity;
use motion::CurrentMotion;
use zoom::ZoomLimits;

// ANCHOR: size_per_pixel
/// The world length one logical pixel covers in the middle of a perspective
/// view `height` logical pixels high, at `distance` from the camera.
pub fn size_per_pixel(distance: f32, fov: f32, height: f32) -> f32 {
    2.0 * distance * (fov / 2.0).tan() / height
}

/// The distance at which one logical pixel covers `size`.
pub fn distance_for_size(size: f32, fov: f32, height: f32) -> f32 {
    size * height / (2.0 * (fov / 2.0).tan())
}

/// Zoom limits that keep the camera between two distances from the anchor,
/// for a view of this height. Valid only for that height.
pub fn zoom_limits(near: f32, far: f32, fov: f32, height: f32) -> ZoomLimits {
    ZoomLimits {
        min_size_per_pixel: f64::from(size_per_pixel(near, fov, height)),
        max_size_per_pixel: f64::from(size_per_pixel(far, fov, height)),
        zoom_through_objects: false,
    }
}
// ANCHOR_END: size_per_pixel

// ANCHOR: distance_limits
/// Zoom limits as distances from the anchor, the turntable's unit. The
/// controller's limits are pixel sizes, so they are computed again whenever
/// the height of the view changes.
#[derive(Component, Clone, Copy, Debug)]
pub struct DistanceLimits {
    pub near: f32,
    pub far: f32,
}

pub fn apply_distance_limits(
    mut cameras: Query<(&Camera, &Projection, &DistanceLimits, &mut PanOrbitCamera)>,
) {
    for (camera, projection, limits, mut controller) in &mut cameras {
        let (Projection::Perspective(perspective), Some(size)) =
            (projection, camera.logical_viewport_size())
        else {
            continue;
        };
        let wanted = zoom_limits(limits.near, limits.far, perspective.fov, size.y);
        let current = &controller.zoom_limits;
        if current.min_size_per_pixel != wanted.min_size_per_pixel
            || current.max_size_per_pixel != wanted.max_size_per_pixel
        {
            controller.zoom_limits = wanted;
        }
    }
}
// ANCHOR_END: distance_limits

// ANCHOR: pitch_limits
/// Keeps the view between two angles below the horizon, in radians: a
/// minimum above zero keeps the camera from looking up from under the table.
#[derive(Component, Clone, Copy, Debug)]
pub struct PitchLimits {
    pub min: f32,
    pub max: f32,
}

/// The angle of a view below the horizon, in radians, positive when the
/// camera looks down. Straight down, the forward vector's y can come out a
/// rounding error below -1, whose `asin` would be NaN: hence the clamp.
pub fn view_pitch(transform: &Transform) -> f32 {
    (-transform.forward().y).clamp(-1.0, 1.0).asin()
}

/// Runs after the controller has moved the cameras. A view that left the
/// limits is turned back about the point the camera turns around, which
/// keeps that point where it is on the screen, so the controller's motion
/// goes on undisturbed.
pub fn clamp_pitch(
    mut cameras: Query<(
        &mut Transform,
        &PanOrbitCamera,
        &PitchLimits,
        Option<&OrbitPivot>,
    )>,
) {
    for (mut transform, controller, limits, pivot) in &mut cameras {
        let pitch = view_pitch(&transform);
        let excess = pitch - pitch.clamp(limits.min, limits.max);
        if excess.abs() < 1e-5 {
            continue;
        }
        let center = match pivot {
            Some(OrbitPivot(point)) => *point,
            None => transform.transform_point(motion_anchor(controller).as_vec3()),
        };
        // A positive turn about the camera's right axis raises the view.
        let rotation = Quat::from_axis_angle(*transform.right(), excess);
        transform.rotate_around(center, rotation);
    }
}

/// The point the camera turns around, in view space: the anchor of the
/// user's motion or of its momentum, else the point ahead at the last depth.
fn motion_anchor(controller: &PanOrbitCamera) -> DVec3 {
    match &controller.current_motion {
        CurrentMotion::UserControlled { anchor, .. }
        | CurrentMotion::Momentum {
            velocity: Velocity::Orbit { anchor, .. } | Velocity::Pan { anchor, .. },
            ..
        } => *anchor,
        _ => DVec3::new(0.0, 0.0, controller.last_anchor_depth()),
    }
}
// ANCHOR_END: pitch_limits
