//! Inspection: the selected station's live statistics in a panel, and
//! floating name labels above the stations. Selecting is `selection.rs`'s.

use bevy::feathers::constants::fonts;
use bevy::feathers::display::label_dim;
use bevy::prelude::*;
use bevy::text::FontSourceTemplate;
use twin2_core::prelude::*;

use crate::scene3d::status_color;
use crate::selection::SelectedStation;

#[derive(Component, Default, Clone)]
pub(crate) struct InspectorText;

/// A UI label that follows a station on screen.
#[derive(Component)]
pub(crate) struct StationLabel(Entity);

pub(crate) fn inspector_panel() -> impl Scene {
    bsn! {
        Node {
            position_type: PositionType::Absolute,
            right: px(12),
            bottom: px(12),
            width: px(380),
            flex_direction: FlexDirection::Column,
            padding: UiRect::all(px(10)),
            row_gap: px(6),
            border_radius: BorderRadius::all(px(6)),
        }
        BackgroundColor(Color::srgba(0.06, 0.07, 0.09, 0.92))
        Children [
            @label_dim("Station inspector")
            --
            Text("Click a station to inspect it.")
            TextFont {
                font: FontSourceTemplate::Handle(fonts::MONO),
                font_size: FontSize::Px(13.0),
            }
            InspectorText
        ]
    }
}

// ANCHOR: inspector
pub(crate) fn update_inspector(
    selected: Res<SelectedStation>,
    stations: Query<(&Name, &StationStatus, &StationParams, &StationStats)>,
    mut text: Single<&mut Text, With<InspectorText>>,
) {
    let Some(Ok((name, status, params, stats))) = selected.0.map(|e| stations.get(e))
    else {
        text.0 = "Click a station to inspect it.".into();
        return;
    };
    let oee = stats.oee(params.ideal_cycle_s);
    text.0 = format!(
        "{name} - {status:?}\n\
         cycle {:.0} s (cv {:.2})  MTBF {:.1} h  MTTR {:.0} min\n\
         availability {:>6.1} %   utilization {:>6.1} %\n\
         performance  {:>6.1} %   starved     {:>6.1} %\n\
         quality      {:>6.1} %   blocked     {:>6.1} %\n\
         OEE          {:>6.1} %   failures    {:>6}\n\
         good {} / scrap {}",
        params.mean_cycle_s,
        params.cycle_cv,
        params.mtbf_s / 3600.0,
        params.mttr_s / 60.0,
        oee.availability * 100.0,
        stats.utilization() * 100.0,
        oee.performance * 100.0,
        share(stats.starved_s, stats.planned_s()),
        oee.quality * 100.0,
        share(stats.blocked_s, stats.planned_s()),
        oee.overall() * 100.0,
        stats.failures,
        stats.good,
        stats.scrapped,
    );
}
// ANCHOR_END: inspector

fn share(part: f64, whole: f64) -> f64 {
    if whole > 0.0 {
        100.0 * part / whole
    } else {
        0.0
    }
}

/// Lifecycle observer: a floating name tag for every station.
pub(crate) fn spawn_station_label(
    add: On<Add<Station>>,
    names: Query<&Name>,
    mut commands: Commands,
) {
    let name = names
        .get(add.entity)
        .map_or("?".into(), ToString::to_string);
    commands.spawn((
        StationLabel(add.entity),
        Node {
            position_type: PositionType::Absolute,
            ..default()
        },
        Text::new(name),
        TextFont::from_font_size(FontSize::Px(15.0)),
        TextLayout::justify(Justify::Center),
        // Labels must not steal clicks from the stations below them.
        Pickable::IGNORE,
    ));
}

/// Lifecycle observer: a station that leaves (the line was rebuilt) takes
/// its label with it.
pub(crate) fn remove_station_label(
    remove: On<Remove<Station>>,
    labels: Query<(Entity, &StationLabel)>,
    mut commands: Commands,
) {
    for (label, station) in &labels {
        if station.0 == remove.entity {
            commands.entity(label).despawn();
        }
    }
}

// ANCHOR: labels
/// Projects a point above each station into screen space and moves its
/// label there.
pub(crate) fn position_labels(
    camera: Single<(&Camera, &Transform)>,
    stations: Query<(&Placement, &Name, &StationStatus), With<Station>>,
    mut labels: Query<(
        &StationLabel,
        &mut Node,
        &mut Text,
        &mut TextColor,
        &ComputedNode,
    )>,
) {
    let (camera, camera_transform) = *camera;
    // The camera has no parent, so its global transform equals its local
    // one; using it avoids a one-frame lag while the camera moves.
    let camera_global = GlobalTransform::from(*camera_transform);
    for (label, mut node, mut text, mut color, computed) in &mut labels {
        let Ok((placement, name, status)) = stations.get(label.0) else {
            continue;
        };
        let top = placement.floor + Vec3::Y * (placement.size.y + 0.9);
        let Ok(screen) = camera.world_to_viewport(&camera_global, top) else {
            // Behind the camera: the label has no place on the screen.
            node.display = Display::None;
            continue;
        };
        node.display = Display::Flex;
        // Center the label (its size is known from the previous layout).
        let size = computed.size() * computed.inverse_scale_factor();
        node.left = px(screen.x - size.x / 2.0);
        node.top = px(screen.y - size.y);
        text.0 = format!("{name}\n{status:?}");
        color.0 = status_color(*status).mix(&Color::WHITE, 0.35);
    }
}
// ANCHOR_END: labels

#[cfg(test)]
mod tests {
    use bevy::ecs::system::RunSystemOnce;

    use super::*;

    #[test]
    fn a_share_of_nothing_is_zero() {
        assert_eq!(share(15.0, 60.0), 25.0);
        assert_eq!(share(15.0, 0.0), 0.0);
    }

    #[test]
    fn the_inspector_shows_the_selected_station_in_hours_and_minutes() {
        let mut world = World::new();
        world.init_resource::<SelectedStation>();
        let panel = world.spawn((InspectorText, Text::default())).id();
        let text = |world: &World| world.get::<Text>(panel).unwrap().0.clone();
        world.run_system_once(update_inspector).unwrap();
        assert_eq!(text(&world), "Click a station to inspect it.");

        // The file's units: MTBF in hours, MTTR in minutes.
        let mill = StationConfig::new("Mill", 55.0, 0.2, 2.5, 15.0, 0.02);
        let stats = StationStats {
            good: 50,
            scrapped: 2,
            failures: 3,
            ..default()
        };
        let station = world
            .spawn((Name::new("Mill"), StationStatus::Down, mill.params, stats))
            .id();
        world.resource_mut::<SelectedStation>().0 = Some(station);
        world.run_system_once(update_inspector).unwrap();
        let shown = text(&world);
        let lines: Vec<&str> = shown.lines().collect();
        assert_eq!(lines.len(), 7, "{shown}");
        assert_eq!(lines[0], "Mill - Down");
        assert_eq!(lines[1], "cycle 55 s (cv 0.20)  MTBF 2.5 h  MTTR 15 min");
        assert!(lines[5].ends_with("failures         3"), "{shown}");
        assert_eq!(lines[6], "good 50 / scrap 2");

        // A selection that is no station (it was despawned): the prompt.
        world.despawn(station);
        world.run_system_once(update_inspector).unwrap();
        assert_eq!(text(&world), "Click a station to inspect it.");
    }
}
