//! The twin's camera with mouse, touch and trackpad input (Chapter 4), in
//! place of Volume 2's mouse-only `TwinCameraPlugin`.
//!
//! The twin is a scene, not one object, so it keeps Bevy's built-in
//! `PanOrbitCamera`, turning about the point under the fingers. Chapter 4's
//! recognizer turns the contacts of each frame into gestures; one finger or
//! the left button orbits, two fingers or the right button pan, and a pinch,
//! the wheel or a trackpad pinch zoom. The camera listens only while the
//! user interface lets the pointer through (`PointerGate`), which the
//! workbench's scene tab decides.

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
use twin2_core::prelude::*;

use crate::gesture::{Contact, GestureEvent, GestureKind, GestureRecognizer};

pub struct TouchCameraPlugin;

impl Plugin for TouchCameraPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(DefaultPanOrbitCameraPlugins)
            .init_resource::<PointerGate>()
            .add_message::<SetView>()
            .add_systems(Startup, spawn_camera)
            .add_systems(
                PreUpdate,
                (
                    drive_camera
                        .after(InputSystems)
                        .before(PanOrbitCamera::update_camera_positions),
                    clamp_pitch.after(SyncCameraPosition),
                ),
            )
            .add_systems(Update, set_views.run_if(in_state(AppState::Ready)));
    }
}

// ANCHOR: types
/// Whether the user interface lets the pointer through to the 3D view. The
/// workbench writes it after each of its passes; without one, it stays open.
/// Picking follows it too (`picking.rs`).
#[derive(Resource, Debug)]
pub struct PointerGate {
    pub open: bool,
}

impl Default for PointerGate {
    fn default() -> Self {
        Self { open: true }
    }
}

/// The 3D view's camera. There is one, so that Volume 2's views (the
/// physical mode's starting views, the labels) find it.
#[derive(Component, Debug)]
pub struct TwinSceneCamera;

/// The views a button, a shortcut or a console command can ask for.
#[derive(Message, Clone, Copy, Debug, PartialEq, Eq)]
pub enum SetView {
    /// The whole line from above and in front, where the view starts.
    Line,
    Top,
    Side,
    /// The selected station, from above and in front.
    Selection,
}
// ANCHOR_END: types

/// Keeps the camera above the floor: Chapter 4's pitch limits, in radians
/// below the horizon.
#[derive(Component, Clone, Copy, Debug)]
pub struct PitchLimits {
    pub min: f32,
    pub max: f32,
}

fn spawn_camera(mut commands: Commands) {
    // Where Volume 2's camera starts: the line from above and in front.
    let eye = Vec3::new(0.0, 13.0, 21.0);
    let target = Vec3::new(0.0, 0.0, -1.5);
    commands.spawn((
        Name::new("Scene camera"),
        TwinSceneCamera,
        Camera3d::default(),
        Transform::from_translation(eye).looking_at(target, Vec3::Y),
        PanOrbitCamera::default()
            .with_initial_anchor_depth(f64::from(eye.distance(target))),
        PitchLimits {
            min: 0.03,
            max: 1.55,
        },
    ));
}

/// The mouse's id among the touch ids.
const MOUSE: u64 = u64::MAX;

#[derive(Default)]
struct DriveState {
    gestures: GestureRecognizer,
    /// A gesture drives the camera.
    active: bool,
    /// The wheel or a trackpad pinch zooms, outside a gesture.
    zooming: bool,
}

/// Chapter 4's input for the cameras: the fingers, the mouse buttons, the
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

// ANCHOR: drive
/// Chapter 4's `drive_cameras` for the one camera of the twin's view: the
/// frame's contacts become gestures, gestures start, feed and end the
/// controller's motions, and the wheel and trackpad pinches zoom.
fn drive_camera(
    input: CameraInput,
    camera: Single<
        (&Camera, &GlobalTransform, &Projection, &mut PanOrbitCamera),
        With<TwinSceneCamera>,
    >,
    mut ray_cast: MeshRayCast,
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
    let (camera, transform, projection, mut controller) = camera.into_inner();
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

    // 2. The gestures they make, if they start in the view and the user
    //    interface lets the pointer through.
    let in_view = |at: Vec2| {
        camera.is_active
            && camera
                .logical_viewport_rect()
                .is_none_or(|rect| rect.contains(at))
    };
    let mut events = Vec::new();
    if touches.any_just_canceled() {
        state.gestures.cancel(&mut events);
    }
    let accept = |at| gate.open && in_view(at);
    state.gestures.update(&contacts, pan, accept, &mut events);

    // 3. Gestures start and end the controller's motions.
    let mut moved = Vec2::ZERO;
    let mut spread = 1.0;
    for event in events {
        match event {
            GestureEvent::Begin { kind, at } => {
                let anchor =
                    anchor_at(at, camera, transform, &controller, &mut ray_cast);
                match kind {
                    GestureKind::Orbit => controller.start_orbit(anchor),
                    GestureKind::PanZoom => controller.start_pan(anchor),
                }
                state.active = true;
                state.zooming = false;
            }
            GestureEvent::Move {
                delta,
                spread: change,
            } => {
                moved += delta;
                spread *= change;
            }
            GestureEvent::End => {
                if std::mem::take(&mut state.active) {
                    controller.end_move();
                }
            }
            // A tap selects through picking, which sees taps as clicks.
            GestureEvent::Tap { .. } => {}
        }
    }

    // 4. The wheel and a trackpad pinch zoom toward the cursor.
    let wheel: f32 = wheel
        .read()
        .map(|w| match w.unit {
            MouseScrollUnit::Line => w.y * 150.0,
            MouseScrollUnit::Pixel => w.y,
        })
        .sum();
    let pinch: f32 = pinches.read().map(|p| 1.0 + p.0).product();
    if !state.active
        && !state.zooming
        && (wheel != 0.0 || pinch != 1.0)
        && gate.open
        && let Some(cursor) = cursor
        && in_view(cursor)
        && !controller.is_actively_controlled()
    {
        let anchor = anchor_at(cursor, camera, transform, &controller, &mut ray_cast);
        controller.start_zoom(anchor);
        state.zooming = true;
    }

    // 5. One input of each kind per frame, zeros included.
    if !(state.active || state.zooming) {
        return;
    }
    let zoom = wheel
        + pinch_zoom(spread * pinch, camera, projection) / controller.sensitivity.zoom;
    controller.send_screenspace_input(moved);
    controller.send_zoom_input(zoom);
    if state.zooming {
        let window = controller.smoothing.zoom * 2;
        let idle = controller
            .current_motion
            .inputs()
            .is_none_or(|inputs| inputs.zoom_velocity_abs(window) <= 0.0);
        if !controller.current_motion.is_zooming_only() || idle {
            if controller.current_motion.is_zooming_only() {
                controller.end_move();
            }
            state.zooming = false;
        }
    }
}
// ANCHOR_END: drive

/// Chapter 4's pinch: the zoom input that brings the camera `ratio` times
/// closer to an anchor in the middle of the view.
pub fn pinch_zoom(ratio: f32, camera: &Camera, projection: &Projection) -> f32 {
    if !ratio.is_finite() || ratio <= 0.0 {
        return 0.0;
    }
    let shrink = 1.0 - 1.0 / ratio;
    match projection {
        Projection::Perspective(p) => {
            let height = camera.logical_viewport_size().map_or(0.0, |size| size.y);
            shrink * height * p.fov / (2.0 * (p.fov / 2.0).tan())
        }
        Projection::Orthographic(_) => shrink / 0.0015,
        Projection::Custom(_) => 0.0,
    }
}

/// Where a motion starting at `at` is anchored, in the camera's view space:
/// at the nearest mesh under `at`, or on the ray under `at` at the depth of
/// the last anchor.
fn anchor_at(
    at: Vec2,
    camera: &Camera,
    transform: &GlobalTransform,
    controller: &PanOrbitCamera,
    ray_cast: &mut MeshRayCast,
) -> Option<DVec3> {
    let view_from_world = transform.affine().inverse();
    let ray = camera.viewport_to_world(transform, at).ok()?;
    let hits = ray_cast.cast_ray(ray, &MeshRayCastSettings::default());
    if let Some((_, hit)) = hits.first() {
        return Some(view_from_world.transform_point3(hit.point).as_dvec3());
    }
    let origin = view_from_world.transform_point3(ray.origin).as_dvec3();
    let direction = view_from_world.transform_vector3(*ray.direction).as_dvec3();
    let depth = controller.last_anchor_depth();
    Some(origin + direction * ((depth - origin.z) / direction.z))
}

/// Chapter 4's pitch limit: a view that left the limits is turned back
/// about the point ahead of the camera.
fn clamp_pitch(mut cameras: Query<(&mut Transform, &PanOrbitCamera, &PitchLimits)>) {
    for (mut transform, controller, limits) in &mut cameras {
        let pitch = (-transform.forward().y).asin();
        let excess = pitch - pitch.clamp(limits.min, limits.max);
        if excess.abs() < 1e-5 {
            continue;
        }
        let ahead = DVec3::new(0.0, 0.0, controller.last_anchor_depth());
        let center = transform.transform_point(ahead.as_vec3());
        let rotation = Quat::from_axis_angle(*transform.right(), excess);
        transform.rotate_around(center, rotation);
    }
}

// ANCHOR: views
/// Moves the camera to a view of the line or the selection, as if the user
/// had moved it there (Chapter 4's `set_view`).
fn set_views(
    mut requests: MessageReader<SetView>,
    stations: Query<(Entity, &Placement), With<Station>>,
    selected: Res<twin2_viz::SelectedStation>,
    camera: Single<(&mut Transform, &mut PanOrbitCamera), With<TwinSceneCamera>>,
) {
    let Some(request) = requests.read().last().copied() else {
        return;
    };
    let (mut transform, mut controller) = camera.into_inner();
    let (min, max) = stations.iter().fold(
        (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN)),
        |(min, max), (_, p)| (min.min(p.floor), max.max(p.floor + p.size)),
    );
    if min.x > max.x {
        return;
    }
    let center = (min + max) / 2.0 * Vec3::new(1.0, 0.0, 1.0);
    let length = (max - min).max_element();
    let (focus, yaw, pitch, radius) = match request {
        SetView::Line => (center, 0.0, 0.55, 0.85 * length + 6.0),
        SetView::Top => (center, 0.0, 1.5, 1.1 * length + 4.0),
        SetView::Side => (center, 0.0, 0.08, 0.9 * length + 4.0),
        SetView::Selection => {
            let Some((_, placement)) = selected.0.and_then(|e| stations.get(e).ok())
            else {
                return;
            };
            let focus = placement.floor + Vec3::Y * placement.size.y / 2.0;
            (focus, 0.4, 0.5, 4.0 * placement.size.max_element())
        }
    };
    let rotation = Quat::from_euler(EulerRot::YXZ, yaw, -pitch, 0.0);
    *transform = Transform::from_translation(focus + rotation * Vec3::Z * radius)
        .looking_at(focus, Vec3::Y);
    controller.current_motion = motion::CurrentMotion::Stationary;
    controller.last_anchor_depth = f64::from(-radius);
}
// ANCHOR_END: views

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pinch_zooms_in_proportion_and_ignores_nonsense() {
        let camera = Camera::default();
        let orthographic =
            Projection::Orthographic(OrthographicProjection::default_3d());
        // Twice as close: half the way to the anchor.
        let twice = pinch_zoom(2.0, &camera, &orthographic);
        assert!((twice - 0.5 / 0.0015).abs() < 1e-3, "{twice}");
        assert!(pinch_zoom(0.5, &camera, &orthographic) < 0.0);
        for ratio in [1.0, 0.0, -2.0, f32::NAN, f32::INFINITY] {
            assert_eq!(pinch_zoom(ratio, &camera, &orthographic), 0.0, "{ratio}");
        }
    }
}
