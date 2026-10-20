//! The 3D view as an egui area: the camera renders into the rectangle egui
//! leaves for it, and egui decides who gets the pointer there.
//!
//! As in Chapter 2, egui has a camera of its own and draws the whole window
//! over the 3D camera, whose viewport is fitted to the view's rectangle.
//! Chapter 2's scene tab turned egui's drag and scroll into its own orbit;
//! this view records only egui's verdict, and the input plugin reads the
//! raw input. A camera that asks egui itself, as the turntable crate does,
//! takes a view that does not sense the pointer. The module also draws
//! circles where fingers touch.

use bevy::camera::{CameraOutputMode, Viewport, visibility::RenderLayers};
use bevy::prelude::*;
use bevy::render::render_resource::BlendState;
use bevy::window::PrimaryWindow;
use bevy_egui::{EguiContexts, EguiGlobalSettings, PrimaryEguiContext, egui};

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

// ANCHOR: show_passive
impl SceneView {
    /// Claims the rest of `ui` for the 3D view without sensing the pointer,
    /// for a camera that asks egui whether egui wants it: a press on the view
    /// is no press on a widget, and egui leaves it to the camera.
    pub fn show_passive(&mut self, ui: &mut egui::Ui) {
        let rect = ui.available_rect_before_wrap();
        ui.allocate_rect(rect, egui::Sense::hover());
        self.rect = Some(rect);
        self.pixels_per_point = ui.ctx().pixels_per_point();
    }
}
// ANCHOR_END: show_passive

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

/// Runs at the start of the egui pass: nothing has shown the view yet. The
/// gate exists only with the input plugin.
pub fn begin_scene_view(
    mut view: ResMut<SceneView>,
    gate: Option<ResMut<PointerGate>>,
) {
    view.rect = None;
    if let Some(mut gate) = gate {
        gate.open = false;
    }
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

/// Circles where fingers touch, and a dot between two of them, so that
/// screenshots of the demo show the gestures.
pub fn touch_markers(mut contexts: EguiContexts, touches: Res<Touches>) -> Result {
    let ctx = contexts.ctx_mut()?;
    let layer = egui::LayerId::new(egui::Order::Foreground, egui::Id::new("touches"));
    let painter = ctx.layer_painter(layer);
    let fill = egui::Color32::from_white_alpha(70);
    let stroke = egui::Stroke::new(2.0, egui::Color32::WHITE);
    let mut points: Vec<egui::Pos2> = touches
        .iter()
        .map(|t| egui::pos2(t.position().x, t.position().y))
        .collect();
    points.sort_by(|a, b| a.x.total_cmp(&b.x));
    for point in &points {
        painter.circle(*point, 22.0, fill, stroke);
    }
    if let [a, b, ..] = points[..] {
        painter.circle_filled(a.lerp(b, 0.5), 5.0, egui::Color32::WHITE);
    }
    Ok(())
}
