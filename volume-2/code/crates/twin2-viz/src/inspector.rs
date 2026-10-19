//! Picking and inspection: click a station to see its live statistics.
//! Also floating name labels above the stations.

use bevy::feathers::constants::fonts;
use bevy::feathers::display::label_dim;
use bevy::picking::pointer::PointerButton;
use bevy::prelude::*;
use bevy::text::FontSourceTemplate;
use twin2_core::prelude::*;

use crate::scene3d::status_color;

/// The station shown in the inspector panel, if any.
#[derive(Resource, Default)]
pub struct SelectedStation(pub Option<Entity>);

#[derive(Component, Default, Clone)]
pub(crate) struct InspectorText;

/// A UI label that follows a station on screen.
#[derive(Component)]
pub(crate) struct StationLabel(Entity);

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

pub(crate) fn deselect_on_escape(
    keys: Res<ButtonInput<KeyCode>>,
    mut selected: ResMut<SelectedStation>,
) {
    if keys.just_pressed(KeyCode::Escape) {
        selected.0 = None;
    }
}

/// Draws a white wireframe box around the selected station.
pub(crate) fn highlight_selection(
    selected: Res<SelectedStation>,
    stations: Query<&Transform, With<Station>>,
    mut gizmos: Gizmos,
) {
    if let Some(transform) = selected.0.and_then(|entity| stations.get(entity).ok()) {
        // A station's transform is scaled to its size (`Placement::size`).
        let outline = Transform::from_translation(transform.translation)
            .with_scale(transform.scale * 1.12);
        gizmos.cube(outline, Color::WHITE);
    }
}
// ANCHOR_END: picking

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
    let name = names.get(add.entity).map_or("?".into(), |n| n.to_string());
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
/// Projects each station's top into screen space and moves its label there.
pub(crate) fn position_labels(
    camera: Single<(&Camera, &Transform)>,
    stations: Query<(&Transform, &Name, &StationStatus), With<Station>>,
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
        let Ok((transform, name, status)) = stations.get(label.0) else {
            continue;
        };
        let top = transform.translation + Vec3::Y * (transform.scale.y / 2.0 + 0.9);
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
