// harness: window frame=240
//! The workbench's views in `egui_tiles` instead of `egui_dock`: the same
//! cell, the same view functions, another layout crate.
//!
//! Drag a tab onto another tile, or onto an edge of one, to rearrange the
//! views; drag the gap between tiles to resize them. The layout is not
//! saved: this program is the other half of the trial that chose
//! `egui_dock` for the workbench.
//!
//! Run with: `cargo run -p ch02-workbench --example ch02_tiles`

use bevy::prelude::*;
use bevy_egui::{EguiContexts, EguiPlugin, EguiPrimaryContextPass, egui};
use ch02_workbench::cell::CellPlugin;
use ch02_workbench::i18n::LocalizationPlugin;
use ch02_workbench::scene::{ScenePlugin, begin_scene_tab, fit_scene_camera};
use ch02_workbench::tiles::{TileViews, default_tree};
use ch02_workbench::view::View;
use ch02_workbench::views::ViewData;

#[derive(Resource)]
struct Tiles(egui_tiles::Tree<View>);

fn main() {
    App::new()
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: "Workbench with egui_tiles".into(),
                resolution: (1600, 900).into(),
                ..default()
            }),
            ..default()
        }))
        .add_plugins((
            EguiPlugin::default(),
            CellPlugin,
            ScenePlugin,
            LocalizationPlugin {
                language: "en".into(),
            },
        ))
        .insert_resource(Tiles(default_tree()))
        .add_systems(
            EguiPrimaryContextPass,
            (begin_scene_tab, workbench, fit_scene_camera).chain(),
        )
        .run();
}

// ANCHOR: workbench
fn workbench(
    mut contexts: EguiContexts,
    mut tiles: ResMut<Tiles>,
    mut data: ViewData,
) -> Result {
    let ctx = contexts.ctx_mut()?;
    let mut root = egui::Ui::new(
        ctx.clone(),
        "root".into(),
        egui::UiBuilder::new()
            .layer_id(egui::LayerId::background())
            .max_rect(ctx.viewport_rect()),
    );
    tiles.0.ui(&mut TileViews { data: &mut data }, &mut root);
    Ok(())
}
// ANCHOR_END: workbench
