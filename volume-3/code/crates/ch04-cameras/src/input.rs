//! Mouse, touch and trackpad input for Bevy's built-in `PanOrbitCamera`,
//! which has no input mapping of its own.
//!
//! The contacts of each frame (fingers, or the mouse with a button held) go
//! through the gesture recognizer; its gestures start, feed and end the
//! controller's motions. The wheel and a trackpad pinch zoom. A gesture
//! belongs to the camera whose viewport it starts in, if the UI lets the
//! pointer through (`PointerGate`).

use bevy::camera_controller::pan_orbit_camera::SyncCameraPosition;
use bevy::camera_controller::pan_orbit_camera::prelude::*;
use bevy::ecs::system::SystemParam;
use bevy::input::InputSystems;
use bevy::input::gestures::PinchGesture;
use bevy::input::mouse::{MouseScrollUnit, MouseWheel};
use bevy::math::DVec3;
use bevy::picking::mesh_picking::ray_cast::{MeshRayCast, MeshRayCastSettings};
use bevy::prelude::*;
use bevy::window::PrimaryWindow;

use crate::gesture::{Contact, GestureEvent, GestureKind, GestureRecognizer};
use crate::limits::{apply_distance_limits, clamp_pitch};

pub struct CameraInputPlugin;

impl Plugin for CameraInputPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<PointerGate>()
            .add_message::<CameraTap>()
            .add_message::<GestureEvent>()
            .add_systems(
                PreUpdate,
                (
                    // After Bevy has updated `Touches` and the mouse buttons,
                    // and before the controller moves the cameras.
                    (apply_distance_limits, drive_cameras)
                        .chain()
                        .after(InputSystems)
                        .before(PanOrbitCamera::update_camera_positions),
                    clamp_pitch.after(SyncCameraPosition),
                ),
            );
    }
}

// ANCHOR: types
/// Whether the UI lets the pointer through to the 3D view. The UI writes it
/// after each of its passes; without a UI it stays open.
#[derive(Resource)]
pub struct PointerGate {
    pub open: bool,
}

impl Default for PointerGate {
    fn default() -> Self {
        Self { open: true }
    }
}

/// With this component, every motion of the camera turns around a fixed
/// point in the world, such as the center of the object on view, instead
/// of the point under the pointer.
#[derive(Component, Clone, Copy, Debug)]
pub struct OrbitPivot(pub Vec3);

/// A tap on a camera's view, with the nearest mesh under it.
#[derive(Message, Clone, Copy, Debug)]
pub struct CameraTap {
    pub camera: Entity,
    pub position: Vec2,
    pub hit: Option<(Entity, Vec3)>,
}
// ANCHOR_END: types

/// The mouse's id among the touch ids.
const MOUSE: u64 = u64::MAX;

#[derive(Default)]
struct DriveState {
    gestures: GestureRecognizer,
    /// The camera a gesture drives.
    active: Option<Entity>,
    /// The camera the wheel or a trackpad pinch zooms, outside a gesture.
    zooming: Option<Entity>,
}

// ANCHOR: drive
/// The frame's input for the cameras: the fingers, the mouse buttons, the
/// wheel, trackpad pinches and the window the cursor is in, with the gate.
#[derive(SystemParam)]
struct CameraInput<'w, 's> {
    touches: Res<'w, Touches>,
    buttons: Res<'w, ButtonInput<MouseButton>>,
    wheel: MessageReader<'w, 's, MouseWheel>,
    pinches: MessageReader<'w, 's, PinchGesture>,
    window: Single<'w, 's, &'static Window, With<PrimaryWindow>>,
    gate: Res<'w, PointerGate>,
}

fn drive_cameras(
    input: CameraInput,
    views: Query<(Entity, &Camera), With<PanOrbitCamera>>,
    mut controllers: Query<(
        &Camera,
        &GlobalTransform,
        &Projection,
        &mut PanOrbitCamera,
        Option<&OrbitPivot>,
    )>,
    mut ray_cast: MeshRayCast,
    mut taps: MessageWriter<CameraTap>,
    mut log: MessageWriter<GestureEvent>,
    mut state: Local<DriveState>,
) {
    let CameraInput {
        touches,
        buttons,
        mut wheel,
        mut pinches,
        window,
        gate,
    } = input;
    // ANCHOR_END: drive
    // ANCHOR: contacts
    // 1. This frame's contacts: every finger, or else the mouse while a
    //    button is held. The secondary buttons pan.
    let mut contacts: Vec<Contact> = touches
        .iter()
        .map(|touch| Contact {
            id: touch.id(),
            position: touch.position(),
        })
        .collect();
    let cursor = window.cursor_position();
    let pan = buttons.any_pressed([MouseButton::Right, MouseButton::Middle]);
    if contacts.is_empty()
        && let Some(position) = cursor
        && (pan || buttons.pressed(MouseButton::Left))
    {
        contacts.push(Contact {
            id: MOUSE,
            position,
        });
    }
    // ANCHOR_END: contacts

    // ANCHOR: gestures
    // 2. The gestures they make. A gesture belongs to the camera whose
    //    viewport it starts in, if the UI lets the pointer through.
    let camera_at = |at: Vec2| {
        views
            .iter()
            .filter(|(_, camera)| {
                camera.is_active
                    && camera
                        .logical_viewport_rect()
                        .is_some_and(|r| r.contains(at))
            })
            .max_by_key(|(_, camera)| camera.order)
            .map(|(entity, _)| entity)
    };
    let mut events = Vec::new();
    if touches.any_just_canceled() {
        state.gestures.cancel(&mut events);
    }
    let accept = |at| gate.open && camera_at(at).is_some();
    state.gestures.update(&contacts, pan, accept, &mut events);
    log.write_batch(events.iter().copied());
    // ANCHOR_END: gestures

    // ANCHOR: begin_end
    // 3. Gestures start and end the controller's motions; their movement
    //    is collected for step 5.
    let mut moved = Vec2::ZERO;
    let mut spread = 1.0;
    for event in events {
        match event {
            GestureEvent::Begin { kind, at } => {
                let Some(entity) = camera_at(at) else {
                    continue;
                };
                let Ok((camera, transform, _, mut controller, pivot)) =
                    controllers.get_mut(entity)
                else {
                    continue;
                };
                let anchor =
                    anchor_at(at, camera, transform, &controller, pivot, &mut ray_cast);
                match kind {
                    GestureKind::Orbit => controller.start_orbit(anchor),
                    GestureKind::PanZoom => controller.start_pan(anchor),
                }
                state.active = Some(entity);
                state.zooming = None;
            }
            GestureEvent::Move {
                delta,
                spread: change,
            } => {
                moved += delta;
                spread *= change;
            }
            GestureEvent::End => {
                if let Some(entity) = state.active.take()
                    && let Ok((.., mut controller, _)) = controllers.get_mut(entity)
                {
                    controller.end_move();
                }
            }
            GestureEvent::Tap { at } => {
                if gate.open
                    && let Some(entity) = camera_at(at)
                    && let Ok((camera, transform, ..)) = controllers.get(entity)
                {
                    let hit = ray_under(at, camera, transform)
                        .and_then(|ray| first_hit(ray, &mut ray_cast));
                    taps.write(CameraTap {
                        camera: entity,
                        position: at,
                        hit,
                    });
                }
            }
        }
    }
    // ANCHOR_END: begin_end

    // ANCHOR: wheel
    // 4. The wheel and a trackpad pinch zoom too. Outside a gesture, they
    //    start a zoom of the camera under the cursor.
    let wheel: f32 = wheel
        .read()
        .map(|w| match w.unit {
            MouseScrollUnit::Line => w.y * 150.0,
            MouseScrollUnit::Pixel => w.y,
        })
        .sum();
    // Each pinch message is a relative change of scale.
    let pinch: f32 = pinches.read().map(|p| 1.0 + p.0).product();
    if state.active.is_none()
        && state.zooming.is_none()
        && (wheel != 0.0 || pinch != 1.0)
        && gate.open
        && let Some(cursor) = cursor
        && let Some(entity) = camera_at(cursor)
        && let Ok((camera, transform, _, mut controller, pivot)) =
            controllers.get_mut(entity)
        && !controller.is_actively_controlled()
    {
        let anchor =
            anchor_at(cursor, camera, transform, &controller, pivot, &mut ray_cast);
        controller.start_zoom(anchor);
        state.zooming = Some(entity);
    }
    // ANCHOR_END: wheel

    // ANCHOR: feed
    // 5. The camera in motion gets one input of each kind per frame, zeros
    //    included. The controller moves by the latest smoothed input, so a
    //    second call in the same frame would replace the first.
    let Some(entity) = state.active.or(state.zooming) else {
        return;
    };
    let Ok((camera, _, projection, mut controller, _)) = controllers.get_mut(entity)
    else {
        // The camera is gone. Forget it, or the wheel would never zoom again.
        state.active = None;
        state.zooming = None;
        return;
    };
    let zoom = wheel
        + pinch_zoom(spread * pinch, camera, projection) / controller.sensitivity.zoom;
    controller.send_screenspace_input(moved);
    controller.send_zoom_input(zoom);
    // A wheel has no release: its zoom ends once the smoothed zoom velocity
    // is zero (Volume 1, Chapter 20).
    if state.zooming.is_some() {
        let window = controller.smoothing.zoom * 2;
        let idle = controller
            .current_motion
            .inputs()
            .is_none_or(|inputs| inputs.zoom_velocity_abs(window) <= 0.0);
        if !controller.current_motion.is_zooming_only() || idle {
            if controller.current_motion.is_zooming_only() {
                controller.end_move();
            }
            state.zooming = None;
        }
    }
    // ANCHOR_END: feed
}

// ANCHOR: pinch_zoom
/// The zoom input that brings the camera `ratio` times closer to an anchor
/// in the middle of the view: the fingers spread from `d` to `ratio * d`
/// pixels, and what is between them grows by the same factor.
pub fn pinch_zoom(ratio: f32, camera: &Camera, projection: &Projection) -> f32 {
    if !ratio.is_finite() || ratio <= 0.0 {
        return 0.0;
    }
    // The fraction of the distance to remove.
    let shrink = 1.0 - 1.0 / ratio;
    match projection {
        // The controller moves the camera toward the anchor by
        // zoom * (size of a pixel at the anchor) / fov, and a pixel at
        // distance d is 2 d tan(fov / 2) / height long.
        Projection::Perspective(p) => {
            let height = camera.logical_viewport_size().map_or(0.0, |size| size.y);
            shrink * height * p.fov / (2.0 * (p.fov / 2.0).tan())
        }
        // The controller scales an orthographic view by 1 - zoom * 0.0015.
        Projection::Orthographic(_) => shrink / 0.0015,
        Projection::Custom(_) => 0.0,
    }
}
// ANCHOR_END: pinch_zoom

// ANCHOR: anchor
/// Where a motion starting at `at` is anchored, in the camera's view space:
/// at the pivot, if the camera has one; else at the nearest mesh under `at`;
/// else on the ray under `at`, at the depth of the last anchor.
fn anchor_at(
    at: Vec2,
    camera: &Camera,
    transform: &GlobalTransform,
    controller: &PanOrbitCamera,
    pivot: Option<&OrbitPivot>,
    ray_cast: &mut MeshRayCast,
) -> Option<DVec3> {
    let view_from_world = transform.affine().inverse();
    let to_view = |world: Vec3| view_from_world.transform_point3(world).as_dvec3();
    if let Some(OrbitPivot(point)) = pivot {
        return Some(to_view(*point));
    }
    let ray = ray_under(at, camera, transform)?;
    if let Some((_, point)) = first_hit(ray, ray_cast) {
        return Some(to_view(point));
    }
    // Over empty space: the controller would fall back to the middle of the
    // view, so a zoom would not go toward the fingers.
    let origin = to_view(ray.origin);
    let direction = view_from_world.transform_vector3(*ray.direction).as_dvec3();
    let depth = controller.last_anchor_depth();
    Some(origin + direction * ((depth - origin.z) / direction.z))
}

/// The ray through a point of the window, for a camera that may render into
/// part of it: `viewport_to_world` subtracts the viewport's corner itself.
fn ray_under(at: Vec2, camera: &Camera, transform: &GlobalTransform) -> Option<Ray3d> {
    camera.viewport_to_world(transform, at).ok()
}

fn first_hit(ray: Ray3d, ray_cast: &mut MeshRayCast) -> Option<(Entity, Vec3)> {
    let hits = ray_cast.cast_ray(ray, &MeshRayCastSettings::default());
    hits.first().map(|(entity, hit)| (*entity, hit.point))
}
// ANCHOR_END: anchor
