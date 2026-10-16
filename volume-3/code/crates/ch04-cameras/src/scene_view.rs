//! The 3D view as an egui area: the camera renders into the rectangle egui
//! leaves for it, and egui decides who gets the pointer there.
//!
//! As in Chapter 2, egui has a camera of its own and draws the whole window
//! over the 3D camera, whose viewport is fitted to the view's rectangle.
//! Chapter 2's scene tab turned egui's drag and scroll into its own orbit;
//! this view records only egui's verdict, and the input plugin reads the
//! raw input.

use bevy::camera::{CameraOutputMode, Viewport, visibility::RenderLayers};
use bevy::prelude::*;
use bevy::render::render_resource::BlendState;
use bevy::window::PrimaryWindow;
use bevy_egui::{EguiGlobalSettings, PrimaryEguiContext, egui};

use crate::input::PointerGate;
use crate::scene::BenchCamera;

/// Where the 3D view is, from the last egui pass.
#[derive(Resource, Default)]
pub struct SceneView {
    /// The view's rectangle in egui points, if something showed it.
    pub rect: Option<egui::Rect>,
    pub pixels_per_point: f32,
}

// ANCHOR: show
impl SceneView {
    /// Claims the rest of `ui` for the 3D view. The rectangle senses clicks
    /// and drags, so egui treats a press on it as a press on a widget of its
    /// own: other widgets do not react, and its response knows whether the
    /// pointer is the view's.
    pub fn show(&mut self, ui: &mut egui::Ui, gate: &mut PointerGate) {
        let rect = ui.available_rect_before_wrap();
        let response = ui.allocate_rect(rect, egui::Sense::click_and_drag());
        self.rect = Some(rect);
        self.pixels_per_point = ui.ctx().pixels_per_point();
        // `hovered` is false under a window, a popup or a menu, and while
        // another widget is being dragged; it stays true during a press
        // that began on the view, wherever the pointer goes.
        gate.open = response.hovered();
    }
}
// ANCHOR_END: show

/// egui's camera: it draws the whole window over the 3D camera without
/// clearing it, so the 3D image shows wherever egui paints nothing.
pub fn spawn_egui_camera(
    mut commands: Commands,
    mut settings: ResMut<EguiGlobalSettings>,
) {
    settings.auto_create_primary_context = false;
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
}

/// Runs at the start of the egui pass: nothing has shown the view yet.
pub fn begin_scene_view(mut view: ResMut<SceneView>, mut gate: ResMut<PointerGate>) {
    view.rect = None;
    gate.open = false;
}

/// Runs after the egui pass: the view's rectangle becomes the 3D camera's
/// viewport, in physical pixels (Chapter 2).
pub fn fit_scene_camera(
    view: Res<SceneView>,
    window: Single<&Window, With<PrimaryWindow>>,
    mut camera: Single<&mut Camera, With<BenchCamera>>,
) {
    let viewport = view.rect.and_then(|rect| {
        let scale = view.pixels_per_point;
        let window_size = window.physical_size();
        let min = UVec2::new((rect.min.x * scale) as u32, (rect.min.y * scale) as u32)
            .min(window_size);
        let max = UVec2::new((rect.max.x * scale) as u32, (rect.max.y * scale) as u32)
            .min(window_size);
        (max.x > min.x && max.y > min.y).then(|| (min, max - min))
    });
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
}
