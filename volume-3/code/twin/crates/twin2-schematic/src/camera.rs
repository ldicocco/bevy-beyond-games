//! The schematic's camera: a `Camera2d` on the schematic's render layer,
//! which sees nothing of the 3D view, and which the 3D view does not see.
//!
//! In a window of its own it fills the window; in the workbench, a tab
//! fits its viewport as Chapter 2's scene tab does. Cameras that render to
//! one window with the same multisampling share its textures, and two
//! details of that sharing decide how the schematic's camera is set up.
//! Only the first camera of a frame clears them, the whole of them,
//! whatever its viewport: so the schematic draws a sheet of paper of its
//! own below the drawing. And a camera that renders second resolves its
//! multisampled texture over the whole of the shared one; Bevy copies the
//! first camera's picture into it beforehand only for a camera that fills
//! the window, so the schematic's camera, which renders after the 3D
//! camera (`order: 1`; the 3D view is 0, the workbench's egui 2), asks for
//! that copy always (`MsaaWriteback::Always`), or its resolve would wipe
//! the 3D view. When it is the first, as beside an HDR 3D view, whose
//! textures are its own, it shares the workbench's, which egui draws over
//! the whole window: it clears them transparent, as egui does.

use bevy::camera::MsaaWriteback;
use bevy::input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll};
use bevy::picking::mesh_picking::MeshPickingCamera;
use bevy::prelude::*;
use bevy::sprite_render::{ColorMaterial, MeshMaterial2d};
use bevy::window::PrimaryWindow;
use twin2_core::prelude::*;
use twin2_viz_extras::prelude::PointerGate;

use crate::draw::{SYMBOL_ROOM, footprint, on_drawing};
use crate::on_schematic;

/// The color of the sheet the schematic is drawn on.
pub const PAPER: Color = Color::srgb(0.96, 0.96, 0.94);

// ANCHOR: camera
/// The schematic's camera.
#[derive(Component, Debug)]
pub struct TwinSchematicCamera;

/// Until the user pans or zooms, the view fits the whole line, and fits it
/// again when its viewport changes size.
#[derive(Resource, Debug, Default)]
pub struct SchematicView {
    pub moved: bool,
    fitted: Option<(Vec2, Rect)>,
}

fn spawn_camera(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<ColorMaterial>>,
) {
    commands.spawn((
        Name::new("Schematic camera"),
        TwinSchematicCamera,
        Camera2d,
        Camera {
            // After the 3D view (0), before the workbench's egui (2).
            order: 1,
            // Keep what the 3D camera drew in the shared texture.
            msaa_writeback: MsaaWriteback::Always,
            // Where it clears first, the workbench's egui draws the
            // texture over the window: transparent outside the paper.
            clear_color: ClearColorConfig::Custom(Color::NONE),
            ..default()
        },
        Msaa::Sample4,
        on_schematic(),
        // Mesh picking casts rays only from cameras with this marker.
        MeshPickingCamera,
    ));
    // The paper: far larger than any view the zoom allows, below the rest.
    commands.spawn((
        Name::new("Schematic sheet"),
        Mesh2d(meshes.add(Rectangle::new(200_000.0, 200_000.0))),
        MeshMaterial2d(materials.add(PAPER)),
        Transform::from_xyz(0.0, 0.0, -10.0),
        on_schematic(),
    ));
}
// ANCHOR_END: camera

/// Everything the drawing covers, from the stations' placements: their
/// bodies, the symbols and dimension lines above, the labels below.
fn line_bounds(stations: &Query<&Placement, With<Station>>) -> Option<Rect> {
    stations
        .iter()
        .map(|placement| {
            let center = on_drawing(placement.floor);
            let half = footprint(placement) / 2.0;
            Rect::from_corners(
                center - Vec2::new(half.x + 30.0, half.y + 40.0),
                center + Vec2::new(half.x + 30.0, half.y + SYMBOL_ROOM),
            )
        })
        .reduce(|a, b| a.union(b))
}

// ANCHOR: fit
/// Fits the line into the camera's viewport, as long as the user has not
/// moved the view.
fn fit_to_line(
    mut view: ResMut<SchematicView>,
    stations: Query<&Placement, With<Station>>,
    camera: Single<
        (&Camera, &mut Transform, &mut Projection),
        With<TwinSchematicCamera>,
    >,
) {
    let (camera, mut transform, mut projection) = camera.into_inner();
    let (Some(size), Some(bounds)) =
        (camera.logical_viewport_size(), line_bounds(&stations))
    else {
        return;
    };
    if view.moved || view.fitted == Some((size, bounds)) || size.min_element() < 1.0 {
        return;
    }
    let Projection::Orthographic(ortho) = &mut *projection else {
        return;
    };
    ortho.scale = (bounds.width() / size.x).max(bounds.height() / size.y) * 1.05;
    transform.translation = bounds.center().extend(transform.translation.z);
    view.fitted = Some((size, bounds));
}
// ANCHOR_END: fit

// ANCHOR: pan_zoom
/// The wheel zooms toward the cursor and a right drag pans, while the
/// cursor is over the schematic's viewport and the user interface lets the
/// pointer through (the workbench's `PointerGate`).
fn pan_and_zoom(
    scroll: Res<AccumulatedMouseScroll>,
    motion: Res<AccumulatedMouseMotion>,
    buttons: Res<ButtonInput<MouseButton>>,
    gate: Res<PointerGate>,
    window: Single<&Window, With<PrimaryWindow>>,
    camera: Single<
        (&Camera, &GlobalTransform, &mut Transform, &mut Projection),
        With<TwinSchematicCamera>,
    >,
    mut view: ResMut<SchematicView>,
) {
    let (camera, global, mut transform, mut projection) = camera.into_inner();
    let Some(cursor) = window.cursor_position() else {
        return;
    };
    let inside = camera
        .logical_viewport_rect()
        .is_none_or(|rect| rect.contains(cursor));
    if !(camera.is_active && gate.open && inside) {
        return;
    }
    let Projection::Orthographic(ortho) = &mut *projection else {
        return;
    };
    if scroll.delta.y != 0.0
        && let Ok(under) = camera.viewport_to_world_2d(global, cursor)
    {
        // The point under the cursor stays where it is.
        let old = ortho.scale;
        let new = (old * 0.9_f32.powf(scroll.delta.y)).clamp(0.05, 20.0);
        let center = transform.translation.truncate();
        let moved = under + (center - under) * (new / old);
        ortho.scale = new;
        transform.translation = moved.extend(transform.translation.z);
        view.moved = true;
    }
    if buttons.pressed(MouseButton::Right) && motion.delta != Vec2::ZERO {
        let delta = Vec2::new(-motion.delta.x, motion.delta.y) * ortho.scale;
        transform.translation += delta.extend(0.0);
        view.moved = true;
    }
}
// ANCHOR_END: pan_zoom

pub(crate) struct SchematicCameraPlugin;

impl Plugin for SchematicCameraPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<SchematicView>()
            .add_systems(Startup, spawn_camera)
            .add_systems(
                PostUpdate,
                fit_to_line.before(bevy::camera::CameraUpdateSystems),
            )
            .add_systems(Update, pan_and_zoom);
    }
}
