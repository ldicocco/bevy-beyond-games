//! # twin2-viz: the visualization half of the digital twin
//!
//! Draws the entities of `twin2-core` in 3D, lets the user pick stations and
//! shows a KPI dashboard with run controls. The dependency points one way:
//! this crate knows the core's components; the core knows nothing about it.
//!
//! Since refactoring 7 of the plan of this series, the view is a group of
//! plugins with one job each, so that an application takes what it needs:
//! Volume 3's workbench replaces the panels and the keys, its station models
//! replace the boxes, and a remote client keeps the scene. `TwinVizPlugins`
//! adds them all; leave one out with
//! `TwinVizPlugins.build().disable::<TwinPanelsPlugin>()`.
//!
//! Required plugins: `DefaultPlugins` and `twin2_core::TwinCorePlugin`.

use bevy::app::PluginGroupBuilder;
use bevy::prelude::*;

mod camera;
mod dashboard;
mod inspector;
mod keys;
mod panels;
#[cfg(feature = "physics")]
mod physics;
mod scene3d;
mod selection;
mod signal_panel;
#[cfg(feature = "physics")]
mod vehicles;

pub use camera::TwinCameraPlugin;
pub use keys::TwinKeysPlugin;
pub use panels::TwinPanelsPlugin;
#[cfg(feature = "physics")]
pub use physics::{PhysicalViewStart, TwinPhysicsViewPlugin};
pub use scene3d::{PartLook, StationBox, TwinScenePlugin, TwinStationBoxesPlugin};
pub use selection::{SelectedStation, TwinSelectionPlugin};
pub use signal_panel::{SignalPanelShown, TwinSignalPanelPlugin};

// ANCHOR: viz_plugins
/// The view of Volume 1's twin, as plugins that can be left out one by one.
pub struct TwinVizPlugins;

impl PluginGroup for TwinVizPlugins {
    fn build(self) -> PluginGroupBuilder {
        PluginGroupBuilder::start::<Self>()
            // The hall, the belts, the parts, and where each station stands.
            .add(TwinScenePlugin)
            // A box per station, in the color of its status.
            .add(TwinStationBoxesPlugin)
            // Bevy's pan-orbit camera with a mouse mapping.
            .add(TwinCameraPlugin)
            // A click on a station selects it; a box marks the selection.
            .add(TwinSelectionPlugin)
            // Feathers panels: the dashboard, the inspector, station labels.
            .add(TwinPanelsPlugin)
            // Space pauses, S and L save and load, Escape deselects.
            .add(TwinKeysPlugin)
    }
}
// ANCHOR_END: viz_plugins
