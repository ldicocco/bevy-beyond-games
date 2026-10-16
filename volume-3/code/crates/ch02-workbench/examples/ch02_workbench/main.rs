// harness: window frame=330
//! A docked workbench around a production cell: a 3D scene, a station
//! table, trends over a day of samples, an alarm list and a log, arranged
//! with egui_dock.
//!
//! The layout is the user's: drag a tab onto another group or to an edge to
//! rearrange the views, drag a tab out of the dock to float it (all views
//! except the scene), close it with its cross, reopen it from the View menu.
//! The layout is saved whenever it changes and restored at the next start.
//! File > Open recording... opens a CSV of sensor readings in a native
//! dialog (try `assets/recordings/line_sensors.csv`); File > Export alarms...
//! saves the alarm list. The Language menu, or `--lang de` on the command
//! line, switches the language; `--lang en-XA` pseudo-localizes.
//!
//! Click a station in the table to select it; drag over the scene to orbit,
//! scroll to zoom. At 4 s, a script opens the sample recording, as if a
//! user had chosen it in the dialog.
//!
//! Options: `--lang <id>`, `--layout <file>` (default: `layout.ron` in the
//! user's preferences directory).
//!
//! Run with: `cargo run -p ch02-workbench --example ch02_workbench`

use std::path::{Path, PathBuf};
use std::time::Duration;

use bevy::prelude::*;
use bevy::settings::{
    ReflectSettingsGroup, SaveSettingsDeferred, SettingsGroup, SettingsPlugin,
};
use bevy_egui::{EguiContexts, EguiPlugin, EguiPrimaryContextPass, egui};
use ch02_workbench::cell::{
    ActivityLog, Alarms, Arg, CellPlugin, DeviceClock, START_S, StationState,
};
use ch02_workbench::dock::DockViews;
use ch02_workbench::files::{
    FileChosen, FileDialogPlugin, FileRequest, read_recording, write_alarms,
};
use ch02_workbench::i18n::{
    LANGUAGES, Localization, LocalizationPlugin, RequestedLanguage,
};
use ch02_workbench::layout;
use ch02_workbench::scene::{ScenePlugin, begin_scene_tab, fit_scene_camera};
use ch02_workbench::view::View;
use ch02_workbench::views::ViewData;
use egui_dock::{DockArea, DockState, Style};
use menu::{MenuActions, apply_menu_actions, menu_bar, status_bar};

mod menu;

/// The folder of the settings file and the layout, in the user's
/// preferences directory.
const APP_NAME: &str = "org.bevy-beyond-games.workbench";

// ANCHOR: settings
/// The user's choices that are not the layout: plain values, saved by
/// `bevy_settings` to `settings.toml` (Volume 1, Chapter 26).
#[derive(Resource, SettingsGroup, Reflect, Clone, PartialEq, Debug, Default)]
#[reflect(Resource, SettingsGroup, Default)]
#[settings_group(group = "workbench")]
struct WorkbenchSettings {
    /// Empty until the user picks a language in the menu.
    language: String,
    /// The most recently opened recordings, newest first.
    recent: Vec<String>,
}
// ANCHOR_END: settings

// ANCHOR: layout_resource
/// The layout and where it is saved. `saved` is the text last written, so
/// that the layout is written only when it changed.
#[derive(Resource)]
struct Layout {
    dock: DockState<View>,
    path: Option<PathBuf>,
    saved: String,
}
// ANCHOR_END: layout_resource

/// Command-line options.
#[derive(Resource, Default)]
struct Options {
    language: Option<String>,
    layout: Option<PathBuf>,
}

fn main() {
    let mut options = Options::default();
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--lang" => options.language = args.next(),
            "--layout" => options.layout = args.next().map(PathBuf::from),
            other => eprintln!("ignoring unknown argument {other:?}"),
        }
    }

    App::new()
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: "Workbench".into(),
                resolution: (1600, 900).into(),
                ..default()
            }),
            ..default()
        }))
        .add_plugins(SettingsPlugin::new(APP_NAME))
        .add_plugins((
            EguiPlugin::default(),
            CellPlugin,
            ScenePlugin,
            FileDialogPlugin,
            LocalizationPlugin {
                language: "en".into(),
            },
        ))
        .insert_resource(options)
        .init_resource::<MenuActions>()
        .add_systems(Startup, (choose_language, restore_layout))
        // ANCHOR: pass
        .add_systems(
            EguiPrimaryContextPass,
            (begin_scene_tab, workbench, fit_scene_camera).chain(),
        )
        // ANCHOR_END: pass
        .add_systems(
            Update,
            (
                apply_menu_actions,
                follow_language,
                handle_files,
                save_layout,
                demo_script,
            ),
        )
        .run();
}

/// `--lang` wins over the saved choice, which wins over English.
fn choose_language(
    options: Res<Options>,
    settings: Res<WorkbenchSettings>,
    mut requested: ResMut<RequestedLanguage>,
) {
    let language = options
        .language
        .clone()
        .or_else(|| (!settings.language.is_empty()).then(|| settings.language.clone()))
        .unwrap_or_else(|| "en".to_owned());
    requested.0 = language;
}

// ANCHOR: restore_layout
fn restore_layout(
    mut commands: Commands,
    options: Res<Options>,
    clock: Res<DeviceClock>,
    mut log: ResMut<ActivityLog>,
) {
    let path = options
        .layout
        .clone()
        .or_else(|| layout::default_layout_path(APP_NAME));
    let text = path
        .as_deref()
        .and_then(|p| std::fs::read_to_string(p).ok());
    let now = clock.now_s;
    let dock = match text.as_deref().map(layout::from_ron) {
        None => {
            log.add(now, "log-layout-default", vec![]);
            layout::default_layout()
        }
        Some(Err(reason)) => {
            log.add(
                now,
                "log-layout-refused",
                vec![("reason", Arg::Text(reason))],
            );
            layout::default_layout()
        }
        Some(Ok(restored)) => {
            let shown = path.as_deref().map(file_name).unwrap_or_default();
            log.add(now, "log-layout-restored", vec![("path", Arg::Text(shown))]);
            for name in restored.dropped {
                log.add(now, "log-layout-dropped", vec![("view", Arg::Text(name))]);
            }
            for view in restored.added {
                let name = format!("{view:?}");
                log.add(now, "log-layout-added", vec![("view", Arg::Text(name))]);
            }
            restored.dock
        }
    };
    commands.insert_resource(Layout {
        dock,
        path,
        saved: text.unwrap_or_default(),
    });
}
// ANCHOR_END: restore_layout

fn file_name(path: &Path) -> String {
    path.file_name().map_or_else(
        || path.display().to_string(),
        |n| n.to_string_lossy().into_owned(),
    )
}

// ANCHOR: workbench
fn workbench(
    mut contexts: EguiContexts,
    mut layout: ResMut<Layout>,
    mut data: ViewData,
    settings: Res<WorkbenchSettings>,
    stations: Query<&StationState>,
    mut actions: ResMut<MenuActions>,
) -> Result {
    let ctx = contexts.ctx_mut()?;
    let mut root = egui::Ui::new(
        ctx.clone(),
        "root".into(),
        egui::UiBuilder::new()
            .layer_id(egui::LayerId::background())
            .max_rect(ctx.viewport_rect()),
    );
    egui::Panel::top("menu").show(&mut root, |ui| {
        menu_bar(
            ui,
            &data.localization,
            &settings,
            &layout.dock,
            &mut actions.0,
        );
    });
    egui::Panel::bottom("status").show(&mut root, |ui| {
        status_bar(ui, &data, &stations);
    });

    // The dock fills what the panels left. The viewer lives for this pass.
    let style = Style::from_egui(root.style());
    DockArea::new(&mut layout.dock)
        .style(style)
        .show_inside(&mut root, &mut DockViews { data: &mut data });
    Ok(())
}
// ANCHOR_END: workbench

/// The docking crate's own texts follow the language, and the log notes
/// the change.
fn follow_language(
    localization: Res<Localization>,
    mut layout: ResMut<Layout>,
    clock: Res<DeviceClock>,
    mut log: ResMut<ActivityLog>,
    mut shown: Local<String>,
) {
    if localization.is_changed() {
        layout.dock.translations = localization.dock_translations();
        let language = localization.language().to_string();
        if *shown != language {
            let name = LANGUAGES
                .iter()
                .find(|(id, _)| *id == language)
                .map_or(language.clone(), |(_, name)| (*name).to_owned());
            log.add(
                clock.now_s,
                "log-language",
                vec![("language", Arg::Text(name))],
            );
            *shown = language;
        }
    }
}

// ANCHOR: handle_files
/// What happens to a chosen file does not depend on how it was chosen.
fn handle_files(
    mut chosen: MessageReader<FileChosen>,
    mut commands: Commands,
    mut settings: ResMut<WorkbenchSettings>,
    alarms: Res<Alarms>,
    localization: Res<Localization>,
    clock: Res<DeviceClock>,
    mut log: ResMut<ActivityLog>,
) {
    for FileChosen { request, path } in chosen.read() {
        let file = Arg::Text(file_name(path));
        match request {
            FileRequest::OpenRecording => match read_recording(path) {
                Ok(recording) => {
                    let args = vec![
                        ("file", file),
                        ("rows", Arg::Number(recording.rows as f64)),
                        ("series", Arg::Number(recording.series.len() as f64)),
                    ];
                    log.add(clock.now_s, "log-recording", args);
                    commands.insert_resource(recording);
                    remember(&mut settings, path);
                    commands.queue(SaveSettingsDeferred(Duration::from_millis(500)));
                }
                Err(reason) => {
                    let args = vec![("file", file), ("reason", Arg::Text(reason))];
                    log.add(clock.now_s, "log-recording-failed", args);
                }
            },
            FileRequest::ExportAlarms => {
                match write_alarms(path, &alarms.0, &localization) {
                    Ok(count) => {
                        let args =
                            vec![("count", Arg::Number(count as f64)), ("file", file)];
                        log.add(clock.now_s, "log-export", args);
                    }
                    Err(reason) => {
                        log.add(
                            clock.now_s,
                            "log-export-failed",
                            vec![("reason", Arg::Text(reason))],
                        );
                    }
                }
            }
        }
    }
}
// ANCHOR_END: handle_files

/// Puts a recording at the top of the recent files, at most five of them.
/// Written only if the list changes, so the settings do not look changed.
fn remember(settings: &mut ResMut<WorkbenchSettings>, path: &Path) {
    let path = path.display().to_string();
    let mut recent = settings.recent.clone();
    recent.retain(|p| *p != path);
    recent.insert(0, path);
    recent.truncate(5);
    if settings.recent != recent {
        settings.recent = recent;
    }
}

// ANCHOR: save_layout
/// Twice a second, writes the layout if it differs from what was last
/// written. Saving on every change, rather than at exit, survives quitting
/// from the macOS menu and crashes (Volume 1, Chapter 26).
fn save_layout(
    time: Res<Time<Real>>,
    mut next_check: Local<f64>,
    mut layout: ResMut<Layout>,
) {
    let now = time.elapsed_secs_f64();
    if now < *next_check {
        return;
    }
    *next_check = now + 0.5;
    let Some(path) = layout.path.clone() else {
        return;
    };
    let Ok(text) = layout::to_ron(&layout.dock) else {
        return;
    };
    if text != layout.saved {
        match layout::save(&layout.dock, &path) {
            Ok(()) => layout.saved = text,
            Err(e) => warn!("layout not saved: {e}"),
        }
    }
}
// ANCHOR_END: save_layout

/// At 4 s of device time, opens the sample recording through the same
/// message a dialog sends.
fn demo_script(
    clock: Res<DeviceClock>,
    mut done: Local<bool>,
    mut chosen: MessageWriter<FileChosen>,
) {
    if !*done && clock.now_s >= START_S + 4.0 {
        *done = true;
        let sample = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("assets/recordings/line_sensors.csv");
        chosen.write(FileChosen {
            request: FileRequest::OpenRecording,
            path: sample,
        });
    }
}
