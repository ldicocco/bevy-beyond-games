//! Command lines: the console's grammar (Chapter 6), which BRP's
//! `twin/command` accepts too. Each command is a struct parsed by `clap`,
//! whose doc comments are the help text. A line names stations by name;
//! `resolve` finds them, so that the command the desk sends names entities,
//! like every other `TwinCommand`.

use bevy::prelude::*;
#[cfg(feature = "dev-tools")]
use bevy_console::ConsoleCommand;
use clap::{CommandFactory, FromArgMatches, Parser};
use twin2_commands::prelude::TwinCommand;
use twin2_core::prelude::*;

// ANCHOR: named
/// A command as a line says it: stations by name.
#[derive(Clone, Debug, PartialEq)]
pub enum Named {
    Command(TwinCommand),
    Acknowledge(String),
    CycleTime(String, f32),
}

/// Finds the stations a line names.
pub fn resolve(named: Named, world: &mut World) -> Result<TwinCommand, String> {
    let mut find = |name: &str| {
        let mut stations = world.query_filtered::<(Entity, &Name), With<Station>>();
        stations
            .iter(world)
            .find(|(_, n)| n.as_str().eq_ignore_ascii_case(name))
            .map(|(e, _)| e)
            .ok_or_else(|| format!("no station named `{name}`"))
    };
    Ok(match named {
        Named::Command(command) => command,
        Named::Acknowledge(name) => TwinCommand::Acknowledge {
            station: find(&name)?,
        },
        Named::CycleTime(name, seconds) => TwinCommand::SetCycleTime {
            station: find(&name)?,
            seconds,
        },
    })
}
// ANCHOR_END: named

// ANCHOR: speed
/// Run the line at FACTOR times real time
#[derive(Parser)]
#[cfg_attr(feature = "dev-tools", derive(ConsoleCommand))]
#[command(name = "speed")]
pub struct SpeedLine {
    /// Simulated seconds per real second (0.1 to 1200)
    factor: f64,
}

impl From<SpeedLine> for Named {
    fn from(line: SpeedLine) -> Self {
        Named::Command(TwinCommand::SetSpeed(line.factor))
    }
}
// ANCHOR_END: speed

/// Pause the line
#[derive(Parser)]
#[cfg_attr(feature = "dev-tools", derive(ConsoleCommand))]
#[command(name = "pause")]
pub struct PauseLine;

impl From<PauseLine> for Named {
    fn from(_: PauseLine) -> Self {
        Named::Command(TwinCommand::Pause)
    }
}

/// Resume the line
#[derive(Parser)]
#[cfg_attr(feature = "dev-tools", derive(ConsoleCommand))]
#[command(name = "resume")]
pub struct ResumeLine;

impl From<ResumeLine> for Named {
    fn from(_: ResumeLine) -> Self {
        Named::Command(TwinCommand::Resume)
    }
}

/// Acknowledge a station's alarm
#[derive(Parser)]
#[cfg_attr(feature = "dev-tools", derive(ConsoleCommand))]
#[command(name = "ack")]
pub struct AckLine {
    /// The station, by name
    station: String,
}

impl From<AckLine> for Named {
    fn from(line: AckLine) -> Self {
        Named::Acknowledge(line.station)
    }
}

/// Set a station's mean cycle time
#[derive(Parser)]
#[cfg_attr(feature = "dev-tools", derive(ConsoleCommand))]
#[command(name = "cycle")]
pub struct CycleLine {
    /// The station, by name
    station: String,
    /// Seconds (1 to 3600)
    seconds: f32,
}

impl From<CycleLine> for Named {
    fn from(line: CycleLine) -> Self {
        Named::CycleTime(line.station, line.seconds)
    }
}

/// Save the twin's state as a scenario
#[derive(Parser)]
#[cfg_attr(feature = "dev-tools", derive(ConsoleCommand))]
#[command(name = "save")]
pub struct SaveLine {
    /// The scenario's name; without one, the twin chooses
    name: Option<String>,
}

impl From<SaveLine> for Named {
    fn from(line: SaveLine) -> Self {
        Named::Command(TwinCommand::SaveScenario {
            name: line.name.unwrap_or_default(),
        })
    }
}

/// Load a scenario
#[derive(Parser)]
#[cfg_attr(feature = "dev-tools", derive(ConsoleCommand))]
#[command(name = "load")]
pub struct LoadLine {
    /// The scenario's name; without one, the newest
    name: Option<String>,
}

impl From<LoadLine> for Named {
    fn from(line: LoadLine) -> Self {
        Named::Command(TwinCommand::LoadScenario {
            name: line.name.unwrap_or_default(),
        })
    }
}

/// Start a new run of the line
#[derive(Parser)]
#[cfg_attr(feature = "dev-tools", derive(ConsoleCommand))]
#[command(name = "restart")]
pub struct RestartLine {
    /// The new run's seed; without one, the same
    #[arg(long)]
    seed: Option<u64>,
}

impl From<RestartLine> for Named {
    fn from(line: RestartLine) -> Self {
        Named::Command(TwinCommand::Restart { seed: line.seed })
    }
}

/// Take control of the line
#[derive(Parser)]
#[cfg_attr(feature = "dev-tools", derive(ConsoleCommand))]
#[command(name = "take")]
pub struct TakeLine;

impl From<TakeLine> for Named {
    fn from(_: TakeLine) -> Self {
        Named::Command(TwinCommand::TakeControl)
    }
}

/// Release control of the line
#[derive(Parser)]
#[cfg_attr(feature = "dev-tools", derive(ConsoleCommand))]
#[command(name = "release")]
pub struct ReleaseLine;

impl From<ReleaseLine> for Named {
    fn from(_: ReleaseLine) -> Self {
        Named::Command(TwinCommand::ReleaseControl)
    }
}

/// Save the window as an image (the 3D view as it is drawn)
#[derive(Parser)]
#[cfg_attr(feature = "dev-tools", derive(ConsoleCommand))]
#[command(name = "still")]
pub struct StillLine {
    /// The image file; without one, `still-<seconds>.png`
    pub file: Option<String>,
}

/// Print the line's KPIs and every station's state
#[derive(Parser)]
#[cfg_attr(feature = "dev-tools", derive(ConsoleCommand))]
#[command(name = "kpi")]
pub struct KpiLine;

// ANCHOR: parse_line
type Parse = fn(&[String]) -> Result<Named, String>;

/// The commands a line may run, by name.
const PARSERS: [(&str, Parse); 10] = [
    ("pause", parse::<PauseLine>),
    ("resume", parse::<ResumeLine>),
    ("speed", parse::<SpeedLine>),
    ("ack", parse::<AckLine>),
    ("cycle", parse::<CycleLine>),
    ("save", parse::<SaveLine>),
    ("load", parse::<LoadLine>),
    ("restart", parse::<RestartLine>),
    ("take", parse::<TakeLine>),
    ("release", parse::<ReleaseLine>),
];

/// Parses a line with the console's grammar and error messages.
pub fn parse_line(line: &str) -> Result<Named, String> {
    let words = shlex::split(line).ok_or("unbalanced quotes")?;
    let Some((name, args)) = words.split_first() else {
        return Err("empty command line".into());
    };
    let Some((_, parse)) = PARSERS.iter().find(|(known, _)| known == name) else {
        let known: Vec<&str> = PARSERS.iter().map(|(known, _)| *known).collect();
        return Err(format!(
            "unknown command `{name}`; known: {}",
            known.join(", ")
        ));
    };
    parse(args)
}

fn parse<T: CommandFactory + FromArgMatches + Into<Named>>(
    args: &[String],
) -> Result<Named, String> {
    let matches = T::command()
        .no_binary_name(true)
        .try_get_matches_from(args)
        .map_err(|error| error.to_string())?;
    T::from_arg_matches(&matches)
        .map(Into::into)
        .map_err(|error| error.to_string())
}
// ANCHOR_END: parse_line

/// The line's KPIs and every station, as the console's `kpi` and BRP's
/// `twin/status` report them.
pub fn kpi_lines(world: &mut World) -> Vec<String> {
    let mut lines =
        world.query::<(&RunState, &SimSpeed, &LineKpis, &SimClock, &LineRun)>();
    let Some((run, speed, kpis, clock, line_run)) = lines.iter(world).next() else {
        return vec!["the line is not ready".into()];
    };
    let mut out = vec![format!(
        "{:.2} h, {run:?} at {}x: {} good, {:.1}/h, WIP {}, OEE {:.1} %",
        (clock.now_s - line_run.started_at_s) / 3600.0,
        speed.0,
        kpis.completed,
        kpis.throughput_per_hour,
        kpis.wip,
        100.0 * kpis.line_oee
    )];
    let mut stations =
        world.query::<(&Station, &Name, &StationStatus, &StationStats)>();
    let mut rows: Vec<_> = stations.iter(world).collect();
    rows.sort_by_key(|(station, ..)| station.index);
    for (_, name, status, stats) in rows {
        out.push(format!(
            "  {:<8} {:<12} {:>5} good  {:>5.1} % busy  {} failures",
            name.as_str(),
            format!("{status:?}"),
            stats.good,
            100.0 * stats.utilization(),
            stats.failures
        ));
    }
    out
}
