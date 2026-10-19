//! # twin2-viz: the visualization half of the digital twin
//!
//! Draws the entities of `twin2-core` in 3D, lets the user pick stations and
//! shows a KPI dashboard with run controls. The dependency points one way:
//! this crate knows the core's components; the core knows nothing about it.
//!
//! Required plugins: `DefaultPlugins` and `twin2_core::TwinCorePlugin`.

use bevy::feathers::{FeathersPlugins, dark_theme::create_dark_theme, theme::UiTheme};
use bevy::prelude::*;
use twin2_core::prelude::AppState;

mod camera;
mod dashboard;
mod inspector;
#[cfg(feature = "physics")]
mod physics;
mod scene3d;
mod signal_panel;

pub use camera::TwinCameraPlugin;
pub use inspector::SelectedStation;
#[cfg(feature = "physics")]
pub use physics::{PhysicalViewStart, TwinPhysicsViewPlugin};
pub use scene3d::PartLook;
pub use signal_panel::{SignalPanelShown, TwinSignalPanelPlugin};

// ANCHOR: viz_plugin
pub struct TwinVizPlugin;

impl Plugin for TwinVizPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((FeathersPlugins, TwinCameraPlugin))
            .insert_resource(UiTheme(create_dark_theme()))
            .insert_resource(ClearColor(Color::srgb(0.09, 0.10, 0.12)))
            .init_resource::<SelectedStation>();

        // 3D view. The shared meshes and materials are created now, so they
        // exist whenever the core spawns, rebuilds or loads the line: the
        // systems below decorate stations and conveyors as they appear.
        app.init_resource::<scene3d::VizAssets>()
            .add_systems(Startup, scene3d::setup_scene)
            .add_observer(scene3d::decorate_part)
            .add_systems(
                Update,
                (
                    (scene3d::decorate_stations, scene3d::decorate_conveyors).chain(),
                    scene3d::follow_placements,
                    scene3d::recolor_stations,
                    scene3d::place_parts,
                )
                    .chain()
                    .run_if(in_state(AppState::Ready)),
            );

        // Picking, inspector and labels.
        app.add_observer(inspector::make_station_pickable)
            .add_observer(inspector::spawn_station_label)
            .add_observer(inspector::remove_station_label)
            .add_systems(
                Startup,
                (
                    dashboard::dashboard.spawn(),
                    inspector::inspector_panel.spawn(),
                ),
            )
            .add_systems(
                Update,
                (
                    inspector::deselect_on_escape,
                    inspector::highlight_selection,
                    inspector::update_inspector,
                    inspector::position_labels,
                ),
            );

        // Dashboard: each system runs only when its data changed, and only
        // while there is a line to show (`SimState` exists only then).
        app.add_systems(
            Update,
            (
                dashboard::update_kpi_cards
                    .run_if(resource_changed::<twin2_core::kpi::LineKpis>),
                dashboard::update_header,
                dashboard::sync_controls,
                dashboard::update_alarms
                    .run_if(resource_changed::<twin2_core::events::AlarmLog>),
                dashboard::keyboard_pause,
                dashboard::keyboard_scenarios,
                dashboard::update_scenario_status
                    .run_if(resource_changed::<twin2_core::control::ScenarioStatus>),
            )
                .run_if(in_state(AppState::Ready)),
        );
    }
}
// ANCHOR_END: viz_plugin
