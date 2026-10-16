# Chapter 11 · Headless Simulations and Batch Experiments

A large part of scientific and engineering software never draws a single pixel. It runs a model for a few thousand time steps, writes a file, and exits; then a script runs it again with different parameters, a hundred times, on every core of the machine. Epidemic models, traffic simulations, queueing models of a production line, Monte Carlo studies of a sensor network: they all share this shape. Part I of this book showed you the pieces Bevy offers for such programs. This chapter puts them to work on a complete, realistic simulation that runs headless from start to finish.

The model is an *agent-based* epidemic: ten thousand people move around a grid, infect each other when they share a cell, and recover after a while. It is a classic of computational epidemiology because it is simple to state and yet behaves in non-obvious ways. You will structure it as a set of plugins, make it reproducible down to the last random number even though it runs in parallel, export its results to CSV, and then run forty variations of it at once to produce a summary table, which you will check against the textbook equations.

**In this chapter you will learn:**

- How to split a simulation into model, dynamics, metrics and output plugins, and why that split pays off as soon as you have a second program
- How to make a stochastic simulation reproducible, and why a shared random-number generator and parallel systems do not mix
- How to give every entity its own random stream so that `par_iter_mut` stays deterministic
- How to export results from inside an app, and why `App::run` forces you to do it that way
- How to run many experiments: one `App` per run, stepped with `app.update()`, with results read from `app.world()`
- How Bevy's process-wide task pools behave when several apps run on parallel threads
- How to validate a simulation against an analytical model

## Why an ECS for a simulation without graphics?

If you have written agent-based models before, you probably used an object-oriented design: an `Agent` class with a `step()` method, a `Model` class that owns a list of agents and calls `step()` on each of them, and a scheduler that decides the order. Frameworks such as NetLogo, Mesa or Repast all look roughly like that. It works, but three problems appear as models grow. Every new aspect of an agent (a location, a disease state, a household, a vaccination record) is another field in the same class, whether or not a given rule needs it. Rules that involve several agents, such as "infect everyone in my cell", do not belong to any single agent and end up in awkward places. And the `step()` loop is inherently sequential: it is hard to tell which parts of it could run in parallel.

The ECS maps onto agent-based modeling with almost no friction:

| Modeling concept | Bevy concept |
|---|---|
| Agent | Entity |
| Agent attribute (location, state) | Component |
| Rule of the model | System |
| Environment, parameters, global statistics | Resource |
| One time step | One run of the schedule |

Each rule is a system that declares exactly which attributes it reads and writes. Bevy's scheduler (Chapter 6) can then tell for itself which rules may run concurrently, and a rule that touches every agent independently can split its loop across cores with one method call. The data layout described in Chapter 2 means that a rule touching only positions streams through positions only. And because the model is plain data in a `World`, the same model plugin can later be shown in a window (Part III), served over the network (Chapter 17), or tested in isolation (Chapter 14).

## The model: SIR on a grid

The SIR model divides a population into three *compartments*: **S**usceptible people can catch the disease, **I**nfected people are infectious, and **R**ecovered people are immune. In its classic form, due to Kermack and McKendrick (1927), it is a pair of ordinary differential equations for the compartment sizes. That form assumes a *well-mixed* population, in which everybody is equally likely to meet everybody else. Real contacts are local, and an agent-based model lets you represent that directly.

Our version works in discrete days on a `100 x 100` grid whose edges wrap around (a torus, so no cell sits on a border). Every day:

1. **Movement.** Every agent steps to a random cell of its `3 x 3` neighborhood, possibly staying where it is. (A second mode, *well-mixed*, lets every agent jump to a uniformly random cell instead; we will need it for validation.)
2. **Contacts.** Agents that share a cell are in contact. If a susceptible agent shares its cell with $k$ infected agents, and each of them independently transmits with probability $p$, the agent escapes infection with probability $(1-p)^k$, so it gets infected with probability $1 - (1-p)^k$.
3. **Recovery.** An infected agent recovers with probability $1/D$ per day. That makes the infectious period geometrically distributed with mean $D$ days, the discrete-time analogue of the exponential distribution assumed by the differential equations.

All transitions in a day are computed from the state at the *start* of that day: an agent that recovers today still counts as infectious for today's contacts, and an agent infected today does not get a chance to recover until tomorrow. This "synchronous update" is the same discipline a cellular automaton uses, and getting it right is mostly a matter of ordering systems correctly.

## Designing the simulation as plugins

The full program is in `code/examples/examples/ch11_epidemic/`, split into one module per plugin:

| Plugin | Owns | Responsibility |
|---|---|---|
| `ModelPlugin` | `SimParams`, `SpatialGrid`, `SimClock` | what exists: parameters, components, initial population |
| `DynamicsPlugin` | movement, contact, recovery systems | how the state changes from one day to the next |
| `MetricsPlugin` | `TimeSeries` | what we measure, and when the run is over |
| `CsvOutputPlugin` | the open CSV file | where results go |

Why bother, for a program of a few hundred lines? Because the moment you have a second program, the split is already the right one. The parameter sweep at the end of this chapter uses the first three plugins and ignores the fourth. A test (Chapter 14) would use the model and the dynamics with hand-made initial states. A visualization would add a rendering plugin and keep everything else. Each plugin is a unit of reuse with a small interface: the components, resources and system sets it defines.

### Parameters, components and resources

Everything that defines an experiment goes into one resource:

```rust
/// How agents move between two simulated days.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mobility {
    /// Every agent steps to a random cell of its 3 x 3 neighborhood
    /// (possibly staying put): contacts are local.
    RandomWalk,
    /// Every agent jumps to a uniformly random cell every day: the
    /// "well-mixed" population assumed by the classic SIR equations.
    WellMixed,
}

/// Everything that defines one experiment. Two runs with equal parameters
/// (including the seed) produce identical results.
#[derive(Resource, Clone, Debug)]
pub struct SimParams {
    pub seed: u64,
    pub grid_width: i32,
    pub grid_height: i32,
    pub population: u32,
    pub initial_infected: u32,
    /// Probability that one infectious cell-mate infects a susceptible
    /// agent during one day.
    pub infection_probability: f64,
    /// Mean number of days an agent stays infectious.
    pub mean_infectious_days: f64,
    pub mobility: Mobility,
    /// Safety net: stop even if the epidemic is still running.
    pub max_days: u32,
}
```

Two runs with equal `SimParams`, seed included, must produce identical results. Keeping all of them in one `Clone`-able struct makes that property easy to state, easy to log, and easy to sweep over.

An agent is an entity with three components:

```rust
/// Cell coordinates of an agent on the (toroidal) grid.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Position {
    pub x: i32,
    pub y: i32,
}

/// The epidemiological compartment of an agent (the S, I and R of SIR).
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub enum HealthState {
    Susceptible,
    Infected,
    Recovered,
}

/// The agent's private random-number stream (see "Per-entity streams").
#[derive(Component)]
pub struct AgentRng(pub ChaCha8Rng);
```

`HealthState` is one enum component, not three marker components `Susceptible`, `Infected` and `Recovered`. With markers, every infection and every recovery would move an entity from one archetype to another (Chapter 2), and a query for "infected agents" would be a filter instead of a `match`. Markers are attractive when a state is rare and you want to iterate only over the entities in it; an enum is better when the state changes often and every rule looks at all agents anyway. Chapter 12 measures the difference. `AgentRng` is the agent's private random-number generator; the section on reproducibility below explains why every agent has one.

The contact structure lives in a resource:

```rust
/// Number of infectious agents per grid cell, rebuilt every day.
///
/// This is the "contact structure" of the model: a susceptible agent can
/// only be infected by infectious agents that share its cell.
#[derive(Resource)]
pub struct SpatialGrid {
    width: i32,
    height: i32,
    infectious: Vec<u32>,
}

impl SpatialGrid {
    pub fn new(width: i32, height: i32) -> Self {
        Self {
            width,
            height,
            infectious: vec![0; (width * height) as usize],
        }
    }

    fn index(&self, p: Position) -> usize {
        (p.y * self.width + p.x) as usize
    }

    pub fn clear(&mut self) {
        self.infectious.fill(0);
    }

    pub fn add_infectious(&mut self, p: Position) {
        let i = self.index(p);
        self.infectious[i] += 1;
    }

    pub fn infectious_at(&self, p: Position) -> u32 {
        self.infectious[self.index(p)]
    }

    /// Wraps a position around the edges: the grid is a torus, so no agent
    /// ever sits on a "border" with fewer neighbors.
    pub fn wrap(&self, x: i32, y: i32) -> Position {
        Position {
            x: x.rem_euclid(self.width),
            y: y.rem_euclid(self.height),
        }
    }
}
```

`SpatialGrid` is an *index*: derived data, rebuilt every day from the components, that answers one question quickly ("how many infectious agents are in this cell?"). Without it, every susceptible agent would have to scan all other agents, which is quadratic in the population. Storing it as a resource rather than inside each agent keeps the agents small and makes the rebuild a single linear pass. Chapter 12 builds a more general version of this idea for neighbor search.

### The model plugin and the initial population

```rust
/// Owns the parameters, the shared resources and the initial population.
pub struct ModelPlugin {
    pub params: SimParams,
}

impl Plugin for ModelPlugin {
    fn build(&self, app: &mut App) {
        let p = &self.params;
        app.insert_resource(p.clone())
            .insert_resource(SpatialGrid::new(p.grid_width, p.grid_height))
            .init_resource::<SimClock>()
            .configure_sets(
                Update,
                (SimSet::Dynamics, SimSet::Metrics, SimSet::Output).chain(),
            )
            .add_systems(Startup, spawn_population);
    }
}
```

The plugin takes its parameters as a field (a *configurable plugin*, Chapter 4) and inserts them as a resource, so systems can read them with `Res<SimParams>`. It also defines the order of the three phases of a day, `SimSet::Dynamics`, `SimSet::Metrics` and `SimSet::Output`, using the system sets of Chapter 6. Other plugins put their systems into these sets without knowing about each other.

Notice what is *not* here: `Time`. One call to `app.update()` is one simulated day, and the day counter is a plain resource, `SimClock`, incremented by a system. In Chapter 9 you decoupled simulated time from wall-clock time with `Time<Fixed>` and `TimeUpdateStrategy`; that is the right tool when the model is formulated in continuous time and you integrate it with a fixed step. A model formulated in discrete days does not need any of it: it runs as fast as the CPU allows, and the number of updates is the number of days.

The population is created in `Startup`:

```rust
fn spawn_population(mut commands: Commands, params: Res<SimParams>) {
    let params = params.clone();
    // `spawn_batch` takes an iterator of bundles; all agents share one
    // archetype, so Bevy can reserve space for them in one go (Chapter 12).
    commands.spawn_batch((0..params.population).map(move |id| {
        // One generator per agent: same key (the experiment seed), but a
        // different *stream* per agent id. The streams are independent, so
        // what agent 17 draws never depends on what agent 16 drew.
        let mut rng = ChaCha8Rng::seed_from_u64(params.seed);
        rng.set_stream(u64::from(id));
        let position = Position {
            x: rng.random_range(0..params.grid_width),
            y: rng.random_range(0..params.grid_height),
        };
        let state = if id < params.initial_infected {
            HealthState::Infected
        } else {
            HealthState::Susceptible
        };
        (position, state, AgentRng(rng))
    }));
}
```

`spawn_batch` takes an iterator of bundles of the same type and spawns them all in one command, which lets Bevy reserve table space for all of them at once (Chapter 12 measures the gain). The closure must be `'static`, which is why it captures a clone of the parameters rather than the `Res`. The first `initial_infected` agents start infected; since every agent's position is random, that is as good as picking random agents.

### One day, in order

```rust
pub struct DynamicsPlugin;

impl Plugin for DynamicsPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            (advance_clock, move_agents, rebuild_grid, recover, transmit)
                .chain()
                .in_set(SimSet::Dynamics),
        );
    }
}
```

The five systems are chained: their order is the order of the day. Two of them deserve a closer look. `rebuild_grid` counts infectious agents per cell:

```rust
fn rebuild_grid(
    mut grid: ResMut<SpatialGrid>,
    agents: Query<(&Position, &HealthState)>,
) {
    grid.clear();
    for (pos, state) in &agents {
        if *state == HealthState::Infected {
            grid.add_infectious(*pos);
        }
    }
}
```

Because it runs *before* `recover`, the grid describes the infectious population at the start of the day, which is exactly what the synchronous update requires. `recover` then moves infected agents to `Recovered`:

```rust
fn recover(
    params: Res<SimParams>,
    mut agents: Query<(&mut HealthState, &mut AgentRng)>,
) {
    // A constant daily recovery probability gives a geometrically
    // distributed infectious period with the requested mean.
    let recovery_probability = 1.0 / params.mean_infectious_days;
    agents.par_iter_mut().for_each(|(mut state, mut rng)| {
        if *state == HealthState::Infected && rng.0.random_bool(recovery_probability) {
            *state = HealthState::Recovered;
        }
    });
}
```

and `transmit` infects susceptible agents using the counts in the grid:

```rust
fn transmit(
    params: Res<SimParams>,
    grid: Res<SpatialGrid>,
    mut agents: Query<(&Position, &mut HealthState, &mut AgentRng)>,
) {
    let p = params.infection_probability;
    agents.par_iter_mut().for_each(|(pos, mut state, mut rng)| {
        if *state != HealthState::Susceptible {
            return;
        }
        // The grid was built *before* `recover` ran, so it holds the
        // infectious agents as they were at the start of the day.
        let k = grid.infectious_at(*pos);
        if k == 0 {
            return;
        }
        // Each of the k infectious cell-mates independently fails to
        // infect with probability (1 - p).
        let p_infection = 1.0 - (1.0 - p).powi(k as i32);
        if rng.0.random_bool(p_infection) {
            *state = HealthState::Infected;
        }
    });
}
```

Both, like `move_agents`, use `par_iter_mut`, previewed in Chapter 3 and explained in depth in Chapter 12: the closure runs on batches of agents on several threads at once. That is safe because each call only touches the components of its own agent and reads shared data (`params`, `grid`) immutably; the borrow checker would reject anything else. But *safe* is not the same as *reproducible*. Each agent draws random numbers inside these closures, and which thread processes which agent, in which order, changes from run to run. Before we can trust any number this program prints, we need to understand where its randomness comes from.

![One simulated day: the systems of the dynamics, metrics and output plugins run in a fixed order; the grid and the time series are resources shared between them.](../images/ch11-epidemic-day.svg)

## Randomness you can reproduce

A stochastic simulation is only useful if you can rerun it. When a reviewer, a colleague or a regression test asks "why did run 17 peak on day 53?", you need to be able to produce run 17 again, bit for bit. That requires three things: a seeded generator, a generator whose output does not change between library versions, and a guarantee that every random number is consumed by the same piece of the model in every run. The first two are easy. The third is where parallel ECS code bites.

### Seeded, portable generators

Never use `rand::rng()` (the thread-local generator) or `rand::random()` in a simulation: they are seeded from the operating system and differ in every run. Create a generator from an explicit seed instead:

```rust
use chacha20::ChaCha8Rng;
use rand::{RngExt, SeedableRng};

let mut rng = ChaCha8Rng::seed_from_u64(42);
let x: f64 = rng.random();                 // uniform in [0, 1)
let cell = rng.random_range(0..100);       // uniform integer
let hit = rng.random_bool(0.25);           // true with probability 0.25
```

Pick the algorithm deliberately. The `rand` crate's `StdRng` is documented as *non-portable*: "any future library version may replace the algorithm", so a seed that reproduces a result today may not reproduce it after `cargo update`. `ChaCha8Rng` from the `chacha20` crate is a fixed, documented algorithm, fast enough for simulation work, and the generator Bevy's own examples use. In `rand` 0.10 the convenience methods (`random`, `random_range`, `random_bool`) live on the `RngExt` trait, so remember to import it. Also keep your `Cargo.lock`: the algorithms that turn raw random bits into, say, a uniform integer in a range are only guaranteed to be stable across patch releases of `rand`.

### Why a shared generator breaks under parallelism

The obvious design is one generator for the whole simulation, stored in a resource:

```rust
#[derive(Resource)]
struct SimRng(ChaCha8Rng);

fn move_agents(mut rng: ResMut<SimRng>, mut agents: Query<&mut Position>) { /* ... */ }
fn import_cases(mut rng: ResMut<SimRng>, mut agents: Query<&mut HealthState>) { /* ... */ }
```

Nothing here is unsafe: both systems take `ResMut<SimRng>`, so the scheduler will never run them at the same time. But nothing says *which one runs first*, and the answer decides which random numbers each of them gets. The two systems look independent (one moves agents, the other changes health states), yet the shared generator couples them: if `import_cases` happens to run first today, every agent's movement draws different numbers than if `move_agents` had gone first. As Chapter 6 explained, the order of such *ambiguous* systems is decided when the schedule is built: deterministically, but arbitrarily. Add an unrelated system, reorder two `add_systems` calls, or update Bevy, and the order may flip; your results change and nothing in the code tells you why. The multithreaded executor can make it worse: it starts whichever ready system it reaches first, so if the two systems depend on different predecessors, the order can depend on which predecessor happened to finish first. That varies from run to run. (The schedule randomization of Chapter 6, `ScheduleBuildSettings::shuffle_seed`, is a good way to flush such hidden dependencies out.)

Inside a system the problem is sharper. A `par_iter_mut` closure cannot borrow `ResMut<SimRng>` mutably on several threads, so the tempting fix is a `Mutex<ChaCha8Rng>`. That compiles and runs, and now the order in which agents take numbers from the stream depends on which thread grabs the lock first: different in every run. Even a purely sequential `for` loop over a query has a subtle version of this: query iteration follows the order of rows in the archetype tables, which depends on the history of spawns, despawns and component insertions. Refactor how entities are created, and the same seed hands its numbers to different agents.

### Three ways out

There are three standard remedies, with different costs:

1. **One generator, a total order, sequential loops.** Chain every system that draws random numbers (`.chain()` or explicit `.before()`/`.after()`), never draw from the generator inside `par_iter`, and accept that the mapping from numbers to agents depends on iteration order. Simple and sufficient for small models, but it serializes all random work and stays fragile under refactoring.
2. **The single-threaded executor.** `schedule.set_executor(SingleThreadedExecutor::new())` (Chapter 6) runs a schedule's systems one after another, in the order the schedule was built. That removes the run-to-run variation caused by thread timing, but not the fragility of an *ambiguous* order, and it gives up system-level parallelism. As a cure for nondeterminism it is a diagnostic tool ("does the problem disappear if I go single-threaded?") more than a design, although the parameter sweep below uses it for a different reason: speed.
3. **Per-entity random streams.** Give every agent its own generator, derived from the experiment seed and a stable agent id. Then the numbers an agent draws depend only on the seed, its id, and how many numbers *that agent* has drawn before. Iteration order, thread assignment and system order no longer matter, and `par_iter_mut` is fair game.

Our model uses the third option. Look again at `spawn_population`: every agent gets a `ChaCha8Rng` with the *same* seed but a different *stream*. ChaCha generators have a 64-bit stream number (a "nonce" in cryptographic terms) as part of their state; `set_stream(id)` selects one of $2^{64}$ independent sequences for the same seed. Agent 17 always gets stream 17, and nothing any other agent does can change what it draws. Note that the stream is chosen from our own loop index, not from the `Entity`: entity ids depend on allocation order and on recycling of despawned ids, which are exactly the kind of incidental history we want to be independent of.

You build these streams by hand here, to see what they are made of. The `bevy_rand` crate packages the same idea for Bevy: generators as components, seeded from one global source and forked per entity. Volume 2, Chapter 2 replaces the hand-built scheme with it, and gives each kind of random event its own stream, so that changing one part of a model does not shift the random numbers of the others.

Two more rules complete the picture. First, every reduction over agents must be order-independent. Our metrics count agents (integer addition is associative), and `SpatialGrid` stores integer counts; summing floating-point values in parallel would not be reproducible, because floating-point addition is not associative and batches finish in a different order every time. Second, if a model really needs a global source of randomness (a random external event per day, say), give it its own stream too, and draw from it in exactly one system.

> [!TIP]
> Per-entity generators cost memory: a `ChaCha8Rng` holds its key, counter and a buffer of pre-generated output, 320 bytes in all (`std::mem::size_of` says so). For ten thousand agents that is irrelevant; for ten million it is not. The alternative is a *counter-based* scheme: derive each random number directly from a hash of `(seed, agent id, day, purpose)`. It needs no state at all, at the price of some care in choosing the hash.

## Getting results out

A simulation is only as good as the data it leaves behind. Our metrics plugin turns the population into a time series:

```rust
/// Size of each compartment at the end of one day (one CSV row).
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct DailyCounts {
    pub day: u32,
    pub susceptible: u32,
    pub infected: u32,
    pub recovered: u32,
}

/// The epidemic curve: one entry per simulated day, starting with day 0.
#[derive(Resource, Default)]
pub struct TimeSeries(pub Vec<DailyCounts>);

/// The handful of numbers an epidemiologist asks for first.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Summary {
    pub days: u32,
    pub peak_infected: u32,
    pub peak_day: u32,
    /// Fraction of the population that was ever infected.
    pub attack_rate: f64,
}

impl TimeSeries {
    pub fn summary(&self) -> Summary {
        let last = self.0.last().expect("at least day 0 is recorded");
        let peak = self
            .0
            .iter()
            .max_by_key(|c| (c.infected, std::cmp::Reverse(c.day)))
            .expect("at least day 0 is recorded");
        let population = last.susceptible + last.infected + last.recovered;
        Summary {
            days: last.day,
            peak_infected: peak.infected,
            peak_day: peak.day,
            attack_rate: f64::from(population - last.susceptible)
                / f64::from(population),
        }
    }
}
```

and decides when the run is over:

```rust
pub struct MetricsPlugin;

impl Plugin for MetricsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<TimeSeries>()
            // Day 0: the initial population exists once Startup's commands
            // have been applied, so count it in PostStartup.
            .add_systems(PostStartup, record_counts)
            .add_systems(
                Update,
                (record_counts, stop_when_finished)
                    .chain()
                    .in_set(SimSet::Metrics),
            );
    }
}

fn record_counts(
    clock: Res<SimClock>,
    agents: Query<&HealthState>,
    mut series: ResMut<TimeSeries>,
) {
    let mut counts = DailyCounts {
        day: clock.day,
        susceptible: 0,
        infected: 0,
        recovered: 0,
    };
    for state in &agents {
        match state {
            HealthState::Susceptible => counts.susceptible += 1,
            HealthState::Infected => counts.infected += 1,
            HealthState::Recovered => counts.recovered += 1,
        }
    }
    series.0.push(counts);
}

/// Ends the run when nobody is infectious any more (or at `max_days`).
fn stop_when_finished(
    params: Res<SimParams>,
    series: Res<TimeSeries>,
    mut exit: MessageWriter<AppExit>,
) {
    let today = series.0.last().expect("recorded just before");
    if today.infected == 0 || today.day >= params.max_days {
        exit.write(AppExit::Success);
    }
}
```

Day 0 is recorded in `PostStartup`: the agents are spawned by commands in `Startup`, and those commands are applied at the end of that schedule (Chapter 5), so `PostStartup` is the first place where queries can see them. The same `record_counts` function serves both schedules. Ending the run is just a message: when nobody is infected any more, there is nothing left to simulate, and `stop_when_finished` writes `AppExit::Success`. The runner checks for that message after every update and returns.

### Writing CSV from inside the app

The CSV plugin keeps the open file in a resource, appends new rows every day, and flushes when the run ends:

```rust
/// Writes one CSV row per simulated day to `path`.
pub struct CsvOutputPlugin {
    pub path: PathBuf,
}

/// The open CSV file. Wrapping it in a resource ties its lifetime to the
/// World: it is created by the plugin and lives as long as the app.
#[derive(Resource)]
struct CsvSink {
    writer: csv::Writer<File>,
    rows_written: usize,
}

impl Plugin for CsvOutputPlugin {
    fn build(&self, app: &mut App) {
        // Failing to create the output file is a configuration error: report
        // it immediately instead of after a long simulation.
        let writer = csv::Writer::from_path(&self.path)
            .unwrap_or_else(|e| panic!("cannot create {}: {e}", self.path.display()));
        app.insert_resource(CsvSink {
            writer,
            rows_written: 0,
        })
        .add_systems(PostStartup, write_new_rows)
        .add_systems(Update, write_new_rows.in_set(SimSet::Output))
        .add_systems(Last, finish_on_exit);
    }
}

/// Appends every day that has not been written yet. Rows are buffered by
/// the CSV writer, so this does not hit the disk every day.
fn write_new_rows(mut sink: ResMut<CsvSink>, series: Res<TimeSeries>) -> Result {
    let start = sink.rows_written;
    for row in &series.0[start..] {
        sink.writer.serialize(row)?;
    }
    sink.rows_written = series.0.len();
    Ok(())
}

/// Runs in `Last`, after the metrics plugin may have requested an exit in
/// `Update`: flush the file and print the summary while the World still
/// exists. (`App::run` consumes the app, so `main` cannot do it afterwards.)
fn finish_on_exit(
    mut exits: MessageReader<AppExit>,
    mut sink: ResMut<CsvSink>,
    series: Res<TimeSeries>,
    params: Res<SimParams>,
) -> Result {
    if exits.read().next().is_none() {
        return Ok(());
    }
    sink.writer.flush()?;
    let s = series.summary();
    let last = series.0.last().expect("at least day 0 is recorded");
    let reason = if last.infected == 0 {
        "no infected agents left"
    } else {
        "day limit reached"
    };
    println!("Finished after {} days ({reason}).", s.days);
    println!(
        "  peak: {} infected agents ({:.1} %) on day {}",
        s.peak_infected,
        100.0 * f64::from(s.peak_infected) / f64::from(params.population),
        s.peak_day
    );
    println!(
        "  attack rate: {:.1} % of the population was infected",
        100.0 * s.attack_rate
    );
    Ok(())
}
```

Several decisions are worth spelling out:

- **The file is opened in `build`.** A misspelled output directory should fail the program immediately, not after an hour of simulation, so the plugin panics with a clear message while the app is being assembled.
- **Rows are streamed, not written at the end.** `write_new_rows` remembers how many rows it has written and appends the rest. A long simulation keeps writing as it goes, and a crash leaves a partial but valid file behind. The `csv` writer buffers internally, so this does not mean one system call per day.
- **The systems return `Result`.** Writing can fail (a full disk, a revoked permission). Returning `Result` and using `?` hands the error to Bevy's error handler instead of unwrapping it in place. The default handler still panics, but the policy now lives in one place, and a long-running service can install one that logs and continues; Chapter 14 covers error handling in depth.
- **The summary is printed from a system in `Last`.** `finish_on_exit` reads `MessageReader<AppExit>`: if any system requested an exit during this update, it flushes the file and prints the summary. It has to happen *inside* the app, because of how `App::run` works.

That last point surprises many people. `App::run` takes `&mut self`, but it moves the whole app into the runner and leaves an empty `App` behind. With `ScheduleRunnerPlugin` (part of `MinimalPlugins`), the runner loops until an `AppExit` arrives, returns the exit code, and drops the app, World and all. After `run()` returns, there is nothing left to query. Results must therefore leave the app *while it is running*: through files, standard output, channels (Chapter 13) or the network (Chapter 17). If you want to inspect the World after the last update, do not call `run()`; drive the app yourself, as the parameter sweep below does.

## Putting it together: `ch11_epidemic`

The `main` function is the *composition root*: the one place that decides which plugins make up this program.

```rust
fn main() -> anyhow::Result<()> {
    let mobility = if std::env::args().any(|arg| arg == "--well-mixed") {
        Mobility::WellMixed
    } else {
        Mobility::RandomWalk
    };
    let params = SimParams {
        seed: 42,
        grid_width: 100,
        grid_height: 100,
        population: 10_000,
        initial_infected: 20,
        infection_probability: 0.25,
        mean_infectious_days: 8.0,
        mobility,
        max_days: 730,
    };
    let csv_path = std::env::temp_dir().join("ch11_epidemic.csv");

    println!(
        "SIR on a {}x{} grid: {} agents ({:?}), p = {}, \
         infectious for {} days on average, seed {}",
        params.grid_width,
        params.grid_height,
        params.population,
        params.mobility,
        params.infection_probability,
        params.mean_infectious_days,
        params.seed
    );

    // The composition root: Bevy's minimal headless plugins plus our four
    // simulation plugins. `run()` loops until a system sends `AppExit`.
    let exit = App::new()
        .add_plugins(MinimalPlugins)
        .add_plugins((
            ModelPlugin { params },
            DynamicsPlugin,
            MetricsPlugin,
            CsvOutputPlugin {
                path: csv_path.clone(),
            },
        ))
        .run();
    anyhow::ensure!(exit.is_success(), "simulation failed: {exit:?}");

    // The CSV file is the run's only artifact; read it back like any
    // downstream tool (a notebook, a spreadsheet) would.
    let csv = std::fs::read_to_string(&csv_path)?;
    println!(
        "Wrote {} rows to {}",
        csv.lines().count() - 1,
        csv_path.display()
    );
    println!("First rows:");
    for line in csv.lines().take(5) {
        println!("  {line}");
    }
    print_curve(&csv)?;
    Ok(())
}
```

`MinimalPlugins` provides the task pools, the frame counter, time, and the `ScheduleRunnerPlugin` whose loop calls `app.update()` as fast as possible until an exit is requested (Chapter 4). On top of that come our four plugins. After `run()` returns, `main` reads the CSV file back exactly as a downstream tool would, prints the first rows, and draws a coarse text chart of the epidemic curve. Run it with:

```sh
cargo run --example ch11_epidemic
```

```text
SIR on a 100x100 grid: 10000 agents (RandomWalk), p = 0.25, infectious for 8 days on average, seed 42
Finished after 368 days (no infected agents left).
  peak: 457 infected agents (4.6 %) on day 84
  attack rate: 59.9 % of the population was infected
Wrote 369 rows to /var/folders/vl/dflq1hbs6sq4fzbt81j3lzw80000gn/T/ch11_epidemic.csv
First rows:
  day,susceptible,infected,recovered
  0,9980,20,0
  1,9977,22,1
  2,9969,28,3
  3,9958,33,9
Infected agents over time:
  day   0    20 ##
  day  21   145 ###############
  day  42   340 #####################################
  day  63   390 ##########################################
  day  84   457 ##################################################
  day 105   304 #################################
  day 126   239 ##########################
  day 147   156 #################
  day 168   104 ###########
  day 189    81 ########
  day 210    63 ######
  day 231    40 ####
  day 252    16 #
  day 273     5 
  day 294     4 
  day 315     1 
  day 336     4 
  day 357     1 
```

The CSV path is printed because it differs between machines: `std::env::temp_dir()` is `/tmp` on Linux and a per-user directory under `/var/folders` on macOS. Run the program twice and you get exactly the same numbers, even though three of the five daily systems spread their loops over several threads with `par_iter_mut`. That is the per-agent streams at work.

The curve has the typical shape of an epidemic in a population with local contacts: a slow start while the first infection clusters grow, a broad peak, and a long tail as the last pockets of susceptible agents are reached. Compare it with the well-mixed version, where every agent jumps to a random cell every day:

```sh
cargo run --example ch11_epidemic -- --well-mixed
```

```text
SIR on a 100x100 grid: 10000 agents (WellMixed), p = 0.25, infectious for 8 days on average, seed 42
Finished after 136 days (no infected agents left).
  peak: 1497 infected agents (15.0 %) on day 53
  attack rate: 79.3 % of the population was infected
...
Infected agents over time:
  day   0    20 
  day  21   237 #######
  day  42  1231 #########################################
  day  63  1103 ####################################
  day  84   299 #########
  day 105    55 #
  day 126    12 
```

Same parameters, same seed, and a much faster, higher epidemic: when contacts are random, an infected agent keeps meeting fresh susceptible agents, whereas on the grid it mostly meets the neighbors it has already infected. This is the central insight that makes spatial models worth building, and it is the kind of question you answer with many runs, not one.

## Running many experiments

A single stochastic run is an anecdote. To learn how the model behaves you vary the parameters, repeat each combination with several seeds, and summarize. The second program, `code/examples/examples/ch11_parameter_sweep.rs`, sweeps five infection probabilities, four seeds each, in both mobility modes: forty runs.

It reuses the model, dynamics and metrics plugins by compiling the same source files:

```rust
#[path = "ch11_epidemic/dynamics.rs"]
mod dynamics;
#[path = "ch11_epidemic/metrics.rs"]
mod metrics;
#[path = "ch11_epidemic/model.rs"]
mod model;
```

In a real project the model would be a library crate that both binaries depend on, as in the capstone of Chapter 27; the `#[path]` attribute keeps the course examples self-contained.

### One `App` per run

```rust
/// One experiment = one `App`. Everything the run needs is in `params`;
/// nothing is shared with other runs except Bevy's global task pools.
fn build_app(params: SimParams) -> App {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins).add_plugins((
        ModelPlugin { params },
        DynamicsPlugin,
        MetricsPlugin,
        // No CsvOutputPlugin: a sweep only keeps the summary of each run.
    ));
    app
}
```

Every run gets a brand-new `App`, and therefore a brand-new `World`. You could try to reuse one app and reset it between runs (despawn all agents, reset the clock and the time series), but every piece of state you forget to reset becomes a silent dependency between runs. A fresh app makes that class of bug impossible, and it is cheap: building an `App` with a handful of plugins takes on the order of a millisecond, negligible next to a simulation. The function `build_app(params) -> App` is the natural seam for this: tests, sweeps and the interactive program can all call it.

### Stepping to completion and reading the World

```rust
/// Steps the app until a system requests an exit, then reads the result
/// straight out of the World. We drive the loop ourselves instead of calling
/// `app.run()`, because `run()` consumes the app (and its World).
fn run_to_completion(params: SimParams, threading: AppThreading) -> Summary {
    let mut app = build_app(params);
    // What a runner does before the first update (Chapter 4).
    app.finish();
    app.cleanup();
    if threading == AppThreading::SingleThreaded {
        use_single_threaded_executors(&mut app);
    }
    loop {
        app.update();
        if app.should_exit().is_some() {
            break;
        }
    }
    app.world().resource::<TimeSeries>().summary()
}
```

This is a tiny custom runner. `finish` and `cleanup` are the two plugin lifecycle steps that `ScheduleRunnerPlugin` performs before the first update (Chapter 4); with `MinimalPlugins` they do little, but calling them keeps the app in the state plugins expect. The loop then calls `update()` (one simulated day) and checks `should_exit()`, which reports whether any `AppExit` message was written during that update. Because we still own the app when the loop ends, `app.world().resource::<TimeSeries>()` reads the results directly: no files, no parsing. (The `threading` parameter selects the executor; we will need it in a moment.)

### Running in parallel

The forty runs are independent, so they can run at the same time. The simplest robust scheme is a fixed number of worker threads that each pull the next job index from an atomic counter:

```rust
/// Runs every job on a fixed number of worker threads. Results are stored by
/// job index, so their order never depends on which thread finished first.
fn run_parallel(
    jobs: &[SimParams],
    threads: usize,
    threading: AppThreading,
) -> Vec<Summary> {
    let next_job = AtomicUsize::new(0);
    let mut results: Vec<Option<Summary>> = vec![None; jobs.len()];
    thread::scope(|scope| {
        let workers: Vec<_> = (0..threads)
            .map(|_| {
                scope.spawn(|| {
                    let mut finished = Vec::new();
                    loop {
                        let index = next_job.fetch_add(1, Ordering::Relaxed);
                        let Some(params) = jobs.get(index) else { break };
                        let summary = run_to_completion(params.clone(), threading);
                        finished.push((index, summary));
                    }
                    finished
                })
            })
            .collect();
        for worker in workers {
            for (index, summary) in worker.join().expect("a simulation panicked") {
                results[index] = Some(summary);
            }
        }
    });
    results
        .into_iter()
        .map(|r| r.expect("every job ran"))
        .collect()
}
```

`std::thread::scope` lets the workers borrow `jobs` and `next_job` without `Arc`, because the scope guarantees that all threads finish before it returns. Each worker returns the `(index, summary)` pairs it produced, and `results[index]` puts them back in job order. However the threads interleave, the output table is the same.

Before trusting this, you should ask whether several Bevy apps can live in one process at all, and the answer requires knowing about one piece of global state.

![The sweep: worker threads take jobs by index, each builds and runs its own App, and all apps share Bevy's process-wide task pools.](../images/ch11-sweep.svg)

### Bevy's task pools are process-wide

Apps and Worlds are ordinary values: you can have as many as you like, on as many threads as you like. The *task pools* are not. `ComputeTaskPool`, `AsyncComputeTaskPool` and `IoTaskPool` (Chapter 13) are global singletons, each stored in a `static` `OnceLock`. `TaskPoolPlugin`, part of both `MinimalPlugins` and `DefaultPlugins`, creates them with `get_or_init`: the first app to build its plugins creates the pools, and every later app silently reuses them. The `TaskPoolOptions` of every app after the first are ignored, and if your own code creates a pool before any app does, every app uses yours.

For correctness this is harmless. Each app's multithreaded executor hands its systems to the shared compute pool, and the pool's threads run systems from different apps side by side, just as they run independent systems of one app side by side. The apps share threads, never data. For *performance* it matters a great deal, because it forces a decision on you.

> [!NOTE]
> Other process-wide state is worth knowing about when you put several apps in one process. `LogPlugin` installs a global `tracing` subscriber; the second app that adds it logs an error ("Could not set global logger...") and keeps using the first one. Headless sweeps are better off without `LogPlugin` in the per-run apps, or with logging set up once in `main`.

### Where should the parallelism go?

A sweep can use parallelism at two levels. *Inside* a run, the multithreaded executor runs independent systems at the same time and `par_iter_mut` splits loops over agents. That is Bevy's default, and what a single large simulation needs. *Across* runs, worker threads run whole simulations side by side. Inner parallelism is not free: every system and every batch of a parallel loop is handed to another thread and waited for, every simulated day. For a model of ten thousand agents, a day's work per system is a fraction of a millisecond, and that overhead is a large part of it. Outer parallelism costs nothing per day: each worker runs its simulation start to finish, alone.

So the sweep puts all of its parallelism at the outer level. Before any app exists, `main` creates the compute pool itself, with a single thread, and every app's schedules are switched to the single-threaded executor of Chapter 6:

```rust
let cores = thread::available_parallelism().map_or(4, |n| n.get());
let threading = if std::env::args().any(|arg| arg == "--bevy-defaults") {
    // Every app multithreaded; the first app's `TaskPoolPlugin` creates
    // the process-wide task pools with their default sizes.
    AppThreading::MultiThreaded
} else {
    // All parallelism comes from our worker threads. Every app runs
    // single-threaded, and we create the process-wide compute pool before
    // any app does, with a single thread, so `par_iter_mut` runs inline.
    ComputeTaskPool::get_or_init(|| TaskPoolBuilder::new().num_threads(1).build());
    AppThreading::SingleThreaded
};
```

```rust
/// Where the parallelism of a sweep comes from.
#[derive(Clone, Copy, PartialEq)]
enum AppThreading {
    /// Bevy's default: every schedule uses the multithreaded executor.
    MultiThreaded,
    /// Every schedule runs its systems one after another on the calling
    /// thread. (`par_iter_mut` still splits its loops across the global
    /// compute pool, if that pool has more than one thread.)
    SingleThreaded,
}

fn use_single_threaded_executors(app: &mut App) {
    let mut schedules = app.world_mut().resource_mut::<Schedules>();
    for (_label, schedule) in schedules.iter_mut() {
        schedule.set_executor(SingleThreadedExecutor::new());
    }
}
```

`Schedules` is the resource that holds all of an app's schedules (`Main`, `Update`, `Last`, `Startup` and the rest); after `finish` it contains every schedule the plugins created. With a one-thread compute pool, `par_iter_mut` notices that there is nobody to share the work with and simply runs the loop on the calling thread. Neither change affects the results, only who does the work. The command-line flag `--bevy-defaults` skips both, so you can compare.

The timing code runs every experiment twice, once one run at a time and once on the workers:

```rust
// The same 40 runs, twice. Every run is deterministic, so both passes
// must produce exactly the same summaries.
let start = Instant::now();
let sequential: Vec<Summary> = jobs
    .iter()
    .map(|params| run_to_completion(params.clone(), threading))
    .collect();
let sequential_time = start.elapsed().as_secs_f64();

let start = Instant::now();
let parallel = run_parallel(&jobs, cores, threading);
let parallel_time = start.elapsed().as_secs_f64();
```

### The results

```sh
cargo run --example ch11_parameter_sweep
```

```text
Sweep: 5 infection probabilities x 4 seeds x 2 mobility models = 40 runs
  single-threaded apps, compute pool of 1 thread(s)
  one run at a time:    1.57 s
  14 worker threads:    0.23 s (6.9x faster)
  identical results: yes

Local contacts (random walk), mean of 4 seeds:
     p   peak infected   peak day   duration   attack rate (min - max)
  0.10              22          4        112     1.3 % (0.8 - 2.0 %)
  0.15              39         40        173     3.7 % (2.3 - 5.9 %)
  0.20             102        170        366    19.3 % (15.7 - 22.0 %)
  0.25             312         96        319    50.4 % (47.8 - 53.2 %)
  0.30             580         61        281    68.9 % (61.6 - 73.7 %)

Well-mixed agents vs. the SIR equations (agents: runs with a major outbreak):
     p   R0   outbreaks   peak agents / ODE   peak day agents / ODE   attack agents / ODE
  0.10  0.8      0 of 4           - / 20              - / 0                   - / 1.0 %
  0.15  1.2      3 of 4         187 / 164           105 / 133            29.7 % / 32.1 %
  0.20  1.6      4 of 4         891 / 825            74 / 70             65.5 % / 64.4 %
  0.25  2.0      4 of 4        1541 / 1544           52 / 48             79.9 % / 79.7 %
  0.30  2.4      4 of 4        2190 / 2193           40 / 37             87.4 % / 87.9 %
```

The first block is the reproducibility check you should build into every parallel experiment runner: the program runs all forty experiments twice and compares the summaries for exact equality. They are identical: per-agent streams make each run's result independent of how the work was scheduled, inside a run and across runs. It also answers the question this section started with: several Bevy apps can run concurrently in one process, and sharing the global task pools does not change their results.

Forty runs took 1.57 s one at a time and 0.23 s on 14 worker threads, almost seven times faster. It is not fourteen times, for two reasons: four of the machine's cores are slower efficiency cores, and the runs have very different lengths (a local run with $p = 0.10$ ends after about 110 simulated days, one near the threshold lasts more than a year), so at the end a few workers are still busy with long runs while the others have nothing left to do.

Now compare Bevy's defaults, with multithreaded apps and the task pools that `TaskPoolPlugin` creates:

```sh
cargo run --example ch11_parameter_sweep -- --bevy-defaults
```

```text
Sweep: 5 infection probabilities x 4 seeds x 2 mobility models = 40 runs
  multithreaded apps, compute pool of 6 thread(s)
  one run at a time:    2.12 s
  14 worker threads:    0.90 s (2.3x faster)
  identical results: yes
...
```

The compute pool has only six threads here: by default `TaskPoolPlugin` gives up to a quarter of the cores (at most four threads) to the I/O pool, the same again to the async compute pool, and the rest to the compute pool, so 4 + 4 + 6 on this 14-core machine. More importantly, *one run at a time is slower with inner parallelism than without it* (2.12 s against 1.57 s): for ten thousand agents, handing systems and loop batches to other threads costs more than it saves. And the forty multithreaded apps on worker threads, all competing for the same six pool threads, end up four times slower than the single-threaded sweep. The lesson generalizes beyond Bevy: put parallelism at the outermost level where the work is independent, and keep the inner levels sequential unless each unit of work is large. Chapter 12 measures where "large" begins.

The second block shows the behavior of the spatial model. At $p = 0.10$ and $0.15$ the epidemic stays small: a few percent of the population, over in a few months. From $p = 0.20$ on it spreads through a large part of the population, and the peak grows and comes earlier as $p$ increases. Right above the threshold, at $p = 0.20$, the epidemic creeps: it peaks after almost half a year and lasts a full year, because it can only advance as a slow front through neighboring cells. The well-mixed runs in the third block cross the same threshold much earlier, between 0.10 and 0.15. On the grid, an infected agent mostly meets neighbors who were exposed to the same local outbreak and are already infected or immune, so it needs a higher transmission probability to keep the epidemic going. This *threshold behavior* is what the reproduction number below quantifies.

## Validating the model

A simulation that runs and produces plausible curves is not yet a simulation you can trust. Validation means comparing the model with something you know to be true, and the most convincing comparisons are against exact results in limiting cases. Our model has such a limit: in well-mixed mode it should behave like the classic SIR equations.

Here is the connection. In well-mixed mode every agent lands in a uniformly random cell each day, so a susceptible agent shares its cell with each of the $I$ infected agents with probability $1/C$, where $C$ is the number of cells. Its daily infection probability is $1 - (1 - p/C)^I \approx pI/C$. Multiplying by the $S$ susceptible agents gives the expected number of new infections per day, $pSI/C$, which is the infection term $\beta S I / N$ of the SIR equations with $\beta = pN/C$:

$$\frac{dS}{dt} = -\beta\frac{SI}{N}, \qquad \frac{dI}{dt} = \beta\frac{SI}{N} - \gamma I, \qquad \gamma = \frac{1}{D}.$$

The ratio $R_0 = \beta/\gamma = pND/C$ is the *basic reproduction number*: the expected number of people one infected person infects in a fully susceptible population. The equations predict a major outbreak exactly when $R_0 > 1$. The sweep integrates them with the classic fourth-order Runge–Kutta method:

```rust
/// The deterministic SIR model for a well-mixed population,
///   dS/dt = -beta S I / N,   dI/dt = beta S I / N - gamma I,
/// integrated with classic Runge-Kutta (RK4), 100 steps per day.
/// For the agent model, beta = p N / cells and gamma = 1 / mean period.
fn sir_ode(params: &SimParams) -> Summary {
    let n = f64::from(params.population);
    let cells = f64::from(params.grid_width * params.grid_height);
    let beta = params.infection_probability * n / cells;
    let gamma = 1.0 / params.mean_infectious_days;
    let derivative = |s: f64, i: f64| {
        let infections = beta * s * i / n;
        (-infections, infections - gamma * i)
    };
    let (mut s, mut i) = (
        n - f64::from(params.initial_infected),
        f64::from(params.initial_infected),
    );
    let (mut peak_infected, mut peak_day) = (i, 0);
    let dt = 0.01;
    let mut day = 0;
    while day < params.max_days && i >= 0.5 {
        for _ in 0..100 {
            let (ds1, di1) = derivative(s, i);
            let (ds2, di2) = derivative(s + 0.5 * dt * ds1, i + 0.5 * dt * di1);
            let (ds3, di3) = derivative(s + 0.5 * dt * ds2, i + 0.5 * dt * di2);
            let (ds4, di4) = derivative(s + dt * ds3, i + dt * di3);
            s += dt / 6.0 * (ds1 + 2.0 * ds2 + 2.0 * ds3 + ds4);
            i += dt / 6.0 * (di1 + 2.0 * di2 + 2.0 * di3 + di4);
        }
        day += 1;
        if i > peak_infected {
            (peak_infected, peak_day) = (i, day);
        }
    }
    Summary {
        days: day,
        peak_infected: peak_infected.round() as u32,
        peak_day,
        attack_rate: (n - s) / n,
    }
}
```

Look at the last table of the output above. For $R_0 \ge 1.6$, the agents and the equations agree to within about one percentage point on the *attack rate* (the fraction of the population ever infected) and within 10 % on the height of the peak, mostly much better. The attack rate is the strongest check available, because the final size of an SIR epidemic depends only on $R_0$, through the classic relation $z = 1 - e^{-R_0 z}$, and not on details such as discrete versus continuous time. The peak *day* agrees less well, and it should not agree exactly: the agents live in discrete days and start from 20 individuals, so the early phase is noisy and a few days of random delay shift the whole curve.

The row for $R_0 = 1.2$ shows what the equations cannot. One of the four seeds died out after infecting about 2 % of the population, which is why the table only averages the runs that "took off". Near the threshold, chance decides whether the first infection chains grow or die, and even the runs that take off grow so slowly that their timing varies by weeks. The equations describe the average behavior of an infinitely large population; a stochastic model also shows the spread around that average, including outbreaks that never happen. For $R_0 = 0.8$ both agree that nothing much happens.

This is what validation looks like in practice: decide which quantities *should* match, explain the ones that should not, and keep the comparison in the code so it runs again whenever the model changes. Deterministic runs make the next step easy as well: a regression test (Chapter 14) can pin the exact summary of a seeded run, and any change to the model's behavior, intended or not, shows up as a failing test.

## Common pitfalls

- **Unseeded or non-portable randomness.** `rand::rng()`, `rand::random()` and `StdRng` make results unreproducible across runs or library versions. Use `ChaCha8Rng::seed_from_u64` and keep `Cargo.lock`.
- **A shared generator in unordered systems.** Two systems that both take `ResMut<SimRng>` without an ordering constraint are an ambiguity; their order, and therefore your results, can change when the schedule changes. Order them, or give each consumer its own stream.
- **Random numbers inside `par_iter` from a shared, locked generator.** Reproducibility is lost even though everything is "safe". Use per-entity streams.
- **Reductions over floats in parallel.** Summing `f64`s across threads gives slightly different results each run. Count integers, or reduce in a fixed order.
- **Expecting to read the World after `app.run()`.** `run()` consumes the app. Write results from inside (a system in `Last` that reacts to `AppExit`), or step the app yourself with `update()`.
- **Configuring `TaskPoolPlugin` in the second app.** Task pools are process-wide and created once. Configure them in the first app, or create them yourself before any app is built.
- **Stopping on the wrong condition.** "No infected agents" ends an SIR run, but always add a `max_days`-style safety net: a bug or an unexpected regime should not turn a sweep into an endless loop.

## Summary

- A headless simulation is an ordinary Bevy app with `MinimalPlugins`: agents are entities, attributes are components, rules are systems, parameters and indices are resources, and one `app.update()` can be one step of simulated time.
- Splitting the program into model, dynamics, metrics and output plugins makes the composition root (`main` or `build_app`) the only place that differs between an interactive run, a sweep and a test.
- Reproducibility needs a seeded, portable generator *and* a fixed assignment of random numbers to their consumers. A shared generator couples otherwise independent systems through the order in which they run.
- Per-entity random streams (`ChaCha8Rng` with `set_stream(id)`) make results independent of system order, iteration order and threading, which lets you keep `par_iter_mut`.
- `App::run` consumes the app: export results from inside, or drive the app with `finish`, `cleanup`, `update` and `should_exit` and read `app.world()` afterwards.
- Many apps can run in one process on separate threads. They share Bevy's process-wide task pools, which the first app (or your own code) creates; size the compute pool for the work you actually do.
- Validate against limits you can compute exactly (here, the SIR equations in the well-mixed limit), and build the reproducibility check into the experiment runner.

## Exercises

1. **A fixed infectious period.** Change the model so that every agent stays infectious for exactly $D$ days instead of recovering with probability $1/D$ per day. Store the day of infection in the enum (`HealthState::Infected { since: u32 }`) and compare the epidemic curves and attack rates of the two versions.
   *Hint:* `recover` no longer needs a random number; it needs `Res<SimClock>`. The final size should barely change, the peak should.

2. **Herd immunity.** Add a `vaccinated_fraction` parameter: that fraction of agents starts in `Recovered`. In well-mixed mode with $R_0 = 2.4$, sweep the fraction from 0 to 0.8 and find where outbreaks stop growing. Compare with the textbook threshold $1 - 1/R_0$.
   *Hint:* decide vaccination with the agent's own stream in `spawn_population`, so that the vaccinated set does not depend on anything else.

3. **Break it on purpose.** Replace `AgentRng` in `transmit` with a single `Mutex<ChaCha8Rng>` stored in a resource, and run the sweep. Does the reproducibility check still say "yes"? Which of the three configurations disagree, and why does even the sequential one stop being reproducible from one program run to the next?
   *Hint:* `par_iter_mut` closures may lock a `Mutex` they borrow from a `Res`; the order in which batches take the lock depends on thread timing.

4. **Results as data.** Make the sweep write one CSV row per run (all parameters plus the summary) to a file in `std::env::temp_dir()`, so the results can be analyzed in a notebook.
   *Hint:* derive `serde::Serialize` for a flat `RunRecord` struct and reuse the `csv` crate as in `CsvOutputPlugin`.

5. **Measure the overhead of an App.** Time `build_app` plus `finish`/`cleanup` on its own, and compare it with the time of a full run. At what population size would reusing a World between runs start to matter?
   *Hint:* use `std::time::Instant` around the calls; take the median of many repetitions.
