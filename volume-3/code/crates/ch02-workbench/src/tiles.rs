//! The same views in `egui_tiles`, for comparison: the adapter between its
//! `Behavior` and the view functions.

use bevy_egui::egui;
use egui_tiles::{Behavior, SimplificationOptions, TileId, Tiles, Tree, UiResponse};

use crate::view::View;
use crate::views::{self, ViewData};

// ANCHOR: default_tree
/// The default layout as a tile tree: the scene over the trends and log on
/// the left, stations over alarms on the right. Containers are tiles too,
/// and their children divide the space by shares.
pub fn default_tree() -> Tree<View> {
    let mut tiles = Tiles::default();
    let scene = tiles.insert_pane(View::Scene);
    let trends = tiles.insert_pane(View::Trends);
    let log = tiles.insert_pane(View::Log);
    let stations = tiles.insert_pane(View::Stations);
    let alarms = tiles.insert_pane(View::Alarms);
    let below = tiles.insert_tab_tile(vec![trends, log]);
    let left = tiles.insert_vertical_tile(vec![scene, below]);
    let right = tiles.insert_vertical_tile(vec![stations, alarms]);
    let root = tiles.insert_horizontal_tile(vec![left, right]);
    let mut tree = Tree::new("workbench", root, tiles);
    set_shares(&mut tree, left, [0.62, 0.38]);
    set_shares(&mut tree, root, [0.64, 0.36]);
    tree
}

fn set_shares(tree: &mut Tree<View>, container: TileId, shares: [f32; 2]) {
    if let Some(egui_tiles::Tile::Container(egui_tiles::Container::Linear(linear))) =
        tree.tiles.get_mut(container)
    {
        let children = linear.children.clone();
        for (child, share) in children.into_iter().zip(shares) {
            linear.shares.set_share(child, share);
        }
    }
}
// ANCHOR_END: default_tree

// ANCHOR: behavior
pub struct TileViews<'a, 'w, 's> {
    pub data: &'a mut ViewData<'w, 's>,
}

impl Behavior<View> for TileViews<'_, '_, '_> {
    fn pane_ui(
        &mut self,
        ui: &mut egui::Ui,
        _tile: TileId,
        view: &mut View,
    ) -> UiResponse {
        // egui_tiles paints nothing behind a pane. Every view but the scene
        // gets the panel background; the scene stays transparent.
        if *view != View::Scene {
            ui.painter()
                .rect_filled(ui.max_rect(), 0.0, ui.visuals().panel_fill);
        }
        let mut content = ui.new_child(
            egui::UiBuilder::new().max_rect(
                ui.max_rect()
                    .shrink(if *view == View::Scene { 0.0 } else { 6.0 }),
            ),
        );
        views::show(*view, &mut content, self.data);
        UiResponse::None
    }

    fn tab_title_for_pane(&mut self, view: &View) -> egui::WidgetText {
        self.data.localization.text(view.title_id()).into()
    }

    /// Keep tab bars even around a single pane, as egui_dock does, so that
    /// every view can be dragged by its tab.
    fn simplification_options(&self) -> SimplificationOptions {
        SimplificationOptions {
            all_panes_must_have_tabs: true,
            ..Default::default()
        }
    }
}
// ANCHOR_END: behavior
