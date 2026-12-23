# Chapter 6 · Ordering, System Sets and Run Conditions

In a simulation, order is meaning. Forces must be computed before positions are
integrated; raw sensor frames must be validated before they are averaged; a
report must be printed after the numbers it reports have been updated. Get the
order wrong and nothing crashes: you simply compute a slightly different model
than the one you intended, perhaps one step behind, perhaps only on some runs.
These are some of the hardest bugs to find in any data pipeline.

Bevy makes the problem explicit. By default, it runs systems in parallel and
promises nothing about their relative order, except where you ask for it. This
chapter explains how the scheduler decides what may run at the same time, how
you state the orderings you need (between systems, and between groups of
systems called *sets*), how you make systems run only under certain conditions,
and how Bevy can help you find the orderings you forgot. It ends with two
tools for structuring work that does not fit a fixed schedule: one-shot systems
and system piping.

The running example is a small sensor-data pipeline for a production line:
ingest, validate, aggregate, report, plus an occasional recalibration.

**In this chapter you will learn:**

- How the multithreaded executor decides which systems run in parallel, and
  what a data-access conflict is.
- How to order systems with `before`, `after` and `chain`, and when the new
  weak orderings (`chain_weak`, `before_weak`, `after_weak`) are the better
  choice.
- How to group systems into `SystemSet`s and order and configure whole stages
  with `configure_sets`.
- How to gate systems with run conditions, built-in and custom, and combine
  them.
- How to find missing orderings with ambiguity detection and schedule
  randomization, and when to use the single-threaded executor.
- How to run systems on demand with one-shot systems, and connect systems with
  piping.

## How the scheduler decides what runs in parallel

Chapter 3 showed that every system declares its data access in its signature:
`Res<Calibration>` reads one resource, `ResMut<Aggregates>` writes another,
`Query<&mut StockLevel, With<Bin>>` writes one component type on a subset of
entities. When a schedule is built, Bevy collects these declarations into an
*access set* per system. Two systems **conflict** if one of them writes data
that the other reads or writes. Reading the same data from many systems at
once is fine, and so is writing two different things. A few details refine
this rule:

- Queries are compared with their filters. `Query<&mut Pos, With<Machine>>`
  and `Query<&mut Pos, Without<Machine>>` can never touch the same entity, so
  they do not conflict.
- `Commands` does not count as access to world data: commands only write to
  the system's private queue (Chapter 5).
- `&World` reads everything; `&mut World` (an exclusive system) conflicts with
  everything.

![The data access of the pipeline's systems. Two systems conflict when one writes a resource that the other reads or writes.](../images/ch06-access-conflicts.svg)

The schedule then turns your ordering constraints into a dependency graph and
sorts it topologically. At run time, the **multithreaded executor** (the
default on native platforms) works greedily. It repeatedly looks for systems
whose dependencies have all finished and whose run conditions pass, and starts
each one on the thread pool as long as it does not conflict with a system that
is still running. Exclusive systems and sync points wait until nothing else is
running.

This design has a consequence that is worth stating carefully:

- For two systems that **do not conflict**, order does not matter: whichever
  runs first, neither can observe the other. Bevy is free to run them in any
  order or at the same time, and that is where parallelism comes from.
- For two systems that **conflict and are not ordered**, the order is
  *unspecified*. In practice it is "deterministic but arbitrary": the same
  schedule graph usually produces the same order, but adding an unrelated
  system, or a different thread finishing first, can flip it. Such a pair is
  called an **ambiguity**.

An ambiguity is not necessarily a bug. Two systems that append to the same log
conflict, but you may not care in which order their lines appear. When the
result depends on the order, though, as with a system that writes
`CleanFrames` and another that reads it, the ambiguity *is* a bug, and an
insidious one, because the program may behave correctly by accident. The rest
of this chapter is about removing such ambiguities on purpose.

### Where the parallelism comes from

Look at the access diagram again. The pipeline is a chain of data dependencies:
`read_sensors` writes `RawFrames`, validation reads it and writes
`CleanFrames`, aggregation reads that, and so on. No amount of cleverness lets
the executor overlap those steps, because each needs the previous one's
output. A single pipeline is inherently sequential, just like a single loop
body in a numerical code.

Parallelism appears when an application contains *independent* work. Add a
second production line with its own resources, a vibration-monitoring plugin,
a network exporter that only reads the aggregates, or an embedded UI that only
reads data: none of these conflict with the temperature pipeline's writes at
every step, so the executor can run them on other threads while the pipeline
advances. This is why Bevy encourages many small systems with narrow access
rather than a few big ones. A system that takes `ResMut` of five resources
"just in case" conflicts with everything that touches any of them, and turns
the schedule back into a sequence. The same logic applies to ordering:
every unnecessary `before`/`after` removes an opportunity to overlap work.
Specify the orderings your data requires, and no others.

## Ordering systems: `before`, `after`, `chain`

You state an ordering with the methods of `IntoScheduleConfigs`, which every
system function implements:

```rust
app.add_systems(Update, (
    advance_drift.before(read_sensors),
    read_sensors,
    detect_drift.after(update_means),
    update_means,
));
// equivalent shorthand for a sequence:
app.add_systems(Update, (advance_drift, read_sensors).chain());
```

`a.before(b)` and `b.after(a)` mean the same thing: `b` does not start until
`a` has finished, in every run of the schedule. `.chain()` on a tuple orders
each element before the next. Orderings are transitive, so if `a` is before
`b` and `b` before `c`, then `a` is before `c`, and Bevy reports a cycle as an
error when the schedule is built.

Notice what the argument of `before`/`after` is: a system *function*, not a
particular registration. Each system type implicitly forms a set of its own,
so `.after(update_means)` orders against every instance of `update_means` in
the schedule. It also works if `update_means` is added later, or in another
plugin.

Ordering also interacts with commands. As Chapter 5 explained, when the earlier
system of an ordered pair has a `Commands` parameter, Bevy inserts a sync point
between the two, so the later system sees the effects of the earlier one's
commands. An ordering is therefore a promise about *visibility*, not just
about timing.

Orderings only make sense within one schedule. Schedules run one after another
(`PreUpdate` completes before `Update` starts), so you never need to order a
system in `Update` against one in `PostUpdate`.

### Weak ordering: `chain_weak`, `before_weak`, `after_weak`

A strict ordering is sometimes stricter than you need. Suppose a set of twenty
systems is chained before another set of twenty. With `.chain()`, *every*
system of the first set must finish before *any* system of the second starts,
even pairs that share no data at all. Worker threads sit idle waiting for the
slowest system of the first set.

> [!NOTE]
> **New in 0.20:** `chain_weak()`, `before_weak()` and `after_weak()` request
> an ordering that is kept only between systems whose data accesses actually
> conflict. Several of Bevy's own schedules (render, UI layout) now order
> their sets this way.

A weak ordering says: "if these two systems could observe each other, run them
in this order; otherwise, do whatever is fastest". Two conflicting systems
stay ordered even when the chain separates them by a third system that
conflicts with neither. Two kinds of systems are always treated as
conflicting, so their ordering is always kept: an earlier system that
produces deferred effects such as commands (with the usual sync point), and
exclusive systems.

```rust
app.configure_sets(Update, (Stage::A, Stage::B, Stage::C).chain_weak());
app.add_systems(Update, exporter.after_weak(Pipeline::Aggregate));
```

There is one important limitation: the scheduler can only respect conflicts it
can *see*. If two systems communicate through something that is not declared
access, such as a `Mutex` inside a resource they both only read, a channel, an
atomic, or a global, a weak ordering between them is silently dropped. Use
strict ordering whenever a dependency is not expressed as ECS data access, or
better, express it as ECS data access.

## System sets: naming the stages

Ordering individual systems scales badly. A real pipeline has many systems per
stage, added by different plugins, and you want to say "validation happens
after ingestion" once, not for every pair. A **system set** is a named group of
systems that can be ordered and configured as a unit. Sets are usually small
enums deriving `SystemSet`. The full program is in
`code/examples/examples/ch06_data_pipeline.rs`:

```rust
/// The stages of the pipeline. Each stage may contain several systems.
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Pipeline {
    Ingest,
    Validate,
    Aggregate,
    Report,
}
```

You put systems into a set with `.in_set(...)`, and configure the set itself
with `app.configure_sets(schedule, ...)`, which accepts the same methods as
systems: `before`, `after`, `chain`, `run_if`, and `in_set` (sets can be
nested). Here is the whole pipeline plugin:

```rust
/// How `update_means` is registered: in its set (correct), or without a set,
/// a realistic slip that leaves it unordered relative to validation.
#[derive(Clone, Copy, PartialEq)]
enum Wiring {
    Correct,
    MissingSet,
}

struct PipelinePlugin {
    wiring: Wiring,
    verbose: bool,
}

impl Plugin for PipelinePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<RawFrames>()
            .init_resource::<CleanFrames>()
            .init_resource::<SensorDrift>()
            .init_resource::<Calibration>()
            .init_resource::<Aggregates>()
            .init_resource::<QualityStats>()
            .insert_resource(SensorRng(ChaCha8Rng::seed_from_u64(7)))
            .insert_resource(Console {
                enabled: self.verbose,
            });

        // The stages run strictly one after another.
        app.configure_sets(
            Update,
            (
                Pipeline::Ingest,
                Pipeline::Validate,
                Pipeline::Aggregate,
                Pipeline::Report,
            )
                .chain(),
        );

        app.add_systems(
            Update,
            (
                // Inside a set, systems are unordered unless we say otherwise.
                advance_drift.before(read_sensors),
                read_sensors,
            )
                .in_set(Pipeline::Ingest),
        )
        .add_systems(
            Update,
            validate_frames
                .pipe(log_rejections)
                .in_set(Pipeline::Validate),
        )
        .add_systems(
            Update,
            detect_drift
                .after(update_means)
                .run_if(resource_changed::<Aggregates>)
                .in_set(Pipeline::Aggregate),
        )
        .add_systems(
            Update,
            print_report
                .run_if(on_timer(Duration::from_secs(1)))
                .in_set(Pipeline::Report),
        );

        match self.wiring {
            Wiring::Correct => {
                app.add_systems(Update, update_means.in_set(Pipeline::Aggregate));
            }
            Wiring::MissingSet => {
                app.add_systems(Update, update_means);
            }
        }

        // A one-shot system: not part of any schedule, run on demand.
        let id = app.register_system(recalibrate);
        app.insert_resource(RecalibrateSystem(id));
    }
}
```

Read it top to bottom:

- `configure_sets` chains the four stages, so every system in `Ingest` runs
  before every system in `Validate`, and so on. Set membership and set
  ordering cost nothing at run time: they are flattened into ordering edges
  between systems when the schedule is built.
- *Inside* a set, systems are as unordered as anywhere else. `advance_drift`
  writes `SensorDrift` and `read_sensors` reads it, so the ingest stage needs
  its own `.before(...)`. Likewise `detect_drift` runs `.after(update_means)`.
- A system can belong to several sets, and a set can contain other sets. Use
  this to give a plugin a small public vocabulary (`Pipeline::Validate`) that
  other plugins can order against, without exposing individual function
  names. Bevy's own plugins do exactly this (`TimeSystems`,
  `TransformSystems`, `UiSystems`, ...).
- Set configuration is per schedule. `configure_sets(Update, ...)` says nothing
  about `FixedUpdate`.

The `Wiring::MissingSet` variant reproduces a realistic slip: `update_means` is
added without `.in_set(Pipeline::Aggregate)`. It is still ordered before
`detect_drift`, but nothing orders it relative to validation. You will see
below how Bevy catches that.

![The pipeline as four chained sets. Because detect_drift has a Commands parameter, an automatic sync point sits between Aggregate and Report.](../images/ch06-pipeline-sets.svg)

### Sync points between stages

When stages are ordered and an earlier stage contains a system with
`Commands`, the automatic sync points of Chapter 5 appear between stages. In
the pipeline, `detect_drift` uses `commands.run_system(...)` to request a
recalibration, so Bevy inserts an `ApplyDeferred` between `Aggregate` and
`Report`, and the recalibration runs there, before the report. If you list the
built schedule's systems (`schedule.systems()`), you will find an entry named
`bevy_ecs::apply_deferred` at that position.

Each sync point is a moment when nothing runs in parallel. A handful per frame
is negligible; dozens, caused by sprinkling commands throughout a long chain,
add up. Group command-producing systems so they share sync points, or use
`after_ignore_deferred`/`chain_ignore_deferred` where a later system does not
need to see the commands.

## Run conditions

Not every system should run every frame. A report runs once per second, a
recalibration only when drift is detected, a whole stage only while the line
is running. You could put an `if` at the top of the system, but then the
system still occupies the executor, still claims its data access, and still
counts as having run for change detection. A **run condition** decides before
the system starts.

A run condition is itself a system: any function that returns `bool` and whose
parameters are read-only (a `Local` is allowed, since it is private). You
attach it with `.run_if(condition)`:

```rust
detect_drift.run_if(resource_changed::<Aggregates>)
print_report.run_if(on_timer(Duration::from_secs(1)))
slow_system.run_if(|tick: Res<TickCount>| tick.0.is_multiple_of(4))
```

Some rules worth knowing:

- A condition on a set is evaluated **at most once per schedule run**, right
  before the first system of the set would start, and gates all systems in
  the set. `(a, b).run_if(c)` behaves like a set: one evaluation for both.
  `(a, b).distributive_run_if(c)` instead gives each system its own copy of
  the condition, evaluated just before that system.
- A system skipped by its condition **does not run at all**, so its
  `last_run` tick does not advance. When it runs again, change detection
  reports everything that changed since its previous *actual* run.
- Conditions are cheap but not free: they run every time the schedule
  reaches them, so prefer simple checks.

### Built-in conditions

The most useful conditions live in `bevy::ecs::schedule::common_conditions`
and are in the prelude:

| Condition | True when |
|---|---|
| `resource_exists::<T>` | the resource exists |
| `resource_changed::<T>` | the resource changed since the condition last ran |
| `resource_exists_and_changed::<T>` | both, without failing when missing |
| `resource_equals(value)` | the resource equals `value` |
| `on_message::<M>` | there are unread messages of type `M` |
| `any_with_component::<T>` | at least one entity has `T` |
| `any_component_removed::<T>` | some `T` was removed recently |
| `run_once` | only the first time |
| `not(condition)` | the inverse of another condition |

Time-based conditions are in `bevy::time::common_conditions`: `on_timer`,
`on_real_timer`, `once_after_delay`, `repeating_after_delay`, `paused`, and
others. State-based conditions such as `in_state` come with states in
Chapter 10. Note that `resource_changed::<T>` takes `Res<T>`, so it fails like
any system if the resource is missing; use `resource_exists_and_changed` when
the resource may be absent.

### Combining conditions

Conditions combine with methods of the `SystemCondition` trait:

- `a.and_then(b)` and `a.or_else(b)` short-circuit like `&&` and `||`: `b` is
  only evaluated when it can change the result. `nand_then` and `nor_else`
  are the negated forms.
- `a.and_eager(b)`, `a.or_eager(b)` (and `nand_eager`, `nor_eager`) always
  evaluate both sides.
- `a.xor(b)` and `a.xnor(b)` always evaluate both.
- `not(a)` negates.
- Chaining `.run_if(a).run_if(b)` requires both, and evaluates both.

The difference between short-circuiting and eager evaluation matters for
conditions with state. `on_timer` ticks its timer when it is evaluated, and
`resource_changed` remembers when it last looked. The example's stop condition
is

```rust
stop.run_if(not(resource_exists::<KeepRunning>).and_then(on_timer(Duration::from_secs(5))))
```

and because of `and_then`, the five-second timer does not advance while
`KeepRunning` exists: the countdown is suspended, not merely ignored. With
`and_eager`, the timer would keep running in the background. Choose
deliberately.

> [!NOTE]
> Code written for some earlier Bevy versions combines conditions with
> `.and(...)` and `.or(...)`. In 0.20, the short-circuiting combinators are
> called `and_then` and `or_else`, and the `*_eager` variants evaluate both
> sides.

## Finding missing orderings: ambiguity detection

You cannot test for an ordering bug by running the program and looking at the
output, because the program may behave correctly by accident. Bevy can do
better: it knows every system's access and every ordering, so it can list all
pairs of systems that conflict and are not ordered. This **ambiguity
detection** is off by default and enabled per schedule through
`ScheduleBuildSettings`:

```rust
/// Builds the `Update` schedule with ambiguity detection turned into an error
/// and returns the detector's report, if any.
fn ambiguity_report(wiring: Wiring) -> Option<String> {
    let mut app = App::new();
    app.edit_schedule(Update, |schedule| {
        schedule.set_build_settings(ScheduleBuildSettings {
            ambiguity_detection: LogLevel::Error,
            ..default()
        });
    });
    app.add_plugins(PipelinePlugin {
        wiring,
        verbose: false,
    });
    app.world_mut().schedule_scope(Update, |world, schedule| {
        match schedule.initialize(world) {
            Ok(_) => None,
            Err(error) => Some(error.to_string(schedule.graph(), world)),
        }
    })
}
```

`LogLevel::Warn` logs the report with `warn!` when the schedule is built (you
need `LogPlugin`, which is part of `DefaultPlugins`, to see it), and the app
keeps running. `LogLevel::Error` makes building the schedule fail. In an app,
that is a panic at the first run of the schedule; here, the example builds the
schedule itself with `schedule.initialize(world)` and turns the error into
text with `to_string`, which replaces internal node ids with system names. To
check every schedule at once, use `app.configure_schedules(settings)` after
adding your plugins.

The output for the two wirings is:

```text
== 1. ambiguity detection ==
1 pairs of systems with conflicting data access have indeterminate execution order. Consider adding `before`, `after`, or `ambiguous_with` relationships between these:
 -- Pipe(validate_frames, log_rejections) (in set Validate) and update_means
    conflict on: ["ch06_data_pipeline::CleanFrames"]
no ambiguities
```

The report names both systems, the sets they belong to, and the data they
conflict on: the piped validation system writes `CleanFrames`, which
`update_means` reads, and nothing orders them. The correct wiring has no
ambiguities.

When the detector reports a pair, decide which of three cases you are in:

1. **The order matters.** Add the missing ordering, usually by putting the
   system into the right set. This is by far the most common case.
2. **The order does not matter for this pair.** Say so with
   `.ambiguous_with(other_system_or_set)`, and leave a comment explaining why.
   `.ambiguous_with_all()` silences a system completely; use it sparingly.
3. **The order never matters for this data.** For a resource or component
   that is, say, an append-only log or a set of counters only ever
   incremented, `app.allow_ambiguous_resource::<T>()` or
   `app.allow_ambiguous_component::<T>()` removes it from all reports.

The detector works on declared access, so it can report false positives (two
systems that write different fields of the same resource). In return, it
reports every unordered pair whose declared accesses conflict, except the
pairs you, or a plugin, have explicitly allowed.

## Shaking out hidden assumptions: schedule randomization

Ambiguity detection finds conflicts the scheduler can see. Schedule
randomization goes further and tests your program's actual behavior under
different orders.

> [!NOTE]
> **New in 0.20:** when the `debug` cargo feature is enabled (the course's
> `dev` feature includes it), `ScheduleBuildSettings` has a `shuffle_seed`
> field. With `Some(seed)`, the schedule's systems are shuffled before the
> topological sort, so orderings *you did not specify* can come out
> differently, reproducibly for a given seed.

The idea comes from property-based testing: if your result is correct for all
orders that satisfy your constraints, it is correct by design rather than by
luck. The example runs the pipeline for 50 ticks with ten different seeds,
once with each wiring, and prints a fingerprint of the final state (the sum of
the three smoothed temperatures):

```rust
/// Runs the pipeline for 50 ticks on one thread, in an order shuffled by
/// `seed`, and returns a fingerprint of the result.
fn shuffled_run(wiring: Wiring, seed: u64) -> f32 {
    let mut app = App::new();
    app.edit_schedule(Update, |schedule| {
        schedule.set_executor(SingleThreadedExecutor::new());
        schedule.set_build_settings(ScheduleBuildSettings {
            shuffle_seed: Some(seed),
            ..default()
        });
    });
    app.add_plugins((
        bevy::time::TimePlugin,
        PipelinePlugin {
            wiring,
            verbose: false,
        },
    ))
    .insert_resource(TimeUpdateStrategy::ManualDuration(TICK));
    for _ in 0..50 {
        app.update();
    }
    app.world().resource::<Aggregates>().mean.iter().sum()
}
```

```text
== 2. results with shuffled system order (seeds 1 to 10) ==
missing set: 285.44 285.44 285.44 285.44 285.44 285.44 285.44 285.50 285.50 285.44
    correct: 285.50 285.50 285.50 285.50 285.50 285.50 285.50 285.50 285.50 285.50
```

With the correct wiring, all ten orders agree. With the missing set, eight
seeds produce one value and two seeds another: depending on the order,
`update_means` either reads this tick's validated frames or last tick's,
silently lagging one tick behind. Note that the *wrong* answer is the more
common one here. Without randomization, you would get one of the two answers
every time, consistently, and could easily ship the wrong one.

Two caveats from the 0.20 release notes apply. First, automatic sync points
constrain the shuffle: systems with commands are always placed before the
earliest sync point they can use, so some orders are never generated. Second,
the multithreaded executor runs systems greedily and can deviate from the
shuffled order when systems conflict; that is why `shuffled_run` also switches
to the single-threaded executor.

Because `shuffle_seed` only exists with the `debug` feature, code that sets it
does not compile without that feature. Keep such code in tests or behind your
own cargo feature. Chapter 14 builds a test suite around this technique.

## Strict determinism: the single-threaded executor

`schedule.set_executor(SingleThreadedExecutor::new())` replaces the
multithreaded executor of one schedule with one that runs systems one at a
time, on the calling thread, in the schedule's topological order.

> [!NOTE]
> **Changed in 0.19:** executors are values passed to `set_executor`. Older
> code selects them with `set_executor_kind(ExecutorKind::SingleThreaded)`.

When do you need it? Less often than you might think. If your schedule has no
ambiguities, the multithreaded executor already produces the same *results*
on every run, because the only systems whose order can vary are the ones that
cannot observe each other. The live run of the example uses the default
executor and prints identical output every time. The single-threaded executor
is the right choice when:

- you are testing with `shuffle_seed`, as above, and want the shuffled order to
  be the executed order;
- the program has dependencies the scheduler cannot see (interior mutability,
  external I/O, global state) and you prefer a guaranteed sequential order to
  hunting them down;
- you are debugging or profiling and want a simple, linear timeline;
- you target a platform without threads (on Wasm, it is the default anyway).

Keep in mind that determinism of the *schedule* is only one ingredient.
Random-number generators, parallel iteration (`par_iter`, Chapter 12), and
floating-point reductions in nondeterministic order also matter; Chapter 11
discusses reproducible simulations in depth.

## One-shot systems

Some work does not belong in any schedule: it runs rarely, at a moment decided
by data rather than by the frame loop. Recalibrating a drifting sensor,
exporting a report on request, executing a command typed by an operator. You
could add such a system with a run condition, but then it is evaluated every
frame forever. **One-shot systems** are systems registered in the world and run
on demand.

```rust
let id: SystemId = app.register_system(recalibrate);   // or world./commands.register_system
world.run_system(id)?;                                  // run now (needs &mut World)
commands.run_system(id);                                // run at the next sync point
```

`register_system` stores the system on an entity and returns a `SystemId`, a
small `Copy` handle you can keep in a resource or a component. Because the
same system object is reused, its `Local` state persists between runs and its
change detection works exactly like a scheduled system's. (That is the
difference from `world.run_system_once(sys)` of Chapter 3, which builds a fresh
system every time.)

In the pipeline, the plugin registers `recalibrate` and stores the id; the
scheduled `detect_drift` runs it when needed:

```rust
fn update_means(clean: Res<CleanFrames>, mut aggregates: ResMut<Aggregates>) {
    const ALPHA: f32 = 0.2;
    for frame in &clean.0 {
        let mean = &mut aggregates.mean[frame.station];
        *mean += ALPHA * (frame.celsius - *mean);
    }
}

/// Requests the one-shot recalibration when a sensor drifts too far.
fn detect_drift(
    aggregates: Res<Aggregates>,
    recalibrate: Res<RecalibrateSystem>,
    mut commands: Commands,
) {
    let drifting = aggregates
        .mean
        .iter()
        .zip(NOMINAL)
        .any(|(mean, nominal)| (mean - nominal).abs() > DRIFT_LIMIT);
    if drifting {
        // Runs at the next sync point, with exclusive access to the World.
        commands.run_system(recalibrate.0);
    }
}
```

```rust
/// One-shot system: compares each sensor against the reference value and
/// stores a correction. Runs only when `detect_drift` asks for it.
fn recalibrate(
    time: Res<Time>,
    console: Res<Console>,
    mut calibration: ResMut<Calibration>,
    mut aggregates: ResMut<Aggregates>,
) {
    for station in 0..STATIONS.len() {
        let error = aggregates.mean[station] - NOMINAL[station];
        if error.abs() > DRIFT_LIMIT {
            calibration.0[station] -= error;
            aggregates.mean[station] = NOMINAL[station];
            console.print(format!(
                "[t={:4.1}s] recalibrated {}: correction {:+.2} C",
                time.elapsed_secs(),
                STATIONS[station],
                calibration.0[station]
            ));
        }
    }
}
```

`commands.run_system` runs the system when the command is applied, at the sync
point after the `Aggregate` stage; a one-shot system run this way has
exclusive access to the world while it runs, so it may use any parameters,
including `Commands`, whose commands are applied right after it. Related
tools:

- `run_system_with(id, input)` passes an input to a system whose first
  parameter is `In<T>`, and `world.run_system` returns the system's output.
- `commands.run_system_cached(sys)` and `world.run_system_cached(sys)`
  register a system on first use and reuse it afterwards, keyed by its type:
  convenient when you do not want to manage ids.
- `world.unregister_system(id)` removes a registered system; its entity is
  despawned.

## System piping

The last tool connects systems end to end. `a.pipe(b)` builds a single system
that runs `a`, then passes its return value to `b`, whose first parameter must
be `In<T>`. The pipeline uses it to separate *finding* bad frames from
*handling* them:

```rust
/// Applies the calibration and returns the frames it rejected.
fn validate_frames(
    raw: Res<RawFrames>,
    calibration: Res<Calibration>,
    mut clean: ResMut<CleanFrames>,
) -> Vec<Frame> {
    clean.0.clear();
    let mut rejected = Vec::new();
    for frame in &raw.0 {
        if (-40.0..=400.0).contains(&frame.celsius) {
            let celsius = frame.celsius + calibration.0[frame.station];
            clean.0.push(Frame { celsius, ..*frame });
        } else {
            rejected.push(*frame);
        }
    }
    rejected
}

/// Receives the output of `validate_frames` through `pipe`.
fn log_rejections(
    In(rejected): In<Vec<Frame>>,
    time: Res<Time>,
    console: Res<Console>,
    mut stats: ResMut<QualityStats>,
    clean: Res<CleanFrames>,
) {
    stats.accepted += clean.0.len() as u32;
    stats.rejected += rejected.len() as u32;
    for frame in rejected {
        console.print(format!(
            "[t={:4.1}s] rejected {} frame: {:.1} C",
            time.elapsed_secs(),
            STATIONS[frame.station],
            frame.celsius
        ));
    }
}
```

`validate_frames` is a pure transformation with a return value, easy to test;
`log_rejections` decides what to do with the result. The combined system has
the union of both systems' access, runs as a single unit (the two parts never
run in parallel, and no sync point separates them), and is what you order and
configure: `validate_frames.pipe(log_rejections).in_set(Pipeline::Validate)`.
The ambiguity report above shows its name: `Pipe(validate_frames,
log_rejections)`.

For a plain function that needs no system parameters, `.map(f)` is the
lightweight variant: `parse_frame.map(|result| result.ok())`. Systems can also
return `Result` directly, in which case Bevy's error handling takes over
(Chapter 14); piping is for when you want to handle the output yourself.

## Putting it together: the data pipeline

The example's `main` runs three experiments in sequence:

```rust
fn main() {
    println!("== 1. ambiguity detection ==");
    for wiring in [Wiring::MissingSet, Wiring::Correct] {
        match ambiguity_report(wiring) {
            Some(report) => print!("{report}"),
            None => println!("no ambiguities"),
        }
    }

    println!("== 2. results with shuffled system order (seeds 1 to 10) ==");
    for (label, wiring) in [
        ("missing set", Wiring::MissingSet),
        ("correct", Wiring::Correct),
    ] {
        let fingerprints: Vec<String> = (1..=10)
            .map(|seed| format!("{:.2}", shuffled_run(wiring, seed)))
            .collect();
        println!("{label:>11}: {}", fingerprints.join(" "));
    }

    println!("== 3. live run ==");
    App::new()
        .add_plugins((
            MinimalPlugins,
            PipelinePlugin {
                wiring: Wiring::Correct,
                verbose: true,
            },
        ))
        .insert_resource(TimeUpdateStrategy::ManualDuration(TICK))
        .add_systems(
            Last,
            stop.run_if(
                not(resource_exists::<KeepRunning>)
                    .and_then(on_timer(Duration::from_secs(5))),
            ),
        )
        .run();
}

/// An operator could insert this resource to suspend the automatic stop.
#[derive(Resource)]
struct KeepRunning;

fn stop(mut exit: MessageWriter<AppExit>) {
    exit.write(AppExit::Success);
}
```

Run it:

```sh
cargo run --example ch06_data_pipeline
```

```text
== 1. ambiguity detection ==
...
== 2. results with shuffled system order (seeds 1 to 10) ==
...
== 3. live run ==
[t= 1.0s] press  44.92 C | welder  60.24 C | oven 180.03 C | ok 33 / rejected 0
[t= 1.6s] rejected oven frame: -273.0 C
[t= 2.0s] press  44.90 C | welder  60.48 C | oven 179.99 C | ok 62 / rejected 1
[t= 2.9s] recalibrated welder: correction -0.84 C
[t= 3.0s] press  45.02 C | welder  60.01 C | oven 179.91 C | ok 92 / rejected 1
[t= 3.3s] rejected oven frame: -273.0 C
[t= 4.0s] press  44.99 C | welder  60.28 C | oven 179.96 C | ok 121 / rejected 2
[t= 5.0s] rejected oven frame: -273.0 C
[t= 5.0s] press  45.05 C | welder  60.61 C | oven 179.94 C | ok 150 / rejected 3
```

You have already seen parts 1 and 2. The live run in part 3 uses the default
multithreaded executor and `MinimalPlugins`, with every update advancing the
virtual clock by 100 ms (Chapter 9 explains `TimeUpdateStrategy`):

- **The report** prints once per simulated second, thanks to
  `run_if(on_timer(...))`. The `ok` counter shows 33 frames after the first
  second: the first update happens at time zero, so ten 100 ms steps take
  eleven updates.
- **Rejections** are printed by `log_rejections`, the second half of the pipe,
  whenever the oven sensor delivers its periodic garbage value.
- **Recalibration**: the welder's sensor drifts by 0.03 degrees per tick. At
  2.9 s its smoothed mean exceeds the limit, `detect_drift` asks for the
  one-shot system, and `recalibrate` runs at the sync point in the same tick,
  before the report. The report at 3.0 s shows the welder back at 60.01. The
  drift continues, so a later recalibration would follow in a longer run.
- **The stop condition** fires after five seconds, because `KeepRunning` was
  never inserted.

## Common pitfalls

- **Assuming declaration order is execution order.** The order of systems in
  an `add_systems` tuple means nothing unless you call `.chain()`.
- **Ordering a system against a set it is not in.** `detect_drift.after(
  update_means)` works even if `update_means` forgot its set, which hides the
  mistake. Ambiguity detection finds it.
- **Configuring sets in the wrong schedule.** `configure_sets(Update, ...)`
  does nothing for systems in `FixedUpdate`.
- **Stateful conditions behind `and_then`.** A timer or change check on the
  right-hand side is only updated when the left-hand side is true.
- **`resource_changed` on an optional resource.** It fails when the resource
  is missing; use `resource_exists_and_changed`.
- **Weak ordering across hidden dependencies.** `chain_weak` drops orderings
  that the scheduler cannot see, such as communication through a `Mutex`.
- **Many small command-producing systems in a chain.** Each may cost a sync
  point. Group them.

## Summary

- Systems run in parallel unless their declared data accesses conflict. Two
  conflicting, unordered systems form an ambiguity: their order is
  unspecified, and if the result depends on it, you have a bug.
- `before`, `after` and `chain` create strict orderings (and sync points after
  systems with commands). `chain_weak`, `before_weak` and `after_weak` (new in
  0.20) keep the ordering only between actually conflicting systems.
- `SystemSet`s name stages; `configure_sets` orders and configures them as
  units. Systems inside a set are unordered unless you say otherwise.
- Run conditions are read-only systems returning `bool`, evaluated before the
  system or set would run. Use the built-ins in `common_conditions` and
  `bevy::time::common_conditions`, and combine them with `and_then`,
  `or_else`, the `*_eager` variants, `xor` and `not`.
- `ScheduleBuildSettings::ambiguity_detection` reports conflicting unordered
  pairs; `shuffle_seed` (0.20, `debug` feature) randomizes unspecified orders
  so that tests can prove results do not depend on luck.
  `SingleThreadedExecutor` gives a strictly sequential order.
- One-shot systems (`register_system`, `run_system`, `SystemId`) run on
  demand with persistent state; `pipe` and `map` connect a system's output to
  another system or function.

## Exercises

1. **Lint everything.** Enable ambiguity detection with `LogLevel::Warn` for
   all schedules of the live run and add `LogPlugin`. Are there ambiguities
   outside your own systems?
   *Hint:* call `app.configure_schedules(ScheduleBuildSettings { ambiguity_detection: LogLevel::Warn, ..default() })`
   after adding the plugins, so that the schedules already exist.

2. **A second ingest system.** Add a vibration sensor with its own
   `VibrationFrames` resource, read by a new system in `Pipeline::Ingest`.
   Check with the ambiguity detector that it needs no ordering relative to
   `read_sensors`, and explain why.
   *Hint:* look at which resources each system writes; a shared random-number
   generator would create a conflict.

3. **Weak stages.** Replace `.chain()` in `configure_sets` with
   `.chain_weak()` and run the shuffled experiment again. Do the results
   change? Now add two small systems, one in `Pipeline::Validate` and one in
   `Pipeline::Report`, that communicate through a `Mutex` inside a resource
   that both only read, and access nothing else. What happens?
   *Hint:* with only `Res` access on both sides, there is no tracked
   conflict, so the weak ordering between them is dropped. (`log_rejections`
   and `print_report` would not show it: both access `QualityStats`.)

4. **Recalibration on demand.** Add a `RecalibrationRequested` message and a
   system that runs the one-shot system whenever such a message arrives,
   instead of from `detect_drift`.
   *Hint:* use the `on_message::<RecalibrationRequested>` run condition on a
   small system that calls `commands.run_system(id)`; Chapter 7 covers
   messages.

5. **Pause the reports.** Add a `ReportsMuted` resource that, while present,
   suppresses `print_report` without affecting the one-second rhythm.
   *Hint:* compare `on_timer(...).and_then(not(resource_exists::<ReportsMuted>))`
   with the reverse order. Which one keeps the timer running?
