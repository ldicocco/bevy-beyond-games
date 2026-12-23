# Errors, Testing and Debugging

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

```rust,ignore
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
{{#include ../../code/examples/examples/ch14_error_handling.rs:ingest}}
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
{{#include ../../code/examples/examples/ch14_error_handling.rs:limits}}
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
{{#include ../../code/examples/examples/ch14_error_handling.rs:handler}}
```

Installing it is one line in `main`:

```rust
{{#include ../../code/examples/examples/ch14_error_handling.rs:main}}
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
{{#include ../../code/examples/examples/ch14_error_handling.rs:panic}}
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
{{#include ../../code/examples/examples/ch14_error_handling.rs:if_param}}
```

A missing `Res<T>`, on the other hand, is treated as a bug and becomes an error
whose message suggests both fixes:

```rust
{{#include ../../code/examples/examples/ch14_error_handling.rs:invalid_param}}
```

## Commands fail later

Commands are queued during a system and applied at the next sync point (Chapter 5).
By then the world may have changed: the entity you wanted to tag may have been
despawned by another system, or one frame earlier, as in this classic bug where a
resource keeps an `Entity` id after the entity is gone:

```rust
{{#include ../../code/examples/examples/ch14_error_handling.rs:commands}}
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
{{#include ../../code/crates/sim-testing/src/lib.rs:data}}
```

`LinePlugin` runs one simulation step per fixed timestep, in three phases that must
happen in this order: idle stations load a part, working stations advance, finished
parts move downstream. The `Load` phase first turns `Stoppage` input messages into
downtime, so that a stopped station does not take a new part.

```rust
{{#include ../../code/crates/sim-testing/src/lib.rs:plugin}}
```

The systems themselves are short. Note that every system that looks up another
entity returns `Result`: a stoppage for something that is not a station, or a
station linked to something that is not a conveyor, is a bug, and `?` (with a
context message where it helps) turns it into an error with no `unwrap()`:

```rust
{{#include ../../code/crates/sim-testing/src/lib.rs:systems}}
```

A startup system checks the configuration once, so that such bugs surface
immediately with a precise message rather than in the middle of a run:

```rust
{{#include ../../code/crates/sim-testing/src/lib.rs:validate}}
```

Finally, a helper builds a line from a list of `(name, cycle time)` pairs. It takes
`&mut World`, so tests can call it on a bare world or on `app.world_mut()`:

```rust
{{#include ../../code/crates/sim-testing/src/lib.rs:spawn}}
```

### Level 1: plain functions

Everything that does not need the ECS should not use it. KPI formulas are ordinary
methods, and their tests (the first test in the module shown in the next section)
are ordinary Rust tests:

```rust
{{#include ../../code/crates/sim-testing/src/lib.rs:kpis}}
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
{{#include ../../code/crates/sim-testing/src/lib.rs:unit_tests}}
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
{{#include ../../code/crates/sim-testing/tests/line_app.rs:harness}}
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
{{#include ../../code/crates/sim-testing/tests/line_app.rs:time_test}}
```

Some behavior is better expressed as a property than as an exact number. A line
cannot be faster than its bottleneck, and the faster station in front of a slow one
must eventually be blocked:

```rust
{{#include ../../code/crates/sim-testing/tests/line_app.rs:bottleneck_test}}
```

#### Inputs: pushing messages into the world

To test how the app reacts to input, write the input message directly into the
world, exactly as another system, a network bridge (Chapter 13) or a BRP client
(Chapter 17) would. `World::write_message` is the world-level twin of
`MessageWriter::write`:

```rust
{{#include ../../code/crates/sim-testing/tests/line_app.rs:input_message_test}}
```

#### Outputs: reading messages

Messages are double-buffered and dropped after two updates (Chapter 7), so a test
that wants to see every message must read after *each* update. A `MessageCursor`,
obtained from `Messages::get_cursor`, remembers what this reader has already seen,
which is exactly what a `MessageReader` does inside a system:

```rust
{{#include ../../code/crates/sim-testing/tests/line_app.rs:message_test}}
```

#### Observers

Events with observers are pushed, not pulled, so you test them by observing. A test
can add its own observer that records what it sees into a resource:

```rust
{{#include ../../code/crates/sim-testing/tests/line_app.rs:observer_test}}
```

#### Invariants and diagnostics

Conservation laws are the cheapest and most powerful assertions in a simulation.
Parts are neither created nor destroyed on the line, so at any moment every
started part is either finished or still in progress:

```rust
{{#include ../../code/crates/sim-testing/tests/line_app.rs:invariant_test}}
```

Custom diagnostics (covered later in this chapter) are just values in a resource,
so they can be asserted as well:

```rust
{{#include ../../code/crates/sim-testing/tests/line_app.rs:diagnostics_test}}
```

#### Expected failures

The default error handler panics, so `#[should_panic]` tests that misconfiguration
is caught. The `expected` string is matched against the panic message, which
contains the system name and your context:

```rust
{{#include ../../code/crates/sim-testing/tests/line_app.rs:should_panic_test}}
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
{{#include ../../code/crates/sim-testing/tests/schedule_order.rs:run_line}}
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
{{#include ../../code/crates/sim-testing/tests/schedule_order.rs:order_independent}}
```

The second test shows what the first one protects against. It installs the same
three systems *without* the `LineSystems` ordering, which is precisely the bug you
would introduce by forgetting `.chain()` or putting a system in the wrong set. Each
order is internally consistent, so no single run looks wrong, but the outcomes
disagree:

```rust
{{#include ../../code/crates/sim-testing/tests/schedule_order.rs:missing_order}}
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
{{#include ../../code/crates/sim-testing/tests/schedule_order.rs:random_lines}}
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
{{#include ../../code/crates/sim-testing/examples/line_diagnostics.rs:fmt_layer}}
```

### Spans

A log line says what happened; a **span** says during what. Spans are named,
structured scopes; every event logged while a span is entered carries the span's
name and fields:

```rust
{{#include ../../code/crates/sim-testing/examples/line_diagnostics.rs:span}}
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
{{#include ../../code/crates/sim-testing/src/lib.rs:diagnostics}}
```

`register_diagnostic` creates the `DiagnosticsStore` if needed, so a custom
diagnostics plugin works with `MinimalPlugins` too. `add_measurement` takes a
closure that is only called if the diagnostic is enabled, so expensive measurements
cost nothing when nobody is looking. Measurements are buffered and merged into the
store at the next sync point, like commands.

The diagnostics example runs the line 20 times faster than real time for three
seconds and logs everything:

```rust
{{#include ../../code/crates/sim-testing/examples/line_diagnostics.rs:main}}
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

```rust,ignore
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
