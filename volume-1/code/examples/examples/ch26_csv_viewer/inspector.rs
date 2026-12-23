//! A second window with column statistics.

use std::fmt::Write as _;

use bevy::camera::RenderTarget;
use bevy::camera::visibility::RenderLayers;
use bevy::diagnostic::FrameCount;
use bevy::prelude::*;
use bevy::window::WindowRef;

use crate::ViewerSettings;
use crate::data::Dataset;
use crate::plot::Readout;

pub struct InspectorPlugin;

impl Plugin for InspectorPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, open_inspector)
            .add_systems(Update, (reopen_inspector, update_inspector))
            .add_observer(close_inspector);
    }
}

/// Everything that belongs to the inspector: its window, camera and UI root.
#[derive(Component)]
struct InspectorPart;

#[derive(Component)]
struct InspectorText;

/// Closes the inspector (sent when its window's close button is pressed).
#[derive(Event)]
pub struct CloseInspector;

// ANCHOR: open_inspector
fn open_inspector(mut commands: Commands, asset_server: Res<AssetServer>) {
    // A window is just an entity with a `Window` component.
    let window = commands
        .spawn((
            InspectorPart,
            Window {
                title: "Inspector".into(),
                resolution: (400, 520).into(),
                // Do not take the focus away from the main window (on macOS this
                // also decides whether the app is activated, see the chapter).
                focused: false,
                ..default()
            },
        ))
        .id();
    // A camera renders to one target. This one draws only UI into the new
    // window; render layer 1 keeps the plot's gizmos and sprite (layer 0) out.
    let camera = commands
        .spawn((
            InspectorPart,
            Camera2d,
            RenderTarget::Window(WindowRef::Entity(window)),
            RenderLayers::layer(1),
        ))
        .id();
    commands.spawn((
        InspectorPart,
        InspectorText,
        Text::default(),
        TextFont {
            font: FontSource::Handle(asset_server.load("fonts/FiraMono-Medium.ttf")),
            font_size: FontSize::Px(14.0),
            ..default()
        },
        Node {
            padding: UiRect::all(px(16)),
            ..default()
        },
        // UI roots render to the default UI camera unless told otherwise.
        UiTargetCamera(camera),
    ));
}
// ANCHOR_END: open_inspector

fn close_inspector(
    _close: On<CloseInspector>,
    parts: Query<Entity, With<InspectorPart>>,
    mut commands: Commands,
) {
    for entity in &parts {
        commands.entity(entity).despawn();
    }
}

fn reopen_inspector(
    keys: Res<ButtonInput<KeyCode>>,
    parts: Query<(), With<InspectorPart>>,
    commands: Commands,
    asset_server: Res<AssetServer>,
) {
    if keys.just_pressed(KeyCode::KeyI) && parts.is_empty() {
        open_inspector(commands, asset_server);
    }
}

fn update_inspector(
    dataset: Res<Dataset>,
    settings: Res<ViewerSettings>,
    readout: Res<Readout>,
    frames: Res<FrameCount>,
    mut text: Single<&mut Text, With<InspectorText>>,
) {
    let mut out = format!(
        "File:    {}\nRows:    {}\nX axis:  {}\n\n",
        dataset.source,
        dataset.x.len(),
        dataset.x_name
    );
    for column in &dataset.columns {
        writeln!(
            out,
            "{}\n  min {:>9.2}  max {:>9.2}\n  mean {:>8.2}",
            column.name, column.min, column.max, column.mean
        )
        .expect("writing to a String cannot fail");
    }
    writeln!(
        out,
        "\nLine width: {:.1}   Grid: {}\nPointer over plot: {}\n\
         Frames rendered: {}",
        settings.line_width,
        if settings.show_grid { "on" } else { "off" },
        if readout.0.is_some() { "yes" } else { "no" },
        frames.0
    )
    .expect("writing to a String cannot fail");
    if text.0 != out {
        text.0 = out;
    }
}

#[cfg(test)]
mod tests {
    use bevy::ecs::system::RunSystemOnce;

    use super::*;
    use crate::data::parse_csv;

    #[test]
    fn the_inspector_lists_every_column_and_the_settings() {
        let mut world = World::new();
        let csv = "t,temp,speed\n0,20,1.5\n1,22,2.5\n";
        let dataset = parse_csv(csv.as_bytes(), "line.csv".into()).unwrap();
        world.insert_resource(dataset);
        world.init_resource::<ViewerSettings>();
        world.insert_resource(Readout(Some(12.0)));
        world.insert_resource(FrameCount(7));
        let text = world.spawn((InspectorText, Text::default())).id();

        world.run_system_once(update_inspector).unwrap();

        assert_eq!(
            world.get::<Text>(text).unwrap().0,
            "File:    line.csv\nRows:    2\nX axis:  t\n\n\
             temp\n  min     20.00  max     22.00\n  mean    21.00\n\
             speed\n  min      1.50  max      2.50\n  mean     2.00\n\
             \nLine width: 2.0   Grid: on\nPointer over plot: yes\n\
             Frames rendered: 7\n"
        );
    }
}
