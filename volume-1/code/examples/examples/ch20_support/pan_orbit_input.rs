//! Mouse bindings for Bevy 0.20's built-in `PanOrbitCamera`.
//!
//! `DefaultPanOrbitCameraPlugins` contains the controller but no input mapping:
//! something has to *start* a motion, feed it pointer deltas and *end* it. This
//! module is a condensed version of the input plugin used by Bevy's own
//! `pan_orbit_camera_*` examples:
//!
//! - right drag: orbit around the point under the cursor
//! - left drag: pan (the point under the cursor sticks to the cursor)
//! - mouse wheel: zoom toward the point under the cursor
//!
//! Shared by the Chapter 20 examples (`ch20_heat_surface`, `ch20_lorenz_attractor`).

use bevy::camera::RenderTarget;
use bevy::camera_controller::pan_orbit_camera::prelude::*;
use bevy::ecs::system::SystemParam;
use bevy::input::mouse::{MouseScrollUnit, MouseWheel};
use bevy::math::DVec3;
use bevy::picking::PickingSystems;
use bevy::picking::pointer::{
    PointerAction, PointerId, PointerInput, PointerInteraction, PointerLocation,
};
use bevy::prelude::*;
use bevy::window::PrimaryWindow;

pub struct PanOrbitMouseInput;

impl Plugin for PanOrbitMouseInput {
    fn build(&self, app: &mut App) {
        app.add_systems(
            PreUpdate,
            drive_pan_orbit_cameras
                // After picking has computed what is under each pointer...
                .after(PickingSystems::Last)
                // ...and before the controller moves the cameras this frame.
                .before(PanOrbitCamera::update_camera_positions),
        );
    }
}

/// This frame's raw mouse input: the buttons, wheel ticks and pointer moves.
#[derive(SystemParam)]
struct RawMouseInput<'w, 's> {
    buttons: Res<'w, ButtonInput<MouseButton>>,
    wheel: MessageReader<'w, 's, MouseWheel>,
    pointer_inputs: MessageReader<'w, 's, PointerInput>,
}

// ANCHOR: drive
fn drive_pan_orbit_cameras(
    raw: RawMouseInput,
    mouse: Query<(&PointerId, &PointerLocation, &PointerInteraction)>,
    windows: Query<(), With<Window>>,
    primary_window: Query<Entity, With<PrimaryWindow>>,
    mut cameras: Query<(
        Entity,
        &Camera,
        &RenderTarget,
        &GlobalTransform,
        &mut PanOrbitCamera,
    )>,
    // The camera currently driven by the mouse, if any.
    mut active: Local<Option<Entity>>,
) {
    let RawMouseInput {
        buttons,
        mut wheel,
        mut pointer_inputs,
    } = raw;
    // 1. This frame's raw input: wheel ticks and mouse movement in logical pixels.
    let zoom: f32 = wheel
        .read()
        .map(|w| match w.unit {
            MouseScrollUnit::Line => w.y * 150.0,
            MouseScrollUnit::Pixel => w.y,
        })
        .sum();
    let drag: Vec2 = pointer_inputs
        .read()
        .filter(|input| input.pointer_id == PointerId::Mouse)
        .filter_map(|input| match input.action {
            PointerAction::Move { delta } => Some(delta),
            _ => None,
        })
        .sum();
    let Some((_, location, interaction)) =
        mouse.iter().find(|(id, ..)| **id == PointerId::Mouse)
    else {
        return;
    };

    // 2. Releasing a button ends an orbit or pan (momentum may continue).
    if buttons.any_just_released([MouseButton::Left, MouseButton::Right])
        && let Some(camera) = active.take()
        && let Ok((.., mut controller)) = cameras.get_mut(camera)
    {
        controller.end_move();
    }

    // 3. Start a motion on the camera whose viewport contains the cursor.
    if active.is_none()
        && let Some(location) = location.location()
    {
        let orbit = buttons.just_pressed(MouseButton::Right);
        let pan = buttons.just_pressed(MouseButton::Left);
        for (entity, camera, target, transform, mut controller) in &mut cameras {
            if !(orbit || pan || zoom != 0.0)
                || !location.is_in_viewport(camera, target, &primary_window)
                || controller.is_actively_controlled()
            {
                continue;
            }
            // The anchor: the nearest picking hit under the cursor, in the camera's
            // view space. Hits on the window itself carry no 3D position.
            let anchor = interaction
                .get_nearest_hit()
                .filter(|(hit_entity, _)| !windows.contains(*hit_entity))
                .and_then(|(_, hit)| hit.position)
                .map(|world| {
                    let view_from_world = transform.affine().inverse();
                    DVec3::from(view_from_world.transform_point3(world))
                });
            if orbit {
                controller.start_orbit(anchor);
            } else if pan {
                controller.start_pan(anchor);
            } else {
                controller.start_zoom(anchor);
            }
            *active = Some(entity);
            break;
        }
    }

    // 4. Feed the active motion; end a wheel-only zoom once the wheel is idle.
    if let Some(camera) = *active
        && let Ok((.., mut controller)) = cameras.get_mut(camera)
    {
        controller.send_screenspace_input(drag);
        controller.send_zoom_input(zoom);
        let zoom_window = controller.smoothing.zoom * 2;
        let idle = controller
            .current_motion
            .inputs()
            .is_none_or(|inputs| inputs.zoom_velocity_abs(zoom_window) <= 0.0);
        if controller.current_motion.is_zooming_only() && idle {
            controller.end_move();
            *active = None;
        }
    }
}
// ANCHOR_END: drive
