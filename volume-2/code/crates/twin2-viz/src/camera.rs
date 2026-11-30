//! Camera: Bevy 0.20's built-in `PanOrbitCamera` plus a small mouse mapping.
//!
//! The controller is input-agnostic: `DefaultPanOrbitCameraPlugins` moves the
//! camera, but *your* code decides which gestures start an orbit, a pan or
//! a zoom. Here: right drag orbits, middle drag pans, the wheel zooms, and
//! the left button stays free for picking stations.

use bevy::camera_controller::pan_orbit_camera::{SyncCameraPosition, prelude::*};
use bevy::input::mouse::{MouseScrollUnit, MouseWheel};
use bevy::picking::PickingSystems;
use bevy::picking::pointer::{
    PointerAction, PointerId, PointerInput, PointerInteraction, PointerMap,
};
use bevy::prelude::*;
use bevy_egui::input::EguiWantsInput;

/// The 3D camera, a pan-orbit camera, with the mouse mapping of this
/// module and mesh picking.
pub struct TwinCameraPlugin;

impl Plugin for TwinCameraPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((MeshPickingPlugin, DefaultPanOrbitCameraPlugins))
            .add_systems(Startup, spawn_camera)
            .add_systems(
                PreUpdate,
                mouse_to_camera
                    .after(PickingSystems::Last)
                    .before(SyncCameraPosition)
                    .run_if(pointer_not_on_egui),
            );
    }
}

/// Scrolling or dragging in an egui window (the signal panel) must not move
/// the camera (Volume 1, Chapter 23). Without egui, the camera always moves.
fn pointer_not_on_egui(egui: Option<Res<EguiWantsInput>>) -> bool {
    egui.is_none_or(|egui| !egui.wants_any_pointer_input())
}

fn spawn_camera(mut commands: Commands) {
    let eye = Vec3::new(0.0, 13.0, 21.0);
    let target = Vec3::new(0.0, 0.0, -1.5);
    commands.spawn((
        Camera3d::default(),
        Transform::from_translation(eye).looking_at(target, Vec3::Y),
        // Orbit around the line when nothing is under the pointer.
        PanOrbitCamera::default()
            .with_initial_anchor_depth(f64::from(eye.distance(target))),
    ));
}

// ANCHOR: mouse_to_camera
fn mouse_to_camera(
    buttons: Res<ButtonInput<MouseButton>>,
    mut wheel: MessageReader<MouseWheel>,
    mut pointer_inputs: MessageReader<PointerInput>,
    pointer_map: Res<PointerMap>,
    interactions: Query<&PointerInteraction>,
    windows: Query<(), With<Window>>,
    mut cameras: Query<(&mut PanOrbitCamera, &GlobalTransform)>,
) {
    let Ok((mut camera, camera_transform)) = cameras.single_mut() else {
        return;
    };
    // The point under the mouse (from picking), in the camera's view space:
    // orbiting and zooming pivot around it, like in CAD tools.
    let anchor = pointer_map
        .get_entity(PointerId::Mouse)
        .and_then(|pointer| interactions.get(pointer).ok())
        .and_then(|interaction| interaction.get_nearest_hit())
        .filter(|(entity, _)| !windows.contains(*entity))
        .and_then(|(_, hit)| hit.position)
        .map(|world| {
            let view_from_world = camera_transform.to_matrix().as_dmat4().inverse();
            view_from_world.transform_point3(world.as_dvec3())
        });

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

    if buttons.just_pressed(MouseButton::Right) {
        camera.start_orbit(anchor);
    } else if buttons.just_pressed(MouseButton::Middle) {
        camera.start_pan(anchor);
    } else if zoom != 0.0 && !camera.is_actively_controlled() {
        camera.start_zoom(anchor);
    }

    if camera.is_actively_controlled() {
        camera.send_screenspace_input(drag);
        camera.send_zoom_input(zoom);
    }

    // A wheel-only motion ends once the smoothed zoom velocity has decayed.
    let zoom_done = camera.current_motion.is_zooming_only()
        && camera.current_motion.inputs().is_some_and(|inputs| {
            inputs.zoom_velocity_abs(camera.smoothing.zoom.mul_f32(2.0)) <= 0.0
        });
    if buttons.any_just_released([MouseButton::Right, MouseButton::Middle]) || zoom_done
    {
        camera.end_move();
    }
}
// ANCHOR_END: mouse_to_camera
