# Chapter 14 · Errors, Testing and Debugging

A game that crashes once in a while annoys a player, who restarts it. A simulation
that crashes after six hours of a twelve-hour parameter sweep, a monitoring tool that
dies because one sensor sent a malformed packet, or an editor that loses an
afternoon of unsaved work because of a bug in one obscure tool are a different
matter. Software that runs for a long time, unattended, on data you do not control,
needs a clear policy for what happens when something goes wrong.

It also needs confidence that it computes the right thing. A production-line model
whose throughput comes out 2% too low because two systems happen to run in the
"wrong" order is not obviously broken; it is subtly, silently wrong. The ECS
architecture helps here: state is plain data in a `World`, systems are plain
functions, and both can be set up and inspected from a test with no window, no
network and no clock. Finally, when something *does* behave strangely, you need to
see inside the running program: logs with enough context, measurements over time,
and names instead of opaque IDs.

This chapter covers all three: errors, tests and debugging tools.

**In this chapter you will learn:**

- how systems, commands and observers report failures with `Result` and
  `BevyError`, and how to add context and a severity to an error
- how Bevy routes errors to handlers, how to replace the fallback error handler,
  and how to make a panicking system "log and continue" (new in 0.20)
- which system parameters can fail validation and what happens when they do
- how to test at three levels: single systems on a bare `World`, whole plugins in
  an `App` stepped by hand, and every legal system order with schedule
  randomization
- how to test time-dependent logic, messages and observers deterministically
- how to observe a running app with logs, spans, the `debug` feature and
  diagnostics

## Fallible systems

Before Bevy 0.16, a system added to a schedule had to return `()` (outputs existed
only for piping one system into another). A system is called by the scheduler, not
by your code, so there was nobody to hand an error to, and the idiomatic choices
were `unwrap()` (crash) or `let ... else { return; }` (silently
do nothing). Neither is a policy; both are a decision made deep inside one function
about something that should be decided once, for the whole application.

Today a system may return a `Result`:

```rust
fn validate_line(stations: Query<(&Name, &Station)>) -> Result {
    // ... use `?` freely ...
    Ok(())
}
```

`Result` here is Bevy's alias from the prelude, `Result<T = (), E = BevyError>`, so
a bare `Result` means "nothing on success, a `BevyError` on failure". You register
the system exactly like any other. The scheduler notices the return type and passes
every `Err` to an **error handler**, which decides what happens: crash, log, count,
ignore. The same mechanism works for observers, run conditions and commands, which
can all return `Result` too.

### `BevyError`: one error type for everything

`BevyError` plays the role `anyhow::Error` plays in applications: a type-erased
box that can hold any error. It has a blanket `From` implementation for every type
that `Box<dyn Error + Send + Sync>` can be built from, which includes every
`std::error::Error + Send + Sync + 'static` and also `&str` and `String`. That is
why `?` works on a `ParseFloatError`, a `QueryEntityError`, an `io::Error` or a
`thiserror` enum in the same function, and why `Err("no such station".into())`
compiles.

A few implementation details are worth knowing:

- The error is stored behind a single `Box`, so `Result<(), BevyError>` is just one
  pointer wide. Errors are the cold path; the happy path stays cheap.
- With the `backtrace` feature (on by default) and `RUST_BACKTRACE=1`, a backtrace
  is captured when the error is created and printed with it, trimmed of Bevy's
  internal frames. `BEVY_BACKTRACE=full` shows everything.
- You can get the original error back with `error.downcast_ref::<MyError>()` or
  test for it with `error.is::<MyError>()`. Chapter 16 uses this to recover a
  loader's own error type from an asset load failure.

### Severity: how bad is it?

Since 0.19 every `BevyError` carries a `Severity`: `Ignore`, `Trace`, `Debug`,
`Info`, `Warning`, `Error` or `Panic`. The severity is advisory metadata for the
error handler; it does not change control flow. An error created with `?` or
`.into()` has severity **`Panic`**. That default is deliberate: an error nobody
thought about is treated as a bug.

When a failure is expected and harmless, say so at the place where you know it.
The snippets in this part of the chapter come from
`code/examples/examples/ch14_error_handling.rs`, a small telemetry gateway that is
run and discussed in full at the end of the section:

```rust
/// Parses this frame's telemetry. The `?` operator returns the first error.
fn ingest_telemetry(frame: Res<Frame>, mut sensors: Query<&mut Sensor>) -> Result {
    for line in TELEMETRY[frame.0 - 1] {
        let (name, raw) = line
            .split_once(':')
            .context("telemetry line without a ':' separator")?;
        let value: f32 = raw
            .parse()
            .with_context(|| format!("sensor `{name}` sent {raw:?}"))
            // Corrupted packets happen; they are worth a warning, not a crash.
            .with_severity(Severity::Warning)?;
        let mut sensor = sensors
            .iter_mut()
            .find(|sensor| sensor.name == name)
            .with_context(|| format!("unknown sensor `{name}`"))?;
        sensor.value = value;
    }
    Ok(())
}
```

`with_severity(Severity::Warning)` converts the error into a `BevyError` and marks
it as a warning. The extension trait `ResultSeverityExt` (in the prelude) also has
shorthands (`.warn()`, `.error()`, `.info()`, `.trace()`, `.ignore()`) and
`map_severity(|e| ...)`, which picks a severity by inspecting the concrete error.
You can also construct errors directly with `BevyError::warning(..)`,
`BevyError::error(..)` and friends, or `BevyError::new(severity, error)`.

### Context messages

> [!NOTE]
> **New in 0.20:** `context` and `with_context` (trait `ContextExt`, in the
> prelude) and the macros `bevy_error!`, `bail!` and `ensure!`. Older code builds
> its messages with `map_err(|e| format!(..))` or brings in `anyhow`.

An error such as `invalid float literal` tells you what went wrong but not where or
with which data. The `ingest_telemetry` system above adds that information:

- `.context("...")` attaches a fixed message;
- `.with_context(|| format!(...))` builds the message lazily, only on failure, so it
  costs nothing on the happy path;
- both also work on `Option`, which turns `None` into an error. That is how
  `split_once(':')` and `iter_mut().find(..)` become fallible with a good message.

With a single context, the error prints as `context: cause`, for example
``sensor `oven` sent "18x.5": invalid float literal``. If an error passes through
several layers that each add context, Bevy prints the outermost message first,
followed by a `Caused by:` list, just like `anyhow`.

The macros mirror `anyhow` as well. `bail!("...")` returns early with a new
error, `ensure!(condition, "...")` bails if the condition is false, and
`bevy_error!("...")` just builds the error. All three accept `format!`-style
arguments, optionally preceded by a severity (default `Panic`):

```rust
/// Fails with `Severity::Error` when a sensor is above its limit.
fn check_limits(sensors: Query<&Sensor>) -> Result {
    for sensor in &sensors {
        ensure!(
            sensor.value <= sensor.limit,
            Severity::Error,
            "`{}` reads {:.1}, limit is {:.1}",
            sensor.name,
            sensor.value,
            sensor.limit
        );
    }
    Ok(())
}

/// Receives `check_limits`' result: errors handled here never reach the
/// fallback handler.
fn raise_alarm(In(result): In<Result>, mut alarms: Local<u32>) {
    if let Err(error) = result {
        *alarms += 1;
        println!("  ALARM #{}: {}", *alarms, first_line(&error));
    }
}
```

They are exported at the crate root of `bevy_ecs`, so you import them as
`use bevy::ecs::{bail, ensure};`; they are not in the prelude.

> [!TIP]
> `ContextExt` and `anyhow::Context` both provide a method called `context`. If a
> module imports `bevy::prelude::*` and `anyhow::Context`, calls become ambiguous.
> In Bevy code, prefer `BevyError` and its `context`; keep `anyhow` for code that
> does not touch Bevy.

One consequence of `?` deserves attention. It returns from the system at the first
failure: in `ingest_telemetry`, a corrupt `oven` value means that every reading
*after* it in the same batch is not processed. That is right when the remaining
work makes no sense without the failed step. When items are independent, handle
each item's error inside the loop (log it, count it, write a message) and keep
going; return `Err` only for failures of the system as a whole.

## Where errors go

Every error ends up at a handler, a plain function with the signature
`fn(BevyError, ErrorContext)`. `ErrorContext` says what failed: a `System`, a
`RunCondition` (with the system it guards), a `Command` or an `Observer`, together
with its name. `context.kind()` returns `"system"`, `"command"` and so on, and
`context.name()` the name.

![Errors flow to a per-site handler if one was given, otherwise to the fallback error handler, whose default decides by severity.](../images/ch14-error-flow.svg)

There are two layers:

1. **Per-site handlers**, chosen where the work is defined:
   - a system's output can be piped into another system with `.pipe(...)`, which
     receives `In<Result>` and does whatever it likes with it (the error never
     reaches the fallback handler);
   - `commands.queue_handled(command, handler)` and its `EntityCommands` twin give a
     single command its own handler; `queue_silenced` ignores errors;
   - observers can be spawned as `Observer::new(system).with_error_handler(handler)`.
2. **The fallback error handler**, used for everything else. It lives in the
   `FallbackErrorHandler` resource, one per `World`, and defaults to
   `match_severity`, which dispatches on the severity: `Ignore` does nothing,
   `Trace` through `Error` log at the matching level, and `Panic` panics.

Bevy ships the building blocks as functions in `bevy::ecs::error`: `panic`, `error`,
`warn`, `info`, `debug`, `trace`, `ignore` and `match_severity`. To replace the
fallback for a whole application, call `App::set_error_handler` before adding
plugins. It installs the handler in the main world and in every sub-app, present
and future (the render world is one). It may be called only once and is meant for
applications, not libraries: a plugin that silently changed the policy of the app
that uses it would be a nasty surprise.

> [!NOTE]
> **Changed in 0.19:** the resource used to be called `DefaultErrorHandler`. 0.19
> kept a deprecated alias; 0.20 removed it.

Here is a fallback handler that never crashes. It counts errors per severity in a
static array (handlers are plain function pointers, with no access to the `World`
and no captured state, so statics, atomics, channels and logging are the tools
available) and prints one line per error:

```rust
/// Number of handled errors per severity (indexed by `Severity as usize`).
static HANDLED: [AtomicUsize; 7] = [const { AtomicUsize::new(0) }; 7];

/// Fallback error handler: report every error, never crash.
fn log_and_continue(mut error: BevyError, context: ErrorContext) {
    let severity = error.severity();
    HANDLED[severity as usize].fetch_add(1, Ordering::Relaxed);
    if severity == Severity::Ignore {
        return;
    }
    // Bevy's messages often continue with hints on further lines; one line is
    // enough here. A caught panic arrives as a `Severity::Panic` error that
    // carries the original panic payload (usually the panic message).
    let mut detail = first_line(&error);
    if let Some(payload) = error.take_payload() {
        detail = format!("{detail} ({})", payload_message(payload.as_ref()));
    }
    println!(
        "  [{severity:?}] {} `{}`: {detail}",
        context.kind(),
        context.name().shortname()
    );
}

fn first_line(error: &BevyError) -> String {
    error
        .to_string()
        .lines()
        .next()
        .unwrap_or_default()
        .to_owned()
}

fn payload_message(payload: &(dyn Any + Send)) -> &str {
    if let Some(message) = payload.downcast_ref::<&str>() {
        message
    } else if let Some(message) = payload.downcast_ref::<String>() {
        message
    } else {
        "<non-string payload>"
    }
}
```

Installing it is one line in `main`:

```rust
fn main() {
    // Panics still run the panic hook before Bevy catches them; keep it short.
    std::panic::set_hook(Box::new(|info| {
        let message = info.payload_as_str().unwrap_or("<non-string payload>");
        println!("  panic hook: {message}");
    }));

    App::new()
        // Must come first: it applies to every (sub-)app, present and future.
        .set_error_handler(log_and_continue)
        .add_plugins(MinimalPlugins)
        .init_resource::<Frame>()
        .init_resource::<Shift>()
        .add_systems(Startup, (spawn_line, load_calibration))
        .add_systems(
            Update,
            (
                next_frame,
                ingest_telemetry,
                show_readings,
                check_limits.pipe(raise_alarm),
                count_production,
                close_ticket,
                escalate_ticket,
                publish_shift_report,
                finish,
            )
                .chain(),
        )
        .run();
}
```

A common production setup feature-gates the policy: the default (panic) in debug
builds and tests, where you want to hear about every bug immediately, and a
"log loudly and continue" handler in release builds, where staying alive matters
more. `cfg!(debug_assertions)` is enough to choose between them.

## Panics become errors

> [!NOTE]
> **New in 0.20:** panics in systems, run conditions and commands are caught and
> passed to the fallback error handler. Before 0.20 they always brought down the
> whole application.

Errors you return are only half of the story. An index out of bounds, an
`unwrap()` on `None` or an integer division by zero in some rarely used code path
panics, and for a long-running tool that has always been the worst case.

In 0.20 the executors wrap each system, run condition and command in
`catch_unwind`. If one panics, the panic is converted into a `BevyError` with
severity `Panic` that carries the original **panic payload**, and handed to the
fallback error handler with the usual `ErrorContext`. The default handler
recognizes such errors and *resumes* the panic with the original payload, so out of
the box nothing changes: the application crashes exactly as before, with the
original message. But if your handler does not panic, the app continues with the
next system. The handler shown above uses `error.take_payload()` to print the
panic message, which is usually more useful than the generic `System panicked`
text of the error itself.

Here is the bug in the example: a production counter that computes a rate per
minute of the current shift, and forgets that the first minute of a shift is
minute zero.

```rust
/// Twelve parts per frame ("minute"); a new shift starts every four frames.
fn count_production(frame: Res<Frame>, mut shift: ResMut<Shift>) {
    shift.parts += 12;
    let minute_in_shift = (frame.0 % 4) as u32;
    // BUG: on the first minute of a new shift this divides by zero and panics.
    shift.parts_per_minute = shift.parts / minute_in_shift;
}
```

Catching panics is a safety net, not a license to panic. Keep three caveats in mind:

- **State may be half-updated.** `count_production` incremented `shift.parts`
  before it panicked, but never stored the rate. Bevy cannot roll that back. The
  data a panicking system touched may now violate invariants your other systems rely
  on.
- **The panic hook still runs.** Rust prints the panic message (or calls your hook)
  at the moment of the panic, before anything is caught. The example installs a
  one-line hook to keep the output readable; in a real tool you would route it into
  your logging.
- **`panic = "abort"` disables all of this.** If a release profile sets
  `panic = "abort"`, there is no unwinding and nothing to catch.

Observers do not have a catch of their own: a panic in an observer unwinds into
whatever triggered it, typically a command being applied or a system, and is caught
there.

## Fallible system parameters

Some failures happen before a system even starts. A `Res<CalibrationTable>` cannot
be handed to a system if the resource does not exist. Every system parameter is
**validated** before the system runs, and a parameter that fails validation either
produces an error or makes the system *skip* this run:

| Parameter | Fails validation when | Result |
| --- | --- | --- |
| `Res<T>`, `ResMut<T>` | resource missing | error, to the fallback handler |
| `Single<D, F>` | zero or several matches | system skipped |
| `Populated<D, F>` | no matches | system skipped |
| `If<P>` | inner parameter invalid | system skipped |
| `Option<P>` | never | `None` if `P` is invalid |
| `Query<D, F>` | never | possibly empty |

A skipped system is not an error; nothing is logged. That makes `Single` and
`Populated` the idiomatic way to say "this system only makes sense when exactly one
selected station exists" or "when there are any alarms". `If<P>` (in the prelude)
extends the same "skip" behavior to any other parameter, which is the right tool
for "run once the report has been produced":

```rust
/// `If<...>` skips the system (no error) while the resource is missing.
fn publish_shift_report(report: If<Res<ShiftReport>>) {
    println!("  shift report: {} parts", report.parts);
}
```

A missing `Res<T>`, on the other hand, is treated as a bug and becomes an error
whose message suggests both fixes:

```rust
/// `Res<T>` must exist: if it does not, the system fails validation and the
/// error goes to the fallback handler.
fn load_calibration(_table: Res<CalibrationTable>) {
    unreachable!("the calibration table is never inserted");
}
```

## Commands fail later

Commands are queued during a system and applied at the next sync point (Chapter 5).
By then the world may have changed: the entity you wanted to tag may have been
despawned by another system, or one frame earlier, as in this classic bug where a
resource keeps an `Entity` id after the entity is gone:

```rust
fn close_ticket(
    frame: Res<Frame>,
    maintenance: Res<Maintenance>,
    mut commands: Commands,
) {
    if frame.0 == 2 {
        commands.entity(maintenance.ticket).despawn();
        println!("  maintenance ticket closed");
    }
}

/// Uses an entity id that went stale one frame earlier.
fn escalate_ticket(
    frame: Res<Frame>,
    maintenance: Res<Maintenance>,
    mut commands: Commands,
) {
    if frame.0 != 3 {
        return;
    }
    // Fails when applied; the error goes to the fallback handler.
    commands.entity(maintenance.ticket).insert(Escalated);
    // Same command, but this one brings its own error handler.
    commands.entity(maintenance.ticket).queue_handled(
        |mut ticket: EntityWorldMut| {
            ticket.insert(Escalated);
        },
        |error, context| {
            let name = context.name();
            println!(
                "  queue_handled: `{}`: {}",
                name.shortname(),
                first_line(&error)
            );
        },
    );
    // And this one silently does nothing if the entity is gone.
    commands.entity(maintenance.ticket).try_insert(Escalated);
}
```

The failure happens when the command is *applied*, long after `escalate_ticket` has
returned, so the system cannot handle it with `?`. Instead the command reports to the
fallback handler with an `ErrorContext::Command`. The three variants above show your
options: the default (fallback handler), a handler for this one command
(`queue_handled`), and "I know the entity may be gone" (`try_insert`, and similarly
`try_despawn`, `queue_silenced`). Note that `despawn()` itself already uses a `warn`
handler internally: despawning something that no longer exists is logged as a
warning and is never fatal.

To fail early instead, `commands.get_entity(entity)?` checks that the entity
exists when you queue the command, so that the system itself returns the error.

## Putting it together: a telemetry gateway that keeps running

The full program is in `code/examples/examples/ch14_error_handling.rs`. Five frames
of telemetry arrive from two sensors. Frame 2 contains a corrupt value, frame 3 an
out-of-range temperature and a command on a stale entity, frame 4 triggers the
division-by-zero bug, and the shift report appears once its resource exists. All
`Update` systems are chained so that the output is in a predictable order.

```sh
cargo run --example ch14_error_handling
```

```text
  [Panic] system `load_calibration`: Parameter `Res<CalibrationTable>` failed validation: Resource does not exist
frame 1
  readings: press=81.5 oven=182.0
frame 2
  [Warning] system `ingest_telemetry`: sensor `oven` sent "18x.5": invalid float literal
  readings: press=82.0 oven=182.0
  maintenance ticket closed
frame 3
  readings: press=83.1 oven=241.0
  ALARM #1: `oven` reads 241.0, limit is 220.0
  [Panic] command `<insert<Escalated>::{{closure}} as EntityCommand>::with_entity::{{closure}}`: Entity despawned: The entity with ID 18v0 is invalid; its index now has generation 1.
  queue_handled: `<escalate_ticket::{{closure}} as EntityCommand>::with_entity::{{closure}}`: Entity despawned: The entity with ID 18v0 is invalid; its index now has generation 1.
frame 4
  readings: press=83.4 oven=184.2
  panic hook: attempt to divide by zero
  [Panic] system `count_production`: System panicked (attempt to divide by zero)
frame 5
  readings: press=83.9 oven=185.0
  shift report: 48 parts
done; the fallback handler saw 1 warning(s) and 3 panic-level error(s)
```

Read the output from top to bottom and match it with the mechanisms of this
section:

- **Before frame 1**, `load_calibration` runs in `Startup`, and its
  `Res<CalibrationTable>` fails validation. The full message continues with a hint
  (*"If this is an expected state, wrap the parameter in `Option<T>` ... or wrap
  the parameter in `If<T>` to skip the system"*); the handler prints only the first
  line of each error. Nobody gave this error a severity, so it is `Panic`: with
  Bevy's default handler, the program would have stopped right here.
- **Frame 2:** the corrupt value arrives as a `Warning` with its context. The
  readings show the consequence of `?`: the press value was updated, but the oven
  kept its old value, because the system returned at the bad line.
- **Frame 3:** the oven is above its limit. `check_limits` returns an
  `Error`-severity error, but it is piped into `raise_alarm`, so the fallback
  handler never sees it. The stale ticket entity then makes both `insert` commands
  fail when they are applied: the first one reaches the fallback handler as a
  `command` error, the second one its own `queue_handled` closure, and
  `try_insert` fails silently. The id `18v0` is index 18, generation 0; the
  message notes that the slot is now at generation 1 (Chapter 2 explained
  generations). The command "names" are the closure types Bevy builds internally;
  without the `debug` feature you would not get even those.
- **Frame 4:** the panic hook prints first, at the moment of the panic. Then the
  executor catches the unwind and the handler receives a `Panic` error whose text
  is `System panicked` and whose payload carries the real message. Frame 5 runs
  normally.
- **Frame 5:** `publish_shift_report` finally runs because its `If<Res<..>>` is
  satisfied. It reports 48 parts, four frames of 12: `parts` was incremented even
  in the frame whose system panicked, a small example of half-updated state.
- **The summary** counts one warning and three panic-level errors (the missing
  resource, the failed command, the panic). The limit violation is not counted,
  because the pipe handled it.

## Testing ECS code

Bevy code is unusually pleasant to test, for the reasons Chapter 2 pointed out: all
state lives in a `World` you can build by hand, systems are functions you can call,
and nothing depends on global state, a window or a clock unless you add one. What
you need is a strategy for *how much* of Bevy to bring into each test.

![Four levels of tests, from plain functions to every legal system order; each adds realism and cost.](../images/ch14-test-layers.svg)

The examples in this section test a small library crate, `code/crates/sim-testing`,
which contains a serial production line: parts enter at the first station, are
processed for that station's cycle time, travel over a bounded conveyor to the next
station, and leave the line after the last one. When a conveyor is full, the
station in front of it is **blocked**; when a station has nothing to work on, it is
**starved**. Those two effects make throughput depend on the slowest station (the
*bottleneck*) and on buffer sizes, which is what makes even two stations worth
testing.

The crate follows the usual Rust layout: the model and its unit tests in
`src/lib.rs`, integration tests in `tests/`, and a small program in `examples/`:

```text
code/crates/sim-testing/
├── Cargo.toml
├── src/lib.rs                    model, LinePlugin, unit tests
├── tests/line_app.rs             app-level tests
├── tests/schedule_order.rs       schedule randomization tests
└── examples/line_diagnostics.rs  logging and diagnostics demo
```

### The model under test

The data is a handful of components, a resource, an input message, an output
message and an entity event:

```rust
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
```

`LinePlugin` runs one simulation step per fixed timestep, in three phases that must
happen in this order: idle stations load a part, working stations advance, finished
parts move downstream. The `Load` phase first turns `Stoppage` input messages into
downtime, so that a stopped station does not take a new part.

```rust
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
```

The systems themselves are short. Note that every system that looks up another
entity returns `Result`: a stoppage for something that is not a station, or a
station linked to something that is not a conveyor, is a bug, and `?` (with a
context message where it helps) turns it into an error with no `unwrap()`:

```rust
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
```

A startup system checks the configuration once, so that such bugs surface
immediately with a precise message rather than in the middle of a run:

```rust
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
```

Finally, a helper builds a line from a list of `(name, cycle time)` pairs. It takes
`&mut World`, so tests can call it on a bare world or on `app.world_mut()`:

```rust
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
```

### Level 1: plain functions

Everything that does not need the ECS should not use it. KPI formulas are ordinary
methods, and their tests (the first test in the module shown in the next section)
are ordinary Rust tests:

```rust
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
```

Keeping logic in plain functions and methods, and keeping systems as thin adapters
between queries and that logic, is the single most effective way to make a Bevy
code base testable.

### Level 2: one system on a bare `World`

The next level runs one system against a world you set up by hand.
`World::run_system_once` (from the `RunSystemOnce` trait in
`bevy::ecs::system`) turns any function into a system, initializes it, runs it once
and applies its commands immediately. This is the full unit-test module of the
crate:

```rust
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
```

A few things to notice:

- **You provide the environment.** A system that takes `Res<Time>` needs a `Time`
  resource; `world.init_resource::<Time>()` creates one at zero. `unload_parts`
  writes messages, so the test creates the `Messages<PartCompleted>` resource that
  `add_message` would normally create.
- **You drive the clock.** `Time::advance_by` moves the clock forward by exactly the
  step you choose. There is no wall clock involved, so the test is deterministic.
- **Choose the output type.** `run_system_once` returns
  `Result<Out, RunSystemError>`: `RunSystemError::Skipped` if a parameter such as
  `Single` asked to skip, `RunSystemError::Failed` if a parameter was invalid (a
  missing resource) or the system failed. A function that returns
  `Result<(), BevyError>` can be turned into a system in two ways: with output
  `Result<(), BevyError>`, where its errors are just values, or with output `()`,
  where an `Err` becomes `RunSystemError::Failed`, exactly as the scheduler treats
  it. Rust cannot pick for you, so the tests annotate the variable:
  `let outcome: Result<(), RunSystemError> = world.run_system_once(load_parts);`.
  With that choice, one `unwrap()` checks everything, and
  `validation_reports_a_dangling_conveyor_link` can match on
  `RunSystemError::Failed(error)` and assert on the exact message, context
  included.
- **Each call is a fresh system.** `run_system_once` builds a new system every time,
  so `Local` state starts over and change detection sees everything as changed. To
  test a system across several runs with its state intact, register it once with
  `let id = world.register_system(my_system);` and call `world.run_system(id)`
  repeatedly (Chapter 6).

### Level 3: the whole plugin in an `App`

Unit tests cannot catch a missing `add_message`, a wrong schedule or a broken
ordering constraint, because they bypass the plugin. For that, build a real `App`
with `MinimalPlugins` and step it yourself with `app.update()`, as Chapter 4 did to
embed Bevy in another loop. The integration tests live in
`code/crates/sim-testing/tests/line_app.rs` and share a small harness:

```rust
/// A headless app whose clock advances by exactly 250 ms per `update()`,
/// which is 16 fixed steps of 1/64 s each.
fn test_app(stations: &[(&str, f32)], capacity: usize) -> (App, LineEntities) {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, LinePlugin))
        .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
            250,
        )));
    let line = spawn_serial_line(app.world_mut(), stations, capacity);
    (app, line)
}

/// Advances simulated time by `seconds`.
fn run_for(app: &mut App, seconds: u32) {
    // The very first update only starts the clock (its delta is zero).
    if app
        .world()
        .resource::<Time<Real>>()
        .first_update()
        .is_none()
    {
        app.update();
    }
    for _ in 0..seconds * 4 {
        app.update();
    }
}
```

`TimeUpdateStrategy::ManualDuration` (Chapter 9) replaces the wall clock: each
`app.update()` advances real and virtual time by exactly 250 ms, which the fixed
timestep (1/64 s by default) divides into exactly 16 `FixedUpdate` runs. Two details
make or break such tests:

- **The first update has a zero delta.** The clock needs a previous instant to
  compute a delta, so the very first update only starts it. The harness spends one
  extra update the first time.
- **`max_delta` still applies.** Virtual time advances by at most 250 ms per update
  by default, even with a manual strategy. A test that steps by 10 s per update must
  raise it with `Time::<Virtual>::set_max_delta`, or it will simulate far less time
  than it thinks. `TimeUpdateStrategy::FixedTimesteps(n)`, which advances by exactly
  `n` fixed timesteps per update, is an alternative when only `FixedUpdate` matters.

With that harness, a time-dependent property becomes an exact assertion. A single
station with a 2 s cycle must finish exactly five parts in 10 s of simulated time:

```rust
#[test]
fn single_station_completes_one_part_per_cycle() {
    let (mut app, _) = test_app(&[("press", 2.0)], 1);

    run_for(&mut app, 10);

    assert_eq!(app.world().resource::<Time<Fixed>>().elapsed_secs(), 10.0);
    assert_eq!(app.world().resource::<LineStats>().completed, 5);
}
```

Some behavior is better expressed as a property than as an exact number. A line
cannot be faster than its bottleneck, and the faster station in front of a slow one
must eventually be blocked:

```rust
#[test]
fn throughput_is_limited_by_the_bottleneck() {
    // The oven (3 s) is slower than the press (2 s): at most 1200 parts/hour.
    let (mut app, line) = test_app(&[("press", 2.0), ("oven", 3.0)], 3);

    run_for(&mut app, 600);

    let throughput = app
        .world()
        .resource::<LineStats>()
        .throughput_per_hour(600.0);
    assert!(
        (1150.0..=1200.0).contains(&throughput),
        "throughput {throughput}"
    );
    // The faster press must have spent time blocked by the full conveyor.
    let press = app.world().get::<StationStats>(line.stations[0]).unwrap();
    assert!(press.blocked > 0.0, "{press:?}");
}
```

#### Inputs: pushing messages into the world

To test how the app reacts to input, write the input message directly into the
world, exactly as another system, a network bridge (Chapter 13) or a BRP client
(Chapter 17) would. `World::write_message` is the world-level twin of
`MessageWriter::write`:

```rust
#[test]
fn stoppage_message_takes_a_station_down() {
    let (mut app, line) = test_app(&[("press", 2.0)], 1);
    run_for(&mut app, 10);
    assert_eq!(app.world().resource::<LineStats>().completed, 5);

    // Inject an input exactly as another system (or a network bridge) would.
    app.world_mut().write_message(Stoppage {
        station: line.stations[0],
        duration: 4.0,
    });
    run_for(&mut app, 10);

    // 6 productive seconds out of 10: three more parts.
    assert_eq!(app.world().resource::<LineStats>().completed, 8);
    let press = app.world().get::<StationStats>(line.stations[0]).unwrap();
    assert_eq!(press.down, 4.0);
}
```

#### Outputs: reading messages

Messages are double-buffered and dropped after two updates (Chapter 7), so a test
that wants to see every message must read after *each* update. A `MessageCursor`,
obtained from `Messages::get_cursor`, remembers what this reader has already seen,
which is exactly what a `MessageReader` does inside a system:

```rust
#[test]
fn every_finished_part_is_announced_once_in_order() {
    let (mut app, _) = test_app(&[("press", 2.0), ("oven", 3.0)], 3);
    // A cursor remembers which messages this reader has already seen.
    let mut cursor = app
        .world()
        .resource::<Messages<PartCompleted>>()
        .get_cursor();
    let mut finished = Vec::new();

    for _ in 0..240 {
        app.update();
        let messages = app.world().resource::<Messages<PartCompleted>>();
        finished.extend(cursor.read(messages).map(|done| done.part.id));
    }

    let completed = app.world().resource::<LineStats>().completed;
    assert_eq!(finished.len() as u64, completed);
    assert!(finished.is_sorted(), "a serial line is first-in, first-out");
}
```

#### Observers

Events with observers are pushed, not pulled, so you test them by observing. A test
can add its own observer that records what it sees into a resource:

```rust
#[derive(Resource, Default)]
struct FullConveyors(Vec<Entity>);

#[test]
fn observer_is_told_when_the_conveyor_fills_up() {
    let (mut app, line) = test_app(&[("press", 1.0), ("oven", 4.0)], 2);
    app.init_resource::<FullConveyors>().add_observer(
        |full: On<ConveyorFull>, mut log: ResMut<FullConveyors>| {
            log.0.push(full.entity);
        },
    );

    run_for(&mut app, 30);

    let log = &app.world().resource::<FullConveyors>().0;
    assert!(!log.is_empty(), "the conveyor never filled up");
    assert!(log.iter().all(|&conveyor| conveyor == line.conveyors[0]));
}
```

#### Invariants and diagnostics

Conservation laws are the cheapest and most powerful assertions in a simulation.
Parts are neither created nor destroyed on the line, so at any moment every
started part is either finished or still in progress:

```rust
#[test]
fn parts_are_conserved() {
    let (mut app, _) = test_app(&[("cut", 1.5), ("press", 2.0), ("oven", 2.5)], 2);

    for _ in 0..20 {
        run_for(&mut app, 15);
        let stats = app.world().resource::<LineStats>().clone();
        let wip = work_in_progress(app.world_mut());
        assert_eq!(stats.started, stats.completed + wip, "{stats:?}, wip {wip}");
    }
}
```

Custom diagnostics (covered later in this chapter) are just values in a resource,
so they can be asserted as well:

```rust
#[test]
fn wip_diagnostic_matches_the_world() {
    let (mut app, _) = test_app(&[("press", 2.0), ("oven", 3.0)], 3);
    app.add_plugins(LineDiagnosticsPlugin);

    run_for(&mut app, 60);

    let store = app.world().resource::<DiagnosticsStore>();
    let measured = store
        .get_measurement(&LineDiagnosticsPlugin::WIP)
        .unwrap()
        .value;
    assert_eq!(measured as u64, work_in_progress(app.world_mut()));
}
```

#### Expected failures

The default error handler panics, so `#[should_panic]` tests that misconfiguration
is caught. The `expected` string is matched against the panic message, which
contains the system name and your context:

```rust
#[test]
#[should_panic(expected = "station `press`: input")]
fn misconfigured_line_fails_at_startup() {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, LinePlugin));
    let not_a_conveyor = app.world_mut().spawn_empty().id();
    app.world_mut().spawn((
        Name::new("press"),
        Station {
            cycle_time: 2.0,
            input: Some(not_a_conveyor),
            ..default()
        },
    ));

    // `Startup` runs on the first update; the default error handler panics.
    app.update();
}
```

Two more practical notes for app-level tests. Systems in `Startup` run during the
first `update()`, not when you add them. And plugins with a `finish` or `cleanup`
step (several rendering plugins have one) expect `app.finish()` and
`app.cleanup()` to be called before the first update; `App::run` does that for you,
a test that steps manually must do it itself.

### Level 4: every legal system order

Chapter 6 explained that when two systems conflict (both write `Station`, say) and
nothing orders them, the scheduler picks an order. The choice is deterministic for
a given schedule but arbitrary, and adding an unrelated system can change it. That
is the most insidious class of simulation bug: the code works by accident, and a
harmless-looking change breaks it.

> [!NOTE]
> **New in 0.20:** with the `debug` feature enabled, `ScheduleBuildSettings` has a
> `shuffle_seed` field. When it is `Some(seed)`, the schedule randomizes the order
> of systems while respecting every explicit constraint (`before`, `after`, `chain`,
> set ordering). The course workspace enables `debug` through Bevy's `dev` feature.

Running the same test under many seeds turns "it worked once" into "it works in
every order the constraints allow", which is the spirit of property-based testing.
The helper in `tests/schedule_order.rs` configures `FixedUpdate` before the plugin
is added:

```rust
/// What we compare between runs.
#[derive(Debug, Clone, PartialEq)]
struct Outcome {
    line: LineStats,
    stations: Vec<StationStats>,
}

/// Runs a line for `seconds`; `install` adds the systems under test.
fn run_line(
    stations: &[(&str, f32)],
    capacity: usize,
    shuffle_seed: Option<u64>,
    seconds: u32,
    install: impl FnOnce(&mut App),
) -> Outcome {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins)
        .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
            250,
        )))
        .edit_schedule(FixedUpdate, |schedule| {
            schedule
                .set_build_settings(ScheduleBuildSettings {
                    shuffle_seed,
                    ..default()
                })
                // One thread: the shuffled order is exactly the order of execution.
                .set_executor(SingleThreadedExecutor::new());
        });
    install(&mut app);
    let line = spawn_serial_line(app.world_mut(), stations, capacity);

    for _ in 0..=seconds * 4 {
        app.update();
    }

    let world = app.world();
    Outcome {
        line: world.resource::<LineStats>().clone(),
        stations: line
            .stations
            .iter()
            .map(|&station| world.get::<StationStats>(station).unwrap().clone())
            .collect(),
    }
}
```

It also switches `FixedUpdate` to the `SingleThreadedExecutor`. The multithreaded
executor starts systems greedily, so even with a shuffled order a later system may
run before an earlier one whose conflicting neighbor is still running. That
explores *more* orders, which can be useful, but the single-threaded executor makes
a failing seed reproducible: the shuffled order is the execution order.

The first property says that `LinePlugin` does not depend on any order it did not
ask for. Thirty-two shuffled runs must produce exactly the outcome of the
unshuffled run:

```rust
#[test]
fn line_plugin_does_not_depend_on_hidden_system_order() {
    let stations = [("cut", 1.5), ("press", 2.0), ("oven", 2.5)];
    let reference = run_line(&stations, 2, None, 120, |app| {
        app.add_plugins(LinePlugin);
    });

    for seed in 0..32 {
        let shuffled = run_line(&stations, 2, Some(seed), 120, |app| {
            app.add_plugins(LinePlugin);
        });
        assert_eq!(shuffled, reference, "shuffle_seed = {seed}");
    }
}
```

The second test shows what the first one protects against. It installs the same
three systems *without* the `LineSystems` ordering, which is precisely the bug you
would introduce by forgetting `.chain()` or putting a system in the wrong set. Each
order is internally consistent, so no single run looks wrong, but the outcomes
disagree:

```rust
/// The same three systems *without* `LineSystems` ordering: the scheduler
/// may run them in any order, and the results silently depend on it.
fn unordered_line(app: &mut App) {
    app.init_resource::<LineStats>()
        .add_message::<Stoppage>()
        .add_message::<PartCompleted>()
        .add_systems(FixedUpdate, (load_parts, process_parts, unload_parts));
}

#[test]
fn shuffling_exposes_a_missing_ordering_constraint() {
    // Short cycles: one lost timestep per cycle becomes visible in throughput.
    let stations = [("press", 0.5), ("oven", 0.75)];
    let mut completed: Vec<u64> = (0..32)
        .map(|seed| run_line(&stations, 2, Some(seed), 120, unordered_line))
        .map(|outcome| outcome.line.completed)
        .collect();
    completed.sort();
    completed.dedup();
    assert!(
        completed.len() > 1,
        "expected order-dependent throughput, got {completed:?}"
    );
}
```

With these sub-second cycle times, one timestep lost per cycle is visible in the
output: depending on the seed, the unordered line finishes either 159 or 156 parts
in two minutes, while the correctly ordered plugin always finishes 159. Without
randomization this bug is invisible: the unordered app happens to run the systems
in an order that gives 159 parts, and every run reproduces it. In a real project
you would not keep this test; you would keep the first one, which fails as soon as
someone removes the ordering.

Finally, randomize the *inputs* too. This test draws a random line (number of
stations, cycle times, conveyor capacity) from the same seed it uses to shuffle the
schedule, and checks physical properties that must hold for any line: it never
beats its bottleneck, it comes close to it, and every station accounts for every
second of simulated time:

```rust
#[test]
fn random_lines_keep_their_invariants_in_any_order() {
    for seed in 0..24 {
        // Random inputs *and* a random system order, both from one seed.
        let mut rng = ChaCha8Rng::seed_from_u64(seed);
        let count = rng.random_range(1..=5);
        let names = ["cut", "drill", "press", "paint", "pack"];
        let stations: Vec<(&str, f32)> = (0..count)
            .map(|i| (names[i], rng.random_range(2..=12) as f32 * 0.25))
            .collect();
        let capacity = rng.random_range(1..=4);

        let outcome = run_line(&stations, capacity, Some(seed), 300, |app| {
            app.add_plugins(LinePlugin);
        });

        let bottleneck = stations.iter().map(|&(_, cycle)| cycle).fold(0.0, f32::max);
        let best_case = 300.0 / bottleneck;
        let context = format!("seed {seed}: {stations:?}, capacity {capacity}");
        assert!(outcome.line.completed as f32 <= best_case, "{context}");
        assert!(
            outcome.line.completed as f32 >= 0.8 * best_case - 1.0,
            "{context}"
        );
        for (stats, &(_, cycle)) in outcome.stations.iter().zip(&stations) {
            let accounted = stats.busy + stats.blocked + stats.starved + stats.down;
            assert!((accounted - 300.0).abs() < 0.01, "{context}: {stats:?}");
            assert!(
                stats.busy <= stats.processed as f32 * cycle + cycle,
                "{context}"
            );
        }
    }
}
```

Two caveats from the 0.20 release notes apply. With `auto_insert_apply_deferred`
on (the default), systems that use commands are always placed before the earliest
sync point they can use, so they are not shuffled across sync points. And
randomization only explores orders; it does not tell you *which* pairs are
ambiguous. For that, set `ambiguity_detection: LogLevel::Warn` (or `Error`) in the
same `ScheduleBuildSettings`, as Chapter 6 showed.

### Running the tests

Run the whole suite with:

```sh
cargo test -p sim-testing
```

```text
   Compiling sim-testing v0.1.0 (.../code/crates/sim-testing)
    Finished `test` profile [optimized + debuginfo] target(s) in 4.40s
     Running unittests src/lib.rs (target/debug/build/sim-testing/9948e2ded4bbe392/out/sim_testing-9948e2ded4bbe392)

running 6 tests
test tests::utilization_is_busy_share_of_observed_time ... ok
test tests::missing_resource_is_a_validation_error_not_a_panic ... ok
test tests::idle_station_takes_the_oldest_part_from_its_input ... ok
test tests::full_conveyor_blocks_the_upstream_station ... ok
test tests::station_finishes_after_its_cycle_time ... ok
test tests::validation_reports_a_dangling_conveyor_link ... ok

test result: ok. 6 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s

     Running tests/line_app.rs (target/debug/build/sim-testing/75d6572b860bb44e/out/line_app-75d6572b860bb44e)

running 11 tests
test misconfigured_line_fails_at_startup - should panic ... ok
test stoppage_for_a_conveyor_is_an_error - should panic ... ok
test mean_lead_time_is_unknown_until_a_part_finishes ... ok
test single_station_completes_one_part_per_cycle ... ok
test stoppage_message_takes_a_station_down ... ok
test observer_is_told_when_the_conveyor_fills_up ... ok
test downstream_station_starves_until_the_first_part_arrives ... ok
test every_finished_part_is_announced_once_in_order ... ok
test wip_diagnostic_matches_the_world ... ok
test parts_are_conserved ... ok
test throughput_is_limited_by_the_bottleneck ... ok

test result: ok. 11 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 2.97s

     Running tests/schedule_order.rs (target/debug/build/sim-testing/f924ff99a5cd5478/out/schedule_order-f924ff99a5cd5478)

running 3 tests
test shuffling_exposes_a_missing_ordering_constraint ... ok
test line_plugin_does_not_depend_on_hidden_system_order ... ok
test random_lines_keep_their_invariants_in_any_order ... ok

test result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 15.96s

   Doc-tests sim_testing

running 0 tests

test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
```

Cargo builds and runs three test binaries: the unit tests in `src/lib.rs`, and one
binary per file in `tests/`. Within a binary, tests run in parallel threads, each
with its own `World` or `App`, which is why the ECS's lack of global state matters.
Three of the app-level tests were not shown above; they check the oven's starved
time, the first part's lead time and a stoppage sent to a conveyor. The
`should_panic` tests pass without printing anything: the test harness captures
the panic messages. The schedule tests are the slowest because they run 89 complete
simulations. Each integration test file is a separate crate that
sees only the public API of `sim_testing`, which is a useful check that the plugin
is usable from the outside. The final "Doc-tests" section runs code blocks in doc
comments; this crate has none.

## Debugging and observing a running app

Tests tell you whether the code is right. When it is not, or when a long run behaves
strangely, you need to see inside the running program. Bevy's tools for that are
logging and tracing, names, and diagnostics.

### Logging

`LogPlugin` (part of `DefaultPlugins`; add it yourself next to `MinimalPlugins`)
installs a `tracing` subscriber, and the prelude exports the familiar macros:
`error!`, `warn!`, `info!`, `debug!`, `trace!`, plus `info_once!` and friends for
messages that should appear only once however often the code runs. Messages from
the `log` crate are forwarded too, which is how the built-in error handlers' output
reaches you.

What gets printed is controlled by `LogPlugin::level` (default `INFO`) and
`LogPlugin::filter`, an `EnvFilter` string such as `"info,sim_testing=debug"`.
Directives in the `RUST_LOG` environment variable are added on top, so you can turn
on detail for one module without recompiling:

```sh
RUST_LOG=sim_testing=trace cargo run -p sim-testing --example line_diagnostics
```

Two hooks customize the output. `custom_layer` adds extra `tracing` layers (to
write a log file, or to forward events into the ECS); `fmt_layer` replaces the
console formatter. The diagnostics example in the crate removes timestamps and
colors, which makes its output easy to compare and to read in a book:

```rust
/// Drop timestamps and colors so the output is easy to read in a book.
fn compact_log_format(_app: &mut App) -> Option<BoxedFmtLayer> {
    Some(Box::new(
        tracing_subscriber::fmt::layer()
            .without_time()
            .with_ansi(false),
    ))
}
```

### Spans

A log line says what happened; a **span** says during what. Spans are named,
structured scopes; every event logged while a span is entered carries the span's
name and fields:

```rust
/// Every 20 simulated seconds, log a short report inside a tracing span.
fn shift_report(time: Res<Time>, line: Res<LineStats>, mut report: Local<u32>) {
    *report += 1;
    // Every event logged while the guard is alive carries the span's fields.
    let _span = info_span!("report", n = *report).entered();
    info!(
        "t = {:.0} s, completed = {}",
        time.elapsed_secs(),
        line.completed
    );
    if let Some(lead_time) = line.mean_lead_time() {
        debug!("mean lead time {lead_time:.2} s");
    }
}
```

With the `trace` feature, Bevy itself opens a span for every schedule and every
system run. Combined with `trace_chrome` or `trace_tracy` (Chapter 12), that
produces a timeline of your app in which your own spans appear nested inside the
systems that created them.

### The `debug` feature and names

Error messages, ambiguity reports and the schedule randomization above all rely on
*names*: of systems, components and resources. Collecting those names costs binary
size, so Bevy keeps them behind the `debug` cargo feature (included in `dev`).
Without it, `ErrorContext::name()` and similar return the placeholder
`<Enable the debug feature to see the name>`. The course workspace enables `dev`
everywhere; for a shipping build (Chapter 28) you decide whether names in error
logs are worth the size.

For entities, add a `Name` component to anything a human may need to identify, as
`spawn_serial_line` does. Logs, inspectors, BRP (Chapter 17) and the
`NameOrEntity` query helper all use it.

### Diagnostics

Logs are events; **diagnostics** are measurements over time. A `Diagnostic` is a
named time series (identified by a `DiagnosticPath` such as `"fps"` or
`"line/wip"`) with a bounded history, an average and an exponentially smoothed
value. All diagnostics live in the `DiagnosticsStore` resource. Systems record
values through the `Diagnostics` system parameter, and consumers (a log printer,
an on-screen overlay, your own UI, a test) read the store.

Bevy provides several producers:

| Plugin | Diagnostics |
| --- | --- |
| `FrameTimeDiagnosticsPlugin` | `fps`, `frame_time` (ms), `frame_count` |
| `EntityCountDiagnosticsPlugin` | `entity_count` |
| `SystemInformationDiagnosticsPlugin` | process and system CPU and memory |
| `AssetPlugin` (automatic) | number of started asset loads |

and one consumer, `LogDiagnosticsPlugin`, which logs every enabled diagnostic once
per `wait_duration` (default one second), optionally limited to a set of paths with
`LogDiagnosticsPlugin::filtered`. `SystemInformationDiagnosticsPlugin` needs the
`sysinfo_plugin` feature, which is part of Bevy's default platform features. On
the macOS machine used for this book its process-level values read zero, so the
demo below leaves it out; try it on yours.

Your own diagnostics take three steps: pick a unique path, register the diagnostic
on the app, and add measurements from a system:

```rust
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
```

`register_diagnostic` creates the `DiagnosticsStore` if needed, so a custom
diagnostics plugin works with `MinimalPlugins` too. `add_measurement` takes a
closure that is only called if the diagnostic is enabled, so expensive measurements
cost nothing when nobody is looking. Measurements are buffered and merged into the
store at the next sync point, like commands.

The diagnostics example runs the line 20 times faster than real time for three
seconds and logs everything:

```rust
fn main() {
    App::new()
        .add_plugins((
            MinimalPlugins
                .set(ScheduleRunnerPlugin::run_loop(Duration::from_millis(10))),
            LogPlugin {
                // Directives in `RUST_LOG` are added on top of this filter.
                filter: "info,line_diagnostics=debug".into(),
                fmt_layer: compact_log_format,
                ..default()
            },
            LinePlugin,
        ))
        .add_plugins((
            // Built-in measurements...
            FrameTimeDiagnosticsPlugin::default(),
            EntityCountDiagnosticsPlugin::default(),
            // ...our own...
            LineDiagnosticsPlugin,
            // ...and a consumer that prints everything once per second.
            LogDiagnosticsPlugin::default(),
        ))
        .add_systems(Startup, (spawn_line, speed_up_time))
        .add_systems(
            Update,
            (
                shift_report.run_if(on_timer(Duration::from_secs(20))),
                stop_after_three_seconds,
            ),
        )
        .run();
}
```

```sh
cargo run -p sim-testing --example line_diagnostics
```

```text
 INFO report{n=1}: line_diagnostics: t = 20 s, completed = 5
DEBUG report{n=1}: line_diagnostics: mean lead time 7.98 s
 INFO bevy_diagnostic: fps           :   80.682843   (avg 86.538270)
 INFO bevy_diagnostic: line/completed: 5.000000 parts
 INFO bevy_diagnostic: frame_time    :   12.395145ms (avg 11.640457ms)
 INFO bevy_diagnostic: frame_count   : 86.000000
 INFO bevy_diagnostic: line/wip      :    4.928029 parts (avg 3.448276 parts)
 INFO bevy_diagnostic: entity_count  :   23.000000   (avg 23.000000)
 INFO report{n=2}: line_diagnostics: t = 40 s, completed = 12
DEBUG report{n=2}: line_diagnostics: mean lead time 11.40 s
 INFO bevy_diagnostic: fps           :   84.456341   (avg 83.867771)
 INFO bevy_diagnostic: line/completed: 12.000000 parts
 INFO bevy_diagnostic: frame_time    :   11.842631ms (avg 11.967039ms)
 INFO bevy_diagnostic: frame_count   : 169.000000
 INFO bevy_diagnostic: line/wip      :    5.256153 parts (avg 5.108333 parts)
 INFO bevy_diagnostic: entity_count  :   23.000000   (avg 23.000000)
 INFO report{n=3}: line_diagnostics: t = 60 s, completed = 19
DEBUG report{n=3}: line_diagnostics: mean lead time 13.08 s
 INFO bevy_diagnostic: fps           :   81.611770   (avg 84.151261)
 INFO bevy_diagnostic: line/completed: 19.000000 parts
 INFO bevy_diagnostic: frame_time    :   12.260339ms (avg 11.934983ms)
 INFO bevy_diagnostic: frame_count   : 253.000000
 INFO bevy_diagnostic: line/wip      :    5.461634 parts (avg 5.333333 parts)
 INFO bevy_diagnostic: entity_count  :   23.000000   (avg 23.000000)
```

Frame times and frame counts on your machine will differ; they are real
measurements. The simulation itself is deterministic, because the line runs in
`FixedUpdate`, but the diagnostics sample it once per frame and print once per real
second, so their line values vary slightly between runs too. A few things to read in
this output:

- The `report{n=1}` prefix is the span from `shift_report`, and the `DEBUG` line
  appears because the filter enables `debug` for this module only.
- `line/completed` is printed as a plain value because it was registered without
  history and smoothing, like Bevy's own `frame_count`. For a counter, an average
  over the last 120 frames would be meaningless.
- `line/wip` shows the smoothed value and the moving average of a fluctuating
  level, which is what the default settings are made for.
- `entity_count` is 23 although the line has only five entities (three stations,
  two conveyors). Since 0.19 resources are stored on entities of their own
  (Chapter 5), and those are counted too.

> [!WARNING]
> `FrameTimeDiagnosticsPlugin` and `LogDiagnosticsPlugin` use `Time<Real>`. Under
> `TimeUpdateStrategy::ManualDuration`, even real time is driven by hand, so frame
> times show the manual step and the log interval counts manual steps. That is
> what you want in a test, and confusing in a fast-forwarded production run.

### On-screen and interactive tools

For windowed apps, `bevy::dev_tools::diagnostics_overlay` (new in 0.19) draws
diagnostics in a draggable, collapsible window. Add `DiagnosticsOverlayPlugin` and
spawn one entity per window:

```rust
app.add_plugins((FrameTimeDiagnosticsPlugin::default(), DiagnosticsOverlayPlugin));
commands.spawn(DiagnosticsOverlay::fps());
commands.spawn(DiagnosticsOverlay::new(
    "Line",
    vec![LineDiagnosticsPlugin::COMPLETED.into(), LineDiagnosticsPlugin::WIP.into()],
));
```

Two more tools are worth knowing about. **System stepping** (the
`bevy_debug_stepping` feature and the `Stepping` resource) pauses selected
schedules and lets you advance them one system at a time, like a debugger's
single-step for the scheduler; Bevy's `system_stepping` example shows the API. And
the **Bevy Remote Protocol** (Chapter 17) lets an external tool query entities,
components and even the schedule graph of a running app, without stopping it.
Volume 3 adds the ecosystem's developer tools: an in-app console, schedule graphs and
more remote methods.

## Common pitfalls

- **Assuming `?` handles errors.** It only moves them up. In a system, "up" is the
  fallback handler, whose default for an unannotated error is to panic. Decide on
  severities where you know them, and on a fallback policy for the app.
- **Calling `set_error_handler` twice, or from a library.** It panics on the second
  call, and libraries should leave the policy to the application.
- **Trusting state after a caught panic.** The system stopped halfway. If its data
  must stay consistent, validate it or reset it.
- **Forgetting the zero first delta.** In app-level tests with a manual clock, the
  first update advances nothing. Off-by-one-step results are the symptom.
- **Stepping a manual clock by more than `max_delta`.** Virtual time is clamped to
  250 ms per update unless you raise the limit.
- **Reading messages too late.** Messages live for two updates. A test that runs
  ten updates and then reads sees only the last two updates' messages.
- **Testing only one system order.** If your systems conflict and you have not
  ordered them, your tests pass by luck. Add a shuffled run.
- **Releasing without names.** Without the `debug` feature, error messages say
  `<Enable the debug feature to see the name>`. Decide consciously.

## Summary

- Systems, observers, run conditions and commands may return `Result`
  (`Result<(), BevyError>`). `BevyError` wraps any error, carries a `Severity`
  (default `Panic`), an optional backtrace and, since 0.20, context messages added
  with `.context()` / `.with_context()`, also on `Option`.
- `bail!`, `ensure!` and `bevy_error!` (from `bevy::ecs`) build errors with
  formatting and optional severity.
- Errors go to a per-site handler if there is one (`pipe`, `queue_handled`,
  `Observer::with_error_handler`), otherwise to the `FallbackErrorHandler`
  resource, set app-wide with `App::set_error_handler`. The default,
  `match_severity`, logs by severity and panics on `Panic`.
- In 0.20, panics in systems, run conditions and commands are caught and passed to
  the fallback handler with their payload. The default handler re-panics; a custom
  handler can log and continue.
- Missing resources are validation errors; `Single`, `Populated` and `If` skip the
  system instead; `Option` and `Query` never fail.
- Test at the right level: plain functions; one system with
  `World::run_system_once`; whole plugins with `App`, `MinimalPlugins`, a manual
  `TimeUpdateStrategy` and `app.update()`; and every legal order with
  `ScheduleBuildSettings::shuffle_seed`.
- Write inputs with `World::write_message`, read outputs with a `MessageCursor`
  after each update, and record observed events into a resource.
- Observe running apps with `LogPlugin` (filters, `RUST_LOG`, custom layers),
  spans, names from the `debug` feature, and diagnostics: built-in plugins, your
  own `Diagnostic`s, `LogDiagnosticsPlugin`, and the `DiagnosticsOverlay` for
  windowed apps.

## Exercises

1. **Feature-gated policy.** Change `ch14_error_handling` so that debug builds keep
   Bevy's default handler and release builds use `log_and_continue`. Run both and
   compare.
   *Hint:* `if !cfg!(debug_assertions) { app.set_error_handler(log_and_continue); }`
   and `cargo run --release --example ch14_error_handling`.

2. **Keep ingesting.** Rewrite `ingest_telemetry` so that a bad line does not stop
   the processing of the following lines, while every bad line is still reported.
   *Hint:* handle each line's `Result` inside the loop, collect the errors, and
   return a single error at the end whose context lists how many lines failed.

3. **OEE.** Add an `availability()` method to `StationStats` (time not down, over
   observed time) and a unit test for it. Then add an app-level test showing that a
   4 s `Stoppage` in a 20 s run gives an availability of 0.8.
   *Hint:* reuse `test_app` and `run_for` from `tests/line_app.rs`.

4. **Catch an ambiguity with a test.** In `tests/schedule_order.rs`, add a
   "sampler" system to `FixedUpdate` that records the maximum conveyor occupancy,
   without ordering it relative to `LineSystems`. Show with shuffled runs that the
   recorded maximum depends on the order, then fix it with
   `.after(LineSystems::Unload)`.
   *Hint:* store the maximum in a resource and include it in `Outcome`.

5. **A diagnostic for blocking.** Add a `line/blocked_share` diagnostic to
   `LineDiagnosticsPlugin` (blocked time of all stations over total observed time)
   and view it in `line_diagnostics`.
   *Hint:* query `&StationStats`; remember that the closure passed to
   `add_measurement` must return an `f64`.
