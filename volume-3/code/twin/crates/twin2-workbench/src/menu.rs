//! The menus, the run controls and the status bar. The interface only
//! records what the user chose, as `WorkbenchAction`s, the same messages
//! the shortcuts send; the role decides what it offers.

use bevy::prelude::*;
use bevy_egui::egui;
use egui_dock::DockState;
use twin2_commands::prelude::*;
use twin2_core::prelude::*;
use twin2_viz_extras::prelude::{Look, Quality};

use crate::actions::WorkbenchAction;
use crate::i18n::{LANGUAGES, Localization};
use crate::shortcuts::{SHORTCUTS, Shortcuts};
use crate::view::View;
use crate::views::clock_text;

/// What the menus changed besides actions: the layout and the language.
pub enum MenuChoice {
    Action(WorkbenchAction),
    ToggleView(View),
    ResetLayout,
    Language(&'static str),
    Look(Look),
    Quality(Quality),
}

/// The state of the line that the bar shows, read before the pass.
pub struct LineSummary {
    pub run: RunState,
    pub speed: f64,
    pub holder: Option<String>,
    pub now_s: f64,
    pub kpis: LineKpis,
    pub scenario: String,
}

/// A menu entry with its shortcut, if it has one.
fn entry(
    ui: &mut egui::Ui,
    l: &Localization,
    shortcuts: &Shortcuts,
    id: &str,
    action: WorkbenchAction,
    enabled: bool,
    choices: &mut Vec<MenuChoice>,
) {
    let mut button = egui::Button::new(l.text(id));
    if let Some(label) = shortcuts.label(action) {
        button = button.shortcut_text(label);
    }
    if ui.add_enabled(enabled, button).clicked() {
        choices.push(MenuChoice::Action(action));
    }
}

// ANCHOR: menu_bar
/// The menu bar. A viewer gets no entries that change the line; an operator
/// runs it and saves scenarios; an engineer also loads them and restarts.
#[allow(clippy::too_many_arguments)]
pub fn menu_bar(
    ui: &mut egui::Ui,
    l: &Localization,
    shortcuts: &Shortcuts,
    role: Role,
    dock: &DockState<View>,
    look: Look,
    quality: Quality,
    choices: &mut Vec<MenuChoice>,
) {
    let operator = role >= Role::Operator;
    let engineer = role >= Role::Engineer;
    egui::MenuBar::new().ui(ui, |ui| {
        ui.menu_button(l.text("menu-file"), |ui| {
            use WorkbenchAction as A;
            entry(
                ui,
                l,
                shortcuts,
                "menu-save",
                A::SaveScenario,
                operator,
                choices,
            );
            entry(
                ui,
                l,
                shortcuts,
                "menu-save-as",
                A::SaveScenarioAs,
                operator,
                choices,
            );
            entry(
                ui,
                l,
                shortcuts,
                "menu-open",
                A::OpenScenario,
                engineer,
                choices,
            );
            entry(
                ui,
                l,
                shortcuts,
                "menu-load-newest",
                A::LoadNewest,
                engineer,
                choices,
            );
            ui.separator();
            // Reading a recording changes nothing in the line: anyone may.
            entry(
                ui,
                l,
                shortcuts,
                "menu-open-recording",
                A::OpenRecording,
                true,
                choices,
            );
            entry(
                ui,
                l,
                shortcuts,
                "menu-export-alarms",
                A::ExportAlarms,
                true,
                choices,
            );
            ui.separator();
            entry(ui, l, shortcuts, "menu-quit", A::Quit, true, choices);
        });
        if operator {
            ui.menu_button(l.text("menu-run"), |ui| {
                use WorkbenchAction as A;
                entry(
                    ui,
                    l,
                    shortcuts,
                    "menu-pause",
                    A::TogglePause,
                    true,
                    choices,
                );
                entry(ui, l, shortcuts, "menu-faster", A::Faster, true, choices);
                entry(ui, l, shortcuts, "menu-slower", A::Slower, true, choices);
                entry(
                    ui,
                    l,
                    shortcuts,
                    "menu-acknowledge",
                    A::Acknowledge,
                    true,
                    choices,
                );
                ui.separator();
                entry(
                    ui,
                    l,
                    shortcuts,
                    "menu-take-control",
                    A::TakeControl,
                    true,
                    choices,
                );
                entry(
                    ui,
                    l,
                    shortcuts,
                    "menu-release-control",
                    A::ReleaseControl,
                    true,
                    choices,
                );
                if engineer {
                    ui.separator();
                    entry(ui, l, shortcuts, "menu-restart", A::Restart, true, choices);
                }
            });
        }
        ui.menu_button(l.text("menu-view"), |ui| {
            for view in View::ALL.into_iter().filter(|v| v.available()) {
                let mut open = dock.find_tab(&view).is_some();
                if ui.checkbox(&mut open, l.text(view.title_id())).changed() {
                    choices.push(MenuChoice::ToggleView(view));
                }
            }
            if ui.button(l.text("menu-reset-layout")).clicked() {
                choices.push(MenuChoice::ResetLayout);
            }
            ui.separator();
            for (id, value) in [
                ("look-engineering", Look::Engineering),
                ("look-presentation", Look::Presentation),
            ] {
                if ui.radio(look == value, l.text(id)).clicked() {
                    choices.push(MenuChoice::Look(value));
                }
            }
            ui.add_enabled_ui(look == Look::Presentation, |ui| {
                for (id, value) in [
                    ("quality-low", Quality::Low),
                    ("quality-medium", Quality::Medium),
                    ("quality-high", Quality::High),
                ] {
                    if ui.radio(quality == value, l.text(id)).clicked() {
                        choices.push(MenuChoice::Quality(value));
                    }
                }
            });
            ui.separator();
            use WorkbenchAction as A;
            entry(
                ui,
                l,
                shortcuts,
                "menu-line-view",
                A::LineView,
                true,
                choices,
            );
            entry(ui, l, shortcuts, "menu-top-view", A::TopView, true, choices);
            entry(
                ui,
                l,
                shortcuts,
                "menu-side-view",
                A::SideView,
                true,
                choices,
            );
            entry(
                ui,
                l,
                shortcuts,
                "menu-frame",
                A::FrameSelection,
                true,
                choices,
            );
        });
        ui.menu_button(l.text("menu-language"), |ui| {
            for (id, name) in LANGUAGES {
                if ui.radio(*l.language() == id, name).clicked() {
                    choices.push(MenuChoice::Language(id));
                }
            }
        });
        ui.menu_button(l.text("menu-help"), |ui| {
            entry(
                ui,
                l,
                shortcuts,
                "menu-shortcuts",
                WorkbenchAction::ShowShortcuts,
                true,
                choices,
            );
        });
    });
}
// ANCHOR_END: menu_bar

// ANCHOR: run_bar
/// The run controls: the state, the speed and who controls the line, with
/// buttons for those who may use them.
pub fn run_bar(
    ui: &mut egui::Ui,
    l: &Localization,
    role: Role,
    me: &str,
    line: &LineSummary,
    choices: &mut Vec<MenuChoice>,
) {
    ui.horizontal(|ui| {
        let state = match line.run {
            RunState::Running => l.text("run-running"),
            RunState::Paused => l.text("run-paused"),
        };
        ui.strong(state);
        ui.label(format!("{}x", l.number(line.speed, 1)));
        let holder = match &line.holder {
            Some(name) => format!("{}: {name}", l.text("run-control")),
            None => l.text("run-control-free"),
        };
        ui.weak(holder);
        if role < Role::Operator {
            return;
        }
        ui.separator();
        let mine = line.holder.as_deref() == Some(me);
        let pause = match line.run {
            RunState::Running => l.text("menu-pause"),
            RunState::Paused => l.text("run-resume"),
        };
        if ui.add_enabled(mine, egui::Button::new(pause)).clicked() {
            choices.push(MenuChoice::Action(WorkbenchAction::TogglePause));
        }
        if ui.add_enabled(mine, egui::Button::new("-")).clicked() {
            choices.push(MenuChoice::Action(WorkbenchAction::Slower));
        }
        if ui.add_enabled(mine, egui::Button::new("+")).clicked() {
            choices.push(MenuChoice::Action(WorkbenchAction::Faster));
        }
        if !mine
            && line.holder.is_none()
            && ui.button(l.text("menu-take-control")).clicked()
        {
            choices.push(MenuChoice::Action(WorkbenchAction::TakeControl));
        }
    });
}
// ANCHOR_END: run_bar

/// The status bar: the run's time and figures, and the last message.
pub fn status_bar(
    ui: &mut egui::Ui,
    l: &Localization,
    line: &LineSummary,
    desk: &Desk,
    status: &str,
) {
    ui.horizontal(|ui| {
        ui.monospace(clock_text(line.now_s));
        ui.separator();
        ui.label(format!(
            "{} {}/h   WIP {}   OEE {} %",
            l.text("status-throughput"),
            l.number(line.kpis.throughput_per_hour, 1),
            line.kpis.wip,
            l.number(100.0 * line.kpis.line_oee, 1),
        ));
        ui.separator();
        if let Some(entry) = desk.last() {
            let outcome = match &entry.state {
                DeskState::Pending => l.text("desk-pending"),
                DeskState::Applied { .. } => l.text("desk-applied"),
                DeskState::Rejected { reason } => {
                    format!("{}: {reason}", l.text("desk-rejected"))
                }
            };
            ui.label(format!("{}: {outcome}", entry.command.verb()));
            ui.separator();
        }
        if !line.scenario.is_empty() {
            ui.weak(&line.scenario);
        }
        if !status.is_empty() {
            ui.weak(status);
        }
    });
}

/// The shortcuts window: every shortcut, by context.
pub fn shortcuts_window(
    ctx: &egui::Context,
    l: &Localization,
    shortcuts: &Shortcuts,
    open: &mut bool,
) {
    egui::Window::new(l.text("menu-shortcuts"))
        .open(open)
        .resizable(false)
        .show(ctx, |ui| {
            egui::Grid::new("shortcuts").striped(true).show(ui, |ui| {
                for (spec, chords) in SHORTCUTS.iter().zip(&shortcuts.0) {
                    ui.label(format!("{:?}", spec.context));
                    ui.label(spec.id);
                    let keys: Vec<String> = chords.iter().map(|c| c.label()).collect();
                    ui.monospace(keys.join(", "));
                    ui.end_row();
                }
            });
        });
}
