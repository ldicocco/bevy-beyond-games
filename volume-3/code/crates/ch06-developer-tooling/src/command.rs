//! The commands of the cell: what anyone can ask for, whoever asks.
//!
//! This is Chapter 5's command layer, with arguments. Shortcuts and the
//! console send a `CommandRequest` message; remote methods, which run
//! between frames with the world to themselves, call `CellControl::execute`
//! directly and return its reply. Both paths end in the same function, and
//! every command is written to the audit log.

use std::fmt;

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;

use crate::cell::{CellClock, CellRng, Station, StationStatus, reseed};

// ANCHOR: command
/// Everything the cell can be asked to do. Queries (the KPIs, the state of
/// a station) are not commands: they change nothing.
#[derive(Clone, Debug, PartialEq)]
pub enum CellCommand {
    Pause,
    Resume,
    /// Run at this multiple of real time.
    Speed(f32),
    /// Take a station out of service for a while, as if it had failed.
    Fail {
        station: String,
        seconds: f32,
    },
    /// Restart the random stream from this seed.
    Seed(u64),
}

/// Who asked. The command does not depend on it; the audit log shows it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Via {
    Shortcut,
    Console,
    Remote,
    Script,
}

/// A request to run a command, from any front end.
#[derive(Message, Clone, Debug, PartialEq)]
pub struct CommandRequest {
    pub command: CellCommand,
    pub via: Via,
}
// ANCHOR_END: command

// ANCHOR: display
/// A command prints as the console line that runs it, so the audit log is
/// also a script that repeats a session.
impl fmt::Display for CellCommand {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            CellCommand::Pause => write!(f, "pause"),
            CellCommand::Resume => write!(f, "resume"),
            CellCommand::Speed(factor) => write!(f, "speed {factor}"),
            CellCommand::Fail { station, seconds } => {
                write!(f, "fail {station} --for {seconds}")
            }
            CellCommand::Seed(seed) => write!(f, "seed {seed}"),
        }
    }
}
// ANCHOR_END: display

impl fmt::Display for Via {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let name = match self {
            Self::Shortcut => "shortcut",
            Self::Console => "console",
            Self::Remote => "remote",
            Self::Script => "script",
        };
        f.write_str(name)
    }
}

/// Whether the cell runs, and how fast. Commands change this; one system
/// mirrors it into Bevy's virtual clock, which drives `FixedUpdate`.
#[derive(Resource, Reflect, Clone, Copy, Debug, PartialEq)]
#[reflect(Resource)]
#[type_path = "cell"]
pub struct RunControl {
    pub paused: bool,
    pub speed: f32,
}

impl Default for RunControl {
    fn default() -> Self {
        Self {
            paused: false,
            speed: 1.0,
        }
    }
}

/// The slowest and the fastest speed. At 60 frames per second, eight
/// times real time is a virtual step of 133 ms, well below the 250 ms that
/// `Time<Virtual>` allows by default (Volume 1, Chapter 9).
pub const SPEED_RANGE: std::ops::RangeInclusive<f32> = 0.25..=8.0;

/// Every command that ran, oldest first, with who asked and whether it
/// succeeded: what a session changed, in the order it changed it.
#[derive(Resource, Default, Debug)]
pub struct CommandLog(pub Vec<LoggedCommand>);

#[derive(Clone, Debug, PartialEq)]
pub struct LoggedCommand {
    pub at_s: f64,
    pub via: Via,
    pub command: CellCommand,
    pub ok: bool,
}

// ANCHOR: control
/// Everything a command may change, borrowed for one system run.
#[derive(SystemParam)]
pub struct CellControl<'w, 's> {
    run: ResMut<'w, RunControl>,
    rng: ResMut<'w, CellRng>,
    clock: Res<'w, CellClock>,
    stations: Query<'w, 's, (&'static Station, &'static mut StationStatus)>,
    log: ResMut<'w, CommandLog>,
}

impl CellControl<'_, '_> {
    /// Carries out a command, records it, and says what happened.
    pub fn execute(
        &mut self,
        command: &CellCommand,
        via: Via,
    ) -> Result<String, String> {
        let result = self.apply(command);
        self.log.0.push(LoggedCommand {
            at_s: self.clock.now_s,
            via,
            command: command.clone(),
            ok: result.is_ok(),
        });
        match &result {
            Ok(reply) => info!(target: "audit", "{via}: {command} -> {reply}"),
            Err(error) => warn!(target: "audit", "{via}: {command} -> {error}"),
        }
        result
    }
}
// ANCHOR_END: control

impl CellControl<'_, '_> {
    // ANCHOR: apply
    fn apply(&mut self, command: &CellCommand) -> Result<String, String> {
        match command {
            CellCommand::Pause => self.run.paused = true,
            CellCommand::Resume => self.run.paused = false,
            CellCommand::Speed(factor) => {
                if !SPEED_RANGE.contains(factor) {
                    return Err(format!(
                        "speed must be between {} and {}, not {factor}",
                        SPEED_RANGE.start(),
                        SPEED_RANGE.end()
                    ));
                }
                self.run.speed = *factor;
            }
            CellCommand::Fail { station, seconds } => {
                let now = self.clock.now_s;
                let Some((_, mut status)) =
                    self.stations.iter_mut().find(|(s, _)| s.name == *station)
                else {
                    return Err(format!("no station named `{station}`"));
                };
                status.down_until_s = Some(now + f64::from(*seconds));
                return Ok(format!("{station} down for {seconds} s"));
            }
            CellCommand::Seed(seed) => {
                reseed(&mut self.rng, *seed);
                return Ok(format!("random stream restarted from {seed}"));
            }
        }
        Ok(self.run_state())
    }
    // ANCHOR_END: apply

    fn run_state(&self) -> String {
        if self.run.paused {
            format!("paused, speed {}x", self.run.speed)
        } else {
            format!("running at {}x", self.run.speed)
        }
    }
}

/// The systems that carry out requests, in `Update`. Front ends that send
/// requests in `Update` run before this set, so that a request is carried
/// out in the frame it was made.
#[derive(SystemSet, Clone, Debug, PartialEq, Eq, Hash)]
pub struct CommandSystems;

pub struct CommandPlugin;

impl Plugin for CommandPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<CommandRequest>()
            .init_resource::<RunControl>()
            .init_resource::<CommandLog>()
            .add_systems(
                Update,
                (execute_requests, apply_run_control)
                    .chain()
                    .in_set(CommandSystems),
            );
    }
}

fn execute_requests(
    mut requests: MessageReader<CommandRequest>,
    mut cell: CellControl,
) {
    for request in requests.read() {
        // The audit log reports the outcome; who asked reads it there.
        let _ = cell.execute(&request.command, request.via);
    }
}

/// The run control as data, the clock as its mirror (Chapter 5): written
/// only when it differs, so that `Time<Virtual>` does not look changed in
/// every frame.
fn apply_run_control(run: Res<RunControl>, mut time: ResMut<Time<Virtual>>) {
    if !run.is_changed() {
        return;
    }
    if run.paused != time.is_paused() {
        if run.paused {
            time.pause();
        } else {
            time.unpause();
        }
    }
    if time.relative_speed() != run.speed {
        time.set_relative_speed(run.speed);
    }
}
