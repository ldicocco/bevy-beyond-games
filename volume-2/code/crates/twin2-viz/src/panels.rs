//! The panels of Volume 1's twin, in Feathers (Volume 1, Chapter 15): the
//! KPI dashboard with its run controls, the station inspector, and a label
//! above every station. The only plugin of the view that draws UI.

use bevy::feathers::{FeathersPlugins, dark_theme::create_dark_theme, theme::UiTheme};
use bevy::prelude::*;
use twin2_core::prelude::*;

use crate::selection::SelectedStation;
use crate::{dashboard, inspector};

/// The KPI dashboard with its run controls, the station inspector and the
/// station labels, in Feathers.
pub struct TwinPanelsPlugin;

impl Plugin for TwinPanelsPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(FeathersPlugins)
            .insert_resource(UiTheme(create_dark_theme()))
            .init_resource::<SelectedStation>();

        // The inspector and the labels.
        app.add_observer(inspector::spawn_station_label)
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
                (inspector::update_inspector, inspector::position_labels),
            );

        // Dashboard: the cards, the alarms and the scenario line are written
        // only when their data changed, the header (with its clock) and the
        // controls every frame; all only while there is a line to show
        // (`SimState` exists only then). The KPIs and the alarm log are on
        // the line entity (refactoring 10).
        app.add_systems(
            Update,
            (
                dashboard::update_kpi_cards
                    .run_if(any_match_filter::<Changed<LineKpis>>),
                dashboard::update_header,
                dashboard::sync_controls,
                dashboard::update_alarms.run_if(any_match_filter::<Changed<AlarmLog>>),
                dashboard::update_scenario_status
                    .run_if(resource_changed::<ScenarioStatus>),
            )
                .run_if(in_state(AppState::Ready)),
        );
    }
}
