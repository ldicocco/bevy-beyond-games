//! Picking stations: a click selects one, and a white box marks it.

use bevy::picking::pointer::PointerButton;
use bevy::prelude::*;
use twin2_core::prelude::*;

/// The selected station, if any: the inspector panel shows it.
#[derive(Resource, Default)]
pub struct SelectedStation(pub Option<Entity>);

/// Clicking a station selects it. The click lands on whatever stands for
/// the station (its box, a model) and bubbles up to the station.
pub struct TwinSelectionPlugin;

impl Plugin for TwinSelectionPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<SelectedStation>()
            .add_observer(make_station_pickable)
            .add_systems(Update, highlight_selection);
    }
}

// ANCHOR: picking
/// Lifecycle observer: give every new station an entity observer that
/// selects it when it is clicked with the primary button.
pub(crate) fn make_station_pickable(add: On<Add<Station>>, mut commands: Commands) {
    commands.entity(add.entity).observe(
        |click: On<PointerClick>, mut selected: ResMut<SelectedStation>| {
            if click.button == PointerButton::Primary {
                selected.0 = Some(click.entity);
            }
        },
    );
}

/// Draws a white wireframe box around the selected station, from its
/// footprint and size in the model.
pub(crate) fn highlight_selection(
    selected: Res<SelectedStation>,
    stations: Query<&Placement, With<Station>>,
    mut gizmos: Gizmos,
) {
    if let Some(placement) = selected.0.and_then(|entity| stations.get(entity).ok()) {
        let center = placement.floor + Vec3::Y * placement.size.y / 2.0;
        let outline =
            Transform::from_translation(center).with_scale(placement.size * 1.12);
        gizmos.cube(outline, Color::WHITE);
    }
}
// ANCHOR_END: picking
