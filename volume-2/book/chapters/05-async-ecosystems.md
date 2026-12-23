# Chapter 5 · Async Ecosystems

Volume 1, Chapter 13 ended with a sketch. Many networking libraries in Rust are
written for tokio, and their futures fail when they run on Bevy's task pools, which
are not a tokio runtime. The answer was the architecture you had just built: a tokio
runtime on a thread of its own, connected to the ECS by channels. "You do not need
any special integration crate," the chapter said, and that is still true. This
chapter looks at what the crates add, and what they cost, before Part III builds its
device drivers on top of one of them.

The question behind all three crates of this chapter is the same: where does
asynchronous code run, and how does it reach the world? `bevy_tokio_tasks` runs a
tokio runtime that the app owns, and lets a task send a closure to the main thread,
where the closure gets the whole `World`. `bevy_defer` runs futures on the main
thread, inside the schedule, and lets them read and write the world in short steps:
async code as a way of writing a procedure that spans many frames, not as a way of
waiting for the network. `bevy_http_client` hides the asynchrony altogether: a
request is a message, and so is its response.

These are three different tools, not three versions of one. By the end of the
chapter you will know which job each one fits, and you will have the shape that every
driver in Part III takes: a task that owns a connection, two bounded channels, and a
link state. The shape does not stay advice. It becomes `twin2-io`, the I/O layer of
the twin's version 2, and the first program of the chapter already runs on it.

**In this chapter you will learn:**
- the three places async code can run in a Bevy application, and what each costs
- how `bevy_tokio_tasks` runs tokio next to the app and lets tasks reach the world
- why a channel is still better than a callback into the world for data
- what happens to tokio tasks when the app exits, and how to stop them in order
- how `bevy_defer` turns a procedure that spans frames into one async function, and
  what the same procedure looks like as a state machine
- how `bevy_http_client` turns HTTP requests and responses into messages
- the driver shape that Part III reuses for MQTT, OPC UA, Modbus and serial devices,
  as the `twin2-io` crate

## Three places for async code

| Where | Runs on | Reaches the world through | Good for |
|---|---|---|---|
| Bevy's task pools (Volume 1) | `async-executor` threads | a polled `Task`, a `CommandQueue` | CPU jobs, files, `smol`-family I/O |
| A tokio runtime | tokio's worker threads | channels, or closures run on the main thread | tokio-based clients and servers |
| An executor in the schedule | the main thread, between systems | short, direct world access | procedures that span frames |

The first row is Volume 1's. The second exists because of the tokio ecosystem: the
MQTT, OPC UA, Modbus and serial crates of Part III (`rumqttc`, `async-opcua`,
`tokio-modbus`, `tokio-serial`) all need tokio's reactor, the part of the runtime
that waits on sockets and timers and wakes the futures that wait for them. A tokio
future polled anywhere else panics at its first socket or timer with "there is no
reactor running, must be called from the context of a Tokio 1.x runtime". The third
row is different in kind. Nothing in it runs in parallel; a future suspends and
resumes between systems, and the async syntax is simply a convenient way to write a
state machine.

![Three places for async code: Bevy's pools reach the world through tasks that systems poll, a tokio runtime through channels and main-thread closures, and bevy_defer's executor runs inside the schedule with direct access.](../images/ch05-three-places.svg)

The code of this chapter is in two crates. `code/crates/ch05-async` holds the three
programs, `ch05_tokio_bridge`, `ch05_homing_sequence` and `ch05_order_feed`, and
`code/crates/twin2-io` is the twin's I/O layer, which starts here and which the first
program uses. The programs are examples, so the crate takes what they use as
dev-dependencies:

```toml
[dev-dependencies]
# On crates.io the first crate is `bevy-tokio-tasks`, with hyphens; its
# library is `bevy_tokio_tasks`. Cargo needs the published name.
bevy_tokio_tasks = { package = "bevy-tokio-tasks", version = "0.20.0" }
bevy_defer = { workspace = true }       # 0.19.0
bevy_http_client = { workspace = true } # 0.12.0
tokio = { workspace = true }
```

Mind the first dependency. The crate is published as `bevy-tokio-tasks`, with hyphens,
and Cargo looks a dependency up by its exact published name:
`bevy_tokio_tasks = "0.20"` fails with "no matching package named `bevy_tokio_tasks`
found". The `package` key names the published crate, and your code still writes
`bevy_tokio_tasks`.

## A tokio runtime as a resource

`TokioTasksPlugin` has two public fields. `make_runtime` is a boxed closure that
builds the tokio `Runtime`: by default a multi-threaded runtime with I/O and timers
enabled (`enable_all`), and a current-thread runtime on wasm. `schedule_label` names
the schedule in which the plugin's one system runs, `Update` by default. The plugin
calls `make_runtime` in `build`, so the runtime and its worker threads exist as soon
as the plugin is added, and stores it in the `TokioTasksRuntime` resource. Its
`runtime()` method returns the tokio `Runtime` itself, for anything the crate does
not wrap: a `Handle` to pass around, `spawn_blocking`, a plain `spawn`.

The wrapped way to start work is `spawn_background_task`. It takes a closure that
receives a `TaskContext` and returns a future, spawns the future on the runtime, and
returns tokio's `JoinHandle`. The `TaskContext` is the task's way back into the app:

- `run_on_main_thread(closure)` sends a closure to the main thread and waits. The
  closure receives a `MainThreadContext`, whose fields are `world: &mut World` and
  `current_tick`, the number of updates so far. Whatever the closure returns becomes
  the value of the `await` in the task.
- `sleep_updates(n)` waits until the app has run `n` more updates, and
  `current_tick()` reads the counter. They tie a task to the frame loop;
  `tokio::time::sleep` is there for the wall clock.

The first program, `ch05_tokio_bridge`
(`code/crates/ch05-async/examples/ch05_tokio_bridge.rs`), uses `spawn_background_task`
and `run_on_main_thread` for a job that happens once.
Before it opens a long-lived link to a device, it asks the device who it is: model,
serial number, and how often it samples. The answer decides how the link is
configured, so the task ends by spawning the link entity from the main thread:

```rust
/// A one-off query: ask the device who it is, then start a link whose
/// settings fit the answer. Both halves are rare events.
fn identify_device(runtime: Res<TokioTasksRuntime>, device: Res<DeviceAddress>) {
    let addr = device.0;
    runtime.spawn_background_task(move |mut ctx| async move {
        let hello = match read_hello(addr).await {
            Ok(hello) => hello,
            Err(error) => {
                eprintln!("identify: {error}");
                return;
            }
        };
        // The closure runs on the main thread, with the whole World, at the
        // next update. Its return value travels back to this task.
        let update = ctx
            .run_on_main_thread(move |main| {
                let silence = Duration::from_millis(3 * hello.period_ms);
                let driver = ProbeDriver { addr, silence };
                main.world
                    .commands()
                    .spawn_link("oven-probe", driver, link_config())
                    .insert(OvenProbe::new(COMMANDED_SETPOINT_C));
                main.world.flush();
                main.current_tick
            })
            .await;
        println!(
            "identify: {} serial {}, one reading every {} ms; \
             link started in update {update}",
            hello.model, hello.serial, hello.period_ms
        );
    });
}

/// Opens a connection, reads the hello, and closes it again.
async fn read_hello(addr: SocketAddr) -> Result<Hello, DriverError> {
    let stream = TcpStream::connect(addr).await?;
    let mut lines = BufReader::new(stream).lines();
    let line = timeout(Duration::from_secs(1), lines.next_line()).await??;
    match serde_json::from_str(&line.ok_or("no hello")?)? {
        FromDevice::Hello(hello) => Ok(hello),
        FromDevice::Reading(_) => Err("expected a hello".into()),
    }
}
```

`read_hello` is ordinary tokio code: a `TcpStream`, a line reader, a timeout. It runs
on a tokio worker thread, and on any of Bevy's pools it would panic. The closure given
to `run_on_main_thread` is not async: it runs to completion on the main thread, with
exclusive access to the world, during the next update. It queues a link spawn on the
world's own command queue (`spawn_link` comes from `twin2-io`; the rest of the
chapter explains it) and applies it with `World::flush`. The value it returns, the
update in which it ran, comes back to the task, which prints it:

```text
identify: TP-200 serial 4711, one reading every 50 ms; link started in update 2
```

The update number depends on how fast the query was, and can differ between runs.

### Under the hood

The plugin adds one exclusive system, `tick_runtime_update`, to the schedule named by
`schedule_label`. Each time it runs, it:

1. increments the update counter and notifies the tasks in `sleep_updates`, through a
   `tokio::sync::watch` channel;
2. takes `TokioTasksRuntime` out of the world, so that it can hold the runtime and
   `&mut World` at the same time;
3. calls `block_on` with a future that yields once, which is the only moment the tasks
   of a current-thread runtime make progress (the default multi-threaded runtime does
   not need it);
4. pops every queued closure with `try_recv` and calls it with the world;
5. puts the resource back.

Two details matter later. During step 4, `TokioTasksRuntime` is not in the world, so a
closure cannot use it to spawn more tasks; that is why `twin2-io` keeps a runtime
handle of its own (`IoRuntime`, in the twin section). And the queue that step 4
drains is a `tokio::sync::mpsc::unbounded_channel`: it has no bound.

Compared with Volume 1's bridge, the crate owns the runtime, its threads and its
lifetime; your code shrinks to the tasks.

## Callbacks or channels

`run_on_main_thread` is the convenient part, and it is tempting to use it for
everything: a reading arrives, and the task sends a closure that writes it into a
component. For a handful of events, that is fine. For a stream of readings, it moves
three decisions to places where you cannot see them.

- **Where.** Every closure is an exclusive access to the world at one point of the
  schedule: wherever `tick_runtime_update` runs, `Update` unless you change
  `schedule_label`, for all tasks at once. That is not the set before the simulation
  tick where Chapter 6 wants readings to enter.
- **How fast.** Each call makes the task wait for the next update. A task that hands
  over its readings one closure at a time hands over one per frame: a device that
  samples at 1 kHz is throttled to the frame rate, in a way nobody chose, and while
  the task waits it is not reading its socket.
- **How many.** The queue is unbounded. Tasks that do not wait for their closures
  (many tasks at once, or one task that clones its `TaskContext` into spawned
  futures) can queue closures without limit while the app is slow: the hidden
  overload that Volume 1, Chapter 13 warned about.

There is a fourth problem, and it is sharper. A `run_on_main_thread` future must not
be dropped before its closure has run. If a task races the call against a timeout or
a cancellation signal, and the other branch wins, the closure is still in the queue.
At the next update it runs, tries to send its result to a task that no longer
listens, and panics on the main thread. An experiment that wrapped the call in a 5 ms
`tokio::time::timeout`, with frames 50 ms apart, ended like this:

```text
thread 'main' (12988563) panicked at .../bevy-tokio-tasks-0.20.0/src/lib.rs:236:17:
Failed to sent output from operation run on main thread back to waiting task
```

A driver must be stoppable at any moment, so it cannot keep such a call pending.
Volume 1's bounded channel avoids all four problems: a drain system placed where you
choose, a capacity, a policy for a full channel (wait, drop the newest, or wait with a
deadline, as in Volume 1, Chapter 13), and a `send` that can be abandoned halfway
without breaking anything.
The rule this book follows: **use the crate for the runtime and for rare events**, such
as a connection coming up or a one-off query finishing, and never race those calls
against cancellation; **use channels for data**.

## Stopping cleanly

Volume 1, Chapter 13 shut its threads down in `Last`, in the frame that wrote
`AppExit`. `TokioTasksPlugin` adds no such system: its runtime lives in a resource,
and the resource is dropped with the world when the app is dropped. With
`ScheduleRunnerPlugin`, that happens inside `App::run`: the runner returns the
`AppExit` value, and the app goes out of scope before `run` returns to `main`.

Dropping a tokio `Runtime` shuts it down. tokio documents what that means, and two
experiments confirmed it with this version:

- A task suspended at an `.await` is dropped right there, on a worker thread, with all
  its destructors. A task sleeping for a minute when the app exited dropped its guard
  within milliseconds, and `run` returned.
- A function started with `spawn_blocking` keeps running until it returns, and the
  drop waits for it, without a time limit. With a two-second blocking job running at
  exit, `run` returned two seconds later. tokio's `shutdown_timeout` would bound the
  wait, but it takes the `Runtime` by value, and the plugin only lends it out.

So a headless run that stops after a fixed number of steps (Volume 1, Chapter 11)
does not hang on a task waiting for a socket, since that wait is an `.await`. It does
hang on a blocking serial read or SDK call inside `spawn_blocking`, until the call
returns. And dropping is not stopping cleanly: a protocol that expects a goodbye (an
MQTT `DISCONNECT`, an OPC UA `CloseSession`) gets none, and nothing tells you which
tasks were still running.

`twin2-io` therefore stops its drivers explicitly. Each driver gets a
`CancellationToken` from `tokio-util`: a cheap, cloneable flag whose `cancelled()`
future completes when someone calls `cancel()`. (A `tokio::sync::watch` channel would
do the same with more code.) The plugin adds a system to `Last` that runs in the frame
of `AppExit`:

```rust
/// Runs in `Last` in the frame the app exits: asks every driver to stop, then
/// waits for them, up to the shutdown timeout in total.
fn stop_drivers(
    mut links: Query<(&mut DriverTask, &mut LinkStatus)>,
    runtime: Res<IoRuntime>,
    timeout: Res<ShutdownTimeout>,
) {
    for (task, _) in &links {
        task.stop.cancel();
    }
    let deadline = tokio::time::Instant::now() + timeout.0;
    for (mut task, mut status) in &mut links {
        let Some(handle) = task.handle.take() else {
            continue;
        };
        let stopped = runtime.0.block_on(async move {
            tokio::time::timeout_at(deadline, handle).await.is_ok()
        });
        copy_counters(&task, &mut status);
        status.running = !stopped;
    }
}
```

It cancels every token first, so that all drivers start stopping at once, then waits
for each task's `JoinHandle` against one shared deadline, two seconds by default
(`TwinIoPlugin::shutdown_timeout`). Blocking a system with `Handle::block_on` is fine
in the last frame of the app. The other half is the future that every driver task
runs:

```rust
/// The future that `spawn_link` puts on the tokio runtime.
pub(crate) async fn run_link<D: Driver>(
    driver: D,
    config: LinkConfig,
    session: Session<D::In, D::Out>,
    events: mpsc::Sender<LinkEvent>,
) {
    let stop = session.stop.clone();
    let grace = config.shutdown_grace;
    let link = supervise(driver, config, session, events);
    tokio::pin!(link);
    tokio::select! {
        _ = &mut link => {}
        _ = stop.cancelled() => {
            // A driver that watches `Session::stopping` returns on its own;
            // any other is dropped (and its connection closed) after `grace`.
            let _ = timeout(grace, &mut link).await;
        }
    }
}
```

The supervisor inside (`supervise`, in the twin section) watches the token at each
of its own awaits, so a driver that is between sessions stops at once. A session in
progress gets `shutdown_grace`, 250 ms by default, to notice the token itself
through `Session::stopping` and return; a driver that ignores it is dropped when the
grace period ends, which closes its connection. Either way, when `stop_drivers`
returns, no driver task is left running, unless one overran the deadline (stuck in a
blocking call), which its `LinkStatus::running` then shows. The same token is
canceled when a link entity is despawned: `DriverTask`, the component that holds it,
cancels it in its `Drop`.

## Procedures that span frames

Some logic is naturally a sequence. Home a linear axis: drive it toward its end
switch; wait until the switch reports, or ten seconds pass; back off slowly until the
switch opens again, because that edge marks the reference precisely; zero the
encoder there; report the result. Written as systems, this becomes a state machine: a
component that holds the current step, a `match` over it, a timer, and transitions
spread through the code. Written with `bevy_defer`, it is one async function that
reads from top to bottom, with an `await` wherever the procedure waits for the world.

`ch05_homing_sequence` (`examples/ch05_homing_sequence.rs` in the chapter's crate)
writes it both ways and runs them side by side. The plant is
four simulated axes, each with a carriage whose true position only the simulation
knows, a drive, an incremental encoder that counts steps but knows no absolute
position, and an end switch that closes when the carriage reaches it. Just past the
switch is a mechanical hard stop.

```rust
/// The carriage of a linear axis. Its true position (in mm from the end
/// switch) is known to the simulation only, never to the controller.
#[derive(Component)]
struct Carriage {
    true_position_mm: f32,
}

/// The motor: a commanded speed, negative toward the end switch.
#[derive(Component, Default)]
struct Drive {
    speed_mm_s: f32,
}

/// An incremental encoder: it counts steps, but knows no absolute position
/// until homing sets its zero.
#[derive(Component, Default)]
struct Encoder {
    counts: i64,
    zero: i64,
}

impl Encoder {
    fn position_mm(&self) -> f32 {
        (self.counts - self.zero) as f32 / COUNTS_PER_MM
    }
}

#[derive(Component, Default)]
struct EndSwitch {
    closed: bool,
    broken: bool,
}

/// Moves every carriage, updates its encoder and its end switch.
fn simulate_axes(
    time: Res<Time>,
    mut axes: Query<(&mut Carriage, &Drive, &mut Encoder, &mut EndSwitch)>,
) {
    for (mut carriage, drive, mut encoder, mut switch) in &mut axes {
        let target = carriage.true_position_mm + drive.speed_mm_s * time.delta_secs();
        let moved = target.max(HARD_STOP_MM) - carriage.true_position_mm;
        carriage.true_position_mm += moved;
        encoder.counts += (moved * COUNTS_PER_MM).round() as i64;
        switch.closed = !switch.broken && carriage.true_position_mm <= 0.0;
    }
}
```

### One async function

```rust
/// Homing as one async function. It reads from top to bottom, with an
/// `await` wherever the procedure waits for the world.
async fn home(axis: Entity) -> AccessResult<Outcome> {
    let started = AsyncWorld.now();
    let drive = AsyncWorld.entity(axis).component::<Drive>();
    let switch = fetch!(axis, EndSwitch); // the same, shorter

    // If this future is dropped half way (its task cancelled, the entity
    // despawned), stop the motor on the way out.
    let _stop_on_drop = defer! {
        AsyncWorld.entity(axis).component::<Drive>().get_mut(|d| d.speed_mm_s = 0.0)?;
    };

    // 1. Seek: drive toward the end switch, fast.
    drive.get_mut(|d| d.speed_mm_s = -SEEK_SPEED_MM_S)?;

    // 2. Wait until the switch closes, or until the timeout: whichever
    //    future completes first wins, and the other one is dropped.
    let closed = switch.watch(|s| s.closed.then_some(true));
    let timeout = async {
        AsyncWorld.sleep(TIMEOUT).await;
        Ok(false)
    };
    if !future::or(closed, timeout).await? {
        drive.get_mut(|d| d.speed_mm_s = 0.0)?;
        return Ok(Outcome::TimedOut);
    }
    let switch_at = AsyncWorld.now() - started;

    // 3. Back off slowly until the switch opens: that edge is the reference.
    drive.get_mut(|d| d.speed_mm_s = CREEP_SPEED_MM_S)?;
    switch.watch(|s| (!s.closed).then_some(())).await?;
    drive.get_mut(|d| d.speed_mm_s = 0.0)?;

    // 4. Zero the encoder at the edge.
    fetch!(axis, Encoder).get_mut(|e| e.zero = e.counts)?;
    let edge_at = AsyncWorld.now() - started;
    Ok(Outcome::Homed { switch_at, edge_at })
}
```

`AsyncWorld` is a unit struct: a handle to "the world of the executor that is running
me", valid only inside a `bevy_defer` future (outside one, its methods panic).
`AsyncWorld.entity(axis).component::<Drive>()` makes an `AsyncComponent<Drive>`, an
address rather than a borrow, which is why the function can keep it across awaits.
The `fetch!` macro makes the same thing more briefly.

On such an address, `get_mut` runs a closure on `&mut Drive` immediately and returns
an `AccessResult` (`get` does the same with `&Drive`). A missing entity or component
becomes an `AccessError`, and `?` ends the procedure. `watch` registers a closure
that runs once per frame until it returns `Some`, and resolves to that value: here,
"until the switch is closed". `AsyncWorld.sleep(TIMEOUT)` resolves once that much
virtual time has passed. `future::or`, from `futures_lite` (which Bevy re-exports as
`bevy::tasks::futures_lite`), polls both and returns the first result; the other
future is dropped, and a dropped `watch` is taken off the queue at its next turn.

`defer!` runs its block when the future ends: normally, through an early `?`, or by
being dropped while the executor runs. A run in which the procedure failed halfway
(a component missing after the drive had started) confirmed that the block ran and
stopped the motor. Every way out of the procedure stops the drive, the way a `Drop`
implementation would, but with access to the world.

The procedures are started from `Commands`, one per entity:

```rust
fn spawn_axes(mut commands: Commands) {
    // Name, starting position (unknown to the controller), broken switch?
    let axes = [("X1", 123.43, false), ("Y1", 80.0, true)];
    for (name, position, broken) in axes {
        commands.spawn(axis(name, position, broken)).spawn_task(
            move |axis| async move {
                let outcome = home(axis).await?;
                AsyncWorld.write_message(HomingFinished { axis, outcome })?;
                Ok(())
            },
        );
    }
    let axes = [("X2", 123.43, false), ("Y2", 80.0, true)];
    for (name, position, broken) in axes {
        commands.spawn((axis(name, position, broken), HomingStep::Start));
    }
}

fn axis(name: &'static str, position: f32, broken: bool) -> impl Bundle {
    (
        Name::new(name),
        Carriage {
            true_position_mm: position,
        },
        Drive::default(),
        Encoder::default(),
        EndSwitch {
            broken,
            ..default()
        },
    )
}
```

`spawn_task` exists on `App` and `World` (the `AsyncExtension` trait), on `Commands`
(`AsyncCommandsExtension`) and on `EntityCommands` (`AsyncEntityCommandsExtension`,
whose closure receives the entity). The `Commands` versions take a closure that
returns the future, rather than the future itself, because the command must be
`Send` while the future need not be. The future's output is an `AccessResult`; an
error is logged with `error!`. The result goes back to the world as a message, with
`AsyncWorld.write_message`.

### Under the hood

`AsyncPlugin::default_settings()` adds the core plugin and an exclusive system,
`run_async_executor`, to `Update`, in the set `AsyncSet`. The executor is
`async-executor`'s single-threaded `LocalExecutor`, kept in a non-send resource
(`AsyncExecutor`), so futures need not be `Send`, and everything they do happens on
the main thread. Just before each run, a schedule of the crate's own,
`BeforeAsyncExecutor`, evaluates the pending `watch` closures. Then
`run_async_executor` puts the world into a scoped thread-local (which is how
`AsyncWorld` finds it) and calls `try_tick` until no task is ready. A procedure
therefore advances as far as it can within one frame: through every `get_mut` and
every await that is already satisfied, until it waits for the world to change.

The timers are resolved earlier, in `First`, against `Time<Virtual>`. Pausing or
speeding up virtual time pauses or speeds up every `sleep`, which is what a
simulation with a speed control (the twin's `SimSpeed`) wants. `sleep_frames` counts
frames, and `yield_now` resumes at the executor's next run.

The executor can run elsewhere: `busy_schedule()` runs it in `PreUpdate`, `Update`
and `PostUpdate`, and `AsyncPlugin::empty().run_in(schedule)` or `run_in_set` places
it where you want (the plugin may be added more than once). With
`run_in(FixedUpdate)`, procedures advance in every fixed step, but `sleep` is still
resolved once per frame, so time-outs keep the granularity of a frame. A future that
computes for long blocks the frame, exactly like a system; `AsyncWorld.unblock` runs
a closure on the `AsyncComputeTaskPool` and awaits its result. Beyond components,
`AsyncWorld` offers resources, queries, `write_message`, `trigger_event`, `set_state`,
`run_system_cached` and `quit`.

In `main`, `simulate_axes` runs before `AsyncSet`, so a procedure sees the switch
state of the current frame:

```rust
fn main() {
    App::new()
        .add_plugins(MinimalPlugins.set(ScheduleRunnerPlugin::run_loop(Duration::ZERO)))
        .insert_resource(TimeUpdateStrategy::ManualDuration(STEP))
        // Runs bevy_defer's executor once per frame, in `Update`.
        .add_plugins(AsyncPlugin::default_settings())
        .add_message::<HomingFinished>()
        .add_systems(Startup, spawn_axes)
        .add_systems(
            Update,
            (
                simulate_axes.before(AsyncSet),
                advance_homing.after(simulate_axes).after(AsyncSet),
                report.after(advance_homing),
            ),
        )
        .run();
}
```

### The same procedure as a state machine

```rust
/// The same procedure as data: the current step lives in a component, and
/// one system moves each axis on when the step's condition holds.
#[derive(Component)]
enum HomingStep {
    Start,
    Seek {
        started: Duration,
    },
    BackOff {
        started: Duration,
        switch_at: Duration,
    },
    Finished,
}

fn advance_homing(
    time: Res<Time>,
    mut axes: Query<(
        Entity,
        &mut HomingStep,
        &mut Drive,
        &EndSwitch,
        &mut Encoder,
    )>,
    mut finished: MessageWriter<HomingFinished>,
) {
    let now = time.elapsed();
    for (axis, mut step, mut drive, switch, mut encoder) in &mut axes {
        match *step {
            HomingStep::Start => {
                drive.speed_mm_s = -SEEK_SPEED_MM_S;
                *step = HomingStep::Seek { started: now };
            }
            HomingStep::Seek { started } => {
                if switch.closed {
                    drive.speed_mm_s = CREEP_SPEED_MM_S;
                    let switch_at = now - started;
                    *step = HomingStep::BackOff { started, switch_at };
                } else if now - started >= TIMEOUT {
                    drive.speed_mm_s = 0.0;
                    let outcome = Outcome::TimedOut;
                    finished.write(HomingFinished { axis, outcome });
                    *step = HomingStep::Finished;
                }
            }
            HomingStep::BackOff { started, switch_at } => {
                if !switch.closed {
                    drive.speed_mm_s = 0.0;
                    encoder.zero = encoder.counts;
                    let edge_at = now - started;
                    let outcome = Outcome::Homed { switch_at, edge_at };
                    finished.write(HomingFinished { axis, outcome });
                    *step = HomingStep::Finished;
                }
            }
            HomingStep::Finished => {}
        }
    }
}
```

Every step of the async version is here, inverted: the `await` points became enum
variants, and the local variables that lived across them (`started`, `switch_at`)
became their fields. The system runs after `AsyncSet`, sees the same switch states in
the same frames, and so produces the same numbers. Time is simulated:
`TimeUpdateStrategy::ManualDuration` (Volume 1, Chapter 9) advances the clock by
exactly 50 ms per update, so ten seconds of procedure take a few tens of milliseconds
of real time, and every run prints the same:

```text
X1  async          switch after  6.20 s, edge after  6.80 s, zero 0.03 mm off
X2  state machine  switch after  6.20 s, edge after  6.80 s, zero 0.03 mm off
Y1  async          no switch within 10 s: stopped at the hard stop (-2.0 mm)
Y2  state machine  no switch within 10 s: stopped at the hard stop (-2.0 mm)
all axes done after 10.00 s of simulated time
```

The X axes found their reference within 0.03 mm (at most one creep step, 0.05 mm).
Had they zeroed the moment the switch closed during the fast approach, they would be
0.57 mm off: in its last 50 ms step at 20 mm/s the carriage moved 1 mm, 0.57 mm of it
past the edge. That is why homing has two speeds. The Y axes, with a broken switch,
reached the hard stop after about four seconds and pushed against it until the
timeout stopped the motor, which is why every procedure that moves hardware needs
one.

Which version is better depends on who else needs the procedure's state. The async
function reads like the procedure's specification and keeps its bookkeeping local. The
state machine is longer, but its state is data: a query answers "which axes are
homing?", and once `HomingStep` derives `Reflect`, an inspector shows the step, BRP can
read it, a saved scenario (Chapter 3) contains it. A suspended future is opaque to all
of these. Use the async version for short procedures whose progress nobody needs to see
or save, and the state machine otherwise; a middle way is a step component for the
outside world that an async procedure updates as it goes.

### bevy_defer and tokio

Can a `bevy_defer` future await tokio's I/O? No. The executor is not tokio, and
`tokio::net::TcpStream::connect` or `tokio::time::sleep` inside a procedure panic with
the "no reactor running" message. tokio's channels and join handles, on the other
hand, do not need a reactor: an experiment awaited a `JoinHandle` of a task on the
`bevy_tokio_tasks` runtime, and a tokio `mpsc` receiver fed from that runtime, from a
`bevy_defer` future, and both worked. The result arrives at the executor's next run.
So a procedure that needs the network spawns that part on tokio and awaits it:

```rust
// Inside a bevy_defer procedure; `runtime` is a tokio Handle, e.g. twin2-io's IoRuntime.
let report = runtime.spawn(async move { fetch_calibration(addr).await }).await;
```

## HTTP as messages

The third crate takes the opposite approach to the first two: no futures in your code
at all. The example's theme is a manufacturing execution system (MES), which
publishes the current shift's production orders over a REST API. A display next to
the line polls the order list, shows it, and tells the MES when an order starts.
`ch05_order_feed` (`examples/ch05_order_feed.rs`) starts a small stand-in for the MES
on a thread, an HTTP/1.1 server on localhost built on `std::net`
(`examples/ch05_order_feed/mes.rs`), so the example needs no network. Its JSON documents are plain serde types:

```rust
/// The JSON document behind `GET /api/shifts/current/orders`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ShiftOrders {
    pub shift: String,
    pub revision: u32,
    pub orders: Vec<OrderLine>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OrderLine {
    pub id: String,
    pub product: String,
    pub quantity: u32,
    pub due: String,
    pub status: String,
}

/// The body of `POST /api/orders/{id}/start`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StartOrder {
    pub station: String,
}
```

### Requests and responses

`HttpClientPlugin` registers three messages (`HttpRequest`, `HttpResponse`,
`HttpResponseError`) and two systems in `Update`. `register_request_type::<T>()`, from
the `HttpTypedRequestTrait` extension of `App`, adds a typed trio for `T`
(`TypedRequest<T>`, `TypedResponse<T>`, `TypedResponseError<T>`) and a system in
`PreUpdate` that sends requests of that type. `T` must implement `Deserialize`,
`Clone`, `Send` and `Sync`.

A request is built with `HttpClient` and written as a message:

```rust
/// Sends a typed GET, unless the previous poll is still in flight.
fn poll_orders(
    url: Res<MesUrl>,
    mut book: ResMut<OrderBook>,
    mut requests: MessageWriter<TypedRequest<ShiftOrders>>,
) {
    if book.in_flight || book.polls_sent == POLLS {
        return;
    }
    let request = HttpClient::new()
        .get(format!("{}/api/shifts/current/orders", url.0))
        .headers(&[
            ("Authorization", &format!("Bearer {TOKEN}")),
            ("Accept", "application/json"),
        ])
        .try_with_type::<ShiftOrders>();
    match request {
        Ok(request) => {
            requests.write(request);
            book.in_flight = true;
            book.polls_sent += 1;
        }
        Err(error) => eprintln!("cannot build the request: {error}"),
    }
}
```

`HttpClient` has `get`, `post`, `put`, `patch`, `delete` and `head`, `headers`, and
body helpers. `headers` replaces the default header list (which holds only
`Accept: */*`), so set every header you need in one call. `try_with_type::<T>()`
returns a `TypedRequest<T>`, or an `HttpClientBuilderError` when the method or URL is
missing. The system runs on a timer (`on_timer`, 300 ms), and the `in_flight` flag
keeps it from sending a poll while the previous one is unanswered: a slow server must
not collect a pile of identical requests.

The response is a message too, and the system that reads it turns it into ECS data,
one entity per order:

```rust
/// A typed response is a message. Reconcile it into one entity per order.
fn on_orders(
    mut responses: MessageReader<TypedResponse<ShiftOrders>>,
    mut book: ResMut<OrderBook>,
    mut orders: Query<&mut Order>,
    mut commands: Commands,
) {
    for response in responses.read() {
        book.in_flight = false;
        let list = response.inner();
        if book.revision == Some(list.revision) {
            println!(
                "poll {}: revision {}, unchanged",
                book.polls_sent, list.revision
            );
            continue;
        }
        println!(
            "poll {}: shift {}, revision {}, {} orders",
            book.polls_sent,
            list.shift,
            list.revision,
            list.orders.len()
        );
        book.revision = Some(list.revision);
        let mut stale: Vec<String> = book.by_id.keys().cloned().collect();
        for line in &list.orders {
            stale.retain(|id| id != &line.id);
            let entity = book.by_id.get(&line.id).copied();
            match entity.and_then(|e| orders.get_mut(e).ok()) {
                Some(mut order) => {
                    if order.0.status != line.status {
                        println!(
                            "  ~ {}  {} -> {}",
                            line.id, order.0.status, line.status
                        );
                    }
                    order.0 = line.clone();
                }
                None => {
                    println!(
                        "  + {}  {:<9} x{:>3}  due {}  {}",
                        line.id, line.product, line.quantity, line.due, line.status
                    );
                    let entity = commands.spawn(Order(line.clone())).id();
                    book.by_id.insert(line.id.clone(), entity);
                }
            }
        }
        for id in stale {
            println!("  - {id}  no longer in this shift");
            if let Some(entity) = book.by_id.remove(&id) {
                commands.entity(entity).despawn();
            }
        }
    }
}
```

This is the usual shape for a polled API: the response is a snapshot, and the world
holds the state. The system reconciles the two (spawn new orders, update changed
ones, despawn the ones that are gone) and prints the differences, so other systems
can react to orders with change detection instead of comparing lists.

Failures arrive on their own message:

```rust
/// Failures are messages too: transport errors, and bodies that do not
/// parse as `ShiftOrders`, such as an error document with HTTP 503.
fn on_orders_error(
    mut errors: MessageReader<TypedResponseError<ShiftOrders>>,
    mut book: ResMut<OrderBook>,
) {
    for error in errors.read() {
        book.in_flight = false;
        let keeping = book.revision.map(|r| format!("revision {r}"));
        let keeping = keeping.unwrap_or_else(|| "nothing".into());
        match &error.response {
            Some(response) => println!(
                "poll {}: MES answered HTTP {} {}; keeping {keeping}",
                book.polls_sent,
                response.status,
                response.text().unwrap_or("")
            ),
            None => {
                println!("poll {}: {}; keeping {keeping}", book.polls_sent, error.err)
            }
        }
    }
}
```

The typed path does not look at the HTTP status: it parses the body whatever the
status is. An error document with status 503 fails to parse as `ShiftOrders` and
becomes a `TypedResponseError` with the response attached, so you can read its
status and body; a transport error (connection refused, DNS) has no response. The
reverse case also exists: an error status whose body happens to parse as `T`
arrives as a success. If your API can produce that, use the untyped `HttpResponse`
and check its `ok` or `status` field before parsing.

### A POST with a body

```rust
/// Starts the first released order: a POST with a JSON body, whose answer
/// arrives as an entity event on the order's entity.
fn start_first_order(
    url: Res<MesUrl>,
    mut book: ResMut<OrderBook>,
    orders: Query<(Entity, &Order)>,
    mut requests: MessageWriter<HttpRequest>,
    mut commands: Commands,
) {
    if book.started_one {
        return;
    }
    let Some((entity, order)) = orders.iter().find(|(_, o)| o.0.status == "released")
    else {
        return;
    };
    let body = StartOrder {
        station: STATION.into(),
    };
    let request = HttpClient::new_with_entity(entity)
        .post(format!("{}/api/orders/{}/start", url.0, order.0.id))
        .headers(&[("Authorization", &format!("Bearer {TOKEN}"))])
        .json(&body)
        .try_build();
    if let Ok(request) = request {
        requests.write(request);
        commands.entity(entity).observe(on_start_answer);
        book.started_one = true;
    }
}

fn on_start_answer(answer: On<HttpObserved<HttpResponse>>, orders: Query<&Order>) {
    let response = answer.event().inner();
    // The MES confirms with a small JSON document; read its `status` field.
    let reply: Option<serde_json::Value> = response.json().ok();
    let status = reply.as_ref().and_then(|reply| reply["status"].as_str());
    if let Ok(order) = orders.get(answer.event_target()) {
        println!(
            "start {} at {STATION}: HTTP {}, MES says {}",
            order.0.id,
            response.status,
            status.unwrap_or("nothing")
        );
    }
}
```

`HttpClient::new_with_entity(entity)` ties the request to an entity. `json(&body)`
serializes the body and sets `Content-Type: application/json` (if serialization
fails, it logs an error and sends `{}`; `json_safe` returns the error instead).
`form_encoded` and `request` (a whole `ehttp::Request`) are the other ways to set a
body. `try_build` returns an untyped `HttpRequest`. Its answer comes back twice: as an
`HttpResponse` message for any reader, and as an `HttpObserved<HttpResponse>` entity
event on the order's entity, which the observer attached by the same system picks up.

### Running it

```rust
fn main() {
    let mes = mes::start();
    App::new()
        .add_plugins(
            MinimalPlugins
                .set(ScheduleRunnerPlugin::run_loop(Duration::from_millis(10))),
        )
        .add_plugins(HttpClientPlugin)
        // One message type per response type: TypedRequest<T>,
        // TypedResponse<T> and TypedResponseError<T>, and a system for them.
        .register_request_type::<ShiftOrders>()
        .insert_resource(MesUrl(format!("http://{}", mes.addr)))
        .init_resource::<OrderBook>()
        .add_systems(
            Update,
            (
                poll_orders.run_if(on_timer(POLL_PERIOD)),
                (on_orders, on_orders_error),
                start_first_order,
                exit_after_last_poll,
            )
                .chain(),
        )
        .run();
    println!("MES answered {} requests", mes.shutdown());
}
```

```text
MES: listening on 127.0.0.1 (OS-assigned port)
poll 1: shift 2026-10-15 early, revision 1, 3 orders
  + PO-4711  bracket-A x120  due 09:30  released
  + PO-4712  bracket-B x 80  due 11:00  released
  + PO-4713  housing-C x 40  due 13:15  planned
start PO-4711 at press-1: HTTP 202, MES says running
poll 2: MES answered HTTP 503 {"error":"maintenance"}; keeping revision 1
poll 3: shift 2026-10-15 early, revision 2, 3 orders
  ~ PO-4711  released -> running
  ~ PO-4713  planned -> released
  + PO-4714  bracket-A x 60  due 14:00  released
  - PO-4712  no longer in this shift
poll 4: revision 2, unchanged
MES answered 5 requests
```

The stand-in answers from a script, so the run is the same every time. The first
released order is started right after the first poll. The second poll finds the MES
in maintenance, and the app keeps the list it has. The third brings revision 2: the
order the app started is running, planning has moved one order to the next shift and
added a rework order.

### Under the hood

For each request message, the crate's system first checks `HttpClientSetting`: the
number of requests in flight must be below `client_limits`, 5 by default. It then spawns
a task on Bevy's `IoTaskPool`, which calls `ehttp::fetch_async`. Natively, `ehttp`
(version 0.5) starts a new operating-system thread named `ehttp` for every request and
runs a blocking `ureq` request on it. Volume 1, Chapter 17's client also made blocking
`ureq` calls, from its own main thread and with a newer major version (3, where `ehttp`
uses 2). The result comes back to the pool task through a channel, the task wraps it in
a `CommandQueue`, and an `Update` system appends that queue to its commands, at most one
per request entity per frame. On the web, `ehttp` uses the browser's `fetch` instead, so
the same code runs in both places. tokio is nowhere in this path.

Two consequences are worth knowing. A request over `client_limits` is dropped
without a trace: it is read from the message queue and never sent, with no error. In
an experiment, eight typed requests written in one frame reached the test server five
times, and the app saw five responses and nothing else. Keep few requests in flight,
as `poll_orders` does, or insert a larger `HttpClientSetting::new(n)` before adding
the plugin. And `ureq`'s default agent has a 30 s connect timeout and no read
timeout, while the crate offers no timeout setting: a server that accepts a
connection and never answers holds a thread and a client slot for good.

Streaming responses, websockets, long polls and authentication flows more involved
than the token refresh of Exercise 5 are beyond this crate. For those, `reqwest` on
the tokio runtime, as a driver in the shape of the next section, is the tool.

## The shape of a driver

Part III connects the application to brokers, PLCs, ESP32 nodes and serial ports.
Every one of those connections looks the same, and this is the place to fix the
shape:

- a **driver task** on the tokio runtime owns the connection and nothing else, and
  reconnects with a backoff when the link drops;
- an **inbound channel**, bounded, carries readings with the device's timestamp
  (Chapter 6), drained by one system in the set before the simulation tick;
- an **outbound channel**, bounded, carries commands, sent by one system after the
  tick;
- a **link state** (connecting, connected, reconnecting, lost) reaches the world as a
  rare event, so that a lost link can mark its readings bad.

![The driver shape: a driver task on tokio owns the device connection; readings travel through a bounded inbound channel to a drain system in PreUpdate, link events through their own channel to the link state system, and commands from a system in PostUpdate through a bounded outbound channel back to the driver.](../images/ch05-driver-shape.svg)

`twin2-io` turns this into a small API. A driver is a type that implements `Driver`:

```rust
/// A connection to one device, endpoint or server, run on the tokio runtime.
///
/// The link's supervisor calls `connect` until it succeeds, then `run` until
/// the session ends, and starts over after a backoff. Neither method sees the
/// ECS: values cross into the world through the [`Session`].
pub trait Driver: Send + 'static {
    /// What the device sends to the application: readings, events, replies.
    type In: Send + 'static;
    /// What the application sends to the device: commands, setpoints.
    type Out: Send + 'static;
    /// One open connection: a socket, a protocol client, a serial port.
    type Connection: Send;

    /// Opens a connection. An error means "try again later".
    fn connect(
        &mut self,
    ) -> impl Future<Output = Result<Self::Connection, DriverError>> + Send;

    /// Runs one session until the connection fails or ends. Returning, with or
    /// without an error, means the link dropped, and the supervisor reconnects.
    fn run(
        &mut self,
        connection: Self::Connection,
        session: &mut Session<Self::In, Self::Out>,
    ) -> impl Future<Output = Result<(), DriverError>> + Send;
}
```

The split into `connect` and `run` gives the supervisor its two kinds of failure:
"could not connect, try again later" and "the session ended". The associated types
name what crosses the boundary: `In` from the device, `Out` to it, and the
`Connection` that `connect` hands to `run`. Errors are boxed (`DriverError`), so `?`
works on I/O errors, parse errors and strings alike. The methods return
`impl Future + Send` because the tasks run on a multi-threaded runtime; an
implementation simply writes `async fn`, and the compiler checks that its future is
`Send`.

A driver talks to the application only through its `Session`:

```rust
/// The driver's end of a link: the two bounded channels, the policy for a
/// full inbound channel, and the stop signal.
pub struct Session<In, Out> {
    pub(crate) inbound: mpsc::Sender<In>,
    pub(crate) outbound: mpsc::Receiver<Out>,
    pub(crate) when_full: WhenFull,
    pub(crate) counters: Arc<Counters>,
    pub(crate) stop: CancellationToken,
}

impl<In: Send, Out: Send> Session<In, Out> {
    /// Hands a value to the application, applying the link's [`WhenFull`]
    /// policy. Fails only when the application side is gone.
    pub async fn send(&self, value: In) -> Result<(), LinkClosed> {
        let delivery = match self.when_full {
            WhenFull::Wait => match self.inbound.send(value).await {
                Ok(()) => Delivery::Sent,
                Err(_) => Delivery::Closed,
            },
            WhenFull::DropNewest => match self.inbound.try_send(value) {
                Ok(()) => Delivery::Sent,
                Err(TrySendError::Full(_)) => Delivery::Dropped,
                Err(TrySendError::Closed(_)) => Delivery::Closed,
            },
            WhenFull::WaitFor(limit) => {
                match self.inbound.send_timeout(value, limit).await {
                    Ok(()) => Delivery::Sent,
                    Err(SendTimeoutError::Timeout(_)) => Delivery::Dropped,
                    Err(SendTimeoutError::Closed(_)) => Delivery::Closed,
                }
            }
        };
        let counter = match delivery {
            Delivery::Sent => &self.counters.received,
            Delivery::Dropped => &self.counters.dropped,
            Delivery::Closed => return Err(LinkClosed),
        };
        counter.fetch_add(1, Ordering::Relaxed);
        Ok(())
    }

    /// Waits for the next command from the application. Cancel safe, so it
    /// can be a branch of `tokio::select!`. `None` means the application side
    /// is gone.
    pub async fn next_command(&mut self) -> Option<Out> {
        self.outbound.recv().await
    }

    /// Completes when the application asks the driver to stop. A driver that
    /// must say goodbye to its device (close a protocol session, send a
    /// disconnect) selects on this and returns; any other driver is dropped
    /// after the link's `shutdown_grace`. The future does not borrow the
    /// session, so it can share a `select!` with `next_command`.
    pub fn stopping(&self) -> WaitForCancellationFutureOwned {
        self.stop.clone().cancelled_owned()
    }
}
```

`send` applies the link's policy for a full inbound channel, Volume 1's three choices
as an enum:

```rust
/// What [`Session::send`] does when the inbound channel is full, that is,
/// when the application drains it more slowly than the device produces.
/// These are the three choices of Volume 1, Chapter 13.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Reflect)]
pub enum WhenFull {
    /// Wait until there is room. Lossless: the driver stops reading, and the
    /// backpressure reaches the device.
    #[default]
    Wait,
    /// Drop the new value and count it. For samples where only the freshest
    /// value matters.
    DropNewest,
    /// Wait up to the given time, then drop the value and count it. Lossless
    /// while the application keeps up; bounded delay when it stalls.
    WaitFor(Duration),
}
```

On the ECS side, `spawn_link` creates a link entity with a `Name`, a `LinkStatus`, an
`Inbox<In>` and an `Outbox<Out>`, and starts the driver:

```rust
/// What the application knows about a link. [`TwinIoPlugin`](crate::TwinIoPlugin)
/// keeps it up to date in [`IoSystems::LinkState`](crate::IoSystems).
#[derive(Component, Debug, Clone, PartialEq, Default, Reflect)]
#[reflect(Component, Default)]
pub struct LinkStatus {
    pub state: LinkState,
    /// The connection attempt (1, 2, ...) that led to `state`.
    pub attempt: u32,
    /// While `Reconnecting` or `Lost`: how the last session ended or the
    /// last attempt failed. `None` in the other states.
    pub reason: Option<String>,
    /// Sessions opened so far.
    pub sessions: u64,
    /// Values the driver handed to the inbound channel.
    pub received: u64,
    /// Values the driver dropped because the inbound channel was full.
    pub dropped: u64,
    /// Whether the driver task is still running.
    pub running: bool,
}

/// Values from the driver, waiting for a system in
/// [`IoSystems::Receive`](crate::IoSystems) to take them.
#[derive(Component)]
pub struct Inbox<T: Send + 'static>(mpsc::Receiver<T>);

impl<T: Send + 'static> Inbox<T> {
    /// Takes up to `max` values without waiting: the per-frame budget.
    pub fn drain(&mut self, max: usize) -> impl Iterator<Item = T> + '_ {
        (0..max).map_while(|_| self.0.try_recv().ok())
    }

    /// The number of values waiting.
    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// Whether no values are waiting.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

/// Commands for the driver, sent by a system in
/// [`IoSystems::Send`](crate::IoSystems).
#[derive(Component)]
pub struct Outbox<T: Send + 'static>(mpsc::Sender<T>);

impl<T: Send + 'static> Outbox<T> {
    /// Hands a command to the driver without waiting. Fails with `Full` when
    /// the driver is behind (keep the command and try again next frame) and
    /// with `Closed` when the driver has stopped.
    pub fn try_send(&self, command: T) -> Result<(), TrySendError<T>> {
        self.0.try_send(command)
    }
}

/// The driver task behind a link. Despawning the link drops this component,
/// which stops the driver.
#[derive(Component)]
pub struct DriverTask {
    pub(crate) stop: CancellationToken,
    pub(crate) handle: Option<JoinHandle<()>>,
    pub(crate) events: mpsc::Receiver<LinkEvent>,
    pub(crate) counters: Arc<Counters>,
}

impl Drop for DriverTask {
    fn drop(&mut self) {
        self.stop.cancel();
    }
}
```

A system in `IoSystems::Receive` takes values with `inbox.drain(max)`, never more than
its budget per frame; a system in `IoSystems::Send` hands commands over with
`outbox.try_send(command)`, which never waits. The plugin keeps `LinkStatus` up to
date and triggers `LinkStateChanged` on the link entity whenever its `LinkState`
changes:

```rust
/// Triggered on the link entity whenever its state changes.
#[derive(EntityEvent, Debug, Clone)]
pub struct LinkStateChanged {
    pub entity: Entity,
    pub from: LinkState,
    pub to: LinkState,
    /// The connection attempt that led to the change.
    pub attempt: u32,
    /// Why the link went down, for `Reconnecting` and `Lost`.
    pub reason: Option<String>,
    /// When the driver saw the change (host clock).
    pub at: SystemTime,
}
```

```rust
/// The state of a link, as the application sees it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Reflect)]
pub enum LinkState {
    /// The driver is trying to open its first connection.
    #[default]
    Connecting,
    /// A session is running: values flow in both directions.
    Connected,
    /// The connection dropped; the driver is trying again, with a backoff.
    Reconnecting,
    /// The link has been down for longer than [`LinkConfig::lost_after`].
    /// The driver keeps trying, but values from this link can no longer be
    /// trusted to be current.
    Lost,
}
```

```rust
/// Where the I/O boundary sits in the schedule.
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum IoSystems {
    /// Your systems that drain [`Inbox`]es. Runs in the receive schedule
    /// (`PreUpdate` by default), before the simulation.
    Receive,
    /// The plugin applies link-state changes, after `Receive`: values that
    /// arrived before a link dropped are written first, and the newest fact
    /// about the link wins.
    LinkState,
    /// Your systems that send commands through [`Outbox`]es. Runs in the send
    /// schedule (`PostUpdate` by default), after the simulation.
    Send,
    /// The plugin stops every driver when the app exits (in `Last`).
    Shutdown,
}
```

`TwinIoPlugin` puts `Receive` and `LinkState` in `PreUpdate` and `Send` in
`PostUpdate` by default, around the fixed-step simulation that runs in between; its
fields `receive_schedule` and `send_schedule` move them. It also adds
`TokioTasksPlugin` if the app does not have it yet.

## Putting it together: `ch05_tokio_bridge`

The device is a temperature probe on a small test oven, simulated in
`examples/ch05_tokio_bridge/device.rs`. It runs on a thread of its own with its own tokio
runtime, as separate from the app as a real device, and speaks JSON lines over TCP:

```rust
/// What the device sends, one JSON object per line.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FromDevice {
    Hello(Hello),
    Reading(Reading),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Hello {
    pub model: String,
    pub serial: String,
    /// Incremented every time the device starts.
    pub boot: u32,
    pub period_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Reading {
    /// Counts readings since the device started.
    pub seq: u32,
    /// The device's own clock: milliseconds since it started.
    pub uptime_ms: u64,
    pub temp_c: f32,
    /// The setpoint the device is working to: the feedback for our command.
    pub setpoint_c: f32,
}

/// What the application sends: a new setpoint.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SetSetpoint {
    pub setpoint_c: f32,
}
```

On every connection it sends a `hello` with its boot counter, then a reading every
50 ms. After 30 readings it loses power for one second: the connection and the
listening socket disappear together, and the device comes back with boot counter 2,
a cold oven and its default setpoint of 20 °C. The driver:

```rust
/// The probe's driver: TCP, JSON lines, a hello and then readings.
struct ProbeDriver {
    addr: SocketAddr,
    /// A device that sends nothing for this long is treated as gone.
    silence: Duration,
}

impl Driver for ProbeDriver {
    type In = FromDevice;
    type Out = SetSetpoint;
    type Connection = TcpStream;

    async fn connect(&mut self) -> Result<TcpStream, DriverError> {
        let stream = TcpStream::connect(self.addr).await;
        stream.map_err(|error| format!("connect: {}", error.kind()).into())
    }

    async fn run(
        &mut self,
        stream: TcpStream,
        session: &mut Session<FromDevice, SetSetpoint>,
    ) -> Result<(), DriverError> {
        let (reader, mut writer) = stream.into_split();
        let mut lines = BufReader::new(reader).lines();
        let mut deadline = Instant::now() + self.silence;
        let stopping = session.stopping();
        tokio::pin!(stopping);
        loop {
            // Four things can happen: a line from the device, a command from
            // the app, silence, or the app stopping. All are cancel safe.
            tokio::select! {
                line = lines.next_line() => {
                    let Some(line) = line? else {
                        return Err("end of stream".into());
                    };
                    // The send can wait while the app falls behind: start
                    // the silence after it, or the wait would count as silence.
                    session.send(serde_json::from_str(&line)?).await?;
                    deadline = Instant::now() + self.silence;
                }
                Some(command) = session.next_command() => {
                    let mut text = serde_json::to_string(&command)?;
                    text.push('\n');
                    writer.write_all(text.as_bytes()).await?;
                }
                _ = sleep_until(deadline) => return Err("device silent".into()),
                // A real protocol would say goodbye here; this one just closes.
                _ = &mut stopping => return Ok(()),
            }
        }
    }
}
```

`connect` reports an error by its kind ("connection refused"), which reads the same
on every operating system. `run` waits for four things at once with `tokio::select!`:
a line from the device, a command from the app, the silence deadline, and the stop
signal. A device that sends nothing for three sampling periods counts as gone,
because a half-open TCP connection (a cable pulled somewhere in between) can look
healthy forever. The branches that lose a `select!` are dropped, so each must be
*cancel safe*: dropping it must not lose data. `Lines::next_line` and
`Session::next_command` are documented as cancel safe; `read_line`, its tempting
neighbor, is not. Every error ends the session with `?`, and the supervisor takes
over.

The link uses a short backoff and a short `lost_after`, so that the example shows
every state within a second and a half:

```rust
fn link_config() -> LinkConfig {
    LinkConfig {
        // Readings are lossless: if the app falls behind, the driver waits.
        when_full: WhenFull::Wait,
        backoff: Backoff {
            initial: Duration::from_millis(100),
            max: Duration::from_secs(1),
            factor: 2.0,
        },
        lost_after: Duration::from_millis(500),
        ..default()
    }
}
```

On the ECS side, one system drains the inbox:

```rust
/// The inbound boundary: turns what the driver received into ECS data.
fn receive_from_probe(mut probes: Query<(&mut Inbox<FromDevice>, &mut OvenProbe)>) {
    for (mut inbox, mut probe) in &mut probes {
        for message in inbox.drain(VALUES_PER_FRAME) {
            match message {
                FromDevice::Hello(hello) => {
                    if let Some(boot) = probe.boot.filter(|&boot| boot != hello.boot) {
                        println!("device restarted (boot {boot} -> {})", hello.boot);
                    }
                    // Every new session gets the commanded state again: the
                    // device may have restarted, or someone else may have
                    // changed it while we were away.
                    probe.boot = Some(hello.boot);
                    probe.send_setpoint = true;
                    probe.confirmed = false;
                    probe.readings_this_session = 0;
                }
                FromDevice::Reading(reading) => {
                    probe.readings_this_session += 1;
                    let commanded = probe.commanded_c;
                    if !probe.confirmed && reading.setpoint_c == commanded {
                        probe.confirmed = true;
                        println!(
                            "  setpoint {commanded:.1} C confirmed by reading {}",
                            reading.seq
                        );
                    }
                    if reading.seq % 10 == 0 {
                        println!(
                            "  reading {:>2}: {:6.1} C at uptime {:.2} s",
                            reading.seq,
                            reading.temp_c,
                            reading.uptime_ms as f64 / 1000.0
                        );
                    }
                    probe.last = Some(reading);
                }
            }
        }
    }
}
```

Each `hello` starts a session, and each session gets the commanded setpoint again.
That is the rule for commanded state after a reconnect: the device may have restarted
(the boot counter says so here, but many devices have none), or someone may have
changed it while the link was down, so the application sends its intent again rather
than assume the device remembers. And a command has not taken effect until the
device's feedback says so: the system waits for a reading that confirms the setpoint.
The outbound system:

```rust
/// The outbound boundary: sends the setpoint when it must be (re)sent.
fn send_setpoint(mut probes: Query<(&Outbox<SetSetpoint>, &mut OvenProbe)>) {
    for (outbox, mut probe) in &mut probes {
        if !probe.send_setpoint {
            continue;
        }
        let command = SetSetpoint {
            setpoint_c: probe.commanded_c,
        };
        // A full channel is not an error: keep the flag and retry next frame.
        if outbox.try_send(command).is_ok() {
            probe.send_setpoint = false;
            println!("  sent setpoint {:.1} C", probe.commanded_c);
        }
    }
}
```

When `try_send` fails (the channel is full, or the driver has stopped), the flag
stays set and the system tries again next frame: a full channel delays a command but
never loses it. Link states arrive through an observer:

```rust
/// Link states are rare events: an observer prints them and judges the
/// last value. Chapter 6 turns this into a quality on every signal.
fn on_link_state(changed: On<LinkStateChanged>, probes: Query<(&Name, &OvenProbe)>) {
    let Ok((name, probe)) = probes.get(changed.entity) else {
        return;
    };
    let reason = changed.reason.as_deref().map(|r| format!(": {r}"));
    println!(
        "link {name}: {} -> {} (attempt {}{})",
        changed.from,
        changed.to,
        changed.attempt,
        reason.unwrap_or_default()
    );
    let quality = match changed.to {
        LinkState::Connected => return,
        LinkState::Connecting | LinkState::Reconnecting => "uncertain",
        LinkState::Lost => "bad",
    };
    if let Some(last) = &probe.last {
        println!("  last value {:.1} C is now {quality}", last.temp_c);
    }
}
```

The observer judges the last reading the way Chapter 6 will judge every signal: a
reconnecting link makes its last value uncertain, a lost one makes it bad. `main`
puts the systems into the sets of `twin2-io`:

```rust
fn main() {
    let device = device::start();
    App::new()
        .add_plugins(
            MinimalPlugins
                .set(ScheduleRunnerPlugin::run_loop(Duration::from_millis(10))),
        )
        // Adds `TokioTasksPlugin` (the runtime) if it is not there yet.
        .add_plugins(TwinIoPlugin::default())
        .insert_resource(DeviceAddress(device.addr))
        .add_systems(Startup, identify_device)
        .add_systems(PreUpdate, receive_from_probe.in_set(IoSystems::Receive))
        .add_systems(Update, exit_when_done)
        .add_systems(PostUpdate, send_setpoint.in_set(IoSystems::Send))
        .add_systems(
            Last,
            report_links
                .after(IoSystems::Shutdown)
                .run_if(on_message::<AppExit>),
        )
        .add_observer(on_link_state)
        .run();
    // The app has closed its connection; the device notices and stops.
    let readings = device.join();
    println!("device: the app disconnected after {readings} readings of boot 2");
}
```

`report_links` runs in `Last` after `IoSystems::Shutdown`, so it sees the drivers
after `stop_drivers` has stopped them. A run prints:

```text
device: listening on 127.0.0.1 (OS-assigned port)
identify: TP-200 serial 4711, one reading every 50 ms; link started in update 2
link oven-probe: Connecting -> Connected (attempt 1)
  sent setpoint 185.0 C
  setpoint 185.0 C confirmed by reading 1
  reading 10:  141.6 C at uptime 0.50 s
  reading 20:  173.6 C at uptime 1.00 s
device: power cut after 30 readings
  reading 30:  182.0 C at uptime 1.50 s
link oven-probe: Connected -> Reconnecting (attempt 1: end of stream)
  last value 182.0 C is now uncertain
link oven-probe: Reconnecting -> Lost (attempt 3: connect: connection refused)
  last value 182.0 C is now bad
device: power back, boot 2
device restarted (boot 1 -> 2)
link oven-probe: Lost -> Connected (attempt 5)
  sent setpoint 185.0 C
  setpoint 185.0 C confirmed by reading 1
  reading 10:  141.6 C at uptime 0.50 s
  reading 20:  173.6 C at uptime 1.00 s
app: 20 readings since the restart, exiting
link oven-probe: driver stopped; 2 sessions, 52 values received, 0 dropped
device: the app disconnected after 20 readings of boot 2
```

Follow the attempts. The session of attempt 1 ended with "end of stream" when the
device lost power, and the link became `Reconnecting`. The backoff waited 100, 200 and
400 ms before attempts 2, 3 and 4, all refused. Half a second after the drop, during
the wait after attempt 3, the link counted as `Lost`, and the last value went from
uncertain to bad. The device was back after one second, and attempt 5, 800 ms after
attempt 4, connected. Except for the update number of the `identify` line, a run
usually prints the same; lines that arrive within a frame of each other depend on
thread timing, and can swap on a busy machine.

The readings carry the device's clock (`uptime`), which restarted with the device, so
the second session repeats the first one's uptimes and temperatures; Chapter 6 maps
device clocks to application time. The setpoint went out once per session and was
confirmed by the first reading after it. In the second session, `device restarted`
comes before `Connected`, although the driver reported the connection first: both
arrived in the same frame, as they usually do, and values are handled before link
states, for a reason the twin section explains. The 52 values are two hellos and fifty
readings.

> [!WARNING]
> The setpoint here goes to a simulated oven. Writing to real actuators takes more
> than a channel: an explicit write mode, confirmation of operator commands, rate
> limits, a heartbeat the controller watches, and a defined state when the link is
> lost. Chapter 6 sets out these rules, and safety functions never depend on the
> application.

## The twin, version 2

`twin2-io` starts in this chapter, as the twin's I/O layer. It holds no protocol
(those live in a crate of their own from Chapter 13 on), and it does not depend on `twin2-core`, `twin2-viz` or `twin2-app`: it knows nothing
about stations, signals or tags, only about links. Its files:

- `src/driver.rs`: `Driver`, `Session`, `WhenFull`, `DriverError`, `LinkClosed`, and
  the supervisor;
- `src/link.rs`: `LinkState`, `LinkConfig`, `Backoff`, the components on a link
  entity, `LinkStateChanged`, `IoRuntime` and `spawn_link`;
- `src/lib.rs`: `TwinIoPlugin`, `IoSystems`, and the systems that update links and
  stop drivers;
- `tests/links.rs`: tests with scripted drivers, without a network.

### The supervisor

The loop that every driver task runs, inside `run_link`, is short:

```rust
/// Connects, runs sessions, and reconnects with a backoff, until stopped.
async fn supervise<D: Driver>(
    mut driver: D,
    config: LinkConfig,
    mut session: Session<D::In, D::Out>,
    events: mpsc::Sender<LinkEvent>,
) {
    let stop = session.stop.clone();
    let mut reporter = Reporter {
        events,
        stop: stop.clone(),
        state: LinkState::Connecting,
    };
    let mut attempt = 0;
    let mut failures = 0; // failed attempts since the link was last up
    let mut down_since = Instant::now();
    loop {
        attempt += 1;
        let connected = tokio::select! {
            _ = stop.cancelled() => return,
            result = timeout(config.connect_timeout, driver.connect()) => result,
        };
        let reason = match connected {
            Ok(Ok(connection)) => {
                failures = 0;
                session.counters.sessions.fetch_add(1, Ordering::Relaxed);
                reporter.report(LinkState::Connected, attempt, None).await;
                let ended = driver.run(connection, &mut session).await;
                if stop.is_cancelled() || session.inbound.is_closed() {
                    return;
                }
                down_since = Instant::now();
                match ended {
                    Ok(()) => "session ended".to_string(),
                    Err(error) => error.to_string(),
                }
            }
            Ok(Err(error)) => error.to_string(),
            Err(_) => "connect timed out".to_string(),
        };
        failures += 1;
        if reporter.state == LinkState::Connected {
            let reason = Some(reason.clone());
            reporter
                .report(LinkState::Reconnecting, attempt, reason)
                .await;
        }
        // Wait before the next attempt. If the link will have been down for
        // longer than `lost_after` by then, report it lost on time.
        let next_attempt = Instant::now() + config.backoff.delay(failures);
        let lost_at = down_since + config.lost_after;
        if reporter.state != LinkState::Lost && lost_at <= next_attempt {
            tokio::select! {
                _ = stop.cancelled() => return,
                _ = sleep_until(lost_at) => {}
            }
            reporter
                .report(LinkState::Lost, attempt, Some(reason))
                .await;
        }
        tokio::select! {
            _ = stop.cancelled() => return,
            _ = sleep_until(next_attempt) => {}
        }
    }
}
```

Each pass makes one connection attempt, under `connect_timeout`. A successful one
reports `Connected` and runs a session; whatever ends the session (or the attempt)
becomes the `reason` of the next state change. `failures` counts consecutive failed
attempts and picks the backoff; `down_since` remembers when the link was last up, or
when the task started, so that `Lost` is reported on time even while the supervisor
is waiting. A link that never connects goes from `Connecting` to `Lost` the same way.
State changes travel through a channel of their own, with capacity 16, and the
supervisor waits rather than drop one: they are rare, and a recording (Chapter 17)
should contain every one of them. The backoff is configurable per link:

```rust
/// How long the driver waits between failed connection attempts: `initial`
/// after the first failure, multiplied by `factor` after each further one,
/// and never more than `max`.
#[derive(Debug, Clone, Copy, PartialEq, Reflect)]
pub struct Backoff {
    pub initial: Duration,
    pub max: Duration,
    pub factor: f32,
}

impl Backoff {
    /// The wait after `failures` consecutive failed attempts (1, 2, ...).
    pub fn delay(&self, failures: u32) -> Duration {
        let exponent = failures.saturating_sub(1).min(32) as i32;
        let delay = self.initial.as_secs_f64() * f64::from(self.factor).powi(exponent);
        Duration::from_secs_f64(delay.min(self.max.as_secs_f64()))
    }
}

impl Default for Backoff {
    fn default() -> Self {
        Self {
            initial: Duration::from_millis(100),
            max: Duration::from_secs(5),
            factor: 2.0,
        }
    }
}
```

```rust
/// The configuration of one link.
#[derive(Debug, Clone, PartialEq, Reflect)]
pub struct LinkConfig {
    /// Capacity of the channel from the driver to the ECS.
    pub inbound_capacity: usize,
    /// Capacity of the channel from the ECS to the driver.
    pub outbound_capacity: usize,
    /// What the driver does when the inbound channel is full.
    pub when_full: WhenFull,
    /// How long one connection attempt may take.
    pub connect_timeout: Duration,
    /// The wait between failed attempts.
    pub backoff: Backoff,
    /// How long the link may be down before it counts as lost.
    pub lost_after: Duration,
    /// How long a stopping driver may take to close its session.
    pub shutdown_grace: Duration,
}

impl Default for LinkConfig {
    fn default() -> Self {
        Self {
            inbound_capacity: 256,
            outbound_capacity: 32,
            when_full: WhenFull::Wait,
            connect_timeout: Duration::from_secs(3),
            backoff: Backoff::default(),
            lost_after: Duration::from_secs(2),
            shutdown_grace: Duration::from_millis(250),
        }
    }
}
```

### Values first, then the link state

On the ECS side, one system applies what the drivers reported:

```rust
/// Applies the state changes the drivers reported, triggers
/// [`LinkStateChanged`] for each, and copies the drivers' counters.
fn update_links(
    mut commands: Commands,
    mut links: Query<(Entity, &mut DriverTask, &mut LinkStatus)>,
) {
    for (entity, mut task, mut status) in &mut links {
        while let Ok(event) = task.events.try_recv() {
            let from = status.state;
            status.state = event.state;
            status.attempt = event.attempt;
            status.reason = event.reason.clone();
            commands.trigger(LinkStateChanged {
                entity,
                from,
                to: event.state,
                attempt: event.attempt,
                reason: event.reason,
                at: event.at,
            });
        }
        copy_counters(&task, &mut status);
        // A driver task never ends by itself unless it panicked. Do not
        // leave such a link looking healthy.
        if let Some(handle) = task.handle.take_if(|h| h.is_finished()) {
            let reason = match bevy::tasks::block_on(handle) {
                Err(error) if error.is_panic() => "driver panicked",
                _ => "driver stopped",
            };
            let from = status.state;
            status.state = LinkState::Lost;
            status.reason = Some(reason.to_string());
            status.running = false;
            commands.trigger(LinkStateChanged {
                entity,
                from,
                to: LinkState::Lost,
                attempt: status.attempt,
                reason: Some(reason.to_string()),
                at: std::time::SystemTime::now(),
            });
        }
    }
}
```

It runs in `IoSystems::LinkState`, after `IoSystems::Receive`, and the order is
deliberate. Values and state changes travel through two channels, so when both
arrive in the same frame, the order between them is lost. Look at the drop in the
example: reading 30 and the `Reconnecting` event arrived together. Handled in the
other order, the state change would have marked reading 29 uncertain, and then
reading 30 would have been written as a fresh, good value on a link that was already
down. Handled values first, reading 30 is written, and then the state change marks
it, correctly, as uncertain. Whatever mix arrives in a frame, applying values first
and then the state leaves the newest fact about the link in force at the end of the
frame. The cost is cosmetic: on a reconnect, the new session's first values are
handled before the `Connected` event, as the example's output showed.

The system also watches the task itself. A driver task ends only when it is stopped,
so a task that finished on its own has panicked (tokio catches the panic and reports
it through the `JoinHandle`). The link then goes to `Lost` with the reason "driver
panicked", rather than looking connected forever.

### Spawning a link

```rust
/// Spawns links from `Commands`.
pub trait SpawnLinkExt {
    /// Spawns a link entity with `Name`, [`LinkStatus`], [`Inbox`] and
    /// [`Outbox`], and starts `driver` on the tokio runtime. Returns the
    /// entity's commands, so you can insert your own components.
    fn spawn_link<D: Driver>(
        &mut self,
        name: impl Into<String>,
        driver: D,
        config: LinkConfig,
    ) -> EntityCommands<'_>;
}

impl SpawnLinkExt for Commands<'_, '_> {
    fn spawn_link<D: Driver>(
        &mut self,
        name: impl Into<String>,
        driver: D,
        config: LinkConfig,
    ) -> EntityCommands<'_> {
        let (inbound_tx, inbound_rx) = mpsc::channel(config.inbound_capacity);
        let (outbound_tx, outbound_rx) = mpsc::channel(config.outbound_capacity);
        let (events_tx, events_rx) = mpsc::channel(EVENT_CAPACITY);
        let stop = CancellationToken::new();
        let counters = Arc::new(Counters::default());
        let session = Session {
            inbound: inbound_tx,
            outbound: outbound_rx,
            when_full: config.when_full,
            counters: counters.clone(),
            stop: stop.clone(),
        };
        let status = LinkStatus {
            running: true,
            ..default()
        };
        let mut link = self.spawn((
            Name::new(name.into()),
            status,
            Inbox(inbound_rx),
            Outbox(outbound_tx),
        ));
        // The runtime's handle lives in the World, so the task starts when
        // the commands are applied.
        link.queue(move |mut entity: EntityWorldMut| {
            let runtime = entity
                .world()
                .get_resource::<IoRuntime>()
                .expect("add TwinIoPlugin before spawning links");
            let future = run_link(driver, config, session, events_tx);
            let handle = runtime.0.spawn(future);
            entity.insert(DriverTask {
                stop,
                handle: Some(handle),
                events: events_rx,
                counters,
            });
        });
        link
    }
}
```

`spawn_link` creates the three channels, the token and the counters, spawns the
entity at once, and queues the start of the task as an entity command, because the
runtime is reached through the world. It uses `IoRuntime`, a tokio `Handle` that the
plugin copies out of `TokioTasksRuntime` when it is built:

```rust
/// A handle to the tokio runtime of `bevy_tokio_tasks`, inserted by
/// [`TwinIoPlugin`](crate::TwinIoPlugin). Unlike `TokioTasksRuntime`, it is
/// also in the world while `run_on_main_thread` closures run (the crate
/// takes its own resource out of the world for that time).
#[derive(Resource, Clone)]
pub struct IoRuntime(pub Handle);
```

That is what allowed `ch05_tokio_bridge` to spawn its link from inside a
`run_on_main_thread` closure, where `TokioTasksRuntime` is absent. Later chapters can
use `IoRuntime` for tasks of their own on the same runtime, from systems, closures or
`bevy_defer` procedures.

### Tests

The tests use scripted drivers instead of a network: one whose "device" accepts or
refuses each attempt from a list, one that echoes commands, one that never reads its
commands and says goodbye when its link stops, one whose device never answers, and one
that panics. They check the backoff, the states through a session, an outage and a
second session, a link that never connects, the counters, all three policies for a full
channel, an inbox's budget, the outbound path with a full and a closed channel,
stopping by despawn and by `AppExit`, a goodbye within the shutdown timeout, and a
panic:

```text
running 14 tests
test backoff_stays_at_its_maximum_however_long_the_outage ... ok
test backoff_doubles_up_to_its_maximum ... ok
test an_inbox_hands_out_at_most_its_budget ... ok
test drop_newest_counts_what_did_not_fit ... ok
test a_panicking_driver_marks_its_link_lost ... ok
test an_outbox_hands_back_what_does_not_fit_or_cannot_go ... ok
test a_driver_that_watches_stopping_says_goodbye_in_time ... ok
test despawning_a_link_stops_its_driver ... ok
test commands_reach_the_driver ... ok
test wait_for_drops_what_found_no_room_in_time ... ok
test app_exit_stops_every_driver ... ok
test wait_loses_nothing_however_small_the_channel ... ok
test a_link_that_never_connects_goes_from_connecting_to_lost ... ok
test reconnects_and_reports_every_state ... ok
test result: ok. 14 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.09s
```

Run them with `cargo test -p twin2-io`. The tests run in parallel, so the order of the
lines and the time vary from run to run. What the crate deliberately leaves out is
everything that belongs to the signals: device timestamps, quality, tags and units
are Chapter 6's, whose device source is a `twin2-io` link. The protocols build on it
too, in a crate of their own (`twin2-protocols`, Chapter 13): MQTT, OPC UA and Modbus
clients are drivers spawned with `spawn_link`, and the twin's servers run under the
same supervisor. Chapter 14 adds a serial driver for the ESP32 nodes, and Chapter 16
builds the headless twin, `twin2-io` included, with a slim Bevy for a Raspberry Pi.

## When not to use the crates

Each crate earns its place in a particular situation, and outside it the simpler tool
wins:

- **No tokio dependency.** If the libraries you need are not tokio-based, Bevy's
  `IoTaskPool` and the `smol` family of crates (Volume 1, Chapter 13) need no runtime
  of their own.
- **One blocking device or SDK.** A thread and a channel, as in Volume 1, Chapter 13.
  A vendor SDK that blocks gains nothing from tokio, and inside `spawn_blocking` it
  would only delay the app's exit.
- **One or two tokio tasks in a small tool.** Volume 1's bridge is short, readable and
  needs no crate. `bevy_tokio_tasks` pays off when many parts of the application share
  one runtime, and when tasks need to reach the world now and then.
- **A procedure whose progress must be saved, inspected or replicated.** A suspended
  future cannot be serialized; keep that state in components (Chapter 3).
- **HTTP with timeouts or streaming.** `bevy_http_client` has neither; use `ureq` on a
  thread with its timeouts set (Volume 1, Chapter 17), or `reqwest` on the tokio
  runtime.

Volume 1, Appendix E suggested looking at a crate's release history before
depending on it. All three crates have followed every Bevy release of 2026 within
about two weeks, and each has a single maintainer:

| Crate | Maintainer | For Bevy 0.18, 0.19, 0.20 | Downloads, last 90 days |
|---|---|---|---|
| `bevy-tokio-tasks` | EkardNT | 18 Jan, 24 Jun, 9 Oct | about 11,000 |
| `bevy_defer` | mintlu8 | 13 Jan, 21 Jun, 9 Oct | about 2,700 |
| `bevy_http_client` | foxzool | 15 Jan, 20 Jun, 9 Oct | about 1,300 |

The figures are from crates.io on 15 October 2026. Two observations temper the table.
`bevy_tokio_tasks` is a single file of about 250 lines, small enough to vendor
(Volume 1, Appendix E's advice for small crates) if it ever falls behind. And
`bevy_http_client` requires `ehttp` 0.5, two minor versions behind `ehttp`'s current
release, which keeps it on `ureq` 2: a crate that lags its own dependencies is worth
watching.

## Common pitfalls

- **Tokio futures outside tokio.** A tokio socket or timer polled on Bevy's pools or
  in a `bevy_defer` procedure panics with "there is no reactor running". Spawn it on
  the tokio runtime and await its `JoinHandle` or a channel.
- **Dropping a `run_on_main_thread` call.** A timeout, a `select!` or an abort that
  drops the call before its closure ran makes the app panic at the next update.
  Never race it against anything.
- **Spawning from inside `run_on_main_thread`.** `TokioTasksRuntime` is out of the
  world while closures run. Keep a `Handle` (as `IoRuntime` does).
- **Blocking work at exit.** `spawn_blocking` tasks delay the app's exit until they
  return. Give them a stop flag, or a thread you can unblock (Volume 1, Chapter 13).
- **Non-cancel-safe `select!` branches.** `read_line` into a buffer loses a partial
  line when another branch wins; use `lines().next_line()`, channels' `recv`, and
  sleeps to a deadline.
- **Watches that write.** `AsyncComponent::watch` gets `&mut` access, so the watched
  component counts as changed in every frame while the watch is pending (a test saw
  `is_changed` true on every frame), and `Changed<T>` filters fire every frame. To
  wait read-only, use `AsyncWorld.watch` with a closure that reads through
  `World::get`.
- **Requests over the limit.** `bevy_http_client` silently drops requests beyond
  `client_limits`, and the typed path parses error bodies as if they were data.

## Summary

- Async code in a Bevy app runs in one of three places: Bevy's task pools, a tokio
  runtime, or an executor inside the schedule. Libraries built on tokio need tokio's
  reactor and panic anywhere else.
- `TokioTasksPlugin` builds a runtime when it is added and keeps it in the
  `TokioTasksRuntime` resource. `spawn_background_task` gives a task a `TaskContext`
  with `run_on_main_thread`, `sleep_updates` and `current_tick`.
- `run_on_main_thread` closures run in one exclusive system, `Update` by default, from
  an unbounded queue, and a call dropped before its closure ran panics the app. Use it
  for rare events; use bounded channels for data.
- At exit, the runtime is dropped with the world: awaiting tasks are dropped at their
  `.await`, blocking ones are waited for. `twin2-io` cancels its drivers in `Last` and
  waits for them with a deadline.
- `bevy_defer` runs `!Send` futures on a single-threaded executor in `Update`;
  `AsyncWorld` reads and writes the world between awaits, `sleep` follows virtual
  time, `defer!` cleans up on every way out. A state machine does the same job with
  its state in components, where tools and saved scenarios can see it.
- `bevy_http_client` turns requests into messages and responses into messages and
  entity events, over `ehttp` and `ureq` on a thread per request, without tokio.
- The driver shape (a task that owns a connection, two bounded channels, a link
  state) is the `twin2-io` crate: implement `Driver`, call `spawn_link`, drain the
  `Inbox` in `IoSystems::Receive`, send through the `Outbox` in `IoSystems::Send`,
  and observe `LinkStateChanged`.

## Exercises

1. **Jitter.** When a broker restarts, every client reconnects at the same moments,
   because they all use the same backoff. Add a `jitter` field to `Backoff` that
   spreads each delay by up to ± that fraction, and keep the tests deterministic.
   *Hint:* draw the factor from a seeded generator (Chapter 2) kept in the
   supervisor, and seed it per link in the tests.
2. **A silent device.** Change the simulated device so that, in its second boot, it
   stops sending after ten readings without closing the connection. What does the
   output show, and after how long?
   *Hint:* skip the `send` in `serve` once `oven.seq` reaches the limit; expect the
   reason "device silent" three sampling periods after the last reading. The app then
   never gets its twenty readings, and the device stops when the link drops, so let
   `exit_when_done` also end the run once the link is `Lost` after the restart.
3. **Lossy telemetry.** Make the app slow (a system that sleeps 300 ms per frame), set
   `WhenFull::DropNewest` and an `inbound_capacity` of 4, and compare `received` and
   `dropped` in the final report with the `Wait` policy. Which messages should never
   go through a lossy link?
   *Hint:* hellos carry the boot counter; think about what a dropped one would do to
   the setpoint logic.
4. **A cancellable homing.** Run the async homing in a state, and leave the state
   after three seconds. Check that the drive stops.
   *Hint:* `spawn_state_scoped` needs `react_to_state::<S>()`; the `defer!` guard
   runs when the executor drops the future.
5. **A token that expires.** Make the MES answer `401 Unauthorized` once the token has
   been used three times, and let the app fetch a new token with a POST before it
   polls again.
   *Hint:* the 401 arrives as a `TypedResponseError` with a response whose `status`
   is 401; keep the token in a resource and the polling state in `OrderBook`.
