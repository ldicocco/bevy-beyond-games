//! The 3D view of the cell, rendered by a Bevy camera into a tab.
//!
//! egui has its own camera and draws the whole window. The scene view
//! reserves a rectangle in its tab and reports it, with the pointer input
//! over it, in `SceneTab`; after the egui pass, `fit_scene_camera` turns the
//! rectangle into the 3D camera's viewport, or switches the camera off when
//! no tab showed the scene.

use bevy::camera::{CameraOutputMode, Viewport, visibility::RenderLayers};
use bevy::prelude::*;
use bevy::render::render_resource::BlendState;
use bevy::window::PrimaryWindow;
use bevy_egui::{EguiGlobalSettings, PrimaryEguiContext, egui};

use crate::cell::{Selected, Station, StationState};

/// The 3D camera that renders the cell into the scene tab.
#[derive(Component)]
pub struct SceneCamera;

// ANCHOR: scene_tab
/// What the scene view reported during this egui pass.
#[derive(Resource, Default)]
pub struct SceneTab {
    /// The tab's drawing area in egui points, if a tab showed the scene.
    pub rect: Option<egui::Rect>,
    pub pixels_per_point: f32,
    /// Pointer movement while dragging over the scene, in points.
    pub drag: egui::Vec2,
    /// Scrolling over the scene, in points.
    pub scroll: f32,
}

impl SceneTab {
    /// Called by the scene view: claims the rest of `ui` for the 3D camera,
    /// and takes the input egui says is meant for it.
    pub fn show(&mut self, ui: &mut egui::Ui) {
        let rect = ui.available_rect_before_wrap();
        let response = ui.allocate_rect(rect, egui::Sense::click_and_drag());
        self.rect = Some(rect);
        self.pixels_per_point = ui.ctx().pixels_per_point();
        if response.dragged_by(egui::PointerButton::Primary) {
            self.drag += response.drag_delta();
        }
        if response.hovered() {
            self.scroll += ui.input(|input| input.smooth_scroll_delta.y);
        }
    }
}
// ANCHOR_END: scene_tab

/// The camera's position around the point it looks at.
#[derive(Resource)]
pub struct Orbit {
    pub target: Vec3,
    pub yaw: f32,
    pub pitch: f32,
    pub distance: f32,
}

impl Default for Orbit {
    fn default() -> Self {
        Self {
            target: Vec3::new(0.0, 0.6, 0.0),
            yaw: 0.55,
            pitch: 0.5,
            distance: 14.0,
        }
    }
}

/// The 3D view: the cell's bodies, their colors and the orbiting camera.
pub struct ScenePlugin;

impl Plugin for ScenePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<SceneTab>()
            .init_resource::<Orbit>()
            .add_systems(Startup, spawn_scene)
            .add_systems(
                Update,
                (
                    add_station_bodies,
                    color_stations,
                    outline_selected,
                    place_camera,
                )
                    .chain(),
            );
    }
}

// ANCHOR: cameras
fn spawn_scene(
    mut commands: Commands,
    mut egui_settings: ResMut<EguiGlobalSettings>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    // egui gets a camera of its own, as in Volume 1, Chapter 23: it draws
    // the whole window on top of the 3D camera, whose viewport is the tab.
    egui_settings.auto_create_primary_context = false;
    commands.spawn((
        SceneCamera,
        Camera3d::default(),
        Camera {
            is_active: false, // until a tab shows the scene
            ..default()
        },
    ));
    commands.spawn((
        PrimaryEguiContext,
        Camera2d,
        RenderLayers::none(),
        Camera {
            order: 1,
            output_mode: CameraOutputMode::Write {
                blend_state: Some(BlendState::ALPHA_BLENDING),
                clear_color: ClearColorConfig::None,
            },
            clear_color: ClearColorConfig::Custom(Color::NONE),
            ..default()
        },
    ));
    // ANCHOR_END: cameras

    commands.spawn((
        DirectionalLight {
            illuminance: 6_000.0,
            shadow_maps_enabled: true,
            ..default()
        },
        Transform::from_xyz(4.0, 9.0, 6.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));
    commands.insert_resource(GlobalAmbientLight {
        brightness: 500.0,
        ..default()
    });
    commands.spawn((
        Mesh3d(meshes.add(Plane3d::default().mesh().size(18.0, 8.0))),
        MeshMaterial3d(materials.add(Color::srgb(0.32, 0.34, 0.37))),
    ));
    // Conveyors between the stations.
    let belt = materials.add(Color::srgb(0.18, 0.19, 0.21));
    for i in 0..3 {
        commands.spawn((
            Mesh3d(meshes.add(Cuboid::new(1.4, 0.25, 0.8))),
            MeshMaterial3d(belt.clone()),
            Transform::from_xyz(station_x(i) + 1.6, 0.45, 0.0),
        ));
    }
}

fn station_x(index: usize) -> f32 {
    (index as f32 - 1.5) * 3.2
}

/// The cell's model has no geometry; the view gives each station a body.
fn add_station_bodies(
    mut commands: Commands,
    stations: Query<(Entity, &Station), Added<Station>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    for (entity, station) in &stations {
        commands.entity(entity).insert((
            Mesh3d(meshes.add(Cuboid::new(1.8, 1.6, 1.8))),
            MeshMaterial3d(materials.add(StandardMaterial::default())),
            Transform::from_xyz(station_x(station.index), 0.8, 0.0),
        ));
    }
}

/// The color of a station in each state, in the scene and in the table.
pub fn state_color(state: StationState) -> Color {
    match state {
        StationState::Running => Color::srgb(0.20, 0.66, 0.33),
        StationState::Starved => Color::srgb(0.55, 0.57, 0.60),
        StationState::Blocked => Color::srgb(0.90, 0.62, 0.10),
        StationState::Down => Color::srgb(0.82, 0.18, 0.16),
    }
}

/// A station whose state changed, or whose material just arrived.
type NeedsColor = Or<(
    Changed<StationState>,
    Added<MeshMaterial3d<StandardMaterial>>,
)>;

fn color_stations(
    stations: Query<(&StationState, &MeshMaterial3d<StandardMaterial>), NeedsColor>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    for (state, material) in &stations {
        if let Some(mut material) = materials.get_mut(&material.0) {
            material.base_color = state_color(*state);
        }
    }
}

fn outline_selected(
    selected: Res<Selected>,
    stations: Query<&Transform, With<Station>>,
    mut gizmos: Gizmos,
) {
    if let Some(transform) = selected.0.and_then(|e| stations.get(e).ok()) {
        let outline = transform.with_scale(Vec3::new(2.1, 1.9, 2.1));
        gizmos.cube(outline, Color::WHITE);
    }
}

fn place_camera(
    orbit: Res<Orbit>,
    mut camera: Single<&mut Transform, With<SceneCamera>>,
) {
    if orbit.is_changed() {
        let rotation = Quat::from_euler(EulerRot::YXZ, orbit.yaw, -orbit.pitch, 0.0);
        let position = orbit.target + rotation * Vec3::Z * orbit.distance;
        **camera =
            Transform::from_translation(position).looking_at(orbit.target, Vec3::Y);
    }
}

/// Runs at the start of the egui pass: nothing has shown the scene yet.
pub fn begin_scene_tab(mut tab: ResMut<SceneTab>) {
    tab.rect = None;
    tab.drag = egui::Vec2::ZERO;
    tab.scroll = 0.0;
}

// ANCHOR: fit_camera
/// Runs after the views were drawn: the scene's rectangle becomes the 3D
/// camera's viewport, in physical pixels; no rectangle, no rendering.
pub fn fit_scene_camera(
    tab: Res<SceneTab>,
    window: Single<&Window, With<PrimaryWindow>>,
    mut camera: Single<&mut Camera, With<SceneCamera>>,
    mut orbit: ResMut<Orbit>,
) {
    let viewport = tab.rect.and_then(|rect| {
        let scale = tab.pixels_per_point;
        let window_size = window.physical_size();
        let min = UVec2::new((rect.min.x * scale) as u32, (rect.min.y * scale) as u32)
            .min(window_size);
        let max = UVec2::new((rect.max.x * scale) as u32, (rect.max.y * scale) as u32)
            .min(window_size);
        // A collapsed tab can have no area; wgpu rejects empty viewports.
        (max.x > min.x && max.y > min.y).then(|| (min, max - min))
    });
    // Written only when they differ, so `Camera` does not look changed in
    // every frame (Volume 1, Chapter 18).
    if camera.is_active != viewport.is_some() {
        camera.is_active = viewport.is_some();
    }
    if let Some((position, size)) = viewport {
        let current = camera
            .viewport
            .as_ref()
            .map(|v| (v.physical_position, v.physical_size));
        if current != Some((position, size)) {
            camera.viewport = Some(Viewport {
                physical_position: position,
                physical_size: size,
                ..default()
            });
        }
    }
    // ANCHOR_END: fit_camera

    if tab.drag != egui::Vec2::ZERO || tab.scroll != 0.0 {
        orbit.yaw -= tab.drag.x * 0.008;
        orbit.pitch = (orbit.pitch + tab.drag.y * 0.008).clamp(0.05, 1.45);
        orbit.distance = (orbit.distance * (1.0 - tab.scroll * 0.002)).clamp(4.0, 40.0);
    }
}
