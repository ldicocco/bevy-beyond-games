//! A small serial production line, written to be tested (Chapter 14).
//!
//! Parts enter at the first [`Station`], are processed for the station's cycle
//! time, travel over a bounded [`Conveyor`] to the next station, and leave the
//! line as finished goods at the last station. When a conveyor is full, the
//! station in front of it is *blocked*; when a station has nothing to work on,
//! it is *starved*. Those two effects are what make even a two-station line
//! interesting (and worth testing).
//!
//! The model runs in `FixedUpdate`, so its behavior depends only on the fixed
//! timestep, never on the frame rate.

use std::collections::VecDeque;

use bevy::diagnostic::{Diagnostic, DiagnosticPath, Diagnostics, RegisterDiagnostic};
use bevy::ecs::ensure;
use bevy::prelude::*;

// ANCHOR: data
/// A work item flowing through the line.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Part {
    pub id: u64,
    /// Simulation time (seconds) at which the part entered the first station.
    pub started_at: f32,
}

/// What a station is doing right now.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum StationState {
    /// Nothing to work on.
    #[default]
    Idle,
    /// Processing `part`; `remaining` seconds of cycle time are left.
    Working { part: Part, remaining: f32 },
    /// Finished `part`, waiting for room on the output conveyor.
    Done { part: Part },
}

/// A machine with a fixed cycle time.
#[derive(Component, Debug, Default)]
#[require(StationStats)]
pub struct Station {
    pub cycle_time: f32,
    /// Conveyor feeding this station; `None` means raw material is always there.
    pub input: Option<Entity>,
    /// Conveyor receiving finished parts; `None` means the part leaves the line.
    pub output: Option<Entity>,
    pub state: StationState,
    /// Remaining downtime (maintenance, breakdown) in seconds.
    pub stopped_for: f32,
}

/// Time accounting per station, the raw material for utilization and OEE.
#[derive(Component, Debug, Default, Clone, PartialEq)]
pub struct StationStats {
    pub busy: f32,
    pub blocked: f32,
    pub starved: f32,
    pub down: f32,
    pub processed: u64,
}

/// A first-in, first-out buffer between two stations.
#[derive(Component, Debug)]
pub struct Conveyor {
    pub capacity: usize,
    pub parts: VecDeque<Part>,
}

/// Line-level counters.
#[derive(Resource, Debug, Default, Clone, PartialEq)]
pub struct LineStats {
    pub started: u64,
    pub completed: u64,
    pub total_lead_time: f32,
}

/// Input: take a station out of service for `duration` seconds.
#[derive(Message, Debug, Clone, Copy)]
pub struct Stoppage {
    pub station: Entity,
    pub duration: f32,
}

/// Written once for every part that leaves the line.
#[derive(Message, Debug, Clone, Copy, PartialEq)]
pub struct PartCompleted {
    pub part: Part,
    pub lead_time: f32,
}

/// Triggered on a conveyor at the moment it becomes full.
#[derive(EntityEvent, Debug)]
pub struct ConveyorFull {
    pub entity: Entity,
}
// ANCHOR_END: data

// ANCHOR: kpis
impl StationStats {
    /// Fraction of the observed time the station was processing a part.
    pub fn utilization(&self) -> f32 {
        let observed = self.busy + self.blocked + self.starved + self.down;
        if observed > 0.0 {
            self.busy / observed
        } else {
            0.0
        }
    }
}

impl LineStats {
    /// Finished parts per hour over `elapsed_secs` of simulated time.
    pub fn throughput_per_hour(&self, elapsed_secs: f32) -> f32 {
        if elapsed_secs > 0.0 {
            self.completed as f32 * 3600.0 / elapsed_secs
        } else {
            0.0
        }
    }

    /// Average time a part spends on the line, if any part has finished.
    pub fn mean_lead_time(&self) -> Option<f32> {
        (self.completed > 0).then(|| self.total_lead_time / self.completed as f32)
    }
}

impl Conveyor {
    /// An empty conveyor that holds at most `capacity` parts.
    pub fn new(capacity: usize) -> Self {
        Self {
            capacity,
            parts: VecDeque::with_capacity(capacity),
        }
    }

    /// No room for another part: the upstream station is blocked.
    pub fn is_full(&self) -> bool {
        self.parts.len() >= self.capacity
    }
}
// ANCHOR_END: kpis

// ANCHOR: plugin
/// The three phases of one simulation step, in this order.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub enum LineSystems {
    /// Idle stations take the next part.
    Load,
    /// Working stations advance by one timestep.
    Process,
    /// Finished parts move downstream (or leave the line).
    Unload,
}

/// Adds the line model: its resource, messages, system sets and systems.
pub struct LinePlugin;

impl Plugin for LinePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<LineStats>()
            .add_message::<Stoppage>()
            .add_message::<PartCompleted>()
            .configure_sets(
                FixedUpdate,
                (LineSystems::Load, LineSystems::Process, LineSystems::Unload).chain(),
            )
            .add_systems(Startup, validate_line)
            .add_systems(
                FixedUpdate,
                (
                    (apply_stoppages, load_parts)
                        .chain()
                        .in_set(LineSystems::Load),
                    process_parts.in_set(LineSystems::Process),
                    unload_parts.in_set(LineSystems::Unload),
                ),
            );
    }
}
// ANCHOR_END: plugin

// ANCHOR: validate
/// Startup check: every station link must point at a conveyor.
pub fn validate_line(
    stations: Query<(&Name, &Station)>,
    conveyors: Query<&Conveyor>,
) -> Result {
    for (name, station) in &stations {
        ensure!(
            station.cycle_time > 0.0,
            "station `{name}` has a non-positive cycle time"
        );
        for (role, link) in [("input", station.input), ("output", station.output)] {
            if let Some(entity) = link {
                conveyors
                    .get(entity)
                    .with_context(|| format!("station `{name}`: {role} {entity}"))?;
            }
        }
    }
    Ok(())
}
// ANCHOR_END: validate

// ANCHOR: systems
/// Turns `Stoppage` messages into downtime on the addressed station.
pub fn apply_stoppages(
    mut stoppages: MessageReader<Stoppage>,
    mut stations: Query<&mut Station>,
) -> Result {
    for stoppage in stoppages.read() {
        let mut station = stations
            .get_mut(stoppage.station)
            .context("stoppage for an entity that is not a station")?;
        station.stopped_for += stoppage.duration;
    }
    Ok(())
}

/// Idle stations pull the next part from their input (or from raw material).
pub fn load_parts(
    time: Res<Time>,
    mut stations: Query<&mut Station>,
    mut conveyors: Query<&mut Conveyor>,
    mut stats: ResMut<LineStats>,
) -> Result {
    for mut station in &mut stations {
        if station.state != StationState::Idle || station.stopped_for > 0.0 {
            continue;
        }
        let next = match station.input {
            None => {
                stats.started += 1;
                Some(Part {
                    id: stats.started,
                    started_at: time.elapsed_secs(),
                })
            }
            Some(conveyor) => conveyors.get_mut(conveyor)?.parts.pop_front(),
        };
        if let Some(part) = next {
            station.state = StationState::Working {
                part,
                remaining: station.cycle_time,
            };
        }
    }
    Ok(())
}

/// Working stations advance by one timestep; every station accounts its time.
pub fn process_parts(
    time: Res<Time>,
    mut stations: Query<(&mut Station, &mut StationStats)>,
) {
    let dt = time.delta_secs();
    for (mut station, mut stats) in &mut stations {
        if station.stopped_for > 0.0 {
            stats.down += dt;
            station.stopped_for = (station.stopped_for - dt).max(0.0);
            continue;
        }
        match station.state {
            StationState::Idle => stats.starved += dt,
            StationState::Done { .. } => stats.blocked += dt,
            StationState::Working { part, remaining } => {
                stats.busy += dt;
                let remaining = remaining - dt;
                station.state = if remaining <= 0.0 {
                    StationState::Done { part }
                } else {
                    StationState::Working { part, remaining }
                };
            }
        }
    }
}

/// Finished parts move to the output conveyor if it has room.
pub fn unload_parts(
    time: Res<Time>,
    mut commands: Commands,
    mut stations: Query<(&mut Station, &mut StationStats)>,
    mut conveyors: Query<&mut Conveyor>,
    mut completed: MessageWriter<PartCompleted>,
    mut line: ResMut<LineStats>,
) -> Result {
    for (mut station, mut stats) in &mut stations {
        let StationState::Done { part } = station.state else {
            continue;
        };
        match station.output {
            None => {
                let lead_time = time.elapsed_secs() - part.started_at;
                line.completed += 1;
                line.total_lead_time += lead_time;
                completed.write(PartCompleted { part, lead_time });
            }
            Some(entity) => {
                let mut conveyor = conveyors.get_mut(entity)?;
                if conveyor.is_full() {
                    continue; // blocked: keep the part, try again next step
                }
                conveyor.parts.push_back(part);
                if conveyor.is_full() {
                    commands.trigger(ConveyorFull { entity });
                }
            }
        }
        station.state = StationState::Idle;
        stats.processed += 1;
    }
    Ok(())
}
// ANCHOR_END: systems

// ANCHOR: spawn
/// The entities of a line built by [`spawn_serial_line`].
#[derive(Debug, Clone)]
pub struct LineEntities {
    pub stations: Vec<Entity>,
    pub conveyors: Vec<Entity>,
}

/// Spawns `stations` (name, cycle time) connected by conveyors of `capacity`.
pub fn spawn_serial_line(
    world: &mut World,
    stations: &[(&str, f32)],
    capacity: usize,
) -> LineEntities {
    let conveyors: Vec<Entity> = (1..stations.len())
        .map(|i| {
            world
                .spawn((Name::new(format!("conveyor-{i}")), Conveyor::new(capacity)))
                .id()
        })
        .collect();
    let stations = stations
        .iter()
        .enumerate()
        .map(|(i, (name, cycle_time))| {
            let station = Station {
                cycle_time: *cycle_time,
                input: i.checked_sub(1).map(|prev| conveyors[prev]),
                output: conveyors.get(i).copied(),
                ..default()
            };
            world.spawn((Name::new(name.to_string()), station)).id()
        })
        .collect();
    LineEntities {
        stations,
        conveyors,
    }
}
// ANCHOR_END: spawn

/// Number of parts currently on the line (in stations or on conveyors).
pub fn work_in_progress(world: &mut World) -> u64 {
    let in_stations = world
        .query::<&Station>()
        .iter(world)
        .filter(|station| station.state != StationState::Idle)
        .count();
    let on_conveyors: usize = world
        .query::<&Conveyor>()
        .iter(world)
        .map(|conveyor| conveyor.parts.len())
        .sum();
    (in_stations + on_conveyors) as u64
}

// ANCHOR: diagnostics
/// Publishes line KPIs as Bevy diagnostics (see `examples/line_diagnostics.rs`).
pub struct LineDiagnosticsPlugin;

impl LineDiagnosticsPlugin {
    /// Parts that have left the line so far.
    pub const COMPLETED: DiagnosticPath = DiagnosticPath::const_new("line/completed");
    /// Parts in stations or on conveyors (work in progress).
    pub const WIP: DiagnosticPath = DiagnosticPath::const_new("line/wip");
}

impl Plugin for LineDiagnosticsPlugin {
    fn build(&self, app: &mut App) {
        // A counter: report the latest value as is, no history or smoothing.
        let completed = Diagnostic::new(Self::COMPLETED)
            .with_suffix(" parts")
            .with_max_history_length(0)
            .with_smoothing_factor(0.0);
        // A fluctuating level: the default history and smoothing are useful.
        let wip = Diagnostic::new(Self::WIP).with_suffix(" parts");
        app.register_diagnostic(completed)
            .register_diagnostic(wip)
            .add_systems(Update, measure_line);
    }
}

fn measure_line(
    mut diagnostics: Diagnostics,
    line: Res<LineStats>,
    stations: Query<&Station>,
    conveyors: Query<&Conveyor>,
) {
    diagnostics
        .add_measurement(&LineDiagnosticsPlugin::COMPLETED, || line.completed as f64);
    // The closure only runs if the diagnostic is enabled, so expensive
    // measurements cost nothing when nobody is looking.
    diagnostics.add_measurement(&LineDiagnosticsPlugin::WIP, || {
        let busy = stations
            .iter()
            .filter(|station| station.state != StationState::Idle)
            .count();
        let queued: usize = conveyors.iter().map(|c| c.parts.len()).sum();
        (busy + queued) as f64
    });
}
// ANCHOR_END: diagnostics

// ANCHOR: unit_tests
#[cfg(test)]
mod tests {
    use super::*;
    use bevy::ecs::system::{RunSystemError, RunSystemOnce};
    use std::time::Duration;

    fn part(id: u64) -> Part {
        Part {
            id,
            started_at: 0.0,
        }
    }

    #[test]
    fn utilization_is_busy_share_of_observed_time() {
        let stats = StationStats {
            busy: 30.0,
            blocked: 5.0,
            starved: 10.0,
            down: 5.0,
            processed: 10,
        };
        assert_eq!(stats.utilization(), 0.6);
        assert_eq!(StationStats::default().utilization(), 0.0);
    }

    #[test]
    fn idle_station_takes_the_oldest_part_from_its_input() {
        let mut world = World::new();
        world.init_resource::<Time>();
        world.init_resource::<LineStats>();
        let line = spawn_serial_line(&mut world, &[("press", 2.0), ("oven", 3.0)], 4);
        world
            .get_mut::<Conveyor>(line.conveyors[0])
            .unwrap()
            .parts
            .extend([part(7), part(8)]);

        // `load_parts` returns `Result`; asking for output `()` turns its
        // `Err` into `RunSystemError::Failed`, so one `unwrap` checks both.
        let outcome: Result<(), RunSystemError> = world.run_system_once(load_parts);
        outcome.unwrap();

        let oven = world.get::<Station>(line.stations[1]).unwrap();
        assert_eq!(
            oven.state,
            StationState::Working {
                part: part(7),
                remaining: 3.0
            }
        );
        let conveyor = world.get::<Conveyor>(line.conveyors[0]).unwrap();
        assert_eq!(conveyor.parts, [part(8)]);
    }

    #[test]
    fn station_finishes_after_its_cycle_time() {
        let mut world = World::new();
        world.init_resource::<Time>();
        let line = spawn_serial_line(&mut world, &[("press", 1.0)], 1);
        world.get_mut::<Station>(line.stations[0]).unwrap().state =
            StationState::Working {
                part: part(1),
                remaining: 1.0,
            };

        // Drive the clock by hand: four steps of 0.25 s.
        for _ in 0..4 {
            world
                .resource_mut::<Time>()
                .advance_by(Duration::from_millis(250));
            world.run_system_once(process_parts).unwrap();
        }

        let station = world.get::<Station>(line.stations[0]).unwrap();
        assert_eq!(station.state, StationState::Done { part: part(1) });
        let stats = world.get::<StationStats>(line.stations[0]).unwrap();
        assert_eq!(stats.busy, 1.0);
    }

    #[test]
    fn full_conveyor_blocks_the_upstream_station() {
        let mut world = World::new();
        world.init_resource::<Time>();
        world.init_resource::<LineStats>();
        world.init_resource::<Messages<PartCompleted>>();
        let line = spawn_serial_line(&mut world, &[("press", 2.0), ("oven", 3.0)], 1);
        world
            .get_mut::<Conveyor>(line.conveyors[0])
            .unwrap()
            .parts
            .push_back(part(1));
        world.get_mut::<Station>(line.stations[0]).unwrap().state =
            StationState::Done { part: part(2) };

        let outcome: Result<(), RunSystemError> = world.run_system_once(unload_parts);
        outcome.unwrap();

        let press = world.get::<Station>(line.stations[0]).unwrap();
        assert_eq!(press.state, StationState::Done { part: part(2) });
    }

    #[test]
    fn validation_reports_a_dangling_conveyor_link() {
        let mut world = World::new();
        let not_a_conveyor = world.spawn(Name::new("forklift")).id();
        world.spawn((
            Name::new("press"),
            Station {
                cycle_time: 2.0,
                output: Some(not_a_conveyor),
                ..default()
            },
        ));

        let outcome: Result<(), RunSystemError> = world.run_system_once(validate_line);

        let Err(RunSystemError::Failed(error)) = outcome else {
            panic!("expected the validation to fail");
        };
        let message = error.to_string();
        assert!(message.starts_with("station `press`: output"), "{message}");
        assert!(message.contains("query does not match entity"), "{message}");
    }

    #[test]
    fn missing_resource_is_a_validation_error_not_a_panic() {
        let mut world = World::new();
        // No `Time` resource: the system cannot even start.
        let result = world.run_system_once(process_parts);
        assert!(matches!(result, Err(RunSystemError::Failed(_))));
    }
}
// ANCHOR_END: unit_tests
