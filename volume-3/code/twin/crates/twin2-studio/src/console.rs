//! The console (Chapter 6), for developer builds: `bevy_console` with the
//! command lines of `lines`. A command goes to the desk like a shortcut's,
//! and the console prints what came of it; `kpi` is a query and answers
//! at once. The backquote key opens it.

use std::collections::HashSet;

use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, save_to_disk};
use bevy_console::{
    AddConsoleCommand, Command, ConsoleCommand, ConsoleConfiguration, ConsolePlugin,
    ConsoleSet, PrintConsoleLine,
};
use twin2_commands::prelude::*;

use crate::lines::*;

// ANCHOR: plugin
pub struct TwinConsolePlugin;

impl Plugin for TwinConsolePlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(ConsoleConfiguration {
            keys: vec![KeyCode::Backquote],
            left_pos: 40.0,
            top_pos: 120.0,
            width: 860.0,
            height: 380.0,
            ..default()
        })
        .add_plugins(ConsolePlugin)
        .add_console_command::<PauseLine, _>(forward::<PauseLine>)
        .add_console_command::<ResumeLine, _>(forward::<ResumeLine>)
        .add_console_command::<SpeedLine, _>(forward::<SpeedLine>)
        .add_console_command::<AckLine, _>(forward::<AckLine>)
        .add_console_command::<CycleLine, _>(forward::<CycleLine>)
        .add_console_command::<SaveLine, _>(forward::<SaveLine>)
        .add_console_command::<LoadLine, _>(forward::<LoadLine>)
        .add_console_command::<RestartLine, _>(forward::<RestartLine>)
        .add_console_command::<TakeLine, _>(forward::<TakeLine>)
        .add_console_command::<ReleaseLine, _>(forward::<ReleaseLine>)
        .add_console_command::<KpiLine, _>(kpi)
        .add_console_command::<StillLine, _>(still)
        // The console's commands before the desk sends, its output after
        // the desk settles (Chapter 6's ordering, with this layer's sets).
        .configure_sets(
            Update,
            (
                ConsoleSet::Commands.before(CommandSystems::Send),
                ConsoleSet::PostCommands.after(CommandSystems::Settle),
            ),
        )
        .add_systems(Update, print_outcomes.in_set(ConsoleSet::PostCommands));
    }
}
// ANCHOR_END: plugin

// ANCHOR: forward
/// Every command that changes the twin: parse, find its stations, issue.
fn forward<T: Command + Into<Named>>(
    mut console: ConsoleCommand<T>,
    mut commands: Commands,
) {
    if let Some(Ok(line)) = console.take() {
        let named = line.into();
        commands.queue(move |world: &mut World| match resolve(named, world) {
            Ok(command) => {
                world.write_message(Issue(command));
            }
            Err(error) => {
                world.write_message(PrintConsoleLine::new(error));
            }
        });
    }
}
// ANCHOR_END: forward

fn kpi(mut console: ConsoleCommand<KpiLine>, mut commands: Commands) {
    if let Some(Ok(_)) = console.take() {
        commands.queue(|world: &mut World| {
            for line in kpi_lines(world) {
                world.write_message(PrintConsoleLine::new(line));
            }
        });
    }
}

// ANCHOR: still
/// A still of the window, as it is drawn (Chapter 13). The path-traced
/// still of Chapter 13's photo mode needs Solari's plugins beside the
/// twin's forward camera, which Bevy 0.20 does not allow (Chapter 13's
/// pitfalls): it is not built.
fn still(
    mut console: ConsoleCommand<StillLine>,
    time: Res<Time<Real>>,
    mut commands: Commands,
) {
    if let Some(Ok(StillLine { file })) = console.take() {
        let path =
            file.unwrap_or_else(|| format!("still-{:.0}.png", time.elapsed_secs()));
        commands
            .spawn(Screenshot::primary_window())
            .observe(save_to_disk(path.clone()));
        console.reply(format!("saving {path}"));
    }
}
// ANCHOR_END: still

/// Prints every command the desk settled since the last frame: the
/// console's own, and those of the shortcuts and menus.
fn print_outcomes(
    desk: Res<Desk>,
    mut printed: Local<HashSet<u32>>,
    mut lines: MessageWriter<PrintConsoleLine>,
) {
    for entry in &desk.entries {
        if printed.contains(&entry.id) {
            continue;
        }
        let text = match &entry.state {
            DeskState::Pending => continue,
            DeskState::Applied { .. } => format!("{}: applied", entry.command),
            DeskState::Rejected { reason } => {
                format!("{}: rejected, {reason}", entry.command)
            }
        };
        printed.insert(entry.id);
        lines.write(PrintConsoleLine::new(text));
    }
}
