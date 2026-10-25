//! What the user can ask of the workbench, from a shortcut or a menu alike
//! (Chapter 5's command layer). Actions that change the twin become
//! `TwinCommand`s for the desk, which the authority checks; the others
//! change only this window: its view, its selection, its dialogs.

use bevy::prelude::*;
use twin2_commands::prelude::*;
use twin2_core::prelude::*;
use twin2_viz::SelectedStation;
use twin2_viz_extras::prelude::{Look, SetView};

use crate::files::{FileRequest, OpenDialog};

// ANCHOR: action
/// Everything the workbench does on request. The variants say what the user
/// wants, not which key or menu entry sent it.
#[derive(Message, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum WorkbenchAction {
    TogglePause,
    Faster,
    Slower,
    /// Acknowledges the selected station's alarm.
    Acknowledge,
    TakeControl,
    ReleaseControl,
    Restart,
    SaveScenario,
    SaveScenarioAs,
    OpenScenario,
    LoadNewest,
    ExportAlarms,
    OpenRecording,
    FrameSelection,
    LineView,
    TopView,
    SideView,
    ToggleLook,
    NextStation,
    PreviousStation,
    ClearSelection,
    ShowShortcuts,
    Quit,
}
// ANCHOR_END: action

/// Whether the shortcuts window is open.
#[derive(Resource, Default)]
pub struct ShortcutsWindow(pub bool);

// ANCHOR: apply
/// Carries out the actions: commands for the twin through the desk, the
/// rest here.
#[allow(clippy::too_many_arguments)]
pub(crate) fn apply_actions(
    mut actions: MessageReader<WorkbenchAction>,
    line: Option<Single<(&RunState, &SimSpeed)>>,
    stations: Query<(Entity, &Station)>,
    mut selected: ResMut<SelectedStation>,
    mut look: ResMut<Look>,
    mut shortcuts: ResMut<ShortcutsWindow>,
    mut issue: MessageWriter<Issue>,
    mut views: MessageWriter<SetView>,
    mut dialogs: MessageWriter<OpenDialog>,
    mut exit: MessageWriter<AppExit>,
) {
    let line = line.map(|line| (*line.0, line.1.0));
    for action in actions.read() {
        let command = match (action, line) {
            (WorkbenchAction::TogglePause, Some((RunState::Running, _))) => {
                Some(TwinCommand::Pause)
            }
            (WorkbenchAction::TogglePause, Some((RunState::Paused, _))) => {
                Some(TwinCommand::Resume)
            }
            (WorkbenchAction::Faster, Some((_, speed))) => {
                Some(TwinCommand::SetSpeed(faster(speed)))
            }
            (WorkbenchAction::Slower, Some((_, speed))) => {
                Some(TwinCommand::SetSpeed(slower(speed)))
            }
            (WorkbenchAction::Acknowledge, _) => selected
                .0
                .map(|station| TwinCommand::Acknowledge { station }),
            (WorkbenchAction::TakeControl, _) => Some(TwinCommand::TakeControl),
            (WorkbenchAction::ReleaseControl, _) => Some(TwinCommand::ReleaseControl),
            (WorkbenchAction::Restart, _) => Some(TwinCommand::Restart { seed: None }),
            (WorkbenchAction::SaveScenario, _) => Some(TwinCommand::SaveScenario {
                name: String::new(),
            }),
            (WorkbenchAction::LoadNewest, _) => Some(TwinCommand::LoadScenario {
                name: String::new(),
            }),
            _ => None,
        };
        if let Some(command) = command {
            issue.write(Issue(command));
            continue;
        }
        match action {
            WorkbenchAction::SaveScenarioAs => {
                dialogs.write(OpenDialog(FileRequest::SaveScenarioAs));
            }
            WorkbenchAction::OpenScenario => {
                dialogs.write(OpenDialog(FileRequest::OpenScenario));
            }
            WorkbenchAction::ExportAlarms => {
                dialogs.write(OpenDialog(FileRequest::ExportAlarms));
            }
            WorkbenchAction::OpenRecording => {
                dialogs.write(OpenDialog(FileRequest::OpenRecording));
            }
            WorkbenchAction::FrameSelection => {
                views.write(SetView::Selection);
            }
            WorkbenchAction::LineView => {
                views.write(SetView::Line);
            }
            WorkbenchAction::TopView => {
                views.write(SetView::Top);
            }
            WorkbenchAction::SideView => {
                views.write(SetView::Side);
            }
            WorkbenchAction::ToggleLook => *look = look.next(),
            WorkbenchAction::NextStation | WorkbenchAction::PreviousStation => {
                let mut order: Vec<(usize, Entity)> =
                    stations.iter().map(|(e, s)| (s.index, e)).collect();
                order.sort();
                if order.is_empty() {
                    continue;
                }
                let n = order.len();
                let next = match order.iter().position(|(_, e)| Some(*e) == selected.0)
                {
                    None => 0,
                    Some(i) if *action == WorkbenchAction::NextStation => (i + 1) % n,
                    Some(i) => (i + n - 1) % n,
                };
                selected.0 = Some(order[next].1);
            }
            WorkbenchAction::ClearSelection => selected.0 = None,
            WorkbenchAction::ShowShortcuts => shortcuts.0 = !shortcuts.0,
            WorkbenchAction::Quit => {
                exit.write(AppExit::Success);
            }
            _ => {}
        }
    }
}
// ANCHOR_END: apply
