// harness: window frame=720
//! A station inspector for a tool: click a machine to see its model in a
//! side panel built from the inspector's pieces. The oven's setpoint has
//! limits and a widget of its own; what the simulation writes is read-only;
//! a counter shows how often `Changed<Oven>` fired.
//!
//! The oven is selected at start. Drag or type a new setpoint and the
//! counter goes up; leave the panel alone and it does not.
//!
//! Controls: click a machine to select it, Escape to clear the selection;
//! "Every component" switches the panel to the crate's `ui_for_entity`.
//!
//! Run with: `cargo run -p ch01-inspectors --example ch01_station_inspector`

use bevy::camera::{CameraOutputMode, Viewport, visibility::RenderLayers};
use bevy::prelude::*;
use bevy::render::render_resource::BlendState;
use bevy_egui::{
    EguiContext, EguiGlobalSettings, EguiPlugin, EguiPrimaryContextPass,
    PrimaryEguiContext, egui,
};
use ch01_inspectors::cell::{CellPlugin, Oven};
use ch01_inspectors::panel::station_panel;
use ch01_inspectors::registration::CellInspectorPlugin;
use ch01_inspectors::view::{CellViewPlugin, Selected};

fn main() {
    let mut app = App::new();
    app.add_plugins((
        DefaultPlugins,
        EguiPlugin::default(),
        CellPlugin,
        CellViewPlugin,
        CellInspectorPlugin,
    ));
    // egui gets a camera of its own (Volume 1, Chapter 23), so the panel
    // does not shrink with the 3D camera's viewport.
    app.world_mut()
        .resource_mut::<EguiGlobalSettings>()
        .auto_create_primary_context = false;
    app.add_systems(Startup, spawn_ui_camera)
        .add_systems(PostStartup, select_oven)
        .add_systems(EguiPrimaryContextPass, inspector_ui)
        .run();
}

fn spawn_ui_camera(mut commands: Commands) {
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

fn select_oven(ovens: Query<Entity, With<Oven>>, mut selected: ResMut<Selected>) {
    selected.0 = ovens.iter().next();
}

// ANCHOR: inspector_ui
/// An exclusive system: the inspector reads and writes any component, so it
/// takes the whole world.
fn inspector_ui(world: &mut World, mut show_all: Local<bool>) -> Result {
    let ctx = world
        .query_filtered::<&mut EguiContext, With<PrimaryEguiContext>>()
        .single_mut(world)?
        .get_mut()
        .clone();
    let mut root = egui::Ui::new(
        ctx.clone(),
        "root".into(),
        egui::UiBuilder::new()
            .layer_id(egui::LayerId::background())
            .max_rect(ctx.viewport_rect()),
    );
    egui::Panel::right("station")
        .default_size(380.0)
        .show(&mut root, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| {
                station_panel(world, ui, &mut show_all);
            });
        });
    fit_scene_camera(
        world,
        root.available_rect_before_wrap(),
        ctx.pixels_per_point(),
    );
    Ok(())
}
// ANCHOR_END: inspector_ui

/// The 3D camera draws into what the panel left free (Volume 1, Chapter 23).
fn fit_scene_camera(world: &mut World, free: egui::Rect, pixels_per_point: f32) {
    let viewport = Viewport {
        physical_position: UVec2::new(
            (free.min.x * pixels_per_point) as u32,
            (free.min.y * pixels_per_point) as u32,
        ),
        physical_size: UVec2::new(
            (free.width() * pixels_per_point).max(1.0) as u32,
            (free.height() * pixels_per_point).max(1.0) as u32,
        ),
        ..default()
    };
    let mut cameras = world.query_filtered::<&mut Camera, With<Camera3d>>();
    for mut camera in cameras.iter_mut(world) {
        let current = camera
            .viewport
            .as_ref()
            .map(|v| (v.physical_position, v.physical_size));
        if current != Some((viewport.physical_position, viewport.physical_size)) {
            camera.viewport = Some(viewport.clone());
        }
    }
}
