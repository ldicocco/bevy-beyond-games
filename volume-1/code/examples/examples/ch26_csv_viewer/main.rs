// harness: window frame=90
//! A desktop CSV viewer: drop a CSV file on the window to plot its columns.
//!
//! Demonstrates: window configuration, a second window with its own camera,
//! reactive low-power updates (`WinitSettings::desktop_app`) and `RequestRedraw`,
//! file drag-and-drop, the clipboard, persistent settings (`SettingsPlugin`),
//! close confirmation and cursor icons.
//!
//! Controls:
//! - drop a `.csv` file on the main window to open it
//! - `+` / `-` change the line width, `G` toggles the grid (both are persisted)
//! - `C` copies the column statistics, `V` loads CSV text from the clipboard
//! - `I` reopens the inspector window
//! - closing the main window asks for confirmation (`Y` / `N`)
//!
//! At startup the viewer opens the last file you viewed, or a sample data set.
//!
//! Run with: `cargo run --example ch26_csv_viewer`

mod data;
mod inspector;
mod plot;

use std::time::Duration;

use bevy::clipboard::Clipboard;
use bevy::ecs::system::SystemParam;
use bevy::picking::cursor::CursorIconPlugin;
use bevy::platform::dirs::preferences_dir;
use bevy::prelude::*;
use bevy::settings::{
    ReflectSettingsGroup, SaveSettingsDeferred, SaveSettingsSync, SettingsGroup,
    SettingsPlugin,
};
use bevy::window::{
    PrimaryWindow, RequestRedraw, WindowCloseRequested, WindowResizeConstraints,
};
use bevy::winit::WinitSettings;

use data::{CsvSource, Dataset, LoadCsv};

const APP_NAME: &str = "org.bevy-beyond-games.csv-viewer";
const SAMPLE_FILE: &str =
    concat!(env!("CARGO_MANIFEST_DIR"), "/assets/ch26/line_sensors.csv");
const TOAST_SECS: f32 = 3.0;

// ANCHOR: main
fn main() {
    App::new()
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: "CSV Viewer".into(),
                resolution: (1100, 680).into(),
                position: WindowPosition::Centered(MonitorSelection::Primary),
                resize_constraints: WindowResizeConstraints {
                    min_width: 640.0,
                    min_height: 420.0,
                    ..default()
                },
                ..default()
            }),
            // Closing a window only sends `WindowCloseRequested`; we decide.
            close_when_requested: false,
            ..default()
        }))
        // Loads `ViewerSettings` from disk while the app is being built.
        .add_plugins(SettingsPlugin::new(APP_NAME))
        // Applies `EntityCursor` components to the window cursor (see plot.rs).
        .add_plugins(CursorIconPlugin)
        // Update only on input/window events (or every 5 s), not 60 times a second.
        .insert_resource(WinitSettings::desktop_app())
        .add_plugins((
            data::DataPlugin,
            plot::PlotPlugin,
            inspector::InspectorPlugin,
        ))
        .init_resource::<Toast>()
        .init_resource::<QuitPrompt>()
        .insert_resource(ClearColor(Color::srgb_u8(18, 20, 25)))
        .add_systems(Startup, (setup, open_initial_file))
        .add_systems(
            Update,
            (
                handle_file_drops,
                handle_keys,
                handle_close_requests,
                answer_quit_prompt,
                show_toast,
                update_header,
                update_status_bar,
                keep_animating,
            ),
        )
        .run();
}
// ANCHOR_END: main

// ANCHOR: settings
/// Everything in here is saved to `settings.toml` in the user's preferences
/// directory and loaded again on the next start.
#[derive(Resource, SettingsGroup, Reflect, Clone, PartialEq, Debug)]
#[reflect(Resource, SettingsGroup, Default)]
#[settings_group(group = "viewer")]
pub struct ViewerSettings {
    pub last_file: Option<String>,
    pub line_width: f32,
    pub show_grid: bool,
}

impl Default for ViewerSettings {
    fn default() -> Self {
        Self {
            last_file: None,
            line_width: 2.0,
            show_grid: true,
        }
    }
}
// ANCHOR_END: settings

/// A short status message at the bottom of the main window; it fades out.
#[derive(Resource, Default)]
pub struct Toast {
    pub text: String,
    pub since: f32,
}

/// The status message and the clock that stamps it.
#[derive(SystemParam)]
struct Notifier<'w> {
    toast: ResMut<'w, Toast>,
    time: Res<'w, Time>,
}

#[derive(Resource, Default)]
struct QuitPrompt(bool);

#[derive(Component)]
struct ToastText;

#[derive(Component)]
struct StatusBar;

#[derive(Component)]
struct Header;

#[derive(Component)]
struct QuitOverlay;

#[derive(Component)]
struct DropOverlay;

fn setup(
    mut commands: Commands,
    asset_server: Res<AssetServer>,
    settings: Res<ViewerSettings>,
) {
    let font = asset_server.load("fonts/MonaSans-VariableFont.ttf");
    let text_font = |size| TextFont {
        font: FontSource::Handle(font.clone()),
        font_size: FontSize::Px(size),
        ..default()
    };
    // The plot camera. `IsDefaultUiCamera`: UI without a `UiTargetCamera`
    // goes to this camera, not to the inspector's.
    commands.spawn((Camera2d, IsDefaultUiCamera));
    commands.spawn((
        Header,
        Text::default(),
        text_font(18.0),
        TextColor(Color::srgb_u8(226, 232, 240)),
        Node {
            position_type: PositionType::Absolute,
            top: px(14),
            left: px(84),
            ..default()
        },
    ));
    commands.spawn((
        StatusBar,
        Text::default(),
        text_font(13.0),
        TextColor(Color::srgb_u8(120, 130, 146)),
        Node {
            position_type: PositionType::Absolute,
            bottom: px(8),
            left: px(16),
            ..default()
        },
    ));
    commands.spawn((
        ToastText,
        Text::default(),
        text_font(15.0),
        Node {
            position_type: PositionType::Absolute,
            top: px(10),
            right: px(28),
            padding: UiRect::axes(px(12), px(6)),
            border_radius: BorderRadius::all(px(6)),
            ..default()
        },
        BackgroundColor(Color::NONE),
    ));
    let question = "Quit the CSV viewer?   Y = quit   N = keep working";
    commands.spawn(overlay(QuitOverlay, question, text_font(22.0)));
    commands.spawn(overlay(
        DropOverlay,
        "Release to open the file",
        text_font(22.0),
    ));
    info!("settings: {settings:?}");
    if let Some(dir) = preferences_dir() {
        println!(
            "Settings file: {}",
            dir.join(APP_NAME).join("settings.toml").display()
        );
    }
}

/// A full-window, initially hidden message overlay.
fn overlay(marker: impl Component, message: &str, font: TextFont) -> impl Bundle {
    (
        marker,
        Node {
            position_type: PositionType::Absolute,
            width: percent(100),
            height: percent(100),
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            display: Display::None,
            ..default()
        },
        BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.7)),
        children![(Text::new(message), font)],
    )
}

fn open_initial_file(settings: Res<ViewerSettings>, mut load: MessageWriter<LoadCsv>) {
    let path = settings
        .last_file
        .clone()
        .filter(|path| std::path::Path::new(path).is_file())
        .unwrap_or_else(|| SAMPLE_FILE.to_string());
    load.write(LoadCsv(CsvSource::File(path.into())));
}

// ANCHOR: drops
fn handle_file_drops(
    mut drops: MessageReader<FileDragAndDrop>,
    mut overlay: Single<&mut Node, With<DropOverlay>>,
    mut load: MessageWriter<LoadCsv>,
) {
    for drop in drops.read() {
        match drop {
            FileDragAndDrop::HoveredFile { .. } => overlay.display = Display::Flex,
            FileDragAndDrop::HoveredFileCanceled { .. } => {
                overlay.display = Display::None
            }
            FileDragAndDrop::DroppedFile { path_buf, .. } => {
                overlay.display = Display::None;
                load.write(LoadCsv(CsvSource::File(path_buf.clone())));
            }
        }
    }
}
// ANCHOR_END: drops

// ANCHOR: keys
// ANCHOR: settings_keys
fn handle_keys(
    keys: Res<ButtonInput<KeyCode>>,
    mut settings: ResMut<ViewerSettings>,
    mut clipboard: ResMut<Clipboard>,
    dataset: Res<Dataset>,
    mut load: MessageWriter<LoadCsv>,
    notifier: Notifier,
    mut commands: Commands,
) {
    let Notifier { mut toast, time } = notifier;
    let mut changed = settings.clone();
    if keys.any_just_pressed([KeyCode::Equal, KeyCode::NumpadAdd]) {
        changed.line_width = (changed.line_width + 0.5).min(6.0);
    }
    if keys.any_just_pressed([KeyCode::Minus, KeyCode::NumpadSubtract]) {
        changed.line_width = (changed.line_width - 0.5).max(1.0);
    }
    if keys.just_pressed(KeyCode::KeyG) {
        changed.show_grid = !changed.show_grid;
    }
    // Only a real change marks the resource as changed, and only then do we
    // schedule a (debounced) save.
    if settings.set_if_neq(changed) {
        commands.queue(SaveSettingsDeferred(Duration::from_millis(500)));
    }
    // ANCHOR_END: settings_keys

    // ANCHOR: clipboard
    if keys.just_pressed(KeyCode::KeyC) {
        let summary = dataset.summary();
        let lines = summary.lines().count();
        let message = match clipboard.set_text(summary) {
            Ok(()) => format!("Copied {lines} lines of statistics"),
            Err(error) => format!("Clipboard error: {error:?}"),
        };
        println!("{message}");
        *toast = Toast {
            text: message,
            since: time.elapsed_secs(),
        };
    }
    if keys.just_pressed(KeyCode::KeyV) {
        // On desktop the read completes immediately; on the web it may be pending.
        if let Some(Ok(text)) = clipboard.fetch_text().poll_result() {
            load.write(LoadCsv(CsvSource::Text(text)));
        }
    }
    // ANCHOR_END: clipboard
}
// ANCHOR_END: keys

// ANCHOR: close
/// With `close_when_requested: false`, the close button only sends a message.
fn handle_close_requests(
    mut requests: MessageReader<WindowCloseRequested>,
    primary: Query<(), With<PrimaryWindow>>,
    mut prompt: ResMut<QuitPrompt>,
    mut commands: Commands,
) {
    for request in requests.read() {
        if primary.contains(request.window) {
            prompt.0 = true; // ask before quitting
        } else {
            // Secondary windows close right away (together with their camera).
            commands.trigger(inspector::CloseInspector);
        }
    }
}

fn answer_quit_prompt(
    keys: Res<ButtonInput<KeyCode>>,
    mut prompt: ResMut<QuitPrompt>,
    mut overlay: Single<&mut Node, With<QuitOverlay>>,
    mut exit: MessageWriter<AppExit>,
    mut commands: Commands,
) {
    if prompt.is_changed() {
        overlay.display = if prompt.0 {
            Display::Flex
        } else {
            Display::None
        };
    }
    if !prompt.0 {
        return;
    }
    if keys.just_pressed(KeyCode::KeyY) {
        // Write pending settings synchronously: there will be no next frame.
        commands.queue(SaveSettingsSync::IfChanged);
        exit.write(AppExit::Success);
    } else if keys.any_just_pressed([KeyCode::KeyN, KeyCode::Escape]) {
        prompt.0 = false;
    }
}
// ANCHOR_END: close

fn show_toast(
    toast: Res<Toast>,
    time: Res<Time>,
    mut text: Single<
        (&mut Text, &mut TextColor, &mut BackgroundColor),
        With<ToastText>,
    >,
) {
    let (text, color, background) = &mut *text;
    let age = time.elapsed_secs() - toast.since;
    // Fully visible for two seconds, then fade out during the last second.
    let alpha = (TOAST_SECS - age).clamp(0.0, 1.0);
    if text.0 != toast.text {
        text.0.clone_from(&toast.text);
    }
    color.0 = Color::srgba(0.95, 0.96, 0.98, alpha);
    background.0 = Color::srgba(0.15, 0.39, 0.92, 0.85 * alpha);
}

fn update_header(dataset: Res<Dataset>, mut header: Single<&mut Text, With<Header>>) {
    if dataset.is_changed() {
        header.0 = format!(
            "{}   {} rows, {} series",
            dataset.source,
            dataset.x.len(),
            dataset.columns.len()
        );
    }
}

fn update_status_bar(
    frames: Res<bevy::diagnostic::FrameCount>,
    mut status: Single<&mut Text, With<StatusBar>>,
) {
    let keys = "+/- line width  G grid  C copy  V paste  I inspector";
    status.0 = format!("frame {}  |  drop a CSV file  |  {keys}", frames.0);
}

// ANCHOR: redraw
/// In reactive mode the app only updates when something happens. Animations
/// (the plot reveal, the fading toast) must ask for the next frame themselves.
fn keep_animating(
    time: Res<Time>,
    toast: Res<Toast>,
    reveal: Res<plot::Reveal>,
    mut redraw: MessageWriter<RequestRedraw>,
) {
    let now = time.elapsed_secs();
    if now - toast.since < TOAST_SECS || reveal.is_running(now) {
        redraw.write(RequestRedraw);
    }
}
// ANCHOR_END: redraw
