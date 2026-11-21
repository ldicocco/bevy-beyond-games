//! The line configuration, the line built from it, and what happens when it
//! changes while the twin runs.
//!
//! In version 2 the configuration comes from files (`twin2-scenarios`,
//! Volume 2, Chapter 1); its `Default` stays as the demo line of Volume 1,
//! for tests and tools that build a line in code. Whoever writes the
//! `LineConfig` resource, the core follows it: values read on every step are
//! patched into the running line, anything else rebuilds the line as a new
//! run (refactoring 6 of the plan of this series).

use std::collections::VecDeque;

use bevy::prelude::*;
use bevy_rand::prelude::{GlobalRng, RngSeed, SeedSource};

use crate::cell::{CellConfig, CellRng, DiscreteCell};
use crate::control::{LineRun, RunState, SimClock, SimSpeed, StartSpeed};
use crate::decisions::{RuleVersions, StationRules};
use crate::delivery::{DiscreteDelivery, ToteDock, VehiclesConfig};
use crate::model::*;
use crate::random::{
    ChaCha8Rng, OrdersRng, StationStreams, global_seed, purpose, stream_rng,
};
use crate::sim::{PartSerials, sample_life};

// ANCHOR: line_config
/// Everything needed to build (and rebuild) a line. A resource, so other
/// plugins and remote tools can read the configuration the twin runs with,
/// and write a new one.
#[derive(Resource, Reflect, Debug, Clone, PartialEq)]
#[reflect(Resource)]
pub struct LineConfig {
    pub name: String,
    /// The run seed: every random stream's seed derives from it and from
    /// the stream's name (`random::stream_seed`).
    pub seed: u64,
    /// Length of one simulation step, in simulated seconds.
    pub step_s: f64,
    /// The stations, in process order.
    pub stations: Vec<StationConfig>,
    /// `conveyors[i]` runs from `stations[i]` to `stations[i + 1]`.
    pub conveyors: Vec<ConveyorConfig>,
    /// Parts already waiting on each conveyor at the start of a run. A twin
    /// starts from the current state of the real plant, which is never empty.
    pub initial_parts_per_conveyor: usize,
    /// Width (along `x`), height and depth (along `z`) of every station, in
    /// meters.
    pub station_size_m: Vec3,
    /// Parts get a due date this many minutes (from, to) after their
    /// release, drawn from the first station's `orders` stream; `None`: no
    /// due dates, as in Volume 1 (Volume 2, Chapter 4).
    pub due_window_min: Option<[f32; 2]>,
    /// Who drives the signals of the stations whose rules are `external`
    /// (Volume 2, Chapter 6): nobody inside the twin (an outside controller
    /// writes them, Chapters 13 and 19), or the twin's own program.
    pub signal_program: SignalProgram,
    /// The cell after the line, for the discrete mode (Volume 2, Chapter
    /// 11); `None`: finished parts leave the line, as in Volume 1.
    pub cell: Option<CellConfig>,
    /// Who runs the sequence of the physical mode's robot cell (Volume 2,
    /// Chapter 19): the twin, or a controller outside it.
    pub cell_control: CellControl,
    /// Totes and the vehicles that carry them to a warehouse (Volume 2,
    /// Chapter 12); `None`: packed parts leave the line.
    pub vehicles: Option<VehiclesConfig>,
}

/// The program that drives the actuators of `external` stations over their
/// signals, as a PLC would.
#[derive(Reflect, Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum SignalProgram {
    /// None inside the twin: a controller outside writes the commands.
    #[default]
    None,
    /// The twin's own program, with Volume 1's rules: every part may be
    /// loaded as soon as it has arrived, no preventive service.
    Builtin,
}

// ANCHOR: cell_control
/// Who runs the robot cell's pick-and-place sequence (Volume 2, Chapters 9
/// and 19). The line file's `cell_control`.
#[derive(Reflect, Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum CellControl {
    /// The twin's own sequence (Chapter 9).
    #[default]
    Twin,
    /// A controller outside the twin, through a protocol server or a node
    /// in the loop: the twin only simulates the plant, and the cell's
    /// actuators take the commands their clients write.
    External,
}
// ANCHOR_END: cell_control

#[derive(Reflect, Debug, Clone, PartialEq)]
pub struct StationConfig {
    pub name: String,
    pub params: StationParams,
    /// The center of the station on the floor, in meters: `x` along the
    /// hall, then `z` across it.
    pub position: Vec2,
    /// The rules that decide for this station (Volume 2, Chapter 4).
    pub rules: StationRules,
}

#[derive(Reflect, Debug, Clone, Copy, PartialEq)]
pub struct ConveyorConfig {
    /// How many parts fit on the belt.
    pub capacity: usize,
    /// Time a part needs from one end to the other, in seconds.
    pub transit_s: f32,
}
// ANCHOR_END: line_config

impl StationConfig {
    /// Convenience constructor: times in seconds / hours / minutes as noted.
    pub fn new(
        name: &str,
        mean_cycle_s: f32,
        cycle_cv: f32,
        mtbf_h: f32,
        mttr_min: f32,
        scrap_rate: f32,
    ) -> Self {
        Self {
            name: name.to_string(),
            params: StationParams {
                mean_cycle_s,
                cycle_cv,
                // The design cycle time is 10% faster than the observed mean.
                ideal_cycle_s: 0.9 * mean_cycle_s,
                mtbf_s: mtbf_h * 3600.0,
                mttr_s: mttr_min * 60.0,
                scrap_rate,
                wear_shape: 1.0,
                service_s: 1800.0,
            },
            position: Vec2::ZERO,
            rules: StationRules::default(),
        }
    }

    /// Failures that depend on age: a Weibull life of this shape (1 keeps
    /// Volume 1's exponential failures), and a preventive service of this
    /// many minutes.
    pub fn wearing(mut self, wear_shape: f32, service_min: f32) -> Self {
        self.params.wear_shape = wear_shape;
        self.params.service_s = service_min * 60.0;
        self
    }

    /// The rules that decide for the station, by name (`StationRules`).
    pub fn ruled_by(mut self, dispatch: &str, service: &str) -> Self {
        self.rules = StationRules {
            dispatch: dispatch.to_string(),
            service: service.to_string(),
        };
        self
    }

    /// Places the station at `x` along the hall and `z` across it, in meters.
    pub fn at(mut self, x: f32, z: f32) -> Self {
        self.position = Vec2::new(x, z);
        self
    }
}

// ANCHOR: demo_line
impl Default for LineConfig {
    /// A five-step machining line for pump housings. Milling is the
    /// designed bottleneck; inspection scraps the most parts. The stations
    /// stand 7 m apart, where Volume 1's view placed them.
    fn default() -> Self {
        Self {
            name: "Line 1 - pump housings".to_string(),
            seed: 42,
            step_s: 0.5,
            stations: vec![
                //                  name   cycle s  cv  MTBF h  MTTR min  scrap
                StationConfig::new("Saw", 40.0, 0.15, 2.0, 6.0, 0.005).at(-14.0, 0.0),
                StationConfig::new("Mill", 55.0, 0.20, 1.5, 10.0, 0.010).at(-7.0, 0.0),
                StationConfig::new("Drill", 45.0, 0.20, 3.0, 5.0, 0.005).at(0.0, 0.0),
                StationConfig::new("Wash", 35.0, 0.10, 4.0, 8.0, 0.0).at(7.0, 0.0),
                StationConfig::new("Inspect", 30.0, 0.25, 6.0, 4.0, 0.020)
                    .at(14.0, 0.0),
            ],
            conveyors: vec![
                ConveyorConfig {
                    capacity: 4,
                    transit_s: 20.0,
                };
                4
            ],
            initial_parts_per_conveyor: 2,
            station_size_m: Vec3::new(2.6, 1.8, 2.6),
            due_window_min: None,
            signal_program: SignalProgram::None,
            cell: None,
            cell_control: CellControl::Twin,
            vehicles: None,
        }
    }
}
// ANCHOR_END: demo_line

/// The configuration the current line was built from, and its run number.
/// Chapter 3's scenario loading sets it after restoring a saved line, so that
/// the restored configuration does not trigger a rebuild.
#[derive(Resource, Debug, Clone)]
pub struct BuiltLine {
    pub config: LineConfig,
    pub run: u32,
}

/// Written whenever the running line followed a new `LineConfig`.
#[derive(Message, Debug, Clone, Copy, PartialEq)]
pub struct LineReconfigured {
    pub change: LineChange,
    /// The run the line is in after the change.
    pub run: u32,
}

// ANCHOR: spawn_line
/// Builds the line entity, its stations and the conveyors between them from
/// `LineConfig`, and places the initial work in progress. Runs in
/// `OnEnter(AppState::Ready)`, and from `RebuildLine`.
pub fn spawn_line(world: &mut World) {
    let speed = world
        .get_resource::<StartSpeed>()
        .map_or_else(SimSpeed::default, |start| SimSpeed(start.0));
    spawn_line_as(world, RunState::Running, speed, 0.0);
}

/// Spawns the line in `run_state` at `speed`, with its clock at `now` (the
/// clock of the line it replaces, or zero).
fn spawn_line_as(world: &mut World, run_state: RunState, speed: SimSpeed, now: f64) {
    let config = world.resource::<LineConfig>().clone();
    world
        .resource_mut::<Time<Fixed>>()
        .set_timestep_seconds(config.step_s);
    let run = world
        .get_resource::<BuiltLine>()
        .map_or(1, |built| built.run + 1);
    reseed_global_generator(world, config.seed);
    let line = world
        .spawn((
            Name::new(config.name.clone()),
            ProductionLine,
            run_state,
            speed,
            // A run starts at the twin's current time; KPIs count from here.
            SimClock { now_s: now },
            LineRun {
                number: run,
                started_at_s: now,
            },
            RuleVersions::default(),
        ))
        .id();

    let size = config.station_size_m;
    let mut upstream: Option<Entity> = None;
    // ANCHOR: spawn_streams
    for (index, station) in config.stations.iter().enumerate() {
        // Four streams keyed on the run seed and the station's name: adding a
        // station leaves the streams of every other station unchanged.
        let mut streams = StationStreams::new(config.seed, &station.name);
        let first_failure = sample_life(&mut streams.failure.0, &station.params);
        let entity = world
            .spawn((
                Name::new(station.name.clone()),
                Station { index },
                station.params.clone(),
                Reliability {
                    until_failure_s: first_failure,
                    ..default()
                },
                streams,
                Placement {
                    floor: Vec3::new(station.position.x, 0.0, station.position.y),
                    size,
                },
                StationOf(line),
            ))
            .id();
        // ANCHOR_END: spawn_streams
        // The rules that decide for the station (Volume 2, Chapter 4).
        world.entity_mut(entity).insert(station.rules.clone());
        if index == 0 {
            // Due dates of the parts it releases: a stream of their own, so
            // that a line with due dates draws its other numbers as before.
            let orders = stream_rng(config.seed, &station.name, purpose::ORDERS);
            world.entity_mut(entity).insert(OrdersRng(orders));
        }

        if let Some(from) = upstream {
            let belt = config.conveyors[index - 1];
            // Initial WIP: parts that have already reached the end of the
            // conveyor (they got on one transit time before the run).
            let mut load = VecDeque::new();
            for _ in 0..config.initial_parts_per_conveyor {
                let mut serials = world.get_mut::<PartSerials>(line).expect("a line");
                let part = serials.new_part(now);
                load.push_back(Carried {
                    part: world.spawn(part).id(),
                    entered_at: now - f64::from(belt.transit_s),
                    arrived_at: Some(now),
                });
            }
            world.spawn((
                Name::new(format!("Conveyor {} -> {}", index - 1, index)),
                Conveyor {
                    capacity: belt.capacity,
                    transit_s: belt.transit_s,
                    load,
                    entry_blocked: false,
                },
                FromStation(from),
                ToStation(entity),
            ));
        }
        upstream = Some(entity);
    }
    // The cell after the line, in the discrete mode (Volume 2, Chapter 11):
    // on the last station, with a stream of its own.
    if let (Some(last), Some(_)) = (upstream, config.cell) {
        let rng = stream_rng(config.seed, "cell", purpose::CYCLE_TIME);
        world
            .entity_mut(last)
            .insert((DiscreteCell::default(), CellRng(rng)));
    }
    // The totes and the vehicles' model (Volume 2, Chapter 12): on the last
    // station too. The physical mode replaces the model with vehicles.
    if let (Some(last), Some(_)) = (upstream, config.vehicles) {
        world
            .entity_mut(last)
            .insert((ToteDock::default(), DiscreteDelivery::default()));
    }
    world.insert_resource(BuiltLine { config, run });
}

// ANCHOR: reseed_global
/// Every run starts the global generator from the run seed. Entities that
/// appear during a run without a name of their own fork their streams from
/// it, in the order the simulation creates them.
fn reseed_global_generator(world: &mut World, run_seed: u64) {
    let mut global = world.query_filtered::<Entity, With<GlobalRng>>();
    let Ok(global) = global.single(world) else {
        return;
    };
    // The seed's hook inserts the new generator with a command: apply it.
    world
        .entity_mut(global)
        .insert(RngSeed::<ChaCha8Rng>::from_seed(global_seed(run_seed)));
    world.flush();
}
// ANCHOR_END: reseed_global
// ANCHOR_END: spawn_line

// ANCHOR: line_change
/// How a new `LineConfig` differs from the one the line was built from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Reflect)]
pub enum LineChange {
    /// Only values that are read again and again changed (cycle times,
    /// failure rates, belt capacities and transit times, positions): they
    /// are patched into the running line, and the run continues.
    Parameters,
    /// The stations, their order, or values read only when the line is
    /// built (seed, step, initial parts, whether there is a cell after the
    /// line, whether there are vehicles) changed: the line is rebuilt, and a
    /// new run starts.
    Structure,
}

impl LineConfig {
    /// Classifies the change from `built` to `self`, if there is one.
    /// Elements are matched by name, never by entity.
    pub fn change_from(&self, built: &LineConfig) -> Option<LineChange> {
        if self == built {
            return None;
        }
        let names = |config: &LineConfig| -> Vec<String> {
            config.stations.iter().map(|s| s.name.clone()).collect()
        };
        let structure = names(self) != names(built)
            || self.conveyors.len() != built.conveyors.len()
            || self.seed != built.seed
            || self.step_s != built.step_s
            || self.initial_parts_per_conveyor != built.initial_parts_per_conveyor
            || self.cell.is_some() != built.cell.is_some()
            || self.vehicles.is_some() != built.vehicles.is_some();
        Some(if structure {
            LineChange::Structure
        } else {
            LineChange::Parameters
        })
    }
}
// ANCHOR_END: line_change

// ANCHOR: follow_config
/// Follows `LineConfig` while the twin is ready. Whoever writes the resource
/// (the configuration files of `twin2-scenarios`, a loaded scenario, a test,
/// a remote client) takes this one path.
pub(crate) fn follow_line_config(
    config: Res<LineConfig>,
    mut built: ResMut<BuiltLine>,
    mut stations: Query<(
        Entity,
        &Station,
        &mut StationParams,
        &mut Placement,
        Option<&mut StationRules>,
    )>,
    mut conveyors: Query<(&ToStation, &mut Conveyor)>,
    mut line_name: Single<&mut Name, With<ProductionLine>>,
    mut reconfigured: MessageWriter<LineReconfigured>,
    mut commands: Commands,
) {
    let Some(change) = config.change_from(&built.config) else {
        return;
    };
    match change {
        LineChange::Parameters => {
            // Same stations in the same order: `Station::index` finds each
            // one's new values; `set_if_neq` marks only what changed.
            let size = config.station_size_m;
            for (entity, station, mut params, mut placement, rules) in &mut stations {
                let new = &config.stations[station.index];
                params.set_if_neq(new.params.clone());
                placement.set_if_neq(Placement {
                    floor: Vec3::new(new.position.x, 0.0, new.position.y),
                    size,
                });
                // Rules are read at every decision: a new rule takes over
                // at the next one (Volume 2, Chapter 4).
                match rules {
                    Some(mut rules) => {
                        rules.set_if_neq(new.rules.clone());
                    }
                    None => {
                        commands.entity(entity).insert(new.rules.clone());
                    }
                }
            }
            for (to, mut conveyor) in &mut conveyors {
                let Ok((_, station, ..)) = stations.get(to.0) else {
                    continue;
                };
                // The conveyor into station i is conveyor i - 1.
                let belt = config.conveyors[station.index - 1];
                if (conveyor.capacity, conveyor.transit_s)
                    != (belt.capacity, belt.transit_s)
                {
                    conveyor.capacity = belt.capacity;
                    conveyor.transit_s = belt.transit_s;
                }
            }
            line_name.set_if_neq(Name::new(config.name.clone()));
            built.config = config.clone();
            reconfigured.write(LineReconfigured {
                change,
                run: built.run,
            });
        }
        LineChange::Structure => {
            commands.queue(RebuildLine);
            reconfigured.write(LineReconfigured {
                change,
                run: built.run + 1,
            });
        }
    }
}
// ANCHOR_END: follow_config

// ANCHOR: rebuild
/// Replaces the line with a new one built from `LineConfig`, as a new run,
/// in the same run state (running or paused) as the line it replaces. A
/// command, so that any code with `Commands` can ask for it.
pub struct RebuildLine;

impl Command for RebuildLine {
    type Out = ();

    fn apply(self, world: &mut World) {
        let now = line_clock(world).unwrap_or_default();
        let speed = world
            .try_query_filtered::<&SimSpeed, With<ProductionLine>>()
            .and_then(|mut lines| lines.single(world).ok().copied())
            .unwrap_or_default();
        let run_state = despawn_line(world).unwrap_or_default();
        // The new line brings fresh KPIs, history, alarm log and serials of
        // its own (refactoring 10): the new run's measurements describe only
        // the new line. Its run state and speed are the old line's.
        spawn_line_as(world, run_state, speed, now);
    }
}

/// The line's simulated time, if there is a line.
pub fn line_clock(world: &mut World) -> Option<f64> {
    let mut clocks = world.query_filtered::<&SimClock, With<ProductionLine>>();
    clocks.iter(world).next().map(|clock| clock.now_s)
}

/// Despawns the line (its stations and conveyors go with it, through
/// `linked_spawn`) and every part, and returns the line's run state.
pub fn despawn_line(world: &mut World) -> Option<RunState> {
    let mut lines = world.query_filtered::<(Entity, &RunState), With<ProductionLine>>();
    let lines: Vec<(Entity, RunState)> = lines
        .iter(world)
        .map(|(entity, run_state)| (entity, *run_state))
        .collect();
    let mut parts = world.query_filtered::<Entity, With<Part>>();
    let parts: Vec<Entity> = parts.iter(world).collect();
    for part in parts {
        world.despawn(part);
    }
    for (line, _) in &lines {
        world.despawn(*line);
    }
    lines.first().map(|(_, run_state)| *run_state)
}
// ANCHOR_END: rebuild

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_read_at_every_step_are_parameters() {
        let built = LineConfig::default();
        assert_eq!(built.change_from(&built), None);
        let mut config = built.clone();
        config.name = "Line 1, renamed".to_string();
        config.stations[1].params.mean_cycle_s = 50.0;
        config.stations[2] = config.stations[2]
            .clone()
            .at(1.0, 2.0)
            .ruled_by("spt", "every_hours(8)");
        config.conveyors[0].capacity = 6;
        config.station_size_m = Vec3::ONE;
        config.due_window_min = Some([60.0, 120.0]);
        assert_eq!(config.change_from(&built), Some(LineChange::Parameters));
    }

    #[test]
    fn values_read_when_the_line_is_built_are_structure() {
        let built = LineConfig::default();
        let changes: [fn(&mut LineConfig); 8] = [
            |c| c.seed = 7,
            |c| c.step_s = 0.25,
            |c| c.initial_parts_per_conveyor = 0,
            |c| c.stations[0].name = "Lathe".to_string(),
            |c| c.stations.swap(0, 1),
            |c| {
                c.stations.pop();
                c.conveyors.pop();
            },
            |c| {
                c.cell = Some(CellConfig {
                    transit_s: 5.0,
                    cycle_s: 30.0,
                    cycle_cv: 0.1,
                    buffer: 2,
                });
            },
            |c| {
                c.vehicles = Some(VehiclesConfig {
                    fleet: 1,
                    tote_capacity: 4,
                    dock_places: 2,
                    distance_m: 20.0,
                    transfer_s: 15.0,
                    pickup_s: 60.0,
                    round_trip_s: 150.0,
                });
            },
        ];
        for (i, change) in changes.into_iter().enumerate() {
            let mut config = built.clone();
            change(&mut config);
            assert_eq!(
                config.change_from(&built),
                Some(LineChange::Structure),
                "change {i}"
            );
        }
    }
}
