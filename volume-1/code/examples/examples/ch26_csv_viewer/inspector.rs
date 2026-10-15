//! A second window with column statistics.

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
        out += &format!(
            "{}\n  min {:>9.2}  max {:>9.2}\n  mean {:>8.2}\n",
            column.name, column.min, column.max, column.mean
        );
    }
    out += &format!(
        "\nLine width: {:.1}   Grid: {}\nPointer over plot: {}\nFrames rendered: {}\n",
        settings.line_width,
        if settings.show_grid { "on" } else { "off" },
        if readout.0.is_some() { "yes" } else { "no" },
        frames.0
    );
    if text.0 != out {
        text.0 = out;
    }
}
