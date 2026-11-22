//! # twin2-viz-extras: additions to Volume 2's 3D view
//!
//! Volume 2's `twin2-viz` draws the twin as Volume 1 did: boxes in status
//! colors, a camera with a mouse mapping, a white box around the selected
//! station. Its view is a group of plugins (refactoring 7), so this crate
//! leaves some of them out and puts this volume's pieces in their place,
//! without changing Volume 2's crates:
//!
//! - `camera`: the built-in camera with mouse, touch and trackpad input
//!   (Chapter 4), in place of `TwinCameraPlugin`;
//! - `cad`, `config`, `models`: station models from CAD files, named in a
//!   view configuration, with colliders (Chapter 7), in place of
//!   `TwinStationBoxesPlugin`;
//! - `highlight`, `picking`: hover, selection and alarms drawn in channels
//!   (Chapter 10), in place of `TwinSelectionPlugin`; with the `outlines`
//!   feature, `outlines` draws hover and selection as one outline instead
//!   of boxes, added on its own with `StationOutlinesPlugin`;
//! - `looks`, `sun`: the engineering drawing and the presentation under the
//!   sky (Chapter 13);
//! - `flows`, with the `particles` feature: illustrative flows at the
//!   stations as GPU particles (Chapter 12), added on their own with
//!   `StationFlowsPlugin`.
//!
//! `twin_view` is Volume 2's view without the plugins this crate replaces;
//! add it with `TwinVizExtrasPlugins`. A view configuration is loaded when
//! the app has a `ViewConfigPath`; without one, every station is a box.

use bevy::app::PluginGroupBuilder;
use bevy::asset::io::AssetSourceBuilder;
use bevy::prelude::*;
use twin2_viz::{
    TwinCameraPlugin, TwinSelectionPlugin, TwinStationBoxesPlugin, TwinVizPlugins,
};

pub mod cad;
pub mod camera;
pub mod config;
#[cfg(feature = "particles")]
pub mod flows;
pub mod gesture;
pub mod highlight;
pub mod looks;
pub mod models;
#[cfg(feature = "outlines")]
pub mod outlines;
pub mod picking;
pub mod sun;

/// What an app of this view uses: the plugins, the view configuration, and
/// the camera's, the highlight's and the looks' types.
pub mod prelude {
    pub use crate::camera::{PointerGate, SetView, TouchCameraPlugin, TwinSceneCamera};
    pub use crate::config::{TwinView, TwinViewConfig, ViewConfigPath};
    #[cfg(feature = "particles")]
    pub use crate::flows::StationFlowsPlugin;
    pub use crate::highlight::{Highlight, Machine, Selected};
    pub use crate::looks::{Look, Quality, SkyClock};
    pub use crate::models::{ENGINEERING, PRESENTATION};
    #[cfg(feature = "outlines")]
    pub use crate::outlines::StationOutlinesPlugin;
    pub use crate::picking::DiscreteColliderPickingPlugin;
    pub use crate::{TwinVizExtrasPlugins, VIEW_ASSETS, add_view_assets, twin_view};
}

// ANCHOR: twin_view
/// Volume 2's view without the plugins this crate replaces: the scene stays,
/// with its panels and keys unless the caller leaves them out too.
pub fn twin_view() -> PluginGroupBuilder {
    TwinVizPlugins
        .build()
        .disable::<TwinCameraPlugin>()
        .disable::<TwinStationBoxesPlugin>()
        .disable::<TwinSelectionPlugin>()
}

/// This volume's pieces of the 3D view.
pub struct TwinVizExtrasPlugins;

impl PluginGroup for TwinVizExtrasPlugins {
    fn build(self) -> PluginGroupBuilder {
        PluginGroupBuilder::start::<Self>()
            .add(camera::TouchCameraPlugin)
            .add(cad::CadPlugin)
            .add(config::ViewConfigPlugin)
            .add(models::StationModelsPlugin)
            .add(highlight::HighlightPlugin)
            .add(picking::GatePickingPlugin)
            .add(looks::LooksPlugin)
    }
}
// ANCHOR_END: twin_view

// ANCHOR: assets
/// The asset source of this volume's view files: station models and view
/// configurations, in this crate's `assets` folder, as `twin3://...`.
pub const VIEW_ASSETS: &str = "twin3";

/// Registers `VIEW_ASSETS`. Call it before `DefaultPlugins`, which builds
/// the asset server with the sources registered so far.
pub fn add_view_assets(app: &mut App) {
    let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/assets");
    app.register_asset_source(
        VIEW_ASSETS,
        AssetSourceBuilder::platform_default(folder, None),
    );
}
// ANCHOR_END: assets
