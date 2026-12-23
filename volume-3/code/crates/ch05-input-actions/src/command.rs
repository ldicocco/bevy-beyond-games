//! The commands of the cell tool: what a user can ask for, whoever asks.
//!
//! Shortcuts, menus, scripts and tests all send the same `CommandRequest`
//! message, and ordinary systems carry it out. Nothing here knows about
//! keys: the input crates are adapters in front of this module.

use std::time::Duration;

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use ch02_workbench::cell::{
    Alarms, DeviceClock, Quantity, Reading, SAMPLE_S, Selected, Sensor, Sensors,
    Station, StationState,
};
use ch02_workbench::scene::Orbit;

use crate::shortcuts::Chord;

// ANCHOR: command
/// Everything the cell tool can do on request. The variants say what the
/// user wants, not which key they pressed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Reflect)]
pub enum CellCommand {
    TogglePause,
    /// One sample period of device time, also while paused.
    Step,
    Faster,
    Slower,
    /// Acknowledges the oldest alarm nobody has acknowledged yet.
    Acknowledge,
    FrameSelection,
    TopView,
    SideView,
    ResetView,
    SelectNext,
    SelectPrevious,
    /// Copies the station table as tab-separated text.
    CopyRows,
    SaveAlarms,
    SaveAlarmsAs,
    OpenRecording,
    ShowShortcuts,
    Quit,
    /// Dialogs: confirm or cancel what the dialog asks.
    Confirm,
    Cancel,
}
// ANCHOR_END: command

// ANCHOR: request
/// Who asked. The command does not depend on it; the log shows it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Via {
    Shortcut(Chord),
    Menu,
    Script,
}

/// A request to run a command, from any front end.
#[derive(Message, Clone, Copy, Debug, PartialEq, Eq)]
pub struct CommandRequest {
    pub command: CellCommand,
    pub via: Via,
}
// ANCHOR_END: request

impl CellCommand {
    /// A short name, for the log and the trial.
    pub fn label(self) -> &'static str {
        match self {
            Self::TogglePause => "Pause",
            Self::Step => "Step",
            Self::Faster => "Faster",
            Self::Slower => "Slower",
            Self::Acknowledge => "Acknowledge",
            Self::FrameSelection => "Frame",
            Self::TopView => "Top view",
            Self::SideView => "Side view",
            Self::ResetView => "Reset view",
            Self::SelectNext => "Next",
            Self::SelectPrevious => "Previous",
            Self::CopyRows => "Copy",
            Self::SaveAlarms => "Save",
            Self::SaveAlarmsAs => "Save as",
            Self::OpenRecording => "Open",
            Self::ShowShortcuts => "Shortcuts",
            Self::Quit => "Quit",
            Self::Confirm => "Confirm",
            Self::Cancel => "Cancel",
        }
    }
}

// ANCHOR: run_control
/// Whether the cell runs, and how fast. Commands change this; one system
/// mirrors it into Bevy's virtual clock, which drives `FixedUpdate`. In the
/// twin, the same data is `RunState` on the line entity (Volume 2, Chapter 1).
#[derive(Resource, Clone, Copy, Debug, PartialEq)]
pub struct RunControl {
    pub paused: bool,
    /// An index into `SPEEDS`.
    pub speed: usize,
}

pub const SPEEDS: [f32; 6] = [0.25, 0.5, 1.0, 2.0, 4.0, 8.0];

impl Default for RunControl {
    fn default() -> Self {
        Self {
            paused: false,
            speed: 2,
        }
    }
}

impl RunControl {
    pub fn factor(&self) -> f32 {
        SPEEDS[self.speed]
    }
}
// ANCHOR_END: run_control

/// Alarms by their index in `Alarms`, which only grows.
#[derive(Resource, Default)]
pub struct Acknowledged(pub Vec<usize>);

/// Text a command copied; the window's clipboard takes it from here.
#[derive(Resource, Default)]
pub struct Clipboard(pub Option<String>);

/// What ran, newest last, for the log view and the tests.
#[derive(Resource, Default)]
pub struct CommandLog(pub Vec<(f64, CommandRequest)>);

/// The systems that carry out commands, in `Update`. Front ends that send
/// requests in `Update` run before this set, so a request is carried out in
/// the frame it was made.
#[derive(SystemSet, Clone, Debug, PartialEq, Eq, Hash)]
pub struct CommandSystems;

pub struct CommandPlugin;

impl Plugin for CommandPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<CommandRequest>()
            .init_resource::<RunControl>()
            .init_resource::<Acknowledged>()
            .init_resource::<Clipboard>()
            .init_resource::<CommandLog>()
            .add_systems(
                Update,
                (
                    (run_commands, apply_run_control).chain(),
                    cell_commands,
                    log_commands,
                )
                    .in_set(CommandSystems),
            );
    }
}

// ANCHOR: run_commands
/// Carries out the commands that change how the cell runs.
fn run_commands(
    mut requests: MessageReader<CommandRequest>,
    mut run: ResMut<RunControl>,
    mut fixed: ResMut<Time<Fixed>>,
) {
    for request in requests.read() {
        match request.command {
            CellCommand::TogglePause => run.paused.toggle(),
            CellCommand::Step => {
                // Bevy runs `FixedUpdate` until the accumulated time is
                // spent, also while the virtual clock is paused: one sample
                // period of device time, in 64 fixed steps.
                fixed.accumulate_overstep(Duration::from_secs_f64(SAMPLE_S));
            }
            CellCommand::Faster => run.speed = (run.speed + 1).min(SPEEDS.len() - 1),
            CellCommand::Slower => run.speed = run.speed.saturating_sub(1),
            _ => {}
        }
    }
}
// ANCHOR_END: run_commands

/// The cell as the commands read it: its alarms, its stations with their
/// sensors and places, and the sensors' readings.
#[derive(SystemParam)]
struct CellView<'w, 's> {
    alarms: Res<'w, Alarms>,
    stations: Query<
        'w,
        's,
        (
            Entity,
            &'static Station,
            &'static StationState,
            &'static Sensors,
            Option<&'static Transform>,
        ),
    >,
    sensors: Query<'w, 's, (&'static Sensor, &'static Reading)>,
}

/// Carries out the commands that act on the selection, the view and the
/// alarms. The file and dialog commands belong to the user interface, which
/// reads the same messages.
fn cell_commands(
    mut requests: MessageReader<CommandRequest>,
    mut selected: ResMut<Selected>,
    mut orbit: ResMut<Orbit>,
    mut acknowledged: ResMut<Acknowledged>,
    mut clipboard: ResMut<Clipboard>,
    cell: CellView,
) {
    let CellView {
        alarms,
        stations,
        sensors,
    } = cell;
    for request in requests.read() {
        match request.command {
            CellCommand::Acknowledge => {
                if let Some(index) =
                    (0..alarms.0.len()).find(|i| !acknowledged.0.contains(i))
                {
                    acknowledged.0.push(index);
                }
            }
            CellCommand::SelectNext | CellCommand::SelectPrevious => {
                let mut order: Vec<(usize, Entity)> =
                    stations.iter().map(|(e, s, ..)| (s.index, e)).collect();
                order.sort();
                let n = order.len();
                if n == 0 {
                    continue;
                }
                // With nothing selected, Next starts from the first station
                // and Previous from the last.
                let current = order.iter().position(|(_, e)| Some(*e) == selected.0);
                let forward = request.command == CellCommand::SelectNext;
                let next = match current {
                    Some(i) if forward => (i + 1) % n,
                    Some(i) => (i + n - 1) % n,
                    None if forward => 0,
                    None => n - 1,
                };
                selected.0 = Some(order[next].1);
            }
            CellCommand::FrameSelection => {
                let target = selected
                    .0
                    .and_then(|e| stations.get(e).ok())
                    .and_then(|(.., transform)| transform);
                if let Some(transform) = target {
                    orbit.target = transform.translation;
                    orbit.distance = 6.0;
                }
            }
            CellCommand::TopView => {
                orbit.yaw = 0.0;
                orbit.pitch = 1.45;
            }
            CellCommand::SideView => {
                orbit.yaw = 0.0;
                orbit.pitch = 0.05;
            }
            CellCommand::ResetView => *orbit = Orbit::default(),
            CellCommand::CopyRows => {
                clipboard.0 = Some(station_rows(&stations, &sensors));
            }
            _ => {}
        }
    }
}

fn log_commands(
    mut requests: MessageReader<CommandRequest>,
    clock: Res<DeviceClock>,
    mut log: ResMut<CommandLog>,
) {
    for request in requests.read() {
        log.0.push((clock.now_s, *request));
    }
}

/// The station table as tab-separated text, one station per row.
fn station_rows(
    stations: &Query<(
        Entity,
        &Station,
        &StationState,
        &Sensors,
        Option<&Transform>,
    )>,
    sensors: &Query<(&Sensor, &Reading)>,
) -> String {
    let mut rows: Vec<(usize, String)> = stations
        .iter()
        .map(|(_, station, state, mounted, _)| {
            let mut cells = vec![
                format!("{} {}", station.code, station.name),
                format!("{state:?}"),
            ];
            for quantity in [Quantity::Temperature, Quantity::Vibration] {
                let reading = mounted
                    .iter()
                    .filter_map(|e| sensors.get(e).ok())
                    .find(|(sensor, _)| sensor.quantity == quantity);
                if let Some((sensor, reading)) = reading {
                    cells.push(format!("{:.1} {}", reading.value, sensor.unit));
                }
            }
            (station.index, cells.join("\t"))
        })
        .collect();
    rows.sort();
    rows.into_iter().map(|(_, row)| row + "\n").collect()
}

// ANCHOR: apply_run_control
/// The run control as data, the clock as its mirror: written only when it
/// differs, so that `Time<Virtual>` does not look changed in every frame.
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
    if time.relative_speed() != run.factor() {
        time.set_relative_speed(run.factor());
    }
}
// ANCHOR_END: apply_run_control
