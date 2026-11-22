//! Views from code: a camera placed by yaw, pitch and distance around a
//! point, the turntable's three numbers, on a camera that has none.

use bevy::camera_controller::pan_orbit_camera::prelude::*;
use bevy::prelude::*;

use motion::CurrentMotion;

// ANCHOR: angles
/// A view of a point: the yaw about the vertical axis (zero looks along
/// -Z), the pitch below the horizon, and the distance, in radians and
/// meters.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ViewAngles {
    pub yaw: f32,
    pub pitch: f32,
    pub radius: f32,
}

/// The camera's transform for a view of `focus`.
pub fn transform_around(focus: Vec3, view: ViewAngles) -> Transform {
    let rotation = Quat::from_euler(EulerRot::YXZ, view.yaw, -view.pitch, 0.0);
    let position = focus + rotation * Vec3::Z * view.radius;
    Transform::from_translation(position).looking_at(focus, Vec3::Y)
}

/// The view of `focus` that a transform shows, if it looks at `focus`.
pub fn angles_around(focus: Vec3, transform: &Transform) -> ViewAngles {
    let offset = transform.translation - focus;
    let radius = offset.length();
    ViewAngles {
        yaw: offset.x.atan2(offset.z),
        pitch: (offset.y / radius).asin(),
        radius,
    }
}
// ANCHOR_END: angles

// ANCHOR: set_view
/// Moves a camera to a view of `focus`, as if the user had moved it there.
/// Whatever motion was running, momentum included, stops, and the depth the
/// controller falls back to over empty space becomes the distance to
/// `focus`: a gesture that starts over empty space is anchored as deep as
/// the focus, not wherever the last gesture was.
pub fn set_view(
    transform: &mut Transform,
    controller: &mut PanOrbitCamera,
    focus: Vec3,
    view: ViewAngles,
) {
    *transform = transform_around(focus, view);
    controller.current_motion = CurrentMotion::Stationary;
    controller.last_anchor_depth = -f64::from(view.radius);
}
// ANCHOR_END: set_view
