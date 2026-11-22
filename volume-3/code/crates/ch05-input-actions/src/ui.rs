//! The cell tool's window: Chapter 2's workbench with this chapter's
//! shortcuts. The menus show each command's shortcut, the alarm list has a
//! filter field, the log lists the commands that ran and who asked, and the
//! status bar shows which contexts have the keyboard.

use std::path::PathBuf;

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use bevy_egui::{EguiContexts, EguiPlugin, EguiPrimaryContextPass, egui};
use ch02_workbench::cell::{Alarms, CellPlugin, DeviceClock};
use ch02_workbench::files::{
    FileChosen, FileDialogPlugin, FileRequest, OpenDialog, alarm_message,
    read_recording, write_alarms,
};
use ch02_workbench::i18n::{Localization, LocalizationPlugin};
use ch02_workbench::layout;
use ch02_workbench::scene::{ScenePlugin, begin_scene_tab, fit_scene_camera};
use ch02_workbench::view::View;
use ch02_workbench::views::{self, ViewData, clock_text};
use egui_dock::{DockArea, DockState, Style, TabStyle, TabViewer};

use crate::ShortcutCorePlugin;
use crate::command::{
    Acknowledged, CellCommand, Clipboard, CommandLog, CommandRequest, CommandSystems,
    RunControl, Via,
};
use crate::focus::{FocusSystems, KeyFocus, follow_egui};
use crate::rebind::{Rebind, RebindPlugin, shortcuts_window};
use crate::shortcuts::{Context, KeyLabels, Shortcuts, chord_label};

/// The workbench of the cell tool. Add one of the two input adapters.
pub struct ToolUiPlugin {
    /// Load the user's shortcuts from the settings, and save changes.
    pub saved_shortcuts: bool,
}

impl Plugin for ToolUiPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((
            EguiPlugin::default(),
            CellPlugin,
            ScenePlugin,
            FileDialogPlugin,
            LocalizationPlugin {
                language: "en".into(),
            },
            ShortcutCorePlugin,
            RebindPlugin {
                saved: self.saved_shortcuts,
            },
        ))
        .insert_resource(Dock(default_dock()))
        .init_resource::<AlarmFilter>()
        .init_resource::<SavePath>()
        .add_systems(PreUpdate, follow_egui.in_set(FocusSystems))
        .add_systems(
            EguiPrimaryContextPass,
            (begin_scene_tab, workbench, fit_scene_camera).chain(),
        )
        .add_systems(Update, (file_commands, handle_files).after(CommandSystems));
    }
}

/// The dock with Chapter 2's views.
#[derive(Resource)]
pub struct Dock(pub DockState<View>);

/// Chapter 2's default layout, with the scene focused and the log in front
/// of the trends.
fn default_dock() -> DockState<View> {
    let mut dock = layout::default_layout();
    if let Some(path) = dock.find_tab(&View::Log) {
        let _ = dock.set_active_tab(path);
    }
    if let Some(path) = dock.find_tab(&View::Scene) {
        dock.set_focused_node_and_surface(path.node_path());
    }
    dock
}

/// The egui id of the alarm list's filter field.
pub const FILTER_ID: &str = "alarm-filter";

/// The text in the alarm list's filter field.
#[derive(Resource, Default)]
pub struct AlarmFilter(pub String);

/// Where Save alarms writes, once Save alarms as... has asked.
#[derive(Resource, Default)]
pub struct SavePath(pub Option<PathBuf>);

/// This chapter's state, for one egui pass; Chapter 2's is in `ViewData`.
#[derive(SystemParam)]
pub struct ToolData<'w> {
    pub shortcuts: ResMut<'w, Shortcuts>,
    pub labels: Res<'w, KeyLabels>,
    pub focus: ResMut<'w, KeyFocus>,
    pub run: Res<'w, RunControl>,
    pub filter: ResMut<'w, AlarmFilter>,
    pub acknowledged: Res<'w, Acknowledged>,
    pub log: Res<'w, CommandLog>,
    pub clipboard: ResMut<'w, Clipboard>,
    pub rebind: ResMut<'w, Rebind>,
    pub requests: MessageWriter<'w, CommandRequest>,
}

// ANCHOR: workbench
fn workbench(
    mut contexts: EguiContexts,
    mut dock: ResMut<Dock>,
    mut data: ViewData,
    mut tool: ToolData,
) -> Result {
    let ctx = contexts.ctx_mut()?.clone();
    if let Some(text) = tool.clipboard.0.take() {
        ctx.copy_text(text);
    }
    let mut root = egui::Ui::new(
        ctx.clone(),
        "root".into(),
        egui::UiBuilder::new()
            .layer_id(egui::LayerId::background())
            .max_rect(ctx.viewport_rect()),
    );
    egui::Panel::top("menu").show(&mut root, |ui| menu_bar(ui, &mut tool));
    egui::Panel::bottom("status").show(&mut root, |ui| status_bar(ui, &data, &tool));
    let style = Style::from_egui(root.style());
    DockArea::new(&mut dock.0).style(style).show_inside(
        &mut root,
        &mut ToolViews {
            data: &mut data,
            tool: &mut tool,
        },
    );
    shortcuts_window(&ctx, &mut tool);

    // The tab the user last clicked into decides the tab's context, and a
    // capture that the window just started is modal from the next frame on.
    let tab = dock.0.find_active_focused().map(|(_, view)| *view);
    let modal = tool.rebind.capture.is_some();
    if tool.focus.tab != tab || tool.focus.modal != modal {
        tool.focus.tab = tab;
        tool.focus.modal = modal;
    }
    Ok(())
}
// ANCHOR_END: workbench

// ANCHOR: menu_item
/// A menu entry that sends a command and shows the command's shortcut, as
/// it is now: rebinding a key changes the menus too.
fn item(ui: &mut egui::Ui, tool: &mut ToolData, text: &str, command: CellCommand) {
    let mut button = egui::Button::new(text);
    if let Some(label) = tool.shortcuts.label(command, &tool.labels) {
        button = button.shortcut_text(label);
    }
    if ui.add(button).clicked() {
        tool.requests.write(CommandRequest {
            command,
            via: Via::Menu,
        });
    }
}
// ANCHOR_END: menu_item

fn menu_bar(ui: &mut egui::Ui, tool: &mut ToolData) {
    use CellCommand as C;
    egui::MenuBar::new().ui(ui, |ui| {
        ui.menu_button("File", |ui| {
            item(ui, tool, "Open recording...", C::OpenRecording);
            item(ui, tool, "Save alarms", C::SaveAlarms);
            item(ui, tool, "Save alarms as...", C::SaveAlarmsAs);
            ui.separator();
            item(ui, tool, "Quit", C::Quit);
        });
        ui.menu_button("Run", |ui| {
            let pause = if tool.run.paused { "Resume" } else { "Pause" };
            item(ui, tool, pause, C::TogglePause);
            item(ui, tool, "Step", C::Step);
            item(ui, tool, "Faster", C::Faster);
            item(ui, tool, "Slower", C::Slower);
        });
        ui.menu_button("View", |ui| {
            item(ui, tool, "Frame selection", C::FrameSelection);
            item(ui, tool, "Top view", C::TopView);
            item(ui, tool, "Side view", C::SideView);
            item(ui, tool, "Reset view", C::ResetView);
            ui.separator();
            item(ui, tool, "Next station", C::SelectNext);
            item(ui, tool, "Previous station", C::SelectPrevious);
        });
        ui.menu_button("Edit", |ui| {
            item(ui, tool, "Copy rows", C::CopyRows);
            item(ui, tool, "Acknowledge alarm", C::Acknowledge);
        });
        ui.menu_button("Help", |ui| {
            item(ui, tool, "Keyboard shortcuts", C::ShowShortcuts);
        });
    });
}

// ANCHOR: status_bar
fn status_bar(ui: &mut egui::Ui, data: &ViewData, tool: &ToolData) {
    let run = if tool.run.paused {
        "Paused".to_owned()
    } else {
        format!("Running at {}x", tool.run.factor())
    };
    let active: Vec<String> = Context::ALL
        .into_iter()
        .filter(|c| tool.focus.is_active(*c))
        .map(|c| format!("{c:?}"))
        .collect();
    let waiting = data.alarms.0.len() - tool.acknowledged.0.len();
    ui.horizontal(|ui| {
        ui.monospace(clock_text(data.clock.now_s, true));
        ui.separator();
        ui.label(run);
        ui.separator();
        ui.label(format!("Keys: {}", active.join(", ")));
        if tool.focus.typing {
            ui.weak("(typing)");
        }
        ui.separator();
        ui.label(format!("Alarms to acknowledge: {waiting}"));
    });
}
// ANCHOR_END: status_bar

/// The views in `egui_dock`, as in Chapter 2, with this chapter's alarm
/// list and log.
struct ToolViews<'a, 'w, 's, 't> {
    data: &'a mut ViewData<'w, 's>,
    tool: &'a mut ToolData<'t>,
}

impl TabViewer for ToolViews<'_, '_, '_, '_> {
    type Tab = View;

    fn id(&mut self, view: &mut View) -> egui::Id {
        egui::Id::new(*view)
    }

    fn title(&mut self, view: &mut View) -> egui::WidgetText {
        self.data.localization.text(view.title_id()).into()
    }

    fn ui(&mut self, ui: &mut egui::Ui, view: &mut View) {
        match view {
            View::Alarms => {
                alarm_list(ui, &self.data.alarms, &self.data.localization, self.tool)
            }
            View::Log => command_log(ui, self.tool),
            other => views::show(*other, ui, self.data),
        }
    }

    // The scene needs the same treatment as in Chapter 2.
    fn clear_background(&self, view: &View) -> bool {
        *view != View::Scene
    }

    fn tab_style_override(&self, view: &View, global: &TabStyle) -> Option<TabStyle> {
        (*view == View::Scene).then(|| {
            let mut style = global.clone();
            style.tab_body.inner_margin = egui::Margin::ZERO;
            style
        })
    }

    fn scroll_bars(&self, _view: &View) -> [bool; 2] {
        [false, false]
    }

    fn allowed_in_windows(&self, view: &mut View) -> bool {
        *view != View::Scene
    }
}

// ANCHOR: alarm_list
/// The alarm list with a filter field. While the field has the keyboard,
/// egui reports that it wants it, and the single-key contexts are off.
fn alarm_list(
    ui: &mut egui::Ui,
    alarms: &Alarms,
    localization: &Localization,
    tool: &mut ToolData,
) {
    ui.horizontal(|ui| {
        ui.label("Filter");
        ui.add(
            egui::TextEdit::singleline(&mut tool.filter.0)
                .id(egui::Id::new(FILTER_ID))
                .hint_text("source or text")
                .desired_width(160.0),
        );
    });
    let needle = tool.filter.0.to_lowercase();
    let rows: Vec<(usize, String)> = alarms
        .0
        .iter()
        .enumerate()
        .rev()
        .filter_map(|(i, alarm)| {
            let message = alarm_message(alarm, localization);
            let shown = needle.is_empty()
                || message.to_lowercase().contains(&needle)
                || alarm.source.to_lowercase().contains(&needle);
            shown.then_some((i, message))
        })
        .collect();
    alarm_table(ui, alarms, &rows, &tool.acknowledged);
}
// ANCHOR_END: alarm_list

fn alarm_table(
    ui: &mut egui::Ui,
    alarms: &Alarms,
    rows: &[(usize, String)],
    acknowledged: &Acknowledged,
) {
    use egui_extras::{Column, TableBuilder};
    TableBuilder::new(ui)
        .id_salt("alarms")
        .striped(true)
        .column(Column::auto().at_least(64.0))
        .column(Column::auto().at_least(56.0))
        .column(Column::auto().at_least(56.0))
        .column(Column::auto().at_least(40.0))
        .column(Column::remainder().clip(true))
        .header(20.0, |mut header| {
            for title in ["Time", "Source", "State", "Ack", "Message"] {
                header.col(|ui| {
                    ui.strong(title);
                });
            }
        })
        .body(|body| {
            body.rows(20.0, rows.len(), |mut row| {
                let (index, message) = &rows[row.index()];
                let alarm = &alarms.0[*index];
                row.col(|ui| {
                    ui.monospace(clock_text(alarm.at_s, true));
                });
                row.col(|ui| {
                    ui.label(&alarm.source);
                });
                row.col(|ui| {
                    if alarm.active {
                        ui.colored_label(ui.visuals().error_fg_color, "active");
                    } else {
                        ui.weak("cleared");
                    }
                });
                row.col(|ui| {
                    if acknowledged.0.contains(index) {
                        ui.label("yes");
                    } else {
                        ui.weak("-");
                    }
                });
                row.col(|ui| {
                    ui.label(message);
                });
            });
        });
}

// ANCHOR: command_log
/// The commands that ran, newest last, with who asked: the same command
/// appears with a key, the menu or a script.
fn command_log(ui: &mut egui::Ui, tool: &ToolData) {
    egui::ScrollArea::vertical()
        .auto_shrink(false)
        .stick_to_bottom(true)
        .show(ui, |ui| {
            egui::Grid::new("commands").striped(true).show(ui, |ui| {
                for (at_s, request) in &tool.log.0 {
                    ui.monospace(clock_text(*at_s, true));
                    ui.label(request.command.label());
                    ui.weak(match request.via {
                        Via::Shortcut(chord) => chord_label(chord, &tool.labels),
                        Via::Menu => "menu".to_owned(),
                        Via::Script => "script".to_owned(),
                    });
                    ui.end_row();
                }
            });
        });
}
// ANCHOR_END: command_log

// ANCHOR: file_commands
/// The commands that need the window: files and quitting. Save alarms asks
/// for a file only the first time.
fn file_commands(
    mut requests: MessageReader<CommandRequest>,
    save_path: Res<SavePath>,
    alarms: Res<Alarms>,
    localization: Res<Localization>,
    mut dialogs: MessageWriter<OpenDialog>,
    mut exit: MessageWriter<AppExit>,
) {
    for request in requests.read() {
        match request.command {
            CellCommand::SaveAlarms => match &save_path.0 {
                Some(path) => {
                    if let Err(e) = write_alarms(path, &alarms.0, &localization) {
                        warn!("alarms not saved: {e}");
                    }
                }
                None => {
                    dialogs.write(OpenDialog(FileRequest::ExportAlarms));
                }
            },
            CellCommand::SaveAlarmsAs => {
                dialogs.write(OpenDialog(FileRequest::ExportAlarms));
            }
            CellCommand::OpenRecording => {
                dialogs.write(OpenDialog(FileRequest::OpenRecording));
            }
            CellCommand::Quit => {
                exit.write(AppExit::Success);
            }
            _ => {}
        }
    }
}
// ANCHOR_END: file_commands

fn handle_files(
    mut chosen: MessageReader<FileChosen>,
    mut commands: Commands,
    mut save_path: ResMut<SavePath>,
    alarms: Res<Alarms>,
    localization: Res<Localization>,
    clock: Res<DeviceClock>,
) {
    for FileChosen { request, path } in chosen.read() {
        match request {
            FileRequest::OpenRecording => match read_recording(path) {
                Ok(recording) => commands.insert_resource(recording),
                Err(e) => warn!("recording not opened: {e}"),
            },
            FileRequest::ExportAlarms => {
                match write_alarms(path, &alarms.0, &localization) {
                    Ok(count) => {
                        info!(
                            "{count} alarms saved at {}",
                            clock_text(clock.now_s, true)
                        );
                        save_path.0 = Some(path.clone());
                    }
                    Err(e) => warn!("alarms not saved: {e}"),
                }
            }
        }
    }
}
