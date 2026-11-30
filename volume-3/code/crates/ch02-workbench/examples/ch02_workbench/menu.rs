//! The workbench's menus and status bar. The UI only records what the user
//! chose, as `MenuAction`s; `apply_menu_actions` carries the choices out after
//! the egui pass, in an ordinary system.

use std::path::{Path, PathBuf};
use std::time::Duration;

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use bevy::settings::SaveSettingsDeferred;
use bevy_egui::egui;
use ch02_workbench::cell::{ActivityLog, DeviceClock, StationState};
use ch02_workbench::files::{FileChosen, FileRequest, OpenDialog};
use ch02_workbench::i18n::{LANGUAGES, Localization, RequestedLanguage};
use ch02_workbench::layout::{self, add_view};
use ch02_workbench::view::View;
use ch02_workbench::views::{ViewData, clock_text};
use egui_dock::DockState;

use crate::{Layout, WorkbenchSettings, file_name};

// ANCHOR: menu_action
/// What the user chose in the menus. The UI only records the choice; an
/// ordinary system carries it out after the egui pass.
pub enum MenuAction {
    Dialog(FileRequest),
    OpenRecent(PathBuf),
    ToggleView(View),
    ResetLayout,
    Language(&'static str),
    Quit,
}

#[derive(Resource, Default)]
pub struct MenuActions(pub Vec<MenuAction>);
// ANCHOR_END: menu_action

/// What the menu actions send: dialogs to open, recent files chosen, the
/// request to quit, and commands (saving the settings).
#[derive(SystemParam)]
pub struct MenuOutput<'w, 's> {
    dialogs: MessageWriter<'w, OpenDialog>,
    chosen: MessageWriter<'w, FileChosen>,
    exit: MessageWriter<'w, AppExit>,
    commands: Commands<'w, 's>,
}

pub fn apply_menu_actions(
    mut actions: ResMut<MenuActions>,
    mut layout: ResMut<Layout>,
    mut settings: ResMut<WorkbenchSettings>,
    mut requested: ResMut<RequestedLanguage>,
    clock: Res<DeviceClock>,
    mut log: ResMut<ActivityLog>,
    output: MenuOutput,
) {
    let MenuOutput {
        mut dialogs,
        mut chosen,
        mut exit,
        mut commands,
    } = output;
    for action in actions.0.drain(..) {
        match action {
            MenuAction::Dialog(request) => {
                dialogs.write(OpenDialog(request));
            }
            MenuAction::OpenRecent(path) => {
                chosen.write(FileChosen {
                    request: FileRequest::OpenRecording,
                    path,
                });
            }
            MenuAction::ToggleView(view) => match layout.dock.find_tab(&view) {
                Some(path) => {
                    layout.dock.remove_tab(path);
                }
                None => add_view(&mut layout.dock, view),
            },
            MenuAction::ResetLayout => {
                let translations = layout.dock.translations.clone();
                layout.dock = layout::default_layout().with_translations(translations);
                log.add(clock.now_s, "log-layout-reset", vec![]);
            }
            MenuAction::Language(id) => {
                requested.0 = id.to_owned();
                // Saved only when the user picks one, not for `--lang`.
                settings.language = id.to_owned();
                commands.queue(SaveSettingsDeferred(Duration::from_millis(500)));
            }
            MenuAction::Quit => {
                exit.write(AppExit::Success);
            }
        }
    }
}

pub fn menu_bar(
    ui: &mut egui::Ui,
    l: &Localization,
    settings: &WorkbenchSettings,
    dock: &DockState<View>,
    actions: &mut Vec<MenuAction>,
) {
    egui::MenuBar::new().ui(ui, |ui| {
        ui.menu_button(l.text("menu-file"), |ui| {
            if ui.button(l.text("menu-open-recording")).clicked() {
                actions.push(MenuAction::Dialog(FileRequest::OpenRecording));
            }
            ui.add_enabled_ui(!settings.recent.is_empty(), |ui| {
                ui.menu_button(l.text("menu-recent"), |ui| {
                    for path in &settings.recent {
                        if ui.button(file_name(Path::new(path))).clicked() {
                            actions.push(MenuAction::OpenRecent(PathBuf::from(path)));
                        }
                    }
                });
            });
            if ui.button(l.text("menu-export-alarms")).clicked() {
                actions.push(MenuAction::Dialog(FileRequest::ExportAlarms));
            }
            ui.separator();
            if ui.button(l.text("menu-quit")).clicked() {
                actions.push(MenuAction::Quit);
            }
        });
        ui.menu_button(l.text("menu-view"), |ui| {
            for view in View::ALL {
                let mut open = dock.find_tab(&view).is_some();
                if ui.checkbox(&mut open, l.text(view.title_id())).changed() {
                    actions.push(MenuAction::ToggleView(view));
                }
            }
            ui.separator();
            if ui.button(l.text("menu-reset-layout")).clicked() {
                actions.push(MenuAction::ResetLayout);
            }
        });
        ui.menu_button(l.text("menu-language"), |ui| {
            for (id, name) in LANGUAGES {
                let current = *l.language() == id;
                if ui.radio(current, name).clicked() {
                    actions.push(MenuAction::Language(id));
                }
            }
        });
    });
}

pub fn status_bar(ui: &mut egui::Ui, data: &ViewData, stations: &Query<&StationState>) {
    let l = &data.localization;
    let waiting = stations
        .iter()
        .filter(|s| matches!(s, StationState::Blocked | StationState::Starved))
        .count();
    let active = data.alarms.0.iter().filter(|a| a.active).count();
    let mut args = fluent_bundle::FluentArgs::new();
    args.set("count", waiting);
    let waiting = l.text_with("status-blocked", &args);
    args.set("count", active);
    let active = l.text_with("status-alarms", &args);
    ui.horizontal(|ui| {
        ui.monospace(clock_text(data.clock.now_s, true));
        ui.separator();
        ui.label(format!("{waiting}, {active}"));
    });
}
