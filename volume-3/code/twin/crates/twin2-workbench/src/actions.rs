//! What the user can ask of the workbench, from a shortcut or a menu alike
//! (Chapter 5's command layer). Actions that change the twin become
//! `TwinCommand`s for the desk, which the authority checks; the others
//! change only this window: its view, its selection, its dialogs.

use bevy::ecs::system::SystemParam;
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

/// What the actions send: commands for the desk, views for the camera,
/// file dialogs, and the request to quit.
#[derive(SystemParam)]
pub(crate) struct ActionOutput<'w> {
    issue: MessageWriter<'w, Issue>,
    views: MessageWriter<'w, SetView>,
    dialogs: MessageWriter<'w, OpenDialog>,
    exit: MessageWriter<'w, AppExit>,
}

// ANCHOR: apply
/// Carries out the actions: commands for the twin through the desk, the
/// rest here.
pub(crate) fn apply_actions(
    mut actions: MessageReader<WorkbenchAction>,
    line: Option<Single<(&RunState, &SimSpeed)>>,
    stations: Query<(Entity, &Station)>,
    mut selected: ResMut<SelectedStation>,
    mut look: ResMut<Look>,
    mut shortcuts: ResMut<ShortcutsWindow>,
    output: ActionOutput,
) {
    let ActionOutput {
        mut issue,
        mut views,
        mut dialogs,
        mut exit,
    } = output;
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

#[cfg(test)]
mod tests {
    use bevy::ecs::message::Messages;

    use super::*;

    fn app() -> App {
        let mut app = App::new();
        app.add_message::<WorkbenchAction>()
            .add_message::<Issue>()
            .add_message::<SetView>()
            .add_message::<OpenDialog>()
            .add_message::<AppExit>()
            .init_resource::<SelectedStation>()
            .init_resource::<Look>()
            .init_resource::<ShortcutsWindow>()
            .add_systems(Update, apply_actions);
        app
    }

    /// Runs one action and returns the commands it issued.
    fn run(app: &mut App, action: WorkbenchAction) -> Vec<TwinCommand> {
        app.world_mut().write_message(action);
        app.update();
        let mut issued = app.world_mut().resource_mut::<Messages<Issue>>();
        issued.drain().map(|Issue(command)| command).collect()
    }

    fn drain<M: Message>(app: &mut App) -> Vec<M> {
        app.world_mut()
            .resource_mut::<Messages<M>>()
            .drain()
            .collect()
    }

    #[test]
    fn the_arrows_walk_the_stations_in_line_order() {
        let mut app = app();
        let world = app.world_mut();
        // Spawned out of order: the order is the stations' index.
        let [second, first, third] =
            [1, 0, 2].map(|index| world.spawn(Station { index }).id());
        let selected = |app: &App| app.world().resource::<SelectedStation>().0;
        use WorkbenchAction::{ClearSelection, NextStation, PreviousStation};
        for (action, expected) in [
            (NextStation, first),
            (NextStation, second),
            (NextStation, third),
            (NextStation, first),
            (PreviousStation, third),
            (PreviousStation, second),
        ] {
            assert_eq!(run(&mut app, action), []);
            assert_eq!(selected(&app), Some(expected), "{action:?}");
        }
        run(&mut app, ClearSelection);
        assert_eq!(selected(&app), None);
        // From no selection, either arrow starts at the first station.
        run(&mut app, PreviousStation);
        assert_eq!(selected(&app), Some(first));
    }

    #[test]
    fn what_changes_the_twin_becomes_a_command() {
        let mut app = app();
        // Without a line, there is nothing to pause or speed up.
        assert_eq!(run(&mut app, WorkbenchAction::TogglePause), []);
        assert_eq!(run(&mut app, WorkbenchAction::Faster), []);
        let line = app
            .world_mut()
            .spawn((RunState::Running, SimSpeed(10.0)))
            .id();
        assert_eq!(
            run(&mut app, WorkbenchAction::TogglePause),
            [TwinCommand::Pause]
        );
        assert_eq!(
            run(&mut app, WorkbenchAction::Faster),
            [TwinCommand::SetSpeed(faster(10.0))]
        );
        assert_eq!(
            run(&mut app, WorkbenchAction::Slower),
            [TwinCommand::SetSpeed(slower(10.0))]
        );
        app.world_mut().entity_mut(line).insert(RunState::Paused);
        assert_eq!(
            run(&mut app, WorkbenchAction::TogglePause),
            [TwinCommand::Resume]
        );

        // Acknowledging needs a selected station.
        assert_eq!(run(&mut app, WorkbenchAction::Acknowledge), []);
        let station = app.world_mut().spawn(Station { index: 0 }).id();
        app.world_mut().resource_mut::<SelectedStation>().0 = Some(station);
        assert_eq!(
            run(&mut app, WorkbenchAction::Acknowledge),
            [TwinCommand::Acknowledge { station }]
        );
    }

    #[test]
    fn the_others_change_only_this_window() {
        let mut app = app();
        assert_eq!(run(&mut app, WorkbenchAction::ToggleLook), []);
        assert_eq!(*app.world().resource::<Look>(), Look::Presentation);
        run(&mut app, WorkbenchAction::ShowShortcuts);
        assert!(app.world().resource::<ShortcutsWindow>().0);
        run(&mut app, WorkbenchAction::ShowShortcuts);
        assert!(!app.world().resource::<ShortcutsWindow>().0);

        run(&mut app, WorkbenchAction::FrameSelection);
        run(&mut app, WorkbenchAction::TopView);
        assert_eq!(
            drain::<SetView>(&mut app),
            [SetView::Selection, SetView::Top]
        );
        run(&mut app, WorkbenchAction::OpenRecording);
        let dialogs: Vec<FileRequest> = drain::<OpenDialog>(&mut app)
            .into_iter()
            .map(|d| d.0)
            .collect();
        assert_eq!(dialogs, [FileRequest::OpenRecording]);
        run(&mut app, WorkbenchAction::Quit);
        assert_eq!(drain::<AppExit>(&mut app), [AppExit::Success]);
    }
}
