//! # twin-viz: the visualization half of the digital twin
//!
//! Draws the entities of `twin-core` in 3D, lets the user pick stations and
//! shows a KPI dashboard with run controls. The dependency points one way:
//! this crate knows the core's components; the core knows nothing about it.
//!
//! Required plugins: `DefaultPlugins` and `twin_core::TwinCorePlugin`.

use bevy::feathers::{FeathersPlugins, dark_theme::create_dark_theme, theme::UiTheme};
use bevy::prelude::*;
use twin_core::TwinStartup;

mod camera;
mod dashboard;
mod inspector;
mod scene3d;

pub use camera::TwinCameraPlugin;
pub use inspector::SelectedStation;

// ANCHOR: viz_plugin
pub struct TwinVizPlugin;

impl Plugin for TwinVizPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((FeathersPlugins, TwinCameraPlugin))
            .insert_resource(UiTheme(create_dark_theme()))
            .insert_resource(ClearColor(Color::srgb(0.09, 0.10, 0.12)))
            .init_resource::<SelectedStation>();

        // 3D view. The assets must exist before the core spawns the line,
        // because the observers below decorate stations as they appear.
        app.add_systems(Startup, scene3d::setup_scene.before(TwinStartup))
            .add_observer(scene3d::decorate_station)
            .add_observer(scene3d::decorate_conveyor)
            .add_observer(scene3d::decorate_part)
            .add_systems(Update, (scene3d::recolor_stations, scene3d::place_parts));

        // Picking, inspector and labels.
        app.add_observer(inspector::make_station_pickable)
            .add_observer(inspector::spawn_station_label)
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

        // Dashboard. The KPI cards and the alarm list are updated only when their
        // data changed; the other systems run every frame.
        app.add_systems(
            Update,
            (
                dashboard::update_kpi_cards
                    .run_if(resource_changed::<twin_core::kpi::LineKpis>),
                dashboard::update_header,
                dashboard::sync_controls,
                dashboard::update_alarms
                    .run_if(resource_changed::<twin_core::events::AlarmLog>),
                dashboard::keyboard_pause,
            ),
        );
    }
}
// ANCHOR_END: viz_plugin
