# Capstone: A Production-Line Digital Twin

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
{{#include ../../code/crates/twin-core/src/lib.rs:sim_sets}}
```

## The model as data

![The entity model. Green rows are the core's components; gray italic rows are added by the visualization plugin.](../images/ch27-entity-model.svg)

### Entities and relationships

There are four kinds of entities: one line, five stations, four conveyors, and the
parts, which are spawned at the head of the line and despawned when they leave it.

A station belongs to a line. That is a foreign key, and Chapter 8 taught you to
express foreign keys as relationships:

```rust
{{#include ../../code/crates/twin-core/src/model.rs:line_relationship}}
```

`StationOf` is the source of truth; Bevy maintains `LineStations` through
component hooks. Because a `Vec<Entity>` relationship target keeps insertion order,
`LineStations` is also the ordered list of process steps, which the transfer
system will need. `linked_spawn` despawns the stations together with the line.

Conveyors are linked to their stations with two more relationships, and here the
targets hold a single `Entity`, which makes them one-to-one:

```rust
{{#include ../../code/crates/twin-core/src/model.rs:conveyor}}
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
{{#include ../../code/crates/twin-core/src/model.rs:station}}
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
{{#include ../../code/crates/twin-core/src/config.rs:demo_line}}
```

A Startup system turns the configuration into entities:

```rust
{{#include ../../code/crates/twin-core/src/config.rs:spawn_line}}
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
{{#include ../../code/crates/twin-core/src/lib.rs:plugin}}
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
{{#include ../../code/crates/twin-core/src/sim.rs:fail_and_repair}}
```

Failures are *operation dependent*: the clock to the next failure only runs while
the station works, which is how wear-related breakdowns behave. Times between
failures and repair times are drawn from an exponential distribution, the
standard "memoryless" model. Processing times use a log-normal distribution: it
is always positive and right-skewed, as real cycle times are. Neither needs an
extra crate:

```rust
{{#include ../../code/crates/twin-core/src/sim.rs:sampling}}
```

Processing is equally short. A part that fails the quality check is despawned and
reported with a `PartScrapped` message; a good part leaves the station in the
`Blocked` state, meaning "finished, waiting to be moved on":

```rust
{{#include ../../code/crates/twin-core/src/sim.rs:advance_work}}
```

The transfer system is the heart of the line:

```rust
{{#include ../../code/crates/twin-core/src/sim.rs:transfer_parts}}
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
{{#include ../../code/crates/twin-core/src/events.rs:messages}}
```

Completed and scrapped parts are a *stream*: dozens per simulated hour, thousands
in a long run, consumed in batches by systems that run anyway (KPIs, CSV export).
Messages fit: they are cheap, buffered, and each reader keeps its own cursor.

```rust
{{#include ../../code/crates/twin-core/src/events.rs:entity_events}}
```

Breakdowns are rare, targeted at one entity, and someone usually needs to react
*now*: log an alarm, page a technician, flash the station red. Entity events with
observers fit. The core itself observes them to maintain the alarm list:

```rust
{{#include ../../code/crates/twin-core/src/events.rs:alarm_observers}}
```

Because `StationFailed` targets the station entity, a plugin can also observe a
single machine with `commands.entity(mill).observe(...)`, and a test can add its
own global observer to count failures, as you will see shortly.

### Run control: state and speed

```rust
{{#include ../../code/crates/twin-core/src/control.rs:sim_state}}
```

`SimState` is an ordinary Bevy state (Chapter 10). Entering `Paused` pauses
`Time<Virtual>`, so no fixed steps accumulate and the simulated clock stands
still; every simulation set also carries `run_if(in_state(SimState::Running))`.
`SimSpeed` maps onto the virtual clock's relative speed, with one trap:

```rust
{{#include ../../code/crates/twin-core/src/control.rs:apply_speed}}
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
{{#include ../../code/crates/twin-core/src/kpi.rs:line_kpis}}
```

and one system keeps them up to date:

```rust
{{#include ../../code/crates/twin-core/src/kpi.rs:update_kpis}}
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
{{#include ../../code/crates/twin-core/src/kpi.rs:oee}}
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
{{#include ../../code/crates/twin-core/tests/line.rs:test_app}}
```

This is Chapter 14's recipe with a clock made for fixed-step simulations:
`TimeUpdateStrategy::FixedTimesteps(n)` makes every `app.update()` advance the
clocks by exactly `n` fixed timesteps, so `FixedUpdate` runs exactly `n` times.
Raising `max_delta` is necessary for the same reason as in `apply_speed`: 600
steps of 0.5 s are 300 s, far beyond the default 250 ms limit.

The determinism test compares floating-point sums bit for bit, which is a much
stronger statement than "the KPIs are close":

```rust
{{#include ../../code/crates/twin-core/tests/line.rs:determinism_test}}
```

The most interesting test validates the model against queueing theory. *Little's
law* says that in any stable system the average number of items inside equals the
arrival (or departure) rate times the average time an item spends inside:
$L = \lambda W$. It holds regardless of distributions, so it is a powerful check
that the bookkeeping of WIP, departures and lead times is consistent:

```rust
{{#include ../../code/crates/twin-core/tests/line.rs:littles_law_test}}
```

Two more tests check the run control and the event plumbing. Pausing works
through the same `NextState` a button would write:

```rust
{{#include ../../code/crates/twin-core/tests/line.rs:pause_test}}
```

and a test-only observer sees exactly as many failures as the alarm log and the
station statistics recorded:

```rust
{{#include ../../code/crates/twin-core/tests/line.rs:observer_test}}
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
{{#include ../../code/crates/twin-app/src/bin/twin-headless.rs:batch}}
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
{{#include ../../code/crates/twin-app/src/bin/twin-headless.rs:serve}}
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
{{#include ../../code/crates/twin-viz/src/lib.rs:viz_plugin}}
```

### Decorating the model's entities

The visualization never spawns its own copy of a station. It adds rendering
components to the core's entities when they appear, with lifecycle observers
(`On<Add<T>>`, the 0.20 syntax):

```rust
{{#include ../../code/crates/twin-viz/src/scene3d.rs:decorate_station}}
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
{{#include ../../code/crates/twin-viz/src/scene3d.rs:recolor}}
```

### Smooth motion from a stepped simulation

At real-time speed the simulation steps only twice per second, but the screen
refreshes 60 times per second. Positions are therefore computed from a continuous
"now": the fixed clock's elapsed time plus its *overstep*, the virtual time that
has accumulated but not yet been consumed by a fixed step:

```rust
{{#include ../../code/crates/twin-viz/src/scene3d.rs:place_parts}}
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
{{#include ../../code/crates/twin-viz/src/camera.rs:mouse_to_camera}}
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
{{#include ../../code/crates/twin-viz/src/inspector.rs:picking}}
```

The inspector panel reads the selected station's components and formats its
statistics, using the same `oee` method as the headless report:

```rust
{{#include ../../code/crates/twin-viz/src/inspector.rs:inspector}}
```

The floating name tags are UI text nodes positioned every frame by projecting the
top of each station into the viewport with `Camera::world_to_viewport`:

```rust
{{#include ../../code/crates/twin-viz/src/inspector.rs:labels}}
```

### The dashboard in BSN

The dashboard's layout is declared with BSN (Chapter 15) and uses Feathers
widgets (Chapter 21) for the buttons, because they bring a consistent dark theme
and the embedded Fira fonts:

```rust
{{#include ../../code/crates/twin-viz/src/dashboard.rs:dashboard_scene}}
```

A KPI card is a small scene function. The value text carries a `KpiField`
component that says which KPI it shows; the scene receives it as an ordinary Rust
value (`field`), which BSN in 0.20 accepts directly as a component:

```rust
{{#include ../../code/crates/twin-viz/src/dashboard.rs:kpi_card}}
```

The run controls are Feathers buttons. A segmented speed control is four buttons
with `RoundedCorners::Left`, `None` and `Right`, each carrying the speed it
selects; one shared observer reads that value from the clicked entity:

```rust
{{#include ../../code/crates/twin-viz/src/dashboard.rs:run_controls}}
```

The observers write `NextState<SimState>` and `SimSpeed`, never the widgets.
Widgets are updated from the model by systems such as this one, so the dashboard
stays correct whoever changes the model, whether the Space key, a test, or a BRP
client:

```rust
{{#include ../../code/crates/twin-viz/src/dashboard.rs:update_kpis}}
```

## Putting it together: the windowed twin

The windowed binary is short, because all the work is in the plugins:

```rust
{{#include ../../code/crates/twin-app/src/main.rs:main}}
```

The one addition is a *warm-up*. Before the first frame, the app simulates two
hours with `fast_forward`, so the dashboard shows meaningful KPIs and the line is
in a typical state when the window opens:

```rust
{{#include ../../code/crates/twin-core/src/sim.rs:fast_forward}}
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
