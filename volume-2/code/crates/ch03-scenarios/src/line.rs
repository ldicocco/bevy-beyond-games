//! A three-station line built to be saved: the twin of Volume 1, Chapter 27
//! in miniature, with the random streams of Chapter 2.
//!
//! Every piece of state is a reflected component with a fixed type path
//! (`line::...`), every entity reference is mapped, and the clock is part of
//! the model. The view lives in [`crate::view`]; the simulation systems only
//! read and write the model.

use std::collections::VecDeque;

use bevy::ecs::entity::MapEntities;
use bevy::ecs::schedule::{ScheduleLabel, SingleThreadedExecutor};
use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use bevy_rand::prelude::*;
use ch02_randomness::seeds::stream_rng;
use moonshine_save::prelude::*;
use rand::RngExt;
use rand_distr::{Distribution, Exp, LogNormal};
use serde::Serialize;

/// Length of one simulation step, in seconds, as in Volume 1's twin.
pub const STEP_S: f64 = 0.5;

// ---------------------------------------------------------------------------
// Configuration
// ---------------------------------------------------------------------------

/// The configuration a line is built from. Not saved: a scenario refers to
/// it by name and hash (see `scenario.rs`).
#[derive(Resource, Clone, Debug, Serialize)]
pub struct LineSetup {
    pub name: String,
    pub run_seed: u64,
    pub stations: Vec<StationSpec>,
    pub conveyor_capacity: usize,
    pub conveyor_transit_s: f64,
}

#[derive(Clone, Debug, Serialize)]
pub struct StationSpec {
    pub name: String,
    pub params: StationParams,
}

impl StationSpec {
    /// Cycle in seconds, MTBF in hours, MTTR in minutes.
    pub fn new(
        name: &str,
        cycle_s: f64,
        mtbf_h: f64,
        mttr_min: f64,
        scrap: f64,
    ) -> Self {
        Self {
            name: name.to_string(),
            params: StationParams {
                mean_cycle_s: cycle_s,
                cycle_cv: 0.2,
                mtbf_s: mtbf_h * 3600.0,
                mttr_s: mttr_min * 60.0,
                scrap_rate: scrap,
            },
        }
    }
}

/// The first three stations of Volume 1's twin: the mill is the bottleneck.
pub fn demo_setup() -> LineSetup {
    LineSetup {
        name: "demo line".to_string(),
        run_seed: 7,
        stations: vec![
            //               name   cycle s  MTBF h  MTTR min  scrap
            StationSpec::new("Saw", 40.0, 2.0, 6.0, 0.005),
            StationSpec::new("Mill", 55.0, 1.5, 10.0, 0.010),
            StationSpec::new("Drill", 45.0, 3.0, 5.0, 0.005),
        ],
        conveyor_capacity: 4,
        conveyor_transit_s: 20.0,
    }
}

// ---------------------------------------------------------------------------
// The model
// ---------------------------------------------------------------------------

// ANCHOR: line_entity
/// The line entity. `Save` is required, so a line is saved because it is a
/// line; the same holds for stations, conveyors and parts.
#[derive(Component, Reflect, Debug, Default, Clone)]
#[reflect(Component, Default)]
#[type_path = "line"]
#[require(Save, RunState, SimClock, LineCounters)]
pub struct Line;

/// Whether the line runs. Data on the line entity, saved with a scenario;
/// buttons, keys and remote clients write it (decision 31).
#[derive(Component, Reflect, Debug, Default, Clone, Copy, PartialEq, Eq)]
#[reflect(Component, Default)]
#[type_path = "line"]
pub enum RunState {
    #[default]
    Running,
    Paused,
}

/// The model's own clock: simulated seconds since the line was built.
/// Bevy's `Time` belongs to the process, like the application state.
#[derive(Component, Reflect, Debug, Default, Clone, Copy, PartialEq)]
#[reflect(Component, Default)]
#[type_path = "line"]
pub struct SimClock {
    pub now_s: f64,
}
// ANCHOR_END: line_entity

/// On the line entity: counters of the whole line, the raw material of its
/// KPIs. (Format 1 of the scenario files kept them in a resource.)
#[derive(Component, Reflect, Debug, Default, Clone, PartialEq)]
#[reflect(Component, Default)]
#[type_path = "line"]
pub struct LineCounters {
    /// Parts released into the line; the next part gets `released + 1`.
    pub released: u64,
    pub completed: u64,
    pub scrapped: u64,
    /// Integral of the parts in the line over time, for the average WIP.
    pub wip_area: f64,
}

/// Relationship: this station belongs to that line.
#[derive(Component, Reflect, Debug)]
#[reflect(Component)]
#[type_path = "line"]
#[relationship(relationship_target = LineStations)]
pub struct StationOf(pub Entity);

/// The stations of a line, in process order.
#[derive(Component, Reflect, Debug)]
#[reflect(Component)]
#[type_path = "line"]
#[relationship_target(relationship = StationOf, linked_spawn)]
pub struct LineStations(Vec<Entity>);

/// A station: a machine and its operator.
#[derive(Component, Reflect, Debug, Clone)]
#[reflect(Component)]
#[type_path = "line"]
#[require(Save, StationStatus, WorkSlot, Reliability, StationStats)]
pub struct Station {
    pub index: usize,
}

/// Engineering data of a station, in seconds of simulated time.
#[derive(Component, Reflect, Serialize, Debug, Clone, PartialEq)]
#[reflect(Component)]
#[type_path = "line"]
pub struct StationParams {
    pub mean_cycle_s: f64,
    pub cycle_cv: f64,
    pub mtbf_s: f64,
    pub mttr_s: f64,
    pub scrap_rate: f64,
}

#[derive(Component, Reflect, Debug, Default, Clone, Copy, PartialEq, Eq)]
#[reflect(Component, Default)]
#[type_path = "line"]
pub enum StationStatus {
    #[default]
    Starved,
    Working,
    Blocked,
    Down,
}

// ANCHOR: work_slot
/// The part a station holds, if any, and the work left on it.
#[derive(Component, Reflect, Debug, Default, Clone, PartialEq)]
#[reflect(Component, Default)]
#[type_path = "line"]
pub struct WorkSlot {
    /// `#[entities]` tells the `Component` derive to map this field when the
    /// entity ids change, as they do when a scenario is loaded.
    #[entities]
    pub part: Option<Entity>,
    pub remaining_s: f64,
}
// ANCHOR_END: work_slot

/// Pre-drawn futures: failures only happen while working, so the time to
/// the next failure counts down only then.
#[derive(Component, Reflect, Debug, Default, Clone, PartialEq)]
#[reflect(Component, Default)]
#[type_path = "line"]
pub struct Reliability {
    pub until_failure_s: f64,
    pub repair_left_s: f64,
}

#[derive(Component, Reflect, Debug, Default, Clone, PartialEq)]
#[reflect(Component, Default)]
#[type_path = "line"]
pub struct StationStats {
    pub starved_s: f64,
    pub working_s: f64,
    pub blocked_s: f64,
    pub down_s: f64,
    pub good: u32,
    pub scrapped: u32,
    pub failures: u32,
}

/// One generator per source of randomness (Chapter 2), without an `RngSeed`,
/// so that a loaded generator continues where it was saved.
#[derive(Component, Reflect, Clone, Debug, PartialEq, Deref, DerefMut)]
#[reflect(Component)]
#[type_path = "line"]
pub struct CycleTimeRng(pub ChaCha8Rng);

#[derive(Component, Reflect, Clone, Debug, PartialEq, Deref, DerefMut)]
#[reflect(Component)]
#[type_path = "line"]
pub struct QualityRng(pub ChaCha8Rng);

#[derive(Component, Reflect, Clone, Debug, PartialEq, Deref, DerefMut)]
#[reflect(Component)]
#[type_path = "line"]
pub struct FailureRng(pub ChaCha8Rng);

#[derive(Component, Reflect, Clone, Debug, PartialEq, Deref, DerefMut)]
#[reflect(Component)]
#[type_path = "line"]
pub struct RepairRng(pub ChaCha8Rng);

// ANCHOR: conveyor
/// A conveyor between two stations: a FIFO with a capacity and a transit
/// time. The parts on it are entities, referenced from inside a collection.
#[derive(Component, Reflect, Debug, Clone, PartialEq)]
#[reflect(Component)]
#[type_path = "line"]
#[require(Save)]
pub struct Conveyor {
    pub capacity: usize,
    pub transit_s: f64,
    /// `VecDeque<T>` implements `MapEntities` when `T` does, so the derive
    /// reaches the entity inside every element.
    #[entities]
    pub load: VecDeque<Carried>,
}

/// A part riding on a conveyor, and the simulated time it got on.
#[derive(Reflect, MapEntities, Debug, Clone, Copy, PartialEq)]
#[type_path = "line"]
pub struct Carried {
    #[entities]
    pub part: Entity,
    pub entered_at_s: f64,
}
// ANCHOR_END: conveyor

impl Conveyor {
    pub fn has_room(&self) -> bool {
        self.load.len() < self.capacity
    }

    /// Removes and returns the front part if it has reached the end.
    pub fn pop_arrived(&mut self, now_s: f64) -> Option<Entity> {
        let front = self.load.front()?;
        if now_s - front.entered_at_s >= self.transit_s {
            self.load.pop_front().map(|carried| carried.part)
        } else {
            None
        }
    }
}

/// Relationship on a conveyor: the station that loads it.
#[derive(Component, Reflect, Debug)]
#[reflect(Component)]
#[type_path = "line"]
#[relationship(relationship_target = Outfeed)]
pub struct FromStation(pub Entity);

/// Relationship on a conveyor: the station it delivers to.
#[derive(Component, Reflect, Debug)]
#[reflect(Component)]
#[type_path = "line"]
#[relationship(relationship_target = Infeed)]
pub struct ToStation(pub Entity);

/// On a station: the conveyor it unloads onto.
#[derive(Component, Reflect, Debug)]
#[reflect(Component)]
#[type_path = "line"]
#[relationship_target(relationship = FromStation, linked_spawn)]
pub struct Outfeed(Entity);

/// On a station: the conveyor it takes parts from.
#[derive(Component, Reflect, Debug)]
#[reflect(Component)]
#[type_path = "line"]
#[relationship_target(relationship = ToStation)]
pub struct Infeed(Entity);

impl Outfeed {
    pub fn conveyor(&self) -> Entity {
        self.0
    }
}

impl Infeed {
    pub fn conveyor(&self) -> Entity {
        self.0
    }
}

/// A work piece.
#[derive(Component, Reflect, Debug, Clone, PartialEq)]
#[reflect(Component)]
#[type_path = "line"]
#[require(Save)]
pub struct Part {
    pub serial: u64,
    pub released_at_s: f64,
}

// ---------------------------------------------------------------------------
// Plugins
// ---------------------------------------------------------------------------

// ANCHOR: model_plugin
/// The model: its types, and nothing that runs. Enough to load, inspect and
/// save a scenario (refactoring 1 of the twin).
pub struct LineModelPlugin;

impl Plugin for LineModelPlugin {
    fn build(&self, app: &mut App) {
        // Bevy registers reflected types automatically; registering them
        // here keeps the plugin correct without `reflect_auto_register`.
        app.register_type::<Line>()
            .register_type::<RunState>()
            .register_type::<SimClock>()
            .register_type::<LineCounters>()
            .register_type::<StationOf>()
            .register_type::<LineStations>()
            .register_type::<Station>()
            .register_type::<StationParams>()
            .register_type::<StationStatus>()
            .register_type::<WorkSlot>()
            .register_type::<Reliability>()
            .register_type::<StationStats>()
            .register_type::<CycleTimeRng>()
            .register_type::<QualityRng>()
            .register_type::<FailureRng>()
            .register_type::<RepairRng>()
            .register_type::<Conveyor>()
            .register_type::<FromStation>()
            .register_type::<ToStation>()
            .register_type::<Outfeed>()
            .register_type::<Infeed>()
            .register_type::<Part>()
            .register_type::<ChaCha8Rng>();
    }
}
// ANCHOR_END: model_plugin

/// The phases of one tick, in order.
#[derive(SystemSet, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LineSystems {
    Clock,
    Reliability,
    Process,
    Transfer,
    Measure,
}

/// The simulation: the fixed step and the systems of one tick. Requires
/// `LineModelPlugin`.
pub struct LineSimPlugin;

impl Plugin for LineSimPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(Time::<Fixed>::from_seconds(STEP_S))
            .configure_sets(
                FixedUpdate,
                (
                    LineSystems::Clock,
                    LineSystems::Reliability,
                    LineSystems::Process,
                    LineSystems::Transfer,
                    LineSystems::Measure,
                )
                    .chain()
                    .run_if(line_running),
            )
            .add_systems(
                FixedUpdate,
                (
                    (advance_clock, account_time)
                        .chain()
                        .in_set(LineSystems::Clock),
                    fail_and_repair.in_set(LineSystems::Reliability),
                    advance_work.in_set(LineSystems::Process),
                    transfer_parts.in_set(LineSystems::Transfer),
                    measure.in_set(LineSystems::Measure),
                ),
            );
    }
}

/// The tick runs while a line exists and its run state says so.
pub fn line_running(lines: Query<&RunState, With<Line>>) -> bool {
    lines.iter().any(|state| *state == RunState::Running)
}

// ---------------------------------------------------------------------------
// Building the line
// ---------------------------------------------------------------------------

/// The four streams of a station, keyed on the run seed and its name
/// (Chapter 2).
pub fn station_streams(
    run_seed: u64,
    name: &str,
) -> (CycleTimeRng, QualityRng, FailureRng, RepairRng) {
    (
        CycleTimeRng(stream_rng(run_seed, name, "cycle_time")),
        QualityRng(stream_rng(run_seed, name, "quality")),
        FailureRng(stream_rng(run_seed, name, "failure")),
        RepairRng(stream_rng(run_seed, name, "repair")),
    )
}

/// An exponentially distributed duration with the given mean.
pub fn sample_exponential(rng: &mut ChaCha8Rng, mean_s: f64) -> f64 {
    Exp::new(1.0 / mean_s).expect("positive mean").sample(rng)
}

/// A log-normal cycle time with the station's mean and variation.
pub fn sample_cycle(rng: &mut ChaCha8Rng, params: &StationParams) -> f64 {
    LogNormal::from_mean_cv(params.mean_cycle_s, params.cycle_cv)
        .expect("valid cycle parameters")
        .sample(rng)
}

/// Spawns the line entity, its stations and the conveyors between them.
pub fn spawn_line(world: &mut World) -> Entity {
    let setup = world.resource::<LineSetup>().clone();
    let line = world.spawn((Name::new(setup.name.clone()), Line)).id();
    let mut upstream: Option<Entity> = None;
    for (index, spec) in setup.stations.iter().enumerate() {
        let (cycle, quality, mut failure, repair) =
            station_streams(setup.run_seed, &spec.name);
        let first_failure = sample_exponential(&mut failure, spec.params.mtbf_s);
        let station = world
            .spawn((
                Name::new(spec.name.clone()),
                Station { index },
                spec.params.clone(),
                Reliability {
                    until_failure_s: first_failure,
                    repair_left_s: 0.0,
                },
                (cycle, quality, failure, repair),
                StationOf(line),
            ))
            .id();
        if let Some(from) = upstream {
            world.spawn((
                Name::new(format!(
                    "{} -> {}",
                    setup.stations[index - 1].name,
                    spec.name
                )),
                Conveyor {
                    capacity: setup.conveyor_capacity,
                    transit_s: setup.conveyor_transit_s,
                    load: VecDeque::new(),
                },
                FromStation(from),
                ToStation(station),
            ));
        }
        upstream = Some(station);
    }
    line
}

// ---------------------------------------------------------------------------
// One tick
// ---------------------------------------------------------------------------

/// The model's clock advances by the fixed step. Every other system reads
/// the time from it, never from `Time::elapsed`.
fn advance_clock(time: Res<Time>, mut clocks: Query<&mut SimClock>) {
    for mut clock in &mut clocks {
        clock.now_s += time.delta_secs_f64();
    }
}

/// Accumulates the time each station spends in its status.
fn account_time(
    time: Res<Time>,
    mut stations: Query<(&StationStatus, &mut StationStats)>,
) {
    let dt = time.delta_secs_f64();
    for (status, mut stats) in &mut stations {
        match status {
            StationStatus::Starved => stats.starved_s += dt,
            StationStatus::Working => stats.working_s += dt,
            StationStatus::Blocked => stats.blocked_s += dt,
            StationStatus::Down => stats.down_s += dt,
        }
    }
}

/// Breakdowns and repairs, each with its own stream.
fn fail_and_repair(
    time: Res<Time>,
    mut stations: Query<(
        &StationParams,
        &mut StationStatus,
        &mut Reliability,
        &mut StationStats,
        &mut FailureRng,
        &mut RepairRng,
    )>,
) {
    let dt = time.delta_secs_f64();
    for (params, mut status, mut reliability, mut stats, mut failure, mut repair) in
        &mut stations
    {
        match *status {
            StationStatus::Down => {
                reliability.repair_left_s -= dt;
                if reliability.repair_left_s <= 0.0 {
                    reliability.until_failure_s =
                        sample_exponential(&mut failure, params.mtbf_s);
                    *status = StationStatus::Working;
                }
            }
            StationStatus::Working => {
                reliability.until_failure_s -= dt;
                if reliability.until_failure_s <= 0.0 {
                    reliability.repair_left_s =
                        sample_exponential(&mut repair, params.mttr_s);
                    *status = StationStatus::Down;
                    stats.failures += 1;
                }
            }
            StationStatus::Starved | StationStatus::Blocked => {}
        }
    }
}

/// Processing. A finished part is scrapped or held until it can move on.
fn advance_work(
    time: Res<Time>,
    mut commands: Commands,
    mut counters: Single<&mut LineCounters>,
    mut stations: Query<(
        &StationParams,
        &mut WorkSlot,
        &mut StationStatus,
        &mut StationStats,
        &mut QualityRng,
    )>,
) {
    let dt = time.delta_secs_f64();
    for (params, mut slot, mut status, mut stats, mut quality) in &mut stations {
        if *status != StationStatus::Working {
            continue;
        }
        slot.remaining_s -= dt;
        if slot.remaining_s > 0.0 {
            continue;
        }
        let Some(part) = slot.part else { continue };
        if quality.random_bool(params.scrap_rate) {
            commands.entity(part).despawn();
            slot.part = None;
            stats.scrapped += 1;
            counters.scrapped += 1;
            *status = StationStatus::Starved;
        } else {
            stats.good += 1;
            *status = StationStatus::Blocked;
        }
    }
}

/// A station as `transfer_parts` reads and changes it.
type TransferStation = (
    Option<&'static Infeed>,
    Option<&'static Outfeed>,
    &'static StationParams,
    &'static mut WorkSlot,
    &'static mut StationStatus,
    &'static mut CycleTimeRng,
);

/// Moves parts between stations and conveyors, downstream first, so that a
/// station that takes a part frees room for its neighbor in the same tick.
fn transfer_parts(
    mut commands: Commands,
    mut lines: Query<(&LineStations, &SimClock, &mut LineCounters)>,
    mut stations: Query<TransferStation>,
    mut conveyors: Query<&mut Conveyor>,
) -> Result {
    for (line_stations, clock, mut counters) in &mut lines {
        let now_s = clock.now_s;
        for station in line_stations.iter().rev() {
            let (infeed, outfeed, params, mut slot, mut status, mut cycle) =
                stations.get_mut(station)?;
            // 1. Hand off a finished part.
            if *status == StationStatus::Blocked
                && let Some(part) = slot.part
            {
                if let Some(outfeed) = outfeed {
                    let mut conveyor = conveyors.get_mut(outfeed.conveyor())?;
                    if conveyor.has_room() {
                        conveyor.load.push_back(Carried {
                            part,
                            entered_at_s: now_s,
                        });
                        slot.part = None;
                    }
                } else {
                    commands.entity(part).despawn();
                    counters.completed += 1;
                    slot.part = None;
                }
                if slot.part.is_none() {
                    *status = StationStatus::Starved;
                }
            }
            // 2. Pick up the next part.
            if *status == StationStatus::Starved {
                let next = match infeed {
                    None => {
                        counters.released += 1;
                        let part = Part {
                            serial: counters.released,
                            released_at_s: now_s,
                        };
                        Some(commands.spawn(part).id())
                    }
                    Some(infeed) => {
                        conveyors.get_mut(infeed.conveyor())?.pop_arrived(now_s)
                    }
                };
                if let Some(part) = next {
                    slot.part = Some(part);
                    slot.remaining_s = sample_cycle(&mut cycle, params);
                    *status = StationStatus::Working;
                }
            }
        }
    }
    Ok(())
}

/// Work in progress: every part in the line, integrated over time.
fn measure(
    time: Res<Time>,
    parts: Query<(), With<Part>>,
    mut counters: Single<&mut LineCounters>,
) {
    counters.wip_area += parts.iter().count() as f64 * time.delta_secs_f64();
}

// ---------------------------------------------------------------------------
// Running
// ---------------------------------------------------------------------------

// ANCHOR: build_app
/// A headless app with the model, the simulation, the view and saving. The
/// line is not spawned: call [`spawn_line`], or load a scenario.
pub fn build_app(setup: LineSetup) -> App {
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        // moonshine-save's load asks for the `AssetServer`, even when the
        // file holds no asset handles.
        AssetPlugin::default(),
        LineModelPlugin,
        LineSimPlugin,
        crate::view::LineViewPlugin,
        crate::scenario::ScenarioPlugin,
    ))
    .insert_resource(setup)
    // Every update runs one simulated hour of fixed steps.
    .insert_resource(TimeUpdateStrategy::FixedTimesteps(STEPS_PER_HOUR));
    let step = app.world().resource::<Time<Fixed>>().timestep();
    app.world_mut()
        .resource_mut::<Time<Virtual>>()
        .set_max_delta(step * STEPS_PER_HOUR);
    // A tick touches a handful of entities: one thread is faster.
    for label in [
        FixedFirst.intern(),
        FixedPreUpdate.intern(),
        FixedUpdate.intern(),
        FixedPostUpdate.intern(),
        FixedLast.intern(),
    ] {
        app.edit_schedule(label, |schedule| {
            schedule.set_executor(SingleThreadedExecutor::new());
        });
    }
    app.finish();
    app.cleanup();
    app
}
// ANCHOR_END: build_app

/// Fixed steps per `app.update()`.
pub const STEPS_PER_HOUR: u32 = (3600.0 / STEP_S) as u32;

/// A simulated time as hours, minutes and seconds.
pub fn hms(seconds: f64) -> String {
    let s = seconds.round() as u64;
    format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
}

/// The model's clock, in seconds, if a line exists.
pub fn now_s(world: &mut World) -> Option<f64> {
    let mut clocks = world.query_filtered::<&SimClock, With<Line>>();
    clocks.iter(world).next().map(|clock| clock.now_s)
}

/// Updates the app until the model's clock reaches `hours`. With
/// `FixedTimesteps`, each update after the first runs one simulated hour.
pub fn run_until(app: &mut App, hours: f64) {
    let target = hours * 3600.0;
    let mut stalled = 0;
    while now_s(app.world_mut()).is_some_and(|now| now < target - 1e-9) {
        let before = now_s(app.world_mut());
        app.update();
        // A paused line does not advance: do not wait forever.
        stalled = if now_s(app.world_mut()) == before {
            stalled + 1
        } else {
            0
        };
        assert!(stalled < 3, "the line does not run");
    }
}

// ---------------------------------------------------------------------------
// Inspecting, comparing and branching
// ---------------------------------------------------------------------------

/// The line entity, if there is one.
pub fn line_entity(world: &mut World) -> Option<Entity> {
    let mut lines = world.query_filtered::<Entity, With<Line>>();
    lines.iter(world).next()
}

/// Sets the line's run state, as a button or a remote client would.
pub fn set_run_state(world: &mut World, run_state: RunState) {
    if let Some(line) = line_entity(world) {
        world.entity_mut(line).insert(run_state);
    }
}

// ANCHOR: check_references
/// Checks that every entity reference of the model points at an entity of
/// the expected kind. Returns the problems, named by station and conveyor.
pub fn check_references(world: &mut World) -> Vec<String> {
    let mut problems = Vec::new();
    let mut stations = world.query::<(&Name, &WorkSlot, &StationOf)>();
    let mut conveyors = world.query::<(&Name, &Conveyor, &FromStation, &ToStation)>();
    let is = |world: &World, entity: Entity, kind: fn(EntityRef) -> bool| {
        world.get_entity(entity).is_ok_and(kind)
    };
    let part = |e: EntityRef| e.contains::<Part>();
    let station = |e: EntityRef| e.contains::<Station>();
    let line = |e: EntityRef| e.contains::<Line>();
    for (name, slot, station_of) in stations.iter(world) {
        if let Some(held) = slot.part
            && !is(world, held, part)
        {
            problems.push(format!("{name}: holds {held}, which is not a part"));
        }
        if !is(world, station_of.0, line) {
            problems.push(format!("{name}: belongs to {}, not a line", station_of.0));
        }
    }
    for (name, conveyor, from, to) in conveyors.iter(world) {
        for carried in &conveyor.load {
            if !is(world, carried.part, part) {
                problems.push(format!("{name}: carries {}, not a part", carried.part));
            }
        }
        for end in [from.0, to.0] {
            if !is(world, end, station) {
                problems.push(format!("{name}: ends at {end}, not a station"));
            }
        }
    }
    problems
}
// ANCHOR_END: check_references

/// One station as it stands, with the part it holds named by serial.
#[derive(Debug, Clone, PartialEq)]
pub struct StationSnapshot {
    pub name: String,
    pub status: StationStatus,
    pub holds: Option<u64>,
    pub slot: WorkSlot,
    pub reliability: Reliability,
    pub stats: StationStats,
    pub streams: (ChaCha8Rng, ChaCha8Rng, ChaCha8Rng, ChaCha8Rng),
}

/// The whole model, with entities replaced by what identifies them across
/// worlds: names for stations, serials for parts. Two snapshots compare
/// equal if two runs are in exactly the same state.
#[derive(Debug, Clone, PartialEq)]
pub struct LineSnapshot {
    pub clock: SimClock,
    pub run_state: RunState,
    pub counters: LineCounters,
    pub stations: Vec<StationSnapshot>,
    /// Per conveyor, in line order: (serial, entered at) of every part.
    pub conveyors: Vec<Vec<(u64, f64)>>,
}

/// Takes a snapshot of the line. Panics if there is no line.
pub fn snapshot(world: &mut World) -> LineSnapshot {
    let line = line_entity(world).expect("a line");
    let serial =
        |world: &World, part: Entity| world.get::<Part>(part).map(|p| p.serial);
    let line_ref = world.entity(line);
    let mut snapshot = LineSnapshot {
        clock: *line_ref.get::<SimClock>().unwrap(),
        run_state: *line_ref.get::<RunState>().unwrap(),
        counters: line_ref.get::<LineCounters>().unwrap().clone(),
        stations: Vec::new(),
        conveyors: Vec::new(),
    };
    let order: Vec<Entity> = line_ref.get::<LineStations>().unwrap().iter().collect();
    for station in order {
        let e = world.entity(station);
        let slot = e.get::<WorkSlot>().unwrap().clone();
        snapshot.stations.push(StationSnapshot {
            name: e.get::<Name>().unwrap().to_string(),
            status: *e.get::<StationStatus>().unwrap(),
            holds: slot.part.and_then(|part| serial(world, part)),
            slot: WorkSlot { part: None, ..slot },
            reliability: e.get::<Reliability>().unwrap().clone(),
            stats: e.get::<StationStats>().unwrap().clone(),
            streams: (
                e.get::<CycleTimeRng>().unwrap().0.clone(),
                e.get::<QualityRng>().unwrap().0.clone(),
                e.get::<FailureRng>().unwrap().0.clone(),
                e.get::<RepairRng>().unwrap().0.clone(),
            ),
        });
        if let Some(outfeed) = e.get::<Outfeed>() {
            let conveyor = world.get::<Conveyor>(outfeed.conveyor()).unwrap();
            let load = conveyor
                .load
                .iter()
                .map(|c| (serial(world, c.part).unwrap_or(0), c.entered_at_s))
                .collect();
            snapshot.conveyors.push(load);
        }
    }
    snapshot
}

// ANCHOR: branch
/// Turns a loaded state into the start of a new branch: every station gets
/// new streams, keyed on the branch seed and its name, and draws again the
/// futures the state had already drawn with the old streams. Times to
/// failure and repairs are exponential, so a fresh draw of the time left is
/// exactly as likely as the old one; the rest of a cycle in progress is
/// not, and stays.
pub fn branch(world: &mut World, branch_seed: u64) {
    let mut stations = world.query::<(
        &Name,
        &StationParams,
        &StationStatus,
        &mut Reliability,
        &mut CycleTimeRng,
        &mut QualityRng,
        &mut FailureRng,
        &mut RepairRng,
    )>();
    for (name, params, status, mut reliability, mut c, mut q, mut f, mut r) in
        stations.iter_mut(world)
    {
        (*c, *q, *f, *r) = station_streams(branch_seed, name);
        reliability.until_failure_s = sample_exponential(&mut f, params.mtbf_s);
        if *status == StationStatus::Down {
            reliability.repair_left_s = sample_exponential(&mut r, params.mttr_s);
        }
    }
}
// ANCHOR_END: branch

/// Like [`branch`], but keeps the futures the state had already drawn.
pub fn branch_streams_only(world: &mut World, branch_seed: u64) {
    let mut stations = world.query::<(
        &Name,
        &mut CycleTimeRng,
        &mut QualityRng,
        &mut FailureRng,
        &mut RepairRng,
    )>();
    for (name, mut c, mut q, mut f, mut r) in stations.iter_mut(world) {
        (*c, *q, *f, *r) = station_streams(branch_seed, name);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn conveyor(capacity: usize, entered: &[f64]) -> Conveyor {
        Conveyor {
            capacity,
            transit_s: 20.0,
            load: entered
                .iter()
                .enumerate()
                .map(|(i, &entered_at_s)| Carried {
                    part: Entity::from_raw_u32(i as u32 + 1).unwrap(),
                    entered_at_s,
                })
                .collect(),
        }
    }

    #[test]
    fn a_conveyor_delivers_in_order_once_the_transit_time_has_passed() {
        let mut belt = conveyor(3, &[0.0, 5.0]);
        assert!(belt.has_room());
        assert_eq!(belt.pop_arrived(19.5), None);
        let first = belt.load[0].part;
        assert_eq!(belt.pop_arrived(20.0), Some(first));
        // The second part got on 5 s later, and arrives 5 s later.
        assert_eq!(belt.pop_arrived(20.0), None);
        let second = belt.load[0].part;
        assert_eq!(belt.pop_arrived(25.0), Some(second));
        assert!(belt.load.is_empty());
        assert_eq!(belt.pop_arrived(100.0), None);
    }

    #[test]
    fn a_full_conveyor_has_no_room() {
        assert!(!conveyor(2, &[0.0, 1.0]).has_room());
        assert!(conveyor(3, &[0.0, 1.0]).has_room());
    }

    #[test]
    fn simulated_times_print_as_hours_minutes_seconds() {
        assert_eq!(hms(0.0), "0:00:00");
        assert_eq!(hms(7200.0), "2:00:00");
        assert_eq!(hms(3725.4), "1:02:05");
        assert_eq!(hms(59.5), "0:01:00");
        assert_eq!(hms(90_000.0), "25:00:00");
    }

    #[test]
    fn a_new_line_has_its_stations_in_order_and_conveyors_between_them() {
        let mut app = build_app(demo_setup());
        let world = app.world_mut();
        let line = spawn_line(world);
        assert_eq!(line_entity(world), Some(line));
        assert_eq!(check_references(world), Vec::<String>::new());
        let start = snapshot(world);
        let names: Vec<&str> = start.stations.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, ["Saw", "Mill", "Drill"]);
        assert_eq!(start.conveyors, [Vec::new(), Vec::new()]);
        assert_eq!(start.clock.now_s, 0.0);
        assert_eq!(start.run_state, RunState::Running);
        // Every station drew its first time to failure from its own stream.
        let (_, _, mut failure, _) = station_streams(7, "Mill");
        let mtbf_s = 1.5 * 3600.0;
        assert_eq!(
            start.stations[1].reliability.until_failure_s,
            sample_exponential(&mut failure, mtbf_s)
        );
        assert_eq!(start.stations[1].streams.2, failure.0);
    }

    #[test]
    fn a_paused_line_keeps_its_state() {
        let mut app = build_app(demo_setup());
        spawn_line(app.world_mut());
        run_until(&mut app, 1.0);
        set_run_state(app.world_mut(), RunState::Paused);
        let before = snapshot(app.world_mut());
        for _ in 0..3 {
            app.update();
        }
        assert_eq!(snapshot(app.world_mut()), before);
    }

    #[test]
    #[should_panic(expected = "the line does not run")]
    fn running_a_paused_line_until_later_fails_instead_of_waiting_forever() {
        let mut app = build_app(demo_setup());
        spawn_line(app.world_mut());
        set_run_state(app.world_mut(), RunState::Paused);
        run_until(&mut app, 1.0);
    }

    #[test]
    fn branching_without_redrawing_keeps_the_drawn_futures() {
        let mut app = build_app(demo_setup());
        spawn_line(app.world_mut());
        run_until(&mut app, 1.0);
        let before = snapshot(app.world_mut());
        branch_streams_only(app.world_mut(), 99);
        let after = snapshot(app.world_mut());
        for (old, new) in before.stations.iter().zip(&after.stations) {
            assert_eq!(new.reliability, old.reliability);
            assert_ne!(new.streams, old.streams);
            let (c, q, f, r) = station_streams(99, &new.name);
            assert_eq!(new.streams, (c.0, q.0, f.0, r.0));
        }
    }
}
