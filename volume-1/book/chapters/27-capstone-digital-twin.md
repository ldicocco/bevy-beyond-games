# Chapter 27 · Capstone: A Production-Line Digital Twin

A *digital twin* is an executable model of a physical system that mirrors its
structure, its parameters and, ideally, its live state. Plant engineers use twins
to answer questions that are too expensive or too risky to ask the real line:
what happens to throughput if the mill gets a faster spindle? How much buffer
space do we need between drilling and washing? Which station should maintenance
look at first? The twin runs faster than real time, it can be paused and
inspected, and the same model can feed a 3D control-room view, a batch study
running overnight on a server, and a web dashboard.

This chapter builds such a twin with everything this volume has covered. You will
not meet many new APIs here. What is new is the *design*: how to split an
application into crates and plugins so that the simulation stays pure and
testable, how the visualization attaches to a model that does not know it is
being drawn, and how one core serves three very different front ends. Every
decision is explained, because in your own projects you will face the same ones.

**In this chapter you will learn:**
- How to organize a Bevy application as a workspace of crates with one-way
  dependencies, and why the simulation core must not depend on rendering.
- How to model a production line with entities, enum components, relationships
  and buffers stored inside components.
- How to write a deterministic, time-stepped simulation in `FixedUpdate` with
  ordered system sets and per-entity random streams.
- How to compute KPIs (throughput, WIP, lead time, utilization, OEE) and validate
  the model with Little's law in integration tests.
- How to attach a 3D view, picking and a BSN dashboard to the model from a
  separate plugin.
- How to run the same core headless: fast-forward batch runs, CSV export and a
  Bevy Remote Protocol server.

## What we are building

The plant is a five-step machining line for pump housings: **Saw**, **Mill**,
**Drill**, **Wash** and **Inspect**. Between two consecutive stations a conveyor
carries parts and doubles as a buffer with room for four parts. Each station
has a stochastic processing time, breaks down from time to time and needs a
repair, and scraps a small fraction of the parts it processes. The first station
always has raw material; finished parts leave the line after inspection.

The twin must:

1. simulate the line faster than real time, reproducibly (same seed, same result);
2. measure the usual shop-floor KPIs: throughput, work in progress (WIP), lead
   time, utilization and Overall Equipment Effectiveness (OEE);
3. show the line in 3D with stations colored by status and parts moving on the
   conveyors, with a dashboard, run controls and a station inspector;
4. run without a window: simulate a whole shift in a fraction of a second, print a
   report, write a CSV file, or serve its live state over BRP;
5. be covered by tests that run in plain `cargo test`.

Here is the end result, two simulated hours into a run (seed 3, with Mill
selected). The top bar shows the KPIs and the run controls. Mill, the slowest
station, broke down twelve minutes earlier: it is red, the Saw upstream of it is blocked
because the conveyor between them is full, and every station downstream has run
out of work. The bottom-left panel lists the most recent breakdowns, and the
inspector on the right shows Mill's statistics.

![The windowed twin: KPI bar with run controls, the line in 3D with status colors (Mill down, Saw blocked, the rest starved), the alarm list and the station inspector.](../images/screens/ch27_twin_app.png)

## Architecture: three crates, two plugins, three front ends

The code lives in three crates under `code/crates/`:

| Crate | Kind | Contents |
|-|-|-|
| `twin-core` | library | `TwinCorePlugin`: model, simulation, events, KPIs, run control, tests |
| `twin-viz` | library | `TwinVizPlugin`: 3D scene, camera, picking, dashboard |
| `twin-app` | binaries | `twin-app` (window) and `twin-headless` (batch / BRP) |

The snippets in this chapter come from these files. In `twin-core/src/`: `lib.rs`
(the plugin and its system sets), `model.rs` (components and relationships),
`config.rs` (the demo line), `sim.rs` (the simulation systems), `events.rs`,
`control.rs` (run control) and `kpi.rs`; the tests are in `twin-core/tests/line.rs`.
In `twin-viz/src/`: `lib.rs`, `scene3d.rs`, `camera.rs`, `inspector.rs` and
`dashboard.rs`. The binaries are `twin-app/src/main.rs` and
`twin-app/src/bin/twin-headless.rs`.

The dependency arrows only point one way: the viz crate knows the core's
components, the binaries know both, and the core knows nobody. The two binaries
share one package for convenience (and a small library with the command-line
parsing and the reports). A production setup would give `twin-headless` a package
of its own, so that building the server never compiles `twin-viz`.

![Crates, plugins and front ends of the twin. Arrows mean "depends on".](../images/ch27-architecture.svg)

### Why the core has no rendering

It is tempting to write a simulation and its visualization as one plugin: the
system that moves a part could just as well update its `Transform`. Resist it.
Keeping the core free of anything visual buys you four things:

- **Headless use for free.** The batch runner and the BRP server are short,
  because the core runs under `MinimalPlugins` (Chapter 4). No window, no
  GPU, no assets: it runs on a CI machine, in a container, or in a test.
- **Speed.** A headless fast-forward runs tens of thousands of times faster than
  real time (you will see the numbers below). Nothing in the hot loop computes a
  transform or touches a mesh.
- **Testability.** Integration tests build the same `App` the headless binary
  builds. If a test passes, the windowed twin runs the same simulation.
- **Replaceable views.** The 3D view is one consumer among several. A web
  dashboard reading BRP, a CSV report and a test assertion are others. None of
  them needs a change in the core.

The rule is enforced by structure, not by discipline: `twin-core` never imports a
rendering type, and the viz crate attaches its components to the core's entities
from the outside.

> [!NOTE]
> Cargo features are unified per build. `twin-core` depends on the course's
> workspace Bevy, which has rendering features enabled because the other crates
> need them; the core simply never *uses* them. In a product you would give the
> core its own trimmed dependency, for example `bevy = { version = "0.20",
> default-features = false, features = ["std", "bevy_state", ...] }`, so that a
> headless build never compiles the renderer. Chapter 28 shows exactly that.

### Plugin boundaries and contracts

Each library crate exports one plugin and a small public surface:

- `TwinCorePlugin { config: LineConfig }` registers the model, the systems, the
  messages and the state. It *requires* `MinimalPlugins` or `DefaultPlugins` plus
  `StatesPlugin` (included in `DefaultPlugins`). It does not add them itself:
  adding a plugin twice panics, and the application, not the library, decides
  which runner and which clock to use.
- `SimSystems` (a public `SystemSet`) and `TwinStartup` let other plugins order
  their systems relative to the simulation without knowing its systems.
- The run control is *data*: `NextState<SimState>` and the `SimSpeed` resource.
  A button, a key, a test and a remote client all control the twin the same way.
- `TwinVizPlugin` requires `DefaultPlugins` and the core plugin. It adds its own
  components to the core's entities and reads the core's data, but the only core
  data it ever writes are the two control values.

```rust
/// The phases of one simulation tick, in order. Public so that other
/// plugins can schedule their own systems relative to the simulation.
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SimSystems {
    /// Time accounting for the state each station was in during the tick.
    Account,
    /// Breakdowns and repairs.
    Reliability,
    /// Work on the parts inside the stations.
    Process,
    /// Moving parts between stations and conveyors.
    Transfer,
    /// KPIs and history (read-only with respect to the model).
    Measure,
}

/// Startup set in which the line entities are spawned.
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TwinStartup;
```

## The model as data

![The entity model. Green rows are the core's components; gray italic rows are added by the visualization plugin.](../images/ch27-entity-model.svg)

### Entities and relationships

There are four kinds of entities: one line, five stations, four conveyors, and the
parts, which are spawned at the head of the line and despawned when they leave it.

A station belongs to a line. That is a foreign key, and Chapter 8 taught you to
express foreign keys as relationships:

```rust
/// Marker for the entity that represents a whole production line.
/// Its human-readable name is stored in Bevy's `Name` component.
#[derive(Component, Reflect, Debug, Default, Clone)]
#[reflect(Component)]
pub struct ProductionLine;

/// Relationship (the "foreign key"): this station belongs to that line.
#[derive(Component, Reflect, Debug)]
#[reflect(Component)]
#[relationship(relationship_target = LineStations)]
pub struct StationOf(pub Entity);

/// The reverse side, maintained by Bevy: all stations of a line, in the
/// order they were added (which is the order of the process steps).
/// `linked_spawn` despawns the stations together with the line.
#[derive(Component, Reflect, Debug)]
#[reflect(Component)]
#[relationship_target(relationship = StationOf, linked_spawn)]
pub struct LineStations(Vec<Entity>);
```

`StationOf` is the source of truth; Bevy maintains `LineStations` through
component hooks. Because a `Vec<Entity>` relationship target keeps insertion order,
`LineStations` is also the ordered list of process steps, which the transfer
system will need. `linked_spawn` despawns the stations together with the line.

Conveyors are linked to their stations with two more relationships, and here the
targets hold a single `Entity`, which makes them one-to-one:

```rust
/// A conveyor (buffer) between two stations: a FIFO with a capacity and a
/// transit time. The parts on it are kept in order inside the component,
/// so moving a part is a cheap, immediate mutation (no archetype change).
#[derive(Component, Reflect, Debug, Clone)]
#[reflect(Component)]
pub struct Conveyor {
    pub capacity: usize,
    pub transit_s: f32,
    /// Front = oldest part (the next one to leave).
    pub load: VecDeque<Carried>,
}

/// A part riding on a conveyor and the simulated time it got on.
#[derive(Reflect, Debug, Clone, Copy)]
pub struct Carried {
    pub part: Entity,
    pub entered_at: f64,
}

impl Conveyor {
    pub fn has_room(&self) -> bool {
        self.load.len() < self.capacity
    }

    /// Removes and returns the front part if it has reached the end.
    pub fn pop_arrived(&mut self, now: f64) -> Option<Entity> {
        let front = self.load.front()?;
        if now - front.entered_at >= f64::from(self.transit_s) {
            self.load.pop_front().map(|carried| carried.part)
        } else {
            None
        }
    }
}

/// Relationship on a conveyor: the station that loads it.
#[derive(Component, Reflect, Debug)]
#[reflect(Component)]
#[relationship(relationship_target = Outfeed)]
pub struct FromStation(pub Entity);

/// Relationship on a conveyor: the station it delivers to.
#[derive(Component, Reflect, Debug)]
#[reflect(Component)]
#[relationship(relationship_target = Infeed)]
pub struct ToStation(pub Entity);

/// On a station: the conveyor it unloads onto (one-to-one, kept by Bevy).
/// The last station of a line has none: its parts leave the line.
#[derive(Component, Reflect, Debug)]
#[reflect(Component)]
#[relationship_target(relationship = FromStation, linked_spawn)]
pub struct Outfeed(Entity);

/// On a station: the conveyor it takes parts from (one-to-one, kept by
/// Bevy). The first station has none: raw material is always available.
#[derive(Component, Reflect, Debug)]
#[reflect(Component)]
#[relationship_target(relationship = ToStation)]
pub struct Infeed(Entity);
```

A station that has an `Outfeed` unloads onto that conveyor; the last station has
none, so its parts leave the line. A station with an `Infeed` takes parts from
that conveyor; the first station has none, so it releases new parts. The
topology of the line is answered by asking "does this component exist?", which is
exactly what `Option<&Infeed>` in a query does.

### What goes into a component, and what does not

Two modeling decisions deserve a closer look.

**Station status is an enum component**, not a set of marker components
(`Working`, `Down`, ...). A station is in exactly one state at a time, the state
changes every few seconds, and with markers each change would move the entity to
another archetype (Chapter 2). With an enum, a change is a write to one column,
and `Changed<StationStatus>` still tells the visualization which stations to
recolor.

**The parts on a conveyor are stored inside the `Conveyor` component**, as a FIFO
of `(part, entered_at)`. An alternative would be a relationship `OnConveyor(c)` on
each part. That would be elegant, but every transfer would then be a deferred
command (insert or remove a relationship component), the conveyor's contents
would only be up to date after the next sync point, and two stations touching the
same conveyor within one tick would see stale data. Keeping the queue in the
component makes a transfer an immediate, ordinary mutation. Parts are still
entities, so other plugins can attach their own components to them (the
visualization gives each part a mesh), but their *position in the process* is
owned by the conveyor or the station that holds them.

```rust
/// A processing station (a machine plus its operator).
#[derive(Component, Reflect, Debug, Clone)]
#[reflect(Component)]
#[require(StationStatus, WorkSlot, StationStats, Reliability)]
pub struct Station {
    /// Position of the station in the process, starting at 0.
    pub index: usize,
}

/// What a station is doing right now. Exactly one state at a time, so an
/// enum component is the natural model (one column, no archetype moves).
#[derive(Component, Reflect, Debug, Default, Clone, Copy, PartialEq, Eq, Hash)]
#[reflect(Component)]
pub enum StationStatus {
    /// Waiting for a part to arrive.
    #[default]
    Starved,
    /// Processing a part.
    Working,
    /// Holding a finished part because the next conveyor is full.
    Blocked,
    /// Broken down and under repair.
    Down,
}

/// The engineering parameters of a station (all durations in seconds of
/// simulated time).
#[derive(Component, Reflect, Debug, Clone)]
#[reflect(Component)]
pub struct StationParams {
    /// Mean processing time per part.
    pub mean_cycle_s: f32,
    /// Coefficient of variation (std. deviation / mean) of processing time.
    pub cycle_cv: f32,
    /// The design ("nameplate") cycle time, used for OEE performance.
    pub ideal_cycle_s: f32,
    /// Mean operating time between failures.
    pub mtbf_s: f32,
    /// Mean time to repair.
    pub mttr_s: f32,
    /// Probability that a processed part is found defective and scrapped.
    pub scrap_rate: f32,
}

/// The part a station is holding, if any, and the work left on it.
#[derive(Component, Reflect, Debug, Default, Clone)]
#[reflect(Component)]
pub struct WorkSlot {
    pub part: Option<Entity>,
    pub remaining_s: f32,
}

/// Failure bookkeeping: failures are *operation dependent*, so the clock
/// to the next failure only runs while the station is working.
#[derive(Component, Reflect, Debug, Default, Clone)]
#[reflect(Component)]
pub struct Reliability {
    pub until_failure_s: f32,
    pub repair_left_s: f32,
}

/// Each station owns its random number stream. Results then do not depend
/// on the order in which systems or queries visit stations.
#[derive(Component)]
pub struct StationRng(pub ChaCha8Rng);
```

Three details in this listing matter later. `#[require(...)]` gives every
`Station` its status, work slot, statistics and reliability state, so spawning
stays short. `StationParams` holds engineering data in seconds of simulated time.
And every station owns its random number generator, `StationRng`, which is the
key to determinism (more below). It is the only component without `Reflect`:
there is nothing useful a remote client could do with an RNG state.

Everything else derives `Reflect` with `#[reflect(Component)]` or
`#[reflect(Resource)]`. Thanks to the `reflect_auto_register` feature (part of
the `default_app` collection) these types are registered automatically, which is
what the BRP server below relies on to read them by name.

### Configuration and spawning

The line is described by a `LineConfig` resource. The default is the demo line:

```rust
impl Default for LineConfig {
    /// A five-step machining line for pump housings. Milling is the
    /// designed bottleneck; inspection scraps the most parts.
    fn default() -> Self {
        Self {
            name: "Line 1 - pump housings".to_string(),
            seed: 42,
            step_s: 0.5,
            stations: vec![
                //                  name   cycle s  cv  MTBF h  MTTR min  scrap
                StationConfig::new("Saw", 40.0, 0.15, 2.0, 6.0, 0.005),
                StationConfig::new("Mill", 55.0, 0.20, 1.5, 10.0, 0.010),
                StationConfig::new("Drill", 45.0, 0.20, 3.0, 5.0, 0.005),
                StationConfig::new("Wash", 35.0, 0.10, 4.0, 8.0, 0.0),
                StationConfig::new("Inspect", 30.0, 0.25, 6.0, 4.0, 0.020),
            ],
            conveyor_capacity: 4,
            conveyor_transit_s: 20.0,
            initial_parts_per_conveyor: 2,
        }
    }
}
```

A Startup system turns the configuration into entities:

```rust
/// Startup system: builds the line entity, its stations and the conveyors
/// between them, then places the initial work in progress.
pub fn spawn_line(
    mut commands: Commands,
    config: Res<LineConfig>,
    mut serials: ResMut<PartSerials>,
) {
    let line = commands
        .spawn((Name::new(config.name.clone()), ProductionLine))
        .id();

    let mut upstream: Option<Entity> = None;
    for (index, station) in config.stations.iter().enumerate() {
        let mut rng = ChaCha8Rng::seed_from_u64(station_seed(config.seed, index));
        let first_failure = sample_exponential(&mut rng, station.params.mtbf_s);
        let entity = commands
            .spawn((
                Name::new(station.name.clone()),
                Station { index },
                station.params.clone(),
                Reliability {
                    until_failure_s: first_failure,
                    repair_left_s: 0.0,
                },
                StationRng(rng),
                StationOf(line),
            ))
            .id();

        if let Some(from) = upstream {
            // Initial WIP: parts that have already reached the end of the
            // conveyor (entered one transit time "before" time zero).
            let load: VecDeque<Carried> = (0..config.initial_parts_per_conveyor)
                .map(|_| Carried {
                    part: commands.spawn(serials.new_part(0.0)).id(),
                    entered_at: -f64::from(config.conveyor_transit_s),
                })
                .collect();
            commands.spawn((
                Name::new(format!("Conveyor {} -> {}", index - 1, index)),
                Conveyor {
                    capacity: config.conveyor_capacity,
                    transit_s: config.conveyor_transit_s,
                    load,
                },
                FromStation(from),
                ToStation(entity),
            ));
        }
        upstream = Some(entity);
    }
}
```

Each station derives its own seed from the master seed and its index. The
conveyors start with two parts each: a twin is initialized from the current state
of the plant, and a real line is never empty. Those parts "entered" one transit
time before time zero, so they are waiting at the end of the belt when the
simulation starts.

## The simulation step

### Time-stepped, not event-driven

Classic factory simulators are *discrete-event* simulations: they keep a priority
queue of future events ("Mill finishes part 17 at t = 1302.4 s") and jump from
one event to the next. That is very efficient, and exact. This twin is
*time-stepped* instead: every tick of `FixedUpdate` advances the whole line by
`dt = 0.5 s` of simulated time. The reasons are practical:

- It is how Bevy's `FixedUpdate` and `Time<Fixed>` work (Chapter 9), so pausing,
  speeding up and fast-forwarding come for free.
- The state is always "now"; the visualization does not need to replay events.
- Each system is a simple loop over components, which is what ECS is good at.

The price is resolution: an event can be up to one step late. With cycle times
of 30 to 55 seconds, half a second is about 1 percent, well within the
uncertainty of the input data. If you need exactness, you can still embed an
event queue in a resource and process all events due within each step.

The plugin sets the fixed timestep to the configured step, so one `FixedUpdate`
run is one simulation step:

```rust
/// The simulation plugin. Configure it with a `LineConfig`.
#[derive(Default)]
pub struct TwinCorePlugin {
    pub config: LineConfig,
}

impl Plugin for TwinCorePlugin {
    fn build(&self, app: &mut App) {
        // The twin owns the fixed clock: one tick = one simulation step.
        app.insert_resource(Time::<Fixed>::from_seconds(self.config.step_s))
            .insert_resource(self.config.clone())
            .init_resource::<PartSerials>()
            .init_resource::<SimSpeed>()
            .init_resource::<LineKpis>()
            .init_resource::<KpiHistory>()
            .init_resource::<AlarmLog>()
            .add_message::<PartCompleted>()
            .add_message::<PartScrapped>()
            .add_observer(log_failure)
            .add_observer(log_repair);

        // Run control. Registering the state for reflection lets remote
        // clients read `State<SimState>` and write `NextState<SimState>`.
        app.init_state::<SimState>()
            .register_type_mutable_state::<SimState>()
            .add_systems(OnEnter(SimState::Paused), pause_clock)
            .add_systems(OnEnter(SimState::Running), resume_clock)
            .add_systems(PreUpdate, apply_speed.run_if(resource_changed::<SimSpeed>));

        app.add_systems(Startup, config::spawn_line.in_set(TwinStartup));

        // A tick is a short chain of small systems over a handful of
        // entities: far too little work to spread over threads. The
        // single-threaded executor skips the coordination overhead; it made
        // headless runs three to four times faster on the author's machine.
        app.edit_schedule(FixedUpdate, |schedule| {
            schedule.set_executor(SingleThreadedExecutor::new());
        });

        // One simulation tick. The chain makes the order explicit; Bevy
        // inserts sync points between the sets, so commands (spawned and
        // despawned parts, triggered events) are applied between phases.
        app.configure_sets(
            FixedUpdate,
            (
                SimSystems::Account,
                SimSystems::Reliability,
                SimSystems::Process,
                SimSystems::Transfer,
                SimSystems::Measure,
            )
                .chain()
                .run_if(in_state(SimState::Running)),
        )
        .add_systems(
            FixedUpdate,
            (
                account_time.in_set(SimSystems::Account),
                fail_and_repair.in_set(SimSystems::Reliability),
                advance_work.in_set(SimSystems::Process),
                transfer_parts.in_set(SimSystems::Transfer),
                (update_kpis, record_history)
                    .chain()
                    .in_set(SimSystems::Measure),
            ),
        );
    }
}
```

Two lines in the plugin deserve a comment. `init_state` and the `OnEnter`
systems are the run control, discussed below. And `edit_schedule` replaces the
executor of `FixedUpdate`. By default Bevy runs a schedule with the
multithreaded executor (Chapter 6), which analyzes which systems can run in
parallel and dispatches them to the task pool. A simulation tick here is six
small systems over ten entities, chained one after the other: there is nothing to
parallelize, but the coordination is paid on every one of the hundreds of
thousands of ticks of a batch run. With `SingleThreadedExecutor` the eight-hour
headless run below took 0.5 to 1.0 s instead of 2.4 to 2.7 s on an otherwise idle
machine, with bit-for-bit identical results. Measure before you copy this:
systems that iterate thousands of entities, or many independent systems, do
benefit from the multithreaded executor.

> [!NOTE]
> **Changed in 0.19:** the executor is set with
> `schedule.set_executor(SingleThreadedExecutor::new())`. Older code uses
> `set_executor_kind(ExecutorKind::SingleThreaded)`, which no longer exists.

### One tick as a recipe

The five sets run in a chain, every tick, as long as the state is `Running`:

1. **Account**: add `dt` to the time counter of each station's current status.
   This runs first, because the status at the start of the tick is the status
   *during* the tick.
2. **Reliability**: count down to the next failure (only while working) or the
   end of a repair.
3. **Process**: advance the work on each part; finished parts are scrapped or
   held for transfer.
4. **Transfer**: move finished parts onto the next conveyor or out of the line;
   pick up the next part.
5. **Measure**: update the KPIs and the hourly history.

Because the chain orders systems that use `Commands` before systems that read the
results (despawned parts, spawned parts), Bevy inserts sync points between the
sets automatically (Chapter 6). When `update_kpis` counts `Part` entities, the
spawns and despawns of this tick have already been applied.

Here is the reliability system:

```rust
/// Breakdowns and repairs. Failures are announced with entity events, so
/// any number of observers (alarm log, visualization, ...) can react.
pub(crate) fn fail_and_repair(
    time: Res<Time>,
    mut commands: Commands,
    mut stations: Query<(
        Entity,
        &StationParams,
        &mut StationStatus,
        &mut Reliability,
        &mut StationStats,
        &mut StationRng,
    )>,
) {
    let dt = time.delta_secs();
    for (entity, params, mut status, mut reliability, mut stats, mut rng) in
        &mut stations
    {
        match *status {
            StationStatus::Down => {
                reliability.repair_left_s -= dt;
                if reliability.repair_left_s <= 0.0 {
                    reliability.until_failure_s =
                        sample_exponential(&mut rng.0, params.mtbf_s);
                    // Failures only happen while working, so resume work.
                    *status = StationStatus::Working;
                    commands.trigger(StationRepaired { entity });
                }
            }
            StationStatus::Working => {
                reliability.until_failure_s -= dt;
                if reliability.until_failure_s <= 0.0 {
                    let repair_s = sample_exponential(&mut rng.0, params.mttr_s);
                    reliability.repair_left_s = repair_s;
                    *status = StationStatus::Down;
                    stats.failures += 1;
                    commands.trigger(StationFailed { entity, repair_s });
                }
            }
            StationStatus::Starved | StationStatus::Blocked => {}
        }
    }
}
```

Failures are *operation dependent*: the clock to the next failure only runs while
the station works, which is how wear-related breakdowns behave. Times between
failures and repair times are drawn from an exponential distribution, the
standard "memoryless" model. Processing times use a log-normal distribution: it
is always positive and right-skewed, as real cycle times are. Neither needs an
extra crate:

```rust
/// Exponentially distributed duration with the given mean (memoryless:
/// the classic model for time between failures).
pub fn sample_exponential(rng: &mut impl Rng, mean: f32) -> f32 {
    -mean * (1.0 - rng.random::<f32>()).ln()
}

/// Log-normally distributed duration with the given mean and coefficient
/// of variation: always positive and right-skewed, like real cycle times.
pub fn sample_lognormal(rng: &mut impl Rng, mean: f32, cv: f32) -> f32 {
    if cv <= 0.0 {
        return mean;
    }
    let sigma2 = (1.0 + cv * cv).ln();
    let mu = mean.ln() - 0.5 * sigma2;
    // Box-Muller transform: two uniforms -> one standard normal value.
    let u1 = rng.random::<f32>().max(f32::MIN_POSITIVE);
    let u2 = rng.random::<f32>();
    let z = (-2.0 * u1.ln()).sqrt() * (TAU * u2).cos();
    (mu + sigma2.sqrt() * z).exp()
}
```

Processing is equally short. A part that fails the quality check is despawned and
reported with a `PartScrapped` message; a good part leaves the station in the
`Blocked` state, meaning "finished, waiting to be moved on":

```rust
/// Processing. A finished part is either scrapped by the quality check or
/// held (status `Blocked`) until the transfer step moves it on.
pub(crate) fn advance_work(
    time: Res<Time>,
    mut commands: Commands,
    mut scrapped: MessageWriter<PartScrapped>,
    parts: Query<&Part>,
    mut stations: Query<(
        Entity,
        &StationParams,
        &mut WorkSlot,
        &mut StationStatus,
        &mut StationStats,
        &mut StationRng,
    )>,
) {
    let (dt, now) = (time.delta_secs(), time.elapsed_secs_f64());
    for (entity, params, mut slot, mut status, mut stats, mut rng) in &mut stations {
        if *status != StationStatus::Working {
            continue;
        }
        slot.remaining_s -= dt;
        if slot.remaining_s > 0.0 {
            continue;
        }
        let Some(part) = slot.part else { continue };
        if rng.0.random::<f32>() < params.scrap_rate {
            let released_at = parts.get(part).map_or(now, |p| p.released_at);
            scrapped.write(PartScrapped {
                part,
                station: entity,
                time_in_line_s: now - released_at,
            });
            commands.entity(part).despawn();
            slot.part = None;
            stats.scrapped += 1;
            *status = StationStatus::Starved;
        } else {
            stats.good += 1;
            *status = StationStatus::Blocked;
        }
    }
}
```

The transfer system is the heart of the line:

```rust
/// Moves parts between stations and conveyors. Stations are visited
/// downstream first (in reverse line order) so that a station that takes a
/// part off a conveyor frees room for its upstream neighbor in the same tick.
pub(crate) fn transfer_parts(
    time: Res<Time>,
    mut commands: Commands,
    lines: Query<&LineStations>,
    mut stations: Query<(
        Option<&Infeed>,
        Option<&Outfeed>,
        &StationParams,
        &mut WorkSlot,
        &mut StationStatus,
        &mut StationRng,
    )>,
    mut conveyors: Query<&mut Conveyor>,
    records: PartRecords,
) -> Result {
    let PartRecords {
        parts,
        mut serials,
        mut completed,
    } = records;
    let now = time.elapsed_secs_f64();
    for line_stations in &lines {
        for station in line_stations.iter().rev() {
            let (infeed, outfeed, params, mut slot, mut status, mut rng) =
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
                            entered_at: now,
                        });
                        slot.part = None;
                    }
                } else {
                    // End of the line: the part is finished.
                    let part_data = parts.get(part)?;
                    completed.write(PartCompleted {
                        part,
                        serial: part_data.serial,
                        lead_time_s: now - part_data.released_at,
                    });
                    commands.entity(part).despawn();
                    slot.part = None;
                }
                if slot.part.is_none() {
                    *status = StationStatus::Starved;
                }
            }

            // 2. Pick up the next part.
            if *status == StationStatus::Starved {
                let next = match infeed {
                    // Head of the line: raw material is always available.
                    None => Some(commands.spawn(serials.new_part(now)).id()),
                    Some(infeed) => {
                        conveyors.get_mut(infeed.conveyor())?.pop_arrived(now)
                    }
                };
                if let Some(part) = next {
                    slot.part = Some(part);
                    slot.remaining_s = sample_lognormal(
                        &mut rng.0,
                        params.mean_cycle_s,
                        params.cycle_cv,
                    );
                    *status = StationStatus::Working;
                }
            }
        }
    }
    Ok(())
}
```

Its last parameter, `PartRecords`, is a custom `SystemParam` that bundles the part
bookkeeping: the `Part` query, the `PartSerials` counter and the `PartCompleted` writer.

Walk through it once:

- It iterates the line's stations *in reverse*: downstream first. When Drill takes
  a part off the Mill-to-Drill conveyor, the slot it frees is available to Mill in
  the same tick. Iterating upstream first would add an artificial one-tick delay
  at every handoff.
- The system returns `Result`, so a missing entity becomes an error handed to
  Bevy's error handler (Chapter 14), which panics by default but can be replaced,
  and the `?` operator keeps the happy path readable.
- A station without `Outfeed` completes parts: it writes a `PartCompleted` message
  with the part's lead time and despawns it.
- A station without `Infeed` never starves: it spawns a new part through
  `PartSerials`, which also counts every part ever released (handy for a
  conservation test).
- `Commands::spawn` returns the new entity's id immediately, even though the
  entity is only created at the next sync point, so the station can store the id
  in its `WorkSlot` right away.

### Determinism

Run the twin twice with the same seed and you get bit-for-bit the same result.
That does not happen by accident in a multithreaded engine. Three choices make it
work:

- **One random stream per station.** If all stations shared one RNG resource, the
  sequence of numbers each station receives would depend on the order in which a
  query visits the stations, which depends on archetype layout and could change
  when you add an unrelated component. With `StationRng` each station consumes its
  own stream, in its own order, whatever the iteration order.
- **Explicit order where order matters.** The sets are chained, and the transfer
  system walks the stations in the order given by `LineStations`, not in query
  order.
- **A fixed timestep.** The step is 0.5 s of simulated time whatever the frame rate
  and the speed; at 600x the twin simply runs more steps per frame.

### Messages or observers?

The core reports what happens through two channels, chosen with the rules from
Chapter 7:

```rust
/// A good part left the end of the line.
#[derive(Message, Debug, Clone)]
pub struct PartCompleted {
    pub part: Entity,
    pub serial: u64,
    /// Time from release at the first station to completion.
    pub lead_time_s: f64,
}

/// A part failed the quality check at `station` and was removed.
#[derive(Message, Debug, Clone)]
pub struct PartScrapped {
    pub part: Entity,
    pub station: Entity,
    /// Time the part spent in the line before it was scrapped.
    pub time_in_line_s: f64,
}
```

Completed and scrapped parts are a *stream*: dozens per simulated hour, thousands
in a long run, consumed in batches by systems that run anyway (KPIs, CSV export).
Messages fit: they are cheap, buffered, and each reader keeps its own cursor.

```rust
/// A station broke down. Targets the station entity, so observers can
/// watch one specific machine or all of them.
#[derive(EntityEvent, Debug, Clone)]
pub struct StationFailed {
    pub entity: Entity,
    /// How long the repair will take (sampled when the failure happens).
    pub repair_s: f32,
}

/// A station is back in operation after a repair.
#[derive(EntityEvent, Debug, Clone)]
pub struct StationRepaired {
    pub entity: Entity,
}
```

Breakdowns are rare, targeted at one entity, and someone usually needs to react
*now*: log an alarm, page a technician, flash the station red. Entity events with
observers fit. The core itself observes them to maintain the alarm list:

```rust
/// Global observer: runs for every `StationFailed`, whichever station.
pub(crate) fn log_failure(
    failed: On<StationFailed>,
    time: Res<Time>,
    names: Query<&Name>,
    mut log: ResMut<AlarmLog>,
) {
    let station = names
        .get(failed.entity)
        .map_or("?".to_string(), Name::to_string);
    log.failures += 1;
    log.push(Alarm {
        at_s: time.elapsed_secs_f64(),
        text: if failed.repair_s < 60.0 {
            format!("DOWN, repair ~{:.0} s", failed.repair_s)
        } else {
            format!("DOWN, repair ~{:.0} min", failed.repair_s / 60.0)
        },
        station,
    });
}
```

Because `StationFailed` targets the station entity, a plugin can also observe a
single machine with `commands.entity(mill).observe(...)`, and a test can add its
own global observer to count failures, as you will see shortly.

### Run control: state and speed

```rust
/// Whether the simulation advances.
#[derive(States, Reflect, Debug, Default, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SimState {
    #[default]
    Running,
    Paused,
}

/// Simulated seconds per real second (1.0 = real time).
#[derive(Resource, Reflect, Debug, Clone, Copy, PartialEq)]
#[reflect(Resource)]
pub struct SimSpeed(pub f64);

impl Default for SimSpeed {
    fn default() -> Self {
        Self(1.0)
    }
}

/// Entering `Paused` stops the virtual clock, so no fixed steps accumulate
/// and the elapsed simulated time (the basis of every KPI) stands still.
pub(crate) fn pause_clock(mut time: ResMut<Time<Virtual>>) {
    time.pause();
}

pub(crate) fn resume_clock(mut time: ResMut<Time<Virtual>>) {
    time.unpause();
}
```

`SimState` is an ordinary Bevy state (Chapter 10). Entering `Paused` pauses
`Time<Virtual>`, so no fixed steps accumulate and the simulated clock stands
still; every simulation set also carries `run_if(in_state(SimState::Running))`.
`SimSpeed` maps onto the virtual clock's relative speed, with one trap:

```rust
/// Applies `SimSpeed` to the virtual clock whenever it changes.
pub(crate) fn apply_speed(
    speed: Res<SimSpeed>,
    strategy: Res<TimeUpdateStrategy>,
    mut time: ResMut<Time<Virtual>>,
) {
    time.set_relative_speed_f64(speed.0);
    // `Time<Virtual>` clamps every frame's *scaled* delta to `max_delta`
    // (250 ms by default). At 60 fps that silently caps the speed at about
    // 15x, so the cap has to grow with the speed. When time is driven
    // manually (tests, batch runs), the driver owns `max_delta` instead.
    if matches!(*strategy, TimeUpdateStrategy::Automatic) {
        time.set_max_delta(Duration::from_secs_f64(0.25 * speed.0.max(1.0)));
    }
}
```

`Time<Virtual>` limits how far it advances in one frame to `max_delta`, 250 ms by
default, and it applies the limit *after* scaling by the speed. At 60 frames per
second a frame lasts about 16.7 ms, so any speed above 15x would be clamped
silently: you would select 600x and get 15x. The system therefore raises the
limit with the speed. When a test or a batch runner drives the clock manually, it
sets `max_delta` itself, and the system leaves it alone.

## Measuring: KPIs and OEE

The KPI code only *reads* the model. You could delete it without changing a single
simulated part, which is a good test for whether a responsibility is in the right
place.

The line-level KPIs live in one reflectable resource:

```rust
/// Line-level KPIs. Raw counters plus derived values, all public and
/// reflectable so dashboards and remote clients can read them directly.
#[derive(Resource, Reflect, Debug, Default, Clone)]
#[reflect(Resource)]
pub struct LineKpis {
    pub sim_seconds: f64,
    pub completed: u64,
    pub scrapped: u64,
    /// Parts currently in the line (work in progress).
    pub wip: usize,
    /// Integral of WIP over time, for the time-averaged WIP.
    pub wip_area: f64,
    pub lead_time_sum_s: f64,
    /// Time in line of every part that left, good or scrapped.
    pub departed_time_sum_s: f64,
    // Derived values, refreshed every tick:
    pub throughput_per_hour: f64,
    pub avg_lead_time_min: f64,
    pub avg_wip: f64,
    /// Good output x bottleneck ideal cycle time / elapsed time.
    pub line_oee: f64,
}
```

and one system keeps them up to date:

```rust
pub(crate) fn update_kpis(
    time: Res<Time>,
    mut completed: MessageReader<PartCompleted>,
    mut scrapped: MessageReader<PartScrapped>,
    parts: Query<(), With<Part>>,
    stations: Query<&StationParams>,
    mut kpis: ResMut<LineKpis>,
) {
    for done in completed.read() {
        kpis.completed += 1;
        kpis.lead_time_sum_s += done.lead_time_s;
        kpis.departed_time_sum_s += done.lead_time_s;
    }
    for scrap in scrapped.read() {
        kpis.scrapped += 1;
        kpis.departed_time_sum_s += scrap.time_in_line_s;
    }
    // Spawns and despawns of this tick were applied at the sync point that
    // Bevy inserted before this system, so counting entities is exact.
    kpis.wip = parts.iter().count();
    kpis.wip_area += kpis.wip as f64 * time.delta_secs_f64();
    kpis.sim_seconds = time.elapsed_secs_f64();

    let hours = kpis.sim_seconds / 3600.0;
    let bottleneck_ideal_s = stations
        .iter()
        .map(|params| f64::from(params.ideal_cycle_s))
        .fold(0.0, f64::max);
    kpis.throughput_per_hour = ratio(kpis.completed as f64, hours);
    kpis.avg_lead_time_min = ratio(kpis.lead_time_sum_s, kpis.completed as f64) / 60.0;
    kpis.avg_wip = ratio(kpis.wip_area, kpis.sim_seconds);
    kpis.line_oee = ratio(kpis.completed as f64 * bottleneck_ideal_s, kpis.sim_seconds);
}
```

- **Throughput** is good parts per simulated hour.
- **WIP** is the number of `Part` entities. Its time average needs an integral,
  `wip_area`, accumulated every step.
- **Lead time** is the time from release to completion of good parts.
- **Line OEE** is good output times the bottleneck's ideal cycle time, divided by
  elapsed time: the share of time the line produced good parts at full speed.

Per station, OEE splits into the three classic factors. The implementation is a
method on `StationStats`, so the dashboard, the report and the tests all compute
it the same way:

```rust
/// Overall Equipment Effectiveness, split into its three classic factors.
#[derive(Reflect, Debug, Default, Clone, Copy, PartialEq)]
pub struct Oee {
    /// Share of planned time the station was not broken down.
    pub availability: f64,
    /// Ideal time for the parts produced / time the station was available.
    pub performance: f64,
    /// Good parts / all parts processed.
    pub quality: f64,
}

impl Oee {
    pub fn overall(&self) -> f64 {
        self.availability * self.performance * self.quality
    }
}

impl StationStats {
    /// Total simulated time accounted so far (the planned production time).
    pub fn planned_s(&self) -> f64 {
        self.starved_s + self.working_s + self.blocked_s + self.down_s
    }

    /// Share of time spent processing parts.
    pub fn utilization(&self) -> f64 {
        ratio(self.working_s, self.planned_s())
    }

    pub fn oee(&self, ideal_cycle_s: f32) -> Oee {
        let planned = self.planned_s();
        let available = planned - self.down_s;
        let processed = f64::from(self.good + self.scrapped);
        Oee {
            availability: ratio(available, planned),
            performance: ratio(processed * f64::from(ideal_cycle_s), available),
            quality: ratio(f64::from(self.good), processed),
        }
    }
}
```

Availability is the share of planned time the station was not broken down.
Performance compares the ideal time for the parts produced with the time the
station was available; starvation and blocking show up here, as they should,
since they are losses the station suffers. Quality is the share of good parts.
Their product simplifies to *good parts times ideal cycle time over planned
time*, which a unit test checks against a hand calculation.

## Testing the twin

The core's tests run with `cargo test -p twin-core`. Unit tests next to the code
check the distributions (a log-normal sample has the requested mean and
coefficient of variation), the conveyor FIFO, the OEE arithmetic, a breakdown
and its repair, the alarm log and the speed control.
Integration tests in `code/crates/twin-core/tests/line.rs` build a real app:

```rust
/// Fixed steps per `app.update()`: 600 x 0.5 s = 5 simulated minutes.
const STEPS_PER_UPDATE: u32 = 600;

fn test_app(config: LineConfig) -> App {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, StatesPlugin, TwinCorePlugin { config }))
        .insert_resource(TimeUpdateStrategy::FixedTimesteps(STEPS_PER_UPDATE));
    let step = app.world().resource::<Time<Fixed>>().timestep();
    app.world_mut()
        .resource_mut::<Time<Virtual>>()
        .set_max_delta(step * STEPS_PER_UPDATE);
    app.finish();
    app.cleanup();
    app
}

/// Advances the app until at least `hours` of simulated time have passed.
fn run_hours(app: &mut App, hours: f64) {
    let target = app.world().resource::<LineKpis>().sim_seconds + hours * 3600.0;
    // The first update only initializes the clocks, so loop on the result.
    while app.world().resource::<LineKpis>().sim_seconds < target - 1e-6 {
        app.update();
    }
}

fn kpis(app: &App) -> LineKpis {
    app.world().resource::<LineKpis>().clone()
}
```

This is Chapter 14's recipe with a clock made for fixed-step simulations:
`TimeUpdateStrategy::FixedTimesteps(n)` makes every `app.update()` advance the
clocks by exactly `n` fixed timesteps, so `FixedUpdate` runs exactly `n` times.
Raising `max_delta` is necessary for the same reason as in `apply_speed`: 600
steps of 0.5 s are 300 s, far beyond the default 250 ms limit.

The determinism test compares floating-point sums bit for bit, which is a much
stronger statement than "the KPIs are close":

```rust
#[test]
fn same_seed_gives_identical_results() {
    let run = |seed| {
        let mut app = test_app(LineConfig { seed, ..default() });
        run_hours(&mut app, 8.0);
        kpis(&app)
    };
    let (a, b, c) = (run(7), run(7), run(8));
    assert_eq!(a.completed, b.completed);
    assert_eq!(a.scrapped, b.scrapped);
    // Bit-for-bit identical floating-point results, not just "close".
    assert_eq!(a.lead_time_sum_s.to_bits(), b.lead_time_sum_s.to_bits());
    assert_ne!(
        (a.completed, a.lead_time_sum_s.to_bits()),
        (c.completed, c.lead_time_sum_s.to_bits()),
        "a different seed should give a different history"
    );
}
```

The most interesting test validates the model against queueing theory. *Little's
law* says that in any stable system the average number of items inside equals the
arrival (or departure) rate times the average time an item spends inside:
$L = \lambda W$. It holds regardless of distributions, so it is a powerful check
that the bookkeeping of WIP, departures and lead times is consistent:

```rust
#[test]
fn littles_law_holds_in_the_long_run() {
    let mut app = test_app(LineConfig::default());
    run_hours(&mut app, 200.0);
    let k = kpis(&app);
    // L = lambda * W: average WIP = departure rate x average time in line.
    let lambda_w = k.departed_time_sum_s / k.sim_seconds;
    let relative_error = (k.avg_wip - lambda_w).abs() / k.avg_wip;
    assert!(
        relative_error < 0.01,
        "L = {}, lambda*W = {lambda_w}",
        k.avg_wip
    );
}
```

Two more tests check the run control and the event plumbing. Pausing works
through the same `NextState` a button would write:

```rust
#[test]
fn a_paused_line_does_not_advance() {
    let mut app = test_app(LineConfig::default());
    run_hours(&mut app, 1.0);
    app.world_mut()
        .resource_mut::<NextState<SimState>>()
        .set(SimState::Paused);
    app.update(); // the state transition happens during this update
    let before = kpis(&app);
    for _ in 0..10 {
        app.update();
    }
    let after = kpis(&app);
    assert_eq!(before.sim_seconds, after.sim_seconds);
    assert_eq!(before.completed, after.completed);
}
```

and a test-only observer sees exactly as many failures as the alarm log and the
station statistics recorded:

```rust
/// Counts failures seen by an observer added by the test itself.
#[derive(Resource, Default)]
struct SeenFailures(u32);

#[test]
fn failures_reach_observers_and_statistics() {
    let mut app = test_app(LineConfig::default());
    app.init_resource::<SeenFailures>().add_observer(
        |_failed: On<StationFailed>, mut seen: ResMut<SeenFailures>| {
            seen.0 += 1;
        },
    );
    run_hours(&mut app, 24.0);

    let seen = app.world().resource::<SeenFailures>().0;
    let logged = app.world().resource::<AlarmLog>().failures;
    let mut stats = app.world_mut().query::<&StationStats>();
    let counted: u32 = stats.iter(app.world()).map(|s| s.failures).sum();
    assert!(seen > 5, "expected several failures in 24 h, saw {seen}");
    assert_eq!(seen, logged);
    assert_eq!(seen, counted);
}
```

Here is a real run:

```text
$ cargo test -p twin-core
...
running 10 tests
test kpi::tests::oee_matches_hand_calculation ... ok
test kpi::tests::empty_stats_do_not_divide_by_zero ... ok
test sim::tests::serials_count_every_released_part ... ok
test sim::tests::exponential_has_requested_mean ... ok
test sim::tests::conveyor_releases_parts_in_order_after_transit ... ok
test events::tests::the_alarm_log_keeps_the_newest_alarms_first ... ok
test sim::tests::a_working_station_breaks_down_and_resumes_after_the_repair ... ok
test sim::tests::lognormal_has_requested_mean_and_cv ... ok
test control::tests::a_manual_clock_keeps_its_own_frame_limit ... ok
test control::tests::speed_scales_the_virtual_clock_and_its_frame_limit ... ok

test result: ok. 10 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.03s

     Running tests/line.rs (...)

running 9 tests
test startup_builds_the_configured_line ... ok
test a_paused_line_does_not_advance ... ok
test history_has_one_row_per_hour ... ok
test fast_forward_matches_the_frame_driven_clock ... ok
test parts_are_conserved ... ok
test same_seed_gives_identical_results ... ok
test failures_reach_observers_and_statistics ... ok
test throughput_is_limited_by_the_bottleneck ... ok
test littles_law_holds_in_the_long_run ... ok

test result: ok. 9 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 17.39s
```

The 200-hour Little's-law test alone simulates 1.44 million steps; in the
course's dev profile (dependencies optimized, see Chapter 28) the whole suite
takes about 17 seconds.

## Running headless

The `twin-headless` binary has two modes. The default batch mode simulates a
number of hours as fast as possible:

```rust
fn batch(args: &Args) -> AppExit {
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        StatesPlugin,
        TwinCorePlugin {
            config: args.line_config(),
        },
    ));
    // Every update pretends that STEPS_PER_UPDATE fixed timesteps of real
    // time have passed, so `FixedUpdate` runs exactly that many times.
    // The virtual clock must be allowed to advance that far in one go.
    app.insert_resource(TimeUpdateStrategy::FixedTimesteps(STEPS_PER_UPDATE));
    let step = app.world().resource::<Time<Fixed>>().timestep();
    app.world_mut()
        .resource_mut::<Time<Virtual>>()
        .set_max_delta(step * STEPS_PER_UPDATE);

    // We drive the app ourselves instead of calling `app.run()`, so we
    // still own the World (and its results) when the loop ends.
    app.finish();
    app.cleanup();
    let started = Instant::now();
    let target_s = args.hours * 3600.0;
    while app.world().resource::<LineKpis>().sim_seconds < target_s {
        app.update();
    }
    let wall = started.elapsed().as_secs_f64();

    println!(
        "Simulated {} h (seed {}) in {wall:.2} s of wall time: {:.0}x real time\n",
        args.hours,
        args.seed,
        target_s / wall
    );
    print!("{}", kpi_report(app.world_mut()));
    let csv = history_csv(app.world().resource::<KpiHistory>());
    match std::fs::write(&args.csv, csv) {
        Ok(()) => println!("\nHourly KPIs written to {}", args.csv.display()),
        Err(error) => {
            eprintln!("could not write {}: {error}", args.csv.display());
            return AppExit::error();
        }
    }
    AppExit::Success
}
```

Instead of `app.run()`, the batch runner drives the app itself (Chapter 4):
`finish` and `cleanup` complete the plugin setup, and a plain `while` loop calls
`app.update()`. Each update runs 7,200 fixed steps, one simulated hour. When the
loop ends, the program still owns the `App`, so it can read the results from the
`World`. (`app.run()` would have consumed it.)

```sh
cargo run -p twin-app --bin twin-headless -- --hours 8 --seed 42
```

```text
Simulated 8 h (seed 42) in 0.63 s of wall time: 45373x real time

Line KPIs after 8.0 h
  output        478 good, 18 scrapped, 15 failures
  throughput    59.8 parts/h
  lead time     9.1 min (average)
  WIP           13 now, 9.57 average
  line OEE      82.2 %
  Little's law  L = 9.57, lambda * W = 9.39

station   avail   perf   qual    OEE   util starved blocked fails
Saw       98.8%  63.2%  99.4%  62.1%  70.1%    0.0%   28.7%     5
Mill      95.2%  89.2%  99.2%  84.2%  93.6%    0.0%    1.6%     2
Drill     96.2%  71.2%  99.6%  68.2%  77.2%   18.4%    0.6%     5
Wash      97.9%  54.3% 100.0%  53.2%  59.4%   37.9%    0.6%     2
Inspect   98.6%  46.3%  98.2%  44.8%  51.1%   47.5%    0.0%     1

Hourly KPIs written to twin_kpis.csv
```

Even in the dev profile, eight simulated hours (57,600 steps) take well under a
second. Now read the table like a production engineer. Mill is the bottleneck: it
has the highest utilization (93.6 percent) and is never starved, while the Saw
upstream of it is blocked 28.7 percent of the time (its outfeed conveyor is full
because Mill is busy) and the stations downstream are starved more and more the
farther they are from Mill. Line throughput, 59.8 parts per hour, stays below
the 65.5 parts per hour that Mill's mean cycle time of 55 s allows, mostly
because every minute Mill is down is a minute lost for the whole line.

The Little's-law line compares the time-averaged WIP with departure rate times
average time in line. After eight hours the two differ by about 2 percent: the
parts that were already in the line at time zero and the parts still in it at the
end distort a short horizon. Over 200 hours the integration test requires
agreement within 1 percent, and gets it.

The hourly history goes to a CSV file, ready for a spreadsheet or a plotting
library:

```text
hour,good_in_hour,scrapped_in_hour,wip,throughput_per_hour,avg_lead_time_min,line_oee
1,67,3,9,67.00,7.47,0.9213
2,60,0,7,63.50,8.55,0.8731
3,61,1,10,62.67,9.02,0.8617
4,37,3,16,56.25,9.40,0.7734
5,69,4,9,58.80,9.49,0.8085
6,65,2,10,59.83,9.26,0.8227
7,64,1,8,60.43,9.16,0.8309
8,55,4,13,59.75,9.15,0.8216
```

### Serving the live twin over BRP

With `--serve`, the same core runs at a chosen speed in (scaled) real time and
exposes its world through the Bevy Remote Protocol (Chapter 17), plus one custom
method:

```rust
fn serve(args: &Args) -> AppExit {
    let target_s = args.hours * 3600.0;
    App::new()
        .add_plugins((
            // 60 updates per second of real time, like a display would do.
            MinimalPlugins.set(ScheduleRunnerPlugin::run_loop(
                Duration::from_secs_f64(1.0 / 60.0),
            )),
            StatesPlugin,
            TwinCorePlugin {
                config: args.line_config(),
            },
            RemotePlugin::default().with_method_main("twin/kpis", kpis_method),
            RemoteHttpPlugin::default(),
        ))
        .insert_resource(SimSpeed(args.speed))
        .add_systems(Last, move |world: &mut World| {
            if world.resource::<LineKpis>().sim_seconds >= target_s {
                print!("{}", kpi_report(world));
                world.write_message(AppExit::Success);
            }
        })
        .run()
}

/// A custom BRP method: a compact JSON summary for external dashboards.
fn kpis_method(
    In(_params): In<Option<Value>>,
    kpis: Res<LineKpis>,
    state: Res<State<SimState>>,
    stations: Query<(&Name, &StationStatus)>,
) -> BrpResult {
    let statuses: serde_json::Map<String, Value> = stations
        .iter()
        .map(|(name, status)| (name.to_string(), json!(format!("{status:?}"))))
        .collect();
    Ok(json!({
        "sim_hours": kpis.sim_seconds / 3600.0,
        "state": format!("{:?}", state.get()),
        "throughput_per_hour": kpis.throughput_per_hour,
        "wip": kpis.wip,
        "line_oee": kpis.line_oee,
        "stations": statuses,
    }))
}
```

Note `MinimalPlugins.set(ScheduleRunnerPlugin::run_loop(...))`: the plugin group
already contains a `ScheduleRunnerPlugin`, so you *replace* its configuration
instead of adding a second one. Start the server for one simulated hour at 600x
(six seconds of wall time):

```sh
cargo run -p twin-app --bin twin-headless -- --serve --speed 600 --hours 1
```

While it runs, any HTTP client can talk to it. The custom method first (the
output is formatted with `python3 -m json.tool`):

```sh
curl -s -X POST http://127.0.0.1:15702 -d '{"jsonrpc":"2.0","id":1,"method":"twin/kpis"}'
```

```json
{
  "jsonrpc": "2.0",
  "id": 1,
  "result": {
    "line_oee": 0.9645362431800467,
    "sim_hours": 0.35638888888888887,
    "state": "Running",
    "stations": {
      "Drill": "Working",
      "Inspect": "Working",
      "Mill": "Working",
      "Saw": "Working",
      "Wash": "Working"
    },
    "throughput_per_hour": 70.14809041309431,
    "wip": 9
  }
}
```

The built-in `world.query` reads any reflected component by its type path. Here
it asks for the name and status of every entity with a `Station` component (the
`components` objects of the result, one per line):

```sh
curl -s -X POST http://127.0.0.1:15702 -d '{"jsonrpc":"2.0","id":2,
  "method":"world.query","params":{
    "data":{"components":["bevy_ecs::name::Name","twin_core::model::StationStatus"]},
    "filter":{"with":["twin_core::model::Station"]}}}'
```

```text
{"bevy_ecs::name::Name": "Saw", "twin_core::model::StationStatus": "Working"}
{"bevy_ecs::name::Name": "Mill", "twin_core::model::StationStatus": "Working"}
{"bevy_ecs::name::Name": "Drill", "twin_core::model::StationStatus": "Starved"}
{"bevy_ecs::name::Name": "Wash", "twin_core::model::StationStatus": "Starved"}
{"bevy_ecs::name::Name": "Inspect", "twin_core::model::StationStatus": "Starved"}
```

Control works the same way. Because the plugin registers `SimState` with
`register_type_mutable_state`, a client can pause the twin by inserting a
`NextState<SimState>` resource, exactly what the dashboard's button does:

```sh
curl -s -X POST http://127.0.0.1:15702 -d '{"jsonrpc":"2.0","id":3,
  "method":"world.insert_resources","params":{
    "resource":"bevy_state::state::resources::NextState<twin_core::control::SimState>",
    "value":{"Pending":"Paused"}}}'
```

Two `twin/kpis` calls one second apart then both report `"state": "Paused"` and
the same `sim_hours` (0.3703 in this run); inserting `{"Pending":"Running"}`
resumes the run. A `world.mutate_resources` request with the resource
`twin_core::control::SimSpeed`, the path `.0` and a new value changes the speed.
When the hour is over, the server prints the same report as the batch mode and
exits:

```text
Line KPIs after 1.0 h
  output        67 good, 3 scrapped, 0 failures
  throughput    66.8 parts/h
...
```

The 67 good and 3 scrapped parts are exactly the first row of the batch run's
CSV above: pausing, changing the speed and a different clock driver do not change
the simulated history, only how fast it is produced.

## The visualization plugin

`TwinVizPlugin` turns the model into a 3D scene and a dashboard. Its structure
mirrors the core's: small systems, each with one job.

```rust
pub struct TwinVizPlugin;

impl Plugin for TwinVizPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((FeathersPlugins, TwinCameraPlugin))
            .insert_resource(UiTheme(create_dark_theme()))
            .insert_resource(ClearColor(Color::srgb(0.09, 0.10, 0.12)))
            .init_resource::<SelectedStation>();

        // 3D view. The assets must exist before the core spawns the line,
        // because the observers below decorate stations as they appear.
        app.add_systems(Startup, scene3d::setup_scene.before(TwinStartup))
            .add_observer(scene3d::decorate_station)
            .add_observer(scene3d::decorate_conveyor)
            .add_observer(scene3d::decorate_part)
            .add_systems(Update, (scene3d::recolor_stations, scene3d::place_parts));

        // Picking, inspector and labels.
        app.add_observer(inspector::make_station_pickable)
            .add_observer(inspector::spawn_station_label)
            .add_systems(
                Startup,
                (
                    dashboard::dashboard.spawn(),
                    inspector::inspector_panel.spawn(),
                ),
            )
            .add_systems(
                Update,
                (
                    inspector::deselect_on_escape,
                    inspector::highlight_selection,
                    inspector::update_inspector,
                    inspector::position_labels,
                ),
            );

        // Dashboard. The KPI cards and the alarm list are updated only when their
        // data changed; the other systems run every frame.
        app.add_systems(
            Update,
            (
                dashboard::update_kpi_cards
                    .run_if(resource_changed::<twin_core::kpi::LineKpis>),
                dashboard::update_header,
                dashboard::sync_controls,
                dashboard::update_alarms
                    .run_if(resource_changed::<twin_core::events::AlarmLog>),
                dashboard::keyboard_pause,
            ),
        );
    }
}
```

### Decorating the model's entities

The visualization never spawns its own copy of a station. It adds rendering
components to the core's entities when they appear, with lifecycle observers
(`On<Add<T>>`, the 0.20 syntax):

```rust
/// Lifecycle observer: runs once for every station the core spawns.
pub(crate) fn decorate_station(
    add: On<Add<Station>>,
    stations: Query<(&Station, &StationStatus)>,
    config: Res<LineConfig>,
    assets: Res<VizAssets>,
    mut commands: Commands,
) -> Result {
    let (station, status) = stations.get(add.entity)?;
    let floor = station_position(station.index, config.stations.len());
    commands.entity(add.entity).insert((
        Mesh3d(assets.station_mesh.clone()),
        MeshMaterial3d(assets.status_material(*status)),
        Transform::from_translation(floor + Vec3::Y * STATION_SIZE.y / 2.0),
    ));
    Ok(())
}
```

This is the ECS answer to the "view" in MVC. The station entity *is* the model
row; the mesh, material and transform are extra columns that only the view cares
about. When a part is despawned by the core, its mesh disappears with it; there is
no second set of entities to keep in sync. The only ordering constraint is that
the shared meshes and materials exist before the first station is spawned, which
the plugin expresses with `setup_scene.before(TwinStartup)`, using the public set
of the core.

Station colors follow the status, and change detection makes this nearly free:

```rust
/// Change detection keeps this cheap: only stations whose status changed
/// since the last frame are visited.
pub(crate) fn recolor_stations(
    assets: Res<VizAssets>,
    mut stations: Query<
        (&StationStatus, &mut MeshMaterial3d<StandardMaterial>),
        Changed<StationStatus>,
    >,
) {
    for (status, mut material) in &mut stations {
        material.0 = assets.status_material(*status);
    }
}
```

### Smooth motion from a stepped simulation

At real-time speed the simulation steps only twice per second, but the screen
refreshes 60 times per second. Positions are therefore computed from a continuous
"now": the fixed clock's elapsed time plus its *overstep*, the virtual time that
has accumulated but not yet been consumed by a fixed step:

```rust
/// Positions every part from the simulation state. The simulation advances
/// in discrete 0.5 s steps; adding the fixed clock's overstep gives a
/// continuous "now", so parts glide smoothly even at real-time speed.
pub(crate) fn place_parts(
    fixed: Res<Time<Fixed>>,
    conveyors: Query<(&Conveyor, &Transform), Without<Part>>,
    stations: Query<(&WorkSlot, &Transform), (With<Station>, Without<Part>)>,
    mut parts: Query<&mut Transform, With<Part>>,
) {
    let now = fixed.elapsed_secs_f64() + fixed.overstep().as_secs_f64();
    for (conveyor, belt) in &conveyors {
        // The belt mesh is 1 m long, scaled along X to the real length.
        let travel = belt.scale.x - PART_SIZE;
        let start = belt.translation - Vec3::X * travel / 2.0;
        let slot = 1.0 / conveyor.capacity.max(1) as f32;
        for (queue_position, carried) in conveyor.load.iter().enumerate() {
            let elapsed = (now - carried.entered_at) / f64::from(conveyor.transit_s);
            // Parts accumulate at the end of the belt, one slot apart.
            let along = (elapsed.clamp(0.0, 1.0) as f32)
                .min(1.0 - queue_position as f32 * slot);
            if let Ok(mut transform) = parts.get_mut(carried.part) {
                transform.translation =
                    start + Vec3::new(along * travel, (0.12 + PART_SIZE) / 2.0, 0.0);
            }
        }
    }
    for (slot, station) in &stations {
        if let Some(part) = slot.part
            && let Ok(mut transform) = parts.get_mut(part)
        {
            transform.translation =
                station.translation + Vec3::Y * (STATION_SIZE.y + PART_SIZE) / 2.0;
        }
    }
}
```

A part's position along the belt is the fraction of the transit time it has
spent on it, capped so that waiting parts queue up one slot apart at the end of
the belt. Parts inside a station sit on top of it. Nothing here is stored: the
transform is a pure function of the simulation state and the clock.

### Camera: the built-in pan-orbit controller

Bevy 0.20 ships the `PanOrbitCamera` in `bevy_camera_controller` (feature
`pan_orbit_camera`). It is deliberately input-agnostic: `DefaultPanOrbitCameraPlugins`
moves the camera, but which gestures start an orbit, a pan or a zoom is up to
you. Without an input mapping, the camera does not move at all.

> [!IMPORTANT]
> **New in 0.20:** `DefaultPanOrbitCameraPlugins` does not read the mouse by
> itself. Bevy's examples wire it up with a custom input plugin
> (`examples/camera/pan_orbit_camera_custom_input_plugin.rs`). The controller also
> uses picking hits as the pivot point, so it needs a picking backend such as
> `MeshPickingPlugin`.

The twin's mapping keeps the left button free for selecting stations:

```rust
fn mouse_to_camera(
    buttons: Res<ButtonInput<MouseButton>>,
    mut wheel: MessageReader<MouseWheel>,
    mut pointer_inputs: MessageReader<PointerInput>,
    pointer_map: Res<PointerMap>,
    interactions: Query<&PointerInteraction>,
    windows: Query<(), With<Window>>,
    mut cameras: Query<(&mut PanOrbitCamera, &GlobalTransform)>,
) {
    let Ok((mut camera, camera_transform)) = cameras.single_mut() else {
        return;
    };
    // The point under the mouse (from picking), in the camera's view space:
    // orbiting and zooming pivot around it, like in CAD tools.
    let anchor = pointer_map
        .get_entity(PointerId::Mouse)
        .and_then(|pointer| interactions.get(pointer).ok())
        .and_then(|interaction| interaction.get_nearest_hit())
        .filter(|(entity, _)| !windows.contains(*entity))
        .and_then(|(_, hit)| hit.position)
        .map(|world| {
            let view_from_world = camera_transform.to_matrix().as_dmat4().inverse();
            view_from_world.transform_point3(world.as_dvec3())
        });

    let zoom: f32 = wheel
        .read()
        .map(|w| match w.unit {
            MouseScrollUnit::Line => w.y * 150.0,
            MouseScrollUnit::Pixel => w.y,
        })
        .sum();
    let drag: Vec2 = pointer_inputs
        .read()
        .filter(|input| input.pointer_id == PointerId::Mouse)
        .filter_map(|input| match input.action {
            PointerAction::Move { delta } => Some(delta),
            _ => None,
        })
        .sum();

    if buttons.just_pressed(MouseButton::Right) {
        camera.start_orbit(anchor);
    } else if buttons.just_pressed(MouseButton::Middle) {
        camera.start_pan(anchor);
    } else if zoom != 0.0 && !camera.is_actively_controlled() {
        camera.start_zoom(anchor);
    }

    if camera.is_actively_controlled() {
        camera.send_screenspace_input(drag);
        camera.send_zoom_input(zoom);
    }

    // A wheel-only motion ends once the smoothed zoom velocity has decayed.
    let zoom_done = camera.current_motion.is_zooming_only()
        && camera.current_motion.inputs().is_some_and(|inputs| {
            inputs.zoom_velocity_abs(camera.smoothing.zoom.mul_f32(2.0)) <= 0.0
        });
    if buttons.any_just_released([MouseButton::Right, MouseButton::Middle]) || zoom_done
    {
        camera.end_move();
    }
}
```

A motion is started with `start_orbit`, `start_pan` or `start_zoom`, fed with
screen-space deltas and zoom amounts while it lasts, and ended with `end_move`.
The anchor is the point under the mouse, converted to the camera's view space; if
nothing is hit (or only the window itself), the controller falls back to the last
known depth, which `with_initial_anchor_depth` initializes to the distance of the
line.

### Picking and the inspector

Every station gets an entity observer for clicks (the flat pointer events of
0.20, Chapter 22). The selection is a resource; a gizmo draws a box around the
selected station:

```rust
/// Lifecycle observer: give every new station an entity observer that
/// selects it when it is clicked with the primary button.
pub(crate) fn make_station_pickable(add: On<Add<Station>>, mut commands: Commands) {
    commands.entity(add.entity).observe(
        |click: On<PointerClick>, mut selected: ResMut<SelectedStation>| {
            if click.button == PointerButton::Primary {
                selected.0 = Some(click.entity);
            }
        },
    );
}

pub(crate) fn deselect_on_escape(
    keys: Res<ButtonInput<KeyCode>>,
    mut selected: ResMut<SelectedStation>,
) {
    if keys.just_pressed(KeyCode::Escape) {
        selected.0 = None;
    }
}

/// Draws a white wireframe box around the selected station.
pub(crate) fn highlight_selection(
    selected: Res<SelectedStation>,
    stations: Query<&Transform, With<Station>>,
    mut gizmos: Gizmos,
) {
    if let Some(transform) = selected.0.and_then(|entity| stations.get(entity).ok()) {
        let outline = Transform::from_translation(transform.translation)
            .with_scale(STATION_SIZE * 1.12);
        gizmos.cube(outline, Color::WHITE);
    }
}
```

The inspector panel reads the selected station's components and formats its
statistics, using the same `oee` method as the headless report:

```rust
pub(crate) fn update_inspector(
    selected: Res<SelectedStation>,
    stations: Query<(&Name, &StationStatus, &StationParams, &StationStats)>,
    mut text: Single<&mut Text, With<InspectorText>>,
) {
    let Some(Ok((name, status, params, stats))) = selected.0.map(|e| stations.get(e))
    else {
        text.0 = "Click a station to inspect it.".into();
        return;
    };
    let oee = stats.oee(params.ideal_cycle_s);
    text.0 = format!(
        "{name} - {status:?}\n\
         cycle {:.0} s (cv {:.2})  MTBF {:.1} h  MTTR {:.0} min\n\
         availability {:>6.1} %   utilization {:>6.1} %\n\
         performance  {:>6.1} %   starved     {:>6.1} %\n\
         quality      {:>6.1} %   blocked     {:>6.1} %\n\
         OEE          {:>6.1} %   failures    {:>6}\n\
         good {} / scrap {}",
        params.mean_cycle_s,
        params.cycle_cv,
        params.mtbf_s / 3600.0,
        params.mttr_s / 60.0,
        oee.availability * 100.0,
        stats.utilization() * 100.0,
        oee.performance * 100.0,
        share(stats.starved_s, stats.planned_s()),
        oee.quality * 100.0,
        share(stats.blocked_s, stats.planned_s()),
        oee.overall() * 100.0,
        stats.failures,
        stats.good,
        stats.scrapped,
    );
}
```

The floating name tags are UI text nodes positioned every frame by projecting the
top of each station into the viewport with `Camera::world_to_viewport`:

```rust
/// Projects each station's top into screen space and moves its label there.
pub(crate) fn position_labels(
    camera: Single<(&Camera, &Transform)>,
    stations: Query<(&Transform, &Name, &StationStatus), With<Station>>,
    mut labels: Query<(
        &StationLabel,
        &mut Node,
        &mut Text,
        &mut TextColor,
        &ComputedNode,
    )>,
) {
    let (camera, camera_transform) = *camera;
    // The camera has no parent, so its global transform equals its local
    // one; using it avoids a one-frame lag while the camera moves.
    let camera_global = GlobalTransform::from(*camera_transform);
    for (label, mut node, mut text, mut color, computed) in &mut labels {
        let Ok((transform, name, status)) = stations.get(label.0) else {
            continue;
        };
        let top = transform.translation + Vec3::Y * (STATION_SIZE.y / 2.0 + 0.9);
        let Ok(screen) = camera.world_to_viewport(&camera_global, top) else {
            continue;
        };
        // Center the label (its size is known from the previous layout).
        let size = computed.size() * computed.inverse_scale_factor();
        node.left = px(screen.x - size.x / 2.0);
        node.top = px(screen.y - size.y);
        text.0 = format!("{name}\n{status:?}");
        color.0 = status_color(*status).mix(&Color::WHITE, 0.35);
    }
}
```

### The dashboard in BSN

The dashboard's layout is declared with BSN (Chapter 15) and uses Feathers
widgets (Chapter 21) for the buttons, because they bring a consistent dark theme
and the embedded Fira fonts:

```rust
/// The whole dashboard as a list of root UI entities.
pub(crate) fn dashboard() -> impl SceneList {
    bsn_list! {
        @top_bar()
        --
        @alarm_panel()
        --
        @legend()
    }
}

fn top_bar() -> impl Scene {
    bsn! {
        Node {
            position_type: PositionType::Absolute,
            top: px(0),
            left: px(0),
            right: px(0),
            padding: UiRect::axes(px(16), px(10)),
            column_gap: px(10),
            align_items: AlignItems::Center,
        }
        BackgroundColor(PANEL_BG)
        Children [
            Node {
                flex_direction: FlexDirection::Column,
                min_width: px(230),
                row_gap: px(4),
            }
            Children [
                @value_text("Digital twin", 18.0) LineTitle
                --
                @value_text("--", 14.0) ClockText TextColor(DIM_COLOR)
            ]
            --
            @kpi_card("Throughput / h", KpiField::Throughput)
            --
            @kpi_card("WIP now / avg", KpiField::Wip)
            --
            @kpi_card("Lead time", KpiField::LeadTime)
            --
            @kpi_card("Line OEE", KpiField::Oee)
            --
            @kpi_card("Good / scrap", KpiField::Output)
            --
            Node { flex_grow: 1.0 }
            --
            @run_controls()
        ]
    }
}
```

A KPI card is a small scene function. The value text carries a `KpiField`
component that says which KPI it shows; the scene receives it as an ordinary Rust
value (`field`), which BSN in 0.20 accepts directly as a component:

```rust
fn kpi_card(title: &'static str, field: KpiField) -> impl Scene {
    bsn! {
        Node {
            flex_direction: FlexDirection::Column,
            padding: UiRect::axes(px(12), px(6)),
            row_gap: px(2),
            min_width: px(128),
            border_radius: BorderRadius::all(px(6)),
        }
        BackgroundColor(CARD_BG)
        Children [
            @label_dim(title)
            --
            @value_text("--", 20.0) field
        ]
    }
}
```

The run controls are Feathers buttons. A segmented speed control is four buttons
with `RoundedCorners::Left`, `None` and `Right`, each carrying the speed it
selects; one shared observer reads that value from the clicked entity:

```rust
fn run_controls() -> impl Scene {
    bsn! {
        Node { column_gap: px(12), align_items: AlignItems::Center }
        Children [
            @FeathersButton {
                @caption: bsn! { @caption("Pause") PauseCaption },
                @variant: ButtonVariant::Primary,
            }
            Node { min_width: px(80) }
            on(toggle_pause)
            --
            // A segmented control: four buttons that touch each other.
            Node { column_gap: px(1) }
            Children [
                @speed_button(1.0, RoundedCorners::Left)
                --
                @speed_button(10.0, RoundedCorners::None)
                --
                @speed_button(60.0, RoundedCorners::None)
                --
                @speed_button(600.0, RoundedCorners::Right)
            ]
        ]
    }
}

fn speed_button(speed: f64, corners: RoundedCorners) -> impl Scene {
    let text = format!("{speed}x");
    bsn! {
        @FeathersButton {
            @caption: bsn! { @caption(text.clone()) },
            @corners: corners,
        }
        SpeedButton(speed)
        on(set_speed)
    }
}

/// Observer on the pause button.
fn toggle_pause(
    _activate: On<Activate>,
    state: Res<State<SimState>>,
    mut next: ResMut<NextState<SimState>>,
) {
    next.set(match state.get() {
        SimState::Running => SimState::Paused,
        SimState::Paused => SimState::Running,
    });
}

/// Observer on every speed button: the button entity carries its speed.
fn set_speed(
    activate: On<Activate>,
    buttons: Query<&SpeedButton>,
    mut speed: ResMut<SimSpeed>,
) {
    if let Ok(button) = buttons.get(activate.entity) {
        speed.0 = button.0;
    }
}
```

The observers write `NextState<SimState>` and `SimSpeed`, never the widgets.
Widgets are updated from the model by systems such as this one, so the dashboard
stays correct whoever changes the model, whether the Space key, a test, or a BRP
client:

```rust
/// Writes the line KPIs into the cards. Runs only when the KPIs changed.
pub(crate) fn update_kpi_cards(
    kpis: Res<LineKpis>,
    mut texts: Query<(&KpiField, &mut Text)>,
) {
    for (field, mut text) in &mut texts {
        text.0 = match field {
            KpiField::Throughput => format!("{:.1}", kpis.throughput_per_hour),
            KpiField::Wip => format!("{} / {:.1}", kpis.wip, kpis.avg_wip),
            KpiField::LeadTime => format!("{:.1} min", kpis.avg_lead_time_min),
            KpiField::Oee => format!("{:.1} %", kpis.line_oee * 100.0),
            KpiField::Output => format!("{} / {}", kpis.completed, kpis.scrapped),
        };
    }
}
```

## Putting it together: the windowed twin

The windowed binary is short, because all the work is in the plugins:

```rust
fn main() -> AppExit {
    let args = Args::from_env(10.0);
    let warmup = Duration::from_secs_f64(args.warmup_hours * 3600.0);

    App::new()
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: "Production line digital twin".into(),
                resolution: (1280, 720).into(),
                ..default()
            }),
            ..default()
        }))
        .add_plugins((
            TwinCorePlugin {
                config: args.line_config(),
            },
            TwinVizPlugin,
        ))
        .insert_resource(SimSpeed(args.speed))
        .insert_resource(InitialSelection(args.inspect))
        .add_systems(
            Startup,
            (
                // Start from a "warm" line: simulate the first hours before
                // the first frame, so the KPIs on screen are meaningful.
                move |world: &mut World| fast_forward(world, warmup),
                select_initial_station,
            )
                .after(TwinStartup),
        )
        .run()
}
```

The one addition is a *warm-up*. Before the first frame, the app simulates two
hours with `fast_forward`, so the dashboard shows meaningful KPIs and the line is
in a typical state when the window opens:

```rust
/// Runs the fixed-step simulation for `duration` of simulated time *right
/// now*, independent of the frame clock. This is what `run_fixed_main_schedule`
/// does every frame, minus the accumulator: advance `Time<Fixed>`, expose it
/// as the generic `Time`, run `FixedMain`. Used for warm-up periods.
pub fn fast_forward(world: &mut World, duration: Duration) {
    let step = world.resource::<Time<Fixed>>().timestep();
    let steps = (duration.as_secs_f64() / step.as_secs_f64()).round() as u64;
    for _ in 0..steps {
        world.resource_mut::<Time<Fixed>>().advance_by(step);
        let fixed = world.resource::<Time<Fixed>>().as_generic();
        *world.resource_mut::<Time>() = fixed;
        world.run_schedule(FixedMain);
    }
    // Outside of `FixedMain`, the generic clock is the virtual clock again.
    let virtual_time = world.resource::<Time<Virtual>>().as_generic();
    *world.resource_mut::<Time>() = virtual_time;
}
```

`fast_forward` does by hand what Bevy's `run_fixed_main_schedule` does every
frame: advance `Time<Fixed>` by one step, publish it as the generic `Time` (so
`Res<Time>` inside `FixedUpdate` sees the fixed clock), and run the `FixedMain`
schedule. An integration test checks that it produces exactly the same results as
the frame-driven clock.

```sh
cargo run -p twin-app --bin twin-app
cargo run -p twin-app --bin twin-app -- --seed 3 --inspect Mill
cargo run -p twin-app --bin twin-app -- --seed 7 --speed 60 --warmup-hours 8
```

The screenshot at the beginning of the chapter is the second command, captured
300 frames (5 seconds at 10x, so 50 simulated seconds) after the two-hour warm-up.

During one frame of the windowed twin, the schedules run in this order:

![One frame of the windowed twin. FixedUpdate runs zero or more times, depending on how much simulated time has accumulated.](../images/ch27-frame-flow.svg)

At 10x and 60 frames per second, each frame advances the simulation by about
0.17 s, so `FixedUpdate` runs in roughly every third frame; at 600x it runs 20
times per frame. Everything downstream of the simulation (colors, part positions,
dashboard texts) runs once per frame, in `Update`.

## Where the twin goes next

This twin is deliberately small: a discrete model, one user, and nothing but Bevy.
Each of those limits is where a later volume picks it up.

Volume 2 builds version 2 of the twin, in crates of its own, starting from a tagged
copy of the code in this chapter. The line moves into configuration files that are
reloaded while it runs, the hand-seeded random streams give way to `bevy_rand`, and
scenarios can be saved and resumed. The decisions that the stations take for
themselves today move into a separate control layer, so that a script, a soft PLC or
a microcontroller can run the line, and sensors and actuators become signals that a
device or a recording can feed. Next to the discrete model you built here, version 2
adds a physical mode, in which parts are rigid bodies on moving belts, together with a
robot cell and vehicles. The two modes check each other: transit times measured with
physics calibrate the queues, and the KPIs of both must agree.

Volume 3 then turns version 2 into an engineering tool, with a docked workbench, a
schematic view of the line and several operators at once.

## Common pitfalls

- **Clamped speed.** If the twin seems capped at about 15x, `Time<Virtual>`'s
  `max_delta` is clamping the scaled frame time. Raise it with the speed.
- **Shared random generator.** One RNG resource for many entities makes results
  depend on query iteration order. Give each simulated object its own stream,
  seeded from a master seed.
- **Rendering in the core.** The first `Transform` written by a simulation system
  is the first step toward a core that cannot run headless. Keep views in their own
  plugin and decorate the model's entities from there.
- **Counting entities before the sync point.** Spawns and despawns are deferred.
  A system that counts `Part` entities must run after the sync point that applies
  them; chaining the sets takes care of it.
- **Adding `StatesPlugin` in a library plugin.** It is already part of
  `DefaultPlugins`, and adding a plugin twice panics. Document the requirement
  instead; `init_state` fails with a clear message when it is missing.
- **`app.run()` in batch tools.** It consumes the `App`. If you need the results
  afterward, drive `app.update()` yourself.

## Summary

- Split an application into a pure simulation core, one or more view plugins, and
  thin binaries. Dependencies point from the views to the core, never back.
- Model one-of-N states as enum components, structure as relationships, and
  hot, ordered data such as buffers inside components.
- A time-stepped simulation maps naturally onto `FixedUpdate`; chain its phases in
  system sets and let Bevy insert the sync points.
- Determinism needs per-entity random streams, explicit order where it matters,
  and a fixed step.
- Use messages for event streams and entity events with observers for rare,
  targeted happenings.
- KPIs belong in read-only systems; validate them with invariants such as part
  conservation and Little's law.
- The same core runs under `MinimalPlugins` in tests and batch tools
  (`TimeUpdateStrategy::FixedTimesteps`, manual `app.update()`), behind a BRP
  server, and under `DefaultPlugins` with a 3D view.
- Views decorate model entities with lifecycle observers, read state with change
  detection, and control the model only through data (`NextState`, resources).

## Exercises

1. **A maintenance what-if.** Add a `--mill-mttr` option to `twin-headless` that
   overrides Mill's mean time to repair, and run a small sweep (5, 10, 20 minutes)
   to see how throughput and line OEE respond.
   *Hint:* `Args::line_config` builds the `LineConfig`; change
   `stations[1].params.mttr_s` before passing it to the plugin.
2. **Alarm propagation.** Make `StationFailed` propagate from the station to its
   line entity, and count active failures in a `LineAlarms` component on the line.
   *Hint:* `#[entity_event(propagate = &'static StationOf, auto_propagate)]`
   uses the relationship as the propagation path (Chapter 7).
3. **A buffer chart.** Add a small strip chart to the dashboard that shows the
   number of parts on each conveyor over the last simulated hour.
   *Hint:* sample `Conveyor::load.len()` in a system in `SimSystems::Measure`
   into a ring buffer, and draw it with 2D gizmos or UI nodes (Chapter 19).
4. **Planned downtime.** Add a shift calendar: every 8 simulated hours the whole
   line stops for 30 minutes. Keep the OEE availability unaffected (planned
   downtime is not a loss).
   *Hint:* a new `StationStatus::Planned` variant, set by a system in
   `SimSystems::Reliability`, excluded from `planned_s()`.
5. **A remote what-if.** While the twin is served, make Mill 20 percent faster
   from a terminal and watch the throughput respond in `twin/kpis`.
   *Hint:* find Mill's entity with `world.query`, then send
   `world.mutate_components` with the component `twin_core::model::StationParams`,
   the path `.mean_cycle_s` and the new value.
