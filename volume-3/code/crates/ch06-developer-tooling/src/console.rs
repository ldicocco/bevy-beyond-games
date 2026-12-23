//! The console: typed commands with `bevy_console`, parsed with `clap`.
//!
//! Each command is a struct. Its doc comments are the help text, its fields
//! the arguments. The commands that change the cell turn into
//! `CommandRequest`s for Chapter 5's command layer; `kpi` is a query and
//! answers directly. `parse_line` gives other front ends (the remote
//! methods) the same grammar.

use std::io;
use std::sync::{Arc, Mutex};

use bevy::log::BoxedLayer;
use bevy::log::tracing_subscriber::{self, EnvFilter, Layer};
use bevy::prelude::*;
use bevy_console::{
    AddConsoleCommand, Command, ConsoleCommand, ConsoleConfiguration, ConsoleOpen,
    ConsolePlugin, ConsoleSet, NamedCommand, PrintConsoleLine, reply,
};
use bevy_egui::{EguiContexts, EguiPrimaryContextPass, egui};
use clap::Parser;

use crate::cell::{Belt, CellClock, Kpis, Station, StationStatus};
use crate::command::{CellCommand, CommandRequest, CommandSystems, RunControl, Via};

// ANCHOR: speed_command
/// Run the cell at FACTOR times real time (0.25 to 8)
#[derive(Parser, ConsoleCommand)]
#[command(name = "speed")]
pub struct SpeedCommand {
    /// Multiple of real time
    factor: f32,
}

impl From<SpeedCommand> for CellCommand {
    fn from(command: SpeedCommand) -> Self {
        CellCommand::Speed(command.factor)
    }
}
// ANCHOR_END: speed_command

// ANCHOR: fail_command
/// Take a station out of service, as if it had failed
#[derive(Parser, ConsoleCommand)]
#[command(name = "fail")]
pub struct FailCommand {
    /// press, oven or packer
    station: String,
    /// Simulated seconds out of service
    #[arg(long = "for", value_name = "SECONDS", default_value_t = 60.0)]
    seconds: f32,
}

impl From<FailCommand> for CellCommand {
    fn from(command: FailCommand) -> Self {
        CellCommand::Fail {
            station: command.station,
            seconds: command.seconds,
        }
    }
}
// ANCHOR_END: fail_command

/// Pause the cell
#[derive(Parser, ConsoleCommand)]
#[command(name = "pause")]
pub struct PauseCommand;

impl From<PauseCommand> for CellCommand {
    fn from(_: PauseCommand) -> Self {
        CellCommand::Pause
    }
}

/// Resume the cell
#[derive(Parser, ConsoleCommand)]
#[command(name = "resume")]
pub struct ResumeCommand;

impl From<ResumeCommand> for CellCommand {
    fn from(_: ResumeCommand) -> Self {
        CellCommand::Resume
    }
}

/// Restart the random stream from SEED
#[derive(Parser, ConsoleCommand)]
#[command(name = "seed")]
pub struct SeedCommand {
    seed: u64,
}

impl From<SeedCommand> for CellCommand {
    fn from(command: SeedCommand) -> Self {
        CellCommand::Seed(command.seed)
    }
}

/// Print the KPIs and the state of every station
#[derive(Parser, ConsoleCommand)]
#[command(name = "kpi")]
pub struct KpiCommand;

// ANCHOR: forward
/// One system for every command that changes the cell: parse, then hand
/// the command to the command layer, which reports the outcome in the log.
fn forward<T: Command + Into<CellCommand>>(
    mut console: ConsoleCommand<T>,
    mut requests: MessageWriter<CommandRequest>,
) {
    // `None`: not this command. `Some(Err(..))`: the parameter has already
    // printed clap's message, with the usage, to the console.
    if let Some(Ok(command)) = console.take() {
        requests.write(CommandRequest {
            command: command.into(),
            via: Via::Console,
        });
    }
}
// ANCHOR_END: forward

// ANCHOR: kpi
/// A query changes nothing, so it answers in the console directly.
fn kpi_command(
    mut kpi: ConsoleCommand<KpiCommand>,
    clock: Res<CellClock>,
    kpis: Res<Kpis>,
    run: Res<RunControl>,
    stations: Query<(&Station, &StationStatus)>,
    belts: Query<&Belt>,
) {
    let Some(Ok(_)) = kpi.take() else {
        return;
    };
    let state = if run.paused { "paused" } else { "running" };
    reply!(
        kpi,
        "t {:.0} s, {state} at {}x: {} shipped, {:.1}/h, wip {}",
        clock.now_s,
        run.speed,
        kpis.parts_out,
        kpis.per_hour,
        kpis.wip
    );
    let mut rows: Vec<_> = stations.iter().collect();
    rows.sort_by_key(|(station, _)| station.index);
    for (station, status) in rows {
        let utilization = status.busy_s / clock.now_s.max(1.0) * 100.0;
        reply!(
            kpi,
            "  {:<7} {:<8} {:>4} parts  {:>3.0} % busy",
            station.name,
            status.label(clock.now_s),
            status.parts_done,
            utilization
        );
    }
    for belt in &belts {
        reply!(
            kpi,
            "  {:<7} {}/{} parts",
            belt.name,
            belt.parts.len(),
            belt.capacity
        );
    }
}
// ANCHOR_END: kpi

// ANCHOR: plugin
pub struct CellConsolePlugin;

impl Plugin for CellConsolePlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(ConsoleConfiguration {
            // The backquote key, left of 1 on a US keyboard, opens it.
            keys: vec![KeyCode::Backquote],
            left_pos: 24.0,
            top_pos: 290.0,
            width: 820.0,
            height: 400.0,
            ..default()
        })
        .add_plugins(ConsolePlugin)
        .add_console_command::<PauseCommand, _>(forward::<PauseCommand>)
        .add_console_command::<ResumeCommand, _>(forward::<ResumeCommand>)
        .add_console_command::<SpeedCommand, _>(forward::<SpeedCommand>)
        .add_console_command::<FailCommand, _>(forward::<FailCommand>)
        .add_console_command::<SeedCommand, _>(forward::<SeedCommand>)
        .add_console_command::<KpiCommand, _>(kpi_command)
        // The crate orders its sets only in the egui pass; the command
        // systems and the log output run in `Update`, where nothing orders
        // them. The command layer goes between the two.
        .configure_sets(
            Update,
            (
                ConsoleSet::Commands.before(CommandSystems),
                ConsoleSet::PostCommands.after(CommandSystems),
            ),
        )
        .add_systems(
            EguiPrimaryContextPass,
            keep_console_focus.after(ConsoleSet::ConsoleUI),
        );
    }
}
// ANCHOR_END: plugin

// ANCHOR: keep_focus
/// egui ends a single-line text field's input on Enter by taking the
/// keyboard focus away, and the console never asks for it back: the next
/// keys would reach the application's shortcuts. So after Enter in the
/// console, its field gets the focus again.
fn keep_console_focus(
    mut contexts: EguiContexts,
    open: Res<ConsoleOpen>,
    mut field: Local<Option<egui::Id>>,
) -> Result {
    let ctx = contexts.ctx_mut()?;
    if !open.open {
        *field = None;
        return Ok(());
    }
    match ctx.memory(egui::Memory::focused) {
        // While the user types, the focused widget is the console's field.
        Some(id) => *field = Some(id),
        None if ctx.input(|input| input.key_pressed(egui::Key::Enter)) => {
            if let Some(id) = *field {
                ctx.memory_mut(|memory| memory.request_focus(id));
            }
        }
        None => {}
    }
    Ok(())
}
// ANCHOR_END: keep_focus

// ANCHOR: log_layer
/// The console's share of the log: warnings and errors from everywhere,
/// and every command from the audit log, whoever sent it. Passed to
/// `LogPlugin::custom_layer`.
///
/// `bevy_console::make_filtered_layer` does the same, but its buffer keeps
/// its write position when it is emptied, so every captured line starts
/// with as many NUL bytes as the log has written before it. This layer
/// writes into a buffer of its own, without timestamps.
pub fn console_log_layer(app: &mut App) -> Option<BoxedLayer> {
    let buffer = CapturedLog::default();
    app.insert_resource(buffer.clone())
        .add_systems(Update, flush_captured_log.in_set(ConsoleSet::PostCommands));
    let layer = tracing_subscriber::fmt::Layer::new()
        .without_time()
        .with_target(false)
        .with_writer(move || buffer.clone())
        .with_filter(EnvFilter::new("warn,audit=info"));
    Some(Box::new(layer))
}

/// Formatted log text, shared by the log layer and the ECS.
#[derive(Resource, Clone, Default)]
struct CapturedLog(Arc<Mutex<Vec<u8>>>);

impl io::Write for CapturedLog {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0
            .lock()
            .map_err(|_| io::Error::other("poisoned"))?
            .extend(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// Moves complete lines from the buffer to the console.
fn flush_captured_log(
    log: Res<CapturedLog>,
    mut lines: MessageWriter<PrintConsoleLine>,
) {
    let Ok(mut buffer) = log.0.lock() else {
        return;
    };
    let Some(end) = buffer.iter().rposition(|&b| b == b'\n') else {
        return;
    };
    let complete: Vec<u8> = buffer.drain(..=end).collect();
    for line in String::from_utf8_lossy(&complete).lines() {
        lines.write(PrintConsoleLine::new(line.to_string()));
    }
}
// ANCHOR_END: log_layer

// ANCHOR: parse_line
/// Parses a console line into a command, with the console's own grammar
/// and error messages: what the remote method `cell.command` accepts.
pub fn parse_line(line: &str) -> Result<CellCommand, String> {
    type Parse = fn(&[String]) -> Result<CellCommand, String>;
    let parsers: [(&str, Parse); 5] = [
        (PauseCommand::name(), parse::<PauseCommand>),
        (ResumeCommand::name(), parse::<ResumeCommand>),
        (SpeedCommand::name(), parse::<SpeedCommand>),
        (FailCommand::name(), parse::<FailCommand>),
        (SeedCommand::name(), parse::<SeedCommand>),
    ];
    let words = shlex::split(line).ok_or("unbalanced quotes")?;
    let Some((name, args)) = words.split_first() else {
        return Err("empty command line".into());
    };
    let Some((_, parse)) = parsers.iter().find(|(known, _)| known == name) else {
        let known: Vec<&str> = parsers.iter().map(|(known, _)| *known).collect();
        return Err(format!(
            "unknown command `{name}`; known: {}",
            known.join(", ")
        ));
    };
    parse(args)
}

/// What `ConsoleCommand` does with a line, without the console.
fn parse<T: Command + Into<CellCommand>>(
    args: &[String],
) -> Result<CellCommand, String> {
    let matches = T::command()
        .no_binary_name(true)
        .try_get_matches_from(args)
        .map_err(|error| error.to_string())?;
    T::from_arg_matches(&matches)
        .map(Into::into)
        .map_err(|error| error.to_string())
}
// ANCHOR_END: parse_line

#[cfg(test)]
mod tests {
    use std::io::Write;

    use bevy::ecs::system::RunSystemOnce;

    use super::*;

    /// Writes `bytes` into the captured log, flushes it once, and returns
    /// the console lines and what stayed in the buffer.
    fn flush_after(world: &mut World, bytes: &[u8]) -> (Vec<String>, Vec<u8>) {
        let mut log = world.resource::<CapturedLog>().clone();
        log.write_all(bytes).unwrap();
        world.run_system_once(flush_captured_log).unwrap();
        let mut messages = world.resource_mut::<Messages<PrintConsoleLine>>();
        let lines = messages.drain().map(|message| message.line).collect();
        let rest = log.0.lock().unwrap().clone();
        (lines, rest)
    }

    #[test]
    fn only_complete_lines_reach_the_console() {
        let mut world = World::new();
        world.init_resource::<CapturedLog>();
        world.init_resource::<Messages<PrintConsoleLine>>();
        // A line and a half: the half waits for its end.
        let (lines, rest) = flush_after(&mut world, b"WARN one\nINFO tw");
        assert_eq!(
            (lines, rest),
            (vec!["WARN one".to_string()], b"INFO tw".to_vec())
        );
        let (lines, rest) = flush_after(&mut world, b"o\nERROR three\n");
        assert_eq!(lines, ["INFO two", "ERROR three"]);
        assert!(rest.is_empty());
        // Nothing complete, nothing sent.
        let (lines, rest) = flush_after(&mut world, b"par");
        assert!(lines.is_empty());
        assert_eq!(rest, b"par");
    }
}
