# Chapter 4 · The App: Plugins, Schedules and the Main Loop

At the end of Chapter 3 you had everything needed to run a simulation: a World, some
systems, a `Schedule`, and a `for` loop calling `schedule.run(&mut world)`. A real
application needs more than that. Some systems should run once at startup, others on
every tick, others at a fixed rate. Bevy's own features, from time keeping to logging
to windows and rendering, have to be wired in. Something has to own the loop, decide
when to stop and return an exit code. And as the program grows, you want to split it
into self-contained modules that can be switched on and off.

That is what the **`App`** does. It is the composition root of a Bevy program: the
place where a World, a set of schedules, a collection of plugins and a *runner* are
assembled into something you can `run()`. None of it is magic. Under the hood it is
the same World and the same `Schedule`s you used by hand in the last two chapters,
which is why we start there and peel the `App` apart piece by piece.

**In this chapter you will learn:**

- what an `App` contains, and what `App::new()` sets up for you;
- how runners drive the main loop, and what `MinimalPlugins` and `DefaultPlugins`
  contain;
- how an application exits, with `AppExit` and a process exit code;
- the main schedule sequence, from `PreStartup` to `Last` and the fixed-timestep
  loop, and where your systems belong;
- how to define custom schedules and run them on demand;
- how to step an app manually with `app.update()`, to embed Bevy in another loop;
- how to organize an application as plugins and plugin groups, configure Bevy's own
  plugins, use logging, and what sub-apps are.

## What is inside an `App`

![The anatomy of an App. The main sub-app owns the World, whose Schedules resource holds every schedule, and a registry of plugins. A runner function drives the loop. Rendering adds a second sub-app with its own World.](../images/ch04-app-anatomy.svg)

An `App` holds three things:

- **Sub-apps.** Every `App` has a *main* sub-app, and each sub-app owns a `World`
  plus the list of plugins added to it. The main World is the World of Chapters 2
  and 3: your entities, components and resources. The schedules live in it too, in a
  resource called `Schedules` that maps schedule labels (`Update`, `Startup`, ...) to
  `Schedule` objects. Additional, labeled sub-apps are optional; the renderer uses
  one (see the end of this chapter).
- **A runner.** A function `fn(App) -> AppExit` that `app.run()` calls. It owns the
  main loop.
- **An error handler** for errors returned by systems (Chapter 14).

`App::new()` is not empty. It installs `MainSchedulePlugin`, which creates the main
schedules described below; registers the `AppExit` message; and, with Bevy's
reflection feature, sets up the type registry. Everything else comes from plugins.
(`App::empty()` gives you a truly bare app, for unusual setups.)

The builder methods you will use most simply forward to the main World or its
`Schedules` resource:

| `App` method | Does |
|---|---|
| `add_systems(Update, systems)` | adds systems to the schedule with that label |
| `insert_resource(r)`, `init_resource::<R>()` | adds a resource to the main World |
| `add_plugins(plugins)` | builds plugins (immediately) and registers them |
| `add_message::<M>()`, `add_observer(o)` | messaging and observers (Chapter 7) |
| `add_schedule(s)`, `init_schedule(label)` | registers a schedule |
| `world()`, `world_mut()` | direct access to the main World |
| `run()` | hands the app to the runner |

## Runners: who owns the loop

`app.run()` moves the app into its runner and returns whatever the runner returns.
What the runner does depends on which plugins you added:

- **No runner plugin:** the default runner waits until the plugins are ready,
  finishes them, calls `app.update()` **once**, and returns. Useful for one-shot
  tools and tests.
- **`ScheduleRunnerPlugin`** (part of `MinimalPlugins`): a headless loop. By default
  it calls `app.update()` over and over as fast as possible and stops when a system
  requests an exit. `ScheduleRunnerPlugin::run_loop(Duration)` waits so that each
  update takes at least the given duration (for example, 60 updates per second), and
  `ScheduleRunnerPlugin::run_once()` runs a single update.
- **`WinitPlugin`** (part of `DefaultPlugins`): the operating system's event loop.
  It updates the app in response to window events and redraws, and it owns the main
  thread for as long as the application runs. On some platforms (iOS, the web) it
  never returns at all.

Each update is the same operation, however it is triggered: `app.update()` runs the
main sub-app's *update schedule* (`Main`), then lets every other sub-app copy what
it needs and run its own schedule, then clears per-frame change trackers. Hold on to
that: an "update", "tick" or "frame" in Bevy is one call to `app.update()`.

## `MinimalPlugins` and `DefaultPlugins`

Bevy ships its features as plugins and offers two ready-made groups.

**`MinimalPlugins`** is the bare minimum for a headless program. In 0.20 it contains:

| Plugin | Provides |
|---|---|
| `TaskPoolPlugin` | the thread pools used by the multithreaded executor and async tasks |
| `FrameCountPlugin` | the `FrameCount` resource, incremented in `Last` |
| `TimePlugin` | the `Time` resources (Chapter 9) |
| `ScheduleRunnerPlugin` | the headless loop described above |

(The course's screenshot tooling adds a testing plugin when its feature is enabled.)
Notably absent are logging, states and assets. A headless program adds what it needs:
`LogPlugin` for log output, `StatesPlugin` for Chapter 10's states, `AssetPlugin` for
files.

**`DefaultPlugins`** is everything a typical windowed application needs, with each
plugin present only if the corresponding Cargo feature is enabled. Roughly in order:
panic handler, `LogPlugin`, task pools, frame count, time, transforms, diagnostics,
input and input focus, window and accessibility, Ctrl+C handling, assets, world
serialization and scenes, `WinitPlugin`, the renderer with image, mesh, camera and
light support, pipelined rendering, post-processing and anti-aliasing, sprites,
clipboard, text, UI, glTF, PBR, audio, gamepads, animation, gizmos, `StatesPlugin`,
UI widgets and picking. (The authoritative list is `default_plugins.rs` in the
`bevy_internal` crate.) If you build without the `bevy_window` feature,
`DefaultPlugins` includes `ScheduleRunnerPlugin` instead of a window, which makes it a
reasonable base for heavier headless programs as well.

Both are **plugin groups**, which you can customize before adding them:

```rust
App::new().add_plugins(
    DefaultPlugins
        .set(LogPlugin { level: Level::DEBUG, ..default() }) // replace one plugin
        .disable::<AudioPlugin>(), // leave one out
);
```

`.set(plugin)` replaces the group's default instance of that plugin type with a
configured one. `.disable::<T>()` keeps the plugin's slot but does not add it; it is
a method of the group's *builder*, so on a plain group you write `.build().disable()`
(after `.set()` you already have a builder). Both panic if the group does not contain
that plugin, which catches typos early.

## Exiting: `AppExit`

A runner stops when any system writes an **`AppExit`** message. You saw this in
Chapter 1:

```rust
fn stop(mut exit: MessageWriter<AppExit>) {
    exit.write(AppExit::Success);
}
```

Messages are covered in Chapter 7; for now, `MessageWriter<AppExit>` is "the way to
ask the app to stop". The current update finishes, the runner checks for the message
with `app.should_exit()`, and `run()` returns the `AppExit` value.

`AppExit` has two variants: `Success` and `Error(NonZero<u8>)`. `AppExit::error()` is
a shortcut for exit code 1 and `AppExit::from_code(n)` builds either variant from a
number. Because `AppExit` implements the standard `Termination` trait, `main` can
return it and the process exits with that code. Here is the `main` function of this
chapter's first example, `code/examples/examples/ch04_plugin_architecture.rs`, which
we take apart in the section on plugins:

```rust
fn main() -> AppExit {
    App::new()
        .add_plugins((
            MinimalPlugins,
            LogPlugin {
                fmt_layer: log_without_timestamps,
                ..default()
            },
            // Our own group, with one plugin replaced by a configured instance.
            ProductionLinePlugins.set(LayoutPlugin {
                stations: vec![("Saw", 3), ("Drill", 4), ("Paint", 6), ("Pack", 2)],
                release_every: 4,
            }),
            StopAfter {
                ticks: 60,
                min_shipped: 6,
            },
        ))
        .run()
}
```

This matters for headless tools that run in scripts and CI pipelines: a simulation
that failed to meet its targets can say so with a non-zero exit code, and the
calling shell sees it. If several systems request an exit in the same update, the
first error wins over success.

## The main schedule

Chapter 3's loop ran one schedule. An `App` runs a whole sequence of them, and the
sequence itself is a schedule: `Main`. Its system `Main::run_main` runs the other
schedules in the order stored in the `MainScheduleOrder` resource:

![The schedules run by one call to app.update(). The startup schedules run only during the first update. RunFixedMainLoop runs the FixedMain sequence zero or more times, depending on elapsed time. StateTransition (*) exists only when StatesPlugin is added. Afterwards, every sub-app extracts data and runs its own update.](../images/ch04-main-schedule.svg)

Each label is a separate `Schedule` with its own systems and its own executor. The
purpose of each:

| Schedule | Runs | Use it for |
|---|---|---|
| `PreStartup`, `Startup`, `PostStartup` | once, in the first update | creating initial entities, loading configuration |
| `First` | every update, first | bookkeeping that must precede everything (Bevy updates messages here) |
| `PreUpdate` | before `Update` | engine work that prepares inputs (input events, picking) |
| `StateTransition` | after `PreUpdate` | applying state changes (Chapter 10) |
| `RunFixedMainLoop` | before `Update` | runs `FixedMain` as many times as fixed steps are due (Chapter 9) |
| `Update` | every update | **your logic**, by default |
| `SpawnScene` | after `Update` | spawning BSN scenes (Chapter 15) |
| `PostUpdate` | after `Update` | engine work that reacts to `Update` (transform propagation, UI layout) |
| `Last` | every update, last | end-of-frame bookkeeping (Bevy increments `FrameCount` here) |

Most application code goes into `Update`, setup into `Startup`, and simulation code
that needs a fixed time step into `FixedUpdate`, the main member of the `FixedMain`
sequence (`FixedFirst`, `FixedPreUpdate`, `FixedUpdate`, `FixedPostUpdate`,
`FixedLast`). The `Pre`/`Post` schedules exist mostly for Bevy's own plugins, so that
engine work happens before or after your systems without every system needing an
explicit ordering constraint; using them for your own "respond to what `Update` did"
logic is fine too.

Two details are easy to miss. First, the order between schedules is fixed, but the
order *within* a schedule is not: systems in `Update` run in parallel where possible,
and you order them with the tools of Chapter 6. Second, the startup schedules really
run *inside* the first `app.update()`, right before `First`. There is no separate
initialization phase.

The chapter's second example, `code/examples/examples/ch04_manual_stepping.rs`,
prints the order from a live app built on `MinimalPlugins`; there is no
`StateTransition`, since that needs `StatesPlugin`:

```rust
let order = app.world().resource::<MainScheduleOrder>();
println!("Startup schedules: {:?}", order.startup_labels);
println!("Main schedules:    {:?}", order.labels);
```

```text
Startup schedules: [PreStartup, Startup, PostStartup]
Main schedules:    [First, PreUpdate, RunFixedMainLoop, Update, SpawnScene, PostUpdate, Last]
```

## Custom schedules

You can create your own schedules. A schedule is identified by a **label**, any type
that derives `ScheduleLabel` (plus the usual `Debug`, `Clone`, `PartialEq`, `Eq`,
`Hash`):

```rust
/// Measurement written into the World by the loop before each update.
#[derive(Component)]
struct BufferSensor {
    level: f32,
}

/// Command computed by Bevy and read back by the loop after each update.
#[derive(Component)]
struct InfeedCommand {
    rate: f32,
}

/// Running statistics, summarized by the `Report` schedule.
#[derive(Component, Default)]
struct BufferStats {
    max_level: f32,
    rate_sum: f32,
    samples: u32,
}

/// Parts completed downstream, and how many the batch needs.
#[derive(Component)]
struct Batch {
    delivered: f32,
    target: f32,
}

/// A schedule of our own. It is not part of `Main`: we run it when we want.
#[derive(ScheduleLabel, Debug, Clone, PartialEq, Eq, Hash)]
struct Report;
```

Register it with `app.init_schedule(Report)` (or `app.add_schedule(Schedule::new(Report))`
if you want to configure the schedule first, for instance with a single-threaded
executor), and add systems to it as to any other schedule. A schedule that is not in
`MainScheduleOrder` never runs by itself. You run it explicitly:

```rust
world.run_schedule(Report);
```

`World::run_schedule` takes the schedule out of the `Schedules` resource, runs it on
the World, and puts it back. You can call it from code that holds the World (as the
manual-stepping example does between updates) or from an exclusive system, one that
takes `&mut World` (Chapter 5). Typical uses are on-demand work: a report, an export,
a recalculation triggered by the user, or a sub-simulation that runs many steps per
frame.

If instead you want your schedule to run every frame at a specific point, insert it
into the main sequence:

```rust
app.world_mut()
    .resource_mut::<MainScheduleOrder>()
    .insert_after(Update, MySchedule);
```

`insert_before`, `insert_startup_after` and `insert_startup_before` exist as well.
Do this while building the app, not from a system running inside `Main`.

## Stepping the app yourself

Not every program wants to hand its main loop to Bevy. A co-simulation master
advances several models in lockstep, a test wants to run exactly three updates and
inspect the World, a host application (a GUI toolkit, a robotics framework, a game
server) already has a loop and wants to call into Bevy once per iteration. For all
of these you skip `run()` and call `app.update()` yourself.

The `ch04_manual_stepping` example couples a Bevy app to an external model of an
accumulation conveyor between a press and an assembly station. The model is plain
Rust and knows nothing about Bevy; in a real project it could be a PLC, a physics
engine or an FMU:

```rust
/// A plant model that lives outside Bevy: an accumulation conveyor between a
/// press (upstream) and an assembly station (downstream). In a real project this
/// could be a PLC, an FMU from a co-simulation, or a physics engine.
struct ConveyorModel {
    parts_on_belt: f32,
    /// Parts per step that the press puts on the belt; set by the controller.
    infeed_rate: f32,
    /// Parts per step taken by assembly: it slows down during a tool change.
    outfeed_rate: f32,
    step: u32,
}

impl ConveyorModel {
    /// Advances the model by one step and returns the parts delivered downstream.
    fn step(&mut self) -> f32 {
        self.step += 1;
        let tool_change = (6..=11).contains(&self.step);
        self.outfeed_rate = if tool_change { 0.3 } else { 1.0 };
        let available = self.parts_on_belt + self.infeed_rate;
        let delivered = available.min(self.outfeed_rate);
        self.parts_on_belt = available - delivered;
        delivered
    }
}
```

Building the app is the usual builder chain, with two additions at the end:

```rust
let mut app = App::new();
app.add_plugins(
    // We drive the loop ourselves, so the runner plugin is not needed.
    MinimalPlugins.build().disable::<ScheduleRunnerPlugin>(),
)
.add_systems(Startup, announce)
.add_systems(Update, (control_infeed, record_stats, finish_batch).chain())
.init_schedule(Report)
.add_systems(Report, print_report);

// The runner would normally do this: let plugins complete their setup.
app.finish();
app.cleanup();
```

- We do not want `ScheduleRunnerPlugin`, since we never call `run()`, so we disable
  it in the group.
- **`app.finish()` and `app.cleanup()`** are what a runner normally does before the
  first update: they call every plugin's `finish` and `cleanup` methods (see "Plugins"
  below). `app.update()` neither calls them for you nor complains when they were
  skipped; a plugin that completes its setup in `finish` would simply never be
  complete. The plugins in this example do not need them, but rendering and several
  other Bevy plugins do. Call both once, before the first `app.update()`, whenever you
  drive an app by hand.

Each step of the loop then pushes data in, updates, and pulls data out:

```rust
for step in 1..=40 {
    // 1. Advance the external model and push its outputs into the World.
    let delivered = model.step();
    let mut entity = app.world_mut().entity_mut(buffer);
    entity.get_mut::<BufferSensor>().unwrap().level = model.parts_on_belt;
    entity.get_mut::<Batch>().unwrap().delivered += delivered;

    // 2. Run Bevy's main schedule exactly once.
    app.update();

    // 3. Pull the controller's decision out and feed it back to the model.
    model.infeed_rate = app.world().get::<InfeedCommand>(buffer).unwrap().rate;
    println!(
        "step {step:>2}: belt {:.1} parts, outfeed {:.1} -> infeed command {:.2}",
        model.parts_on_belt, model.outfeed_rate, model.infeed_rate
    );

    // 4. Run our custom schedule on demand: every 5 steps and at the end.
    let exit = app.should_exit();
    if step % 5 == 0 || exit.is_some() {
        app.world_mut().run_schedule(Report);
    }

    // 5. Stop when a system wrote `AppExit`.
    if let Some(exit) = exit {
        println!("App requested exit after step {step}: {exit:?}");
        break;
    }
}
```

`app.world_mut()` gives you the main World between updates, with the full API of
Chapter 2. Since the World is just data, "communication with Bevy" is just reading
and writing components. The systems on the Bevy side are small: a proportional
controller that sets the infeed rate from the belt level, statistics, a report and a
batch counter that requests the exit:

```rust
const TARGET_LEVEL: f32 = 3.0;

fn announce() {
    println!("(Startup) supervisory controller online");
}

/// Proportional controller: feed more when the belt is short of parts.
fn control_infeed(
    sensor: Single<&BufferSensor>,
    mut command: Single<&mut InfeedCommand>,
) {
    let error = TARGET_LEVEL - sensor.level;
    command.rate = (1.0 + 0.4 * error).clamp(0.0, 1.5);
}

fn record_stats(
    sensor: Single<&BufferSensor>,
    command: Single<&InfeedCommand>,
    mut stats: Single<&mut BufferStats>,
) {
    stats.max_level = stats.max_level.max(sensor.level);
    stats.rate_sum += command.rate;
    stats.samples += 1;
}

/// Requests the end of the run once the batch is complete.
fn finish_batch(batch: Single<&Batch>, mut exit: MessageWriter<AppExit>) {
    if batch.delivered >= batch.target {
        exit.write(AppExit::Success);
    }
}

/// Runs only when the loop calls `world.run_schedule(Report)`.
fn print_report(mut stats: Single<&mut BufferStats>, batch: Single<&Batch>) {
    let mean_rate = stats.rate_sum / stats.samples as f32;
    println!(
        "  [Report] {} updates: max belt level {:.1}, mean infeed {mean_rate:.2}; \
         delivered {:.1}/{}",
        stats.samples, stats.max_level, batch.delivered, batch.target
    );
    **stats = BufferStats::default();
}
```

The run:

```text
(Startup) supervisory controller online
step  1: belt 0.0 parts, outfeed 1.0 -> infeed command 1.50
step  2: belt 0.5 parts, outfeed 1.0 -> infeed command 1.50
step  3: belt 1.0 parts, outfeed 1.0 -> infeed command 1.50
step  4: belt 1.5 parts, outfeed 1.0 -> infeed command 1.50
step  5: belt 2.0 parts, outfeed 1.0 -> infeed command 1.40
  [Report] 5 updates: max belt level 2.0, mean infeed 1.48; delivered 5.0/15
step  6: belt 3.1 parts, outfeed 0.3 -> infeed command 0.96
step  7: belt 3.8 parts, outfeed 0.3 -> infeed command 0.70
step  8: belt 4.2 parts, outfeed 0.3 -> infeed command 0.54
step  9: belt 4.4 parts, outfeed 0.3 -> infeed command 0.44
step 10: belt 4.5 parts, outfeed 0.3 -> infeed command 0.39
  [Report] 5 updates: max belt level 4.5, mean infeed 0.60; delivered 6.5/15
step 11: belt 4.6 parts, outfeed 0.3 -> infeed command 0.35
step 12: belt 4.0 parts, outfeed 1.0 -> infeed command 0.61
step 13: belt 3.6 parts, outfeed 1.0 -> infeed command 0.77
step 14: belt 3.4 parts, outfeed 1.0 -> infeed command 0.86
step 15: belt 3.2 parts, outfeed 1.0 -> infeed command 0.92
  [Report] 5 updates: max belt level 4.6, mean infeed 0.70; delivered 10.8/15
step 16: belt 3.1 parts, outfeed 1.0 -> infeed command 0.95
step 17: belt 3.1 parts, outfeed 1.0 -> infeed command 0.97
step 18: belt 3.0 parts, outfeed 1.0 -> infeed command 0.98
step 19: belt 3.0 parts, outfeed 1.0 -> infeed command 0.99
step 20: belt 3.0 parts, outfeed 1.0 -> infeed command 0.99
  [Report] 5 updates: max belt level 3.1, mean infeed 0.98; delivered 15.8/15
App requested exit after step 20: Success
```

The `Startup` schedule ran inside the first update, as promised. When the
downstream station slows down for a tool change (steps 6 to 11), parts accumulate on
the belt and the controller throttles the press; afterwards it opens up again to
refill the belt to its target level. The `Report` schedule ran only when the loop
asked for it, and the app's own decision to stop (`finish_batch` writing `AppExit`)
reached the loop through `app.should_exit()`, which returns an exit request written
during the last two updates, if any.

> [!TIP]
> When you step an app manually, `Time` still measures *real* elapsed time between
> updates, because `TimePlugin` reads the system clock. For simulation time under
> your control, Chapter 9 shows `TimeUpdateStrategy::ManualDuration`.

## Plugins: organizing an application

A **plugin** is a unit of app configuration: anything that implements the `Plugin`
trait. Bevy's own features are plugins, and so should yours be once a program has
more than a handful of systems. A plugin collects the components, resources and
systems of one concern (layout, material flow, metrics) behind a single
`add_plugins` call, so that the `main` function reads like a table of contents and
features can be swapped, configured or disabled.

The trait has one required method and a few optional ones:

```rust
pub trait Plugin: Downcast + Any + Send + Sync {
    fn build(&self, app: &mut App);
    fn ready(&self, _app: &App) -> bool { true }
    fn finish(&self, _app: &mut App) {}
    fn cleanup(&self, _app: &mut App) {}
    fn name(&self) -> &str { core::any::type_name::<Self>() }
    fn is_unique(&self) -> bool { true }
}
```

- **`build`** runs immediately, inside `add_plugins`. Plugins are built in the order
  they are added, so a plugin's `build` cannot rely on a plugin added later.
- **`ready`** is polled by the runner before the first update; a plugin that waits
  for something asynchronous (the renderer waits for the GPU) returns `false` until
  it is done.
- **`finish`** runs after *all* plugins are built and ready: the place for setup that
  depends on other plugins' resources, whatever order they were added in.
- **`cleanup`** runs after every `finish`.
- **`is_unique`**: by default a plugin type can be added only once; adding it again
  panics with "plugin was already added in application".

The `ch04_plugin_architecture` example splits a headless production line into
plugins. Its `main`, which you saw above, adds `MinimalPlugins`, a configured
`LogPlugin`, the line's own plugin group (with one plugin replaced), and a plugin that
stops the run. Let us look at the different kinds of plugins it uses.

### Configurable plugins

A plugin is a value, so its fields can carry configuration. `LayoutPlugin` describes
the stations of the line:

```rust
/// Spawns the stations. Its fields are the plugin's configuration.
struct LayoutPlugin {
    stations: Vec<(&'static str, u32)>,
    release_every: u32,
}

impl Default for LayoutPlugin {
    fn default() -> Self {
        Self {
            stations: vec![("Press", 3), ("Assembly", 5)],
            release_every: 5,
        }
    }
}

impl Plugin for LayoutPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(LineLayout {
            stations: self.stations.clone(),
            release_every: self.release_every,
        })
        .add_systems(Startup, spawn_stations);
    }
}

fn spawn_stations(mut commands: Commands, layout: Res<LineLayout>) {
    for (index, &(name, cycle_ticks)) in layout.stations.iter().enumerate() {
        // Commands queue the spawn; Chapter 5 explains when it is applied.
        commands.spawn((
            Name::new(name),
            Station { index, cycle_ticks },
            Queue::default(),
            Busy::default(),
        ));
    }
    info!("line ready: {} stations", layout.stations.len());
}
```

The usual pattern is visible here: `build` copies the configuration into a resource,
so that systems can read it, and registers the systems. `spawn_stations` runs in
`Startup` and uses `Commands` to spawn one entity per station. (Chapter 5 explains why
spawning from a system goes through `Commands`; in short, systems may run in parallel,
so structural changes are queued and applied at a safe point.)

### Function plugins

A plugin without configuration can be a plain function: every
`fn(&mut App)` implements `Plugin`. The flow of parts through the line is one:

```rust
/// Moves parts through the line. A plugin without configuration can be a function.
fn flow_plugin(app: &mut App) {
    app.init_resource::<Shipped>()
        .add_systems(Update, (release_parts, process_stations).chain());
}

/// Feeds a new part into the first station every `release_every` ticks.
fn release_parts(
    frame: Res<FrameCount>,
    layout: Res<LineLayout>,
    mut stations: Query<(&Station, &mut Queue)>,
) {
    if !frame.0.is_multiple_of(layout.release_every) {
        return;
    }
    for (station, mut queue) in &mut stations {
        if station.index == 0 {
            queue.0 += 1;
        }
    }
}

/// Advances every station by one tick and hands finished parts downstream.
fn process_stations(
    mut stations: Query<(&Name, &Station, &mut Queue, &mut Busy)>,
    mut shipped: ResMut<Shipped>,
) {
    let mut finished_at = Vec::new();
    for (name, station, mut queue, mut busy) in &mut stations {
        busy.0 = match busy.0 {
            Some(1) => {
                finished_at.push(station.index);
                None
            }
            Some(remaining) => Some(remaining - 1),
            None => None,
        };
        if busy.0.is_none() && queue.0 > 0 {
            queue.0 -= 1;
            busy.0 = Some(station.cycle_ticks);
            debug!("{name} starts a part");
        }
    }
    // Second pass: deliver finished parts to the next station's queue.
    for (_, station, mut queue, _) in &mut stations {
        if station.index > 0 {
            queue.0 += finished_at
                .iter()
                .filter(|&&i| i + 1 == station.index)
                .count() as u32;
        }
    }
    let last = stations
        .iter()
        .map(|(_, s, _, _)| s.index)
        .max()
        .unwrap_or(0);
    shipped.0 += finished_at.iter().filter(|&&i| i == last).count() as u32;
}
```

The model is deliberately simple: one tick is one second, each station works on one
part at a time for `cycle_ticks`, and parts wait in the next station's `Queue`.
`process_stations` makes two passes over the same query: first it advances every
station and notes which ones finished a part, then it delivers those parts to the
next station's queue. A single pass would need to borrow the next station mutably
while the iterator still holds the current one, which Rust (and Bevy) forbid;
collecting first and applying afterwards is the usual way around it.

### Plugins that use `finish`

`MetricsPlugin` needs to know how many stations there are, to size a vector of busy
times. That information comes from `LayoutPlugin`'s resource, and in the plugin group
`MetricsPlugin` is added *before* `LayoutPlugin`. In `build`, the resource does not
exist yet; in `finish`, every plugin has been built:

```rust
/// Tracks station utilization and logs a report every `report_every` ticks.
struct MetricsPlugin {
    report_every: u32,
}

/// Ticks each station spent busy, indexed by `Station::index`.
#[derive(Resource)]
struct Utilization {
    busy_ticks: Vec<u32>,
    report_every: u32,
}

impl Plugin for MetricsPlugin {
    fn build(&self, app: &mut App) {
        // `.after` orders two systems (Chapter 6); `PostUpdate` runs after `Update`.
        app.add_systems(Update, track_utilization.after(process_stations))
            .add_systems(PostUpdate, report_metrics);
    }

    // `finish` runs after *every* plugin has been built, so the layout resource
    // exists here even though `LayoutPlugin` is added after this plugin.
    fn finish(&self, app: &mut App) {
        let station_count = app.world().resource::<LineLayout>().stations.len();
        app.insert_resource(Utilization {
            busy_ticks: vec![0; station_count],
            report_every: self.report_every,
        });
    }
}

fn track_utilization(
    stations: Query<(&Station, &Busy)>,
    mut stats: ResMut<Utilization>,
) {
    for (station, busy) in &stations {
        if busy.0.is_some() {
            stats.busy_ticks[station.index] += 1;
        }
    }
}

fn report_metrics(
    frame: Res<FrameCount>,
    stats: Res<Utilization>,
    shipped: Res<Shipped>,
    stations: Query<(&Name, &Station, &Queue)>,
) {
    let ticks = frame.0 + 1; // `FrameCount` is only incremented in `Last`
    if !ticks.is_multiple_of(stats.report_every) {
        return;
    }
    let mut rows: Vec<_> = stations.iter().collect();
    rows.sort_by_key(|(_, station, _)| station.index);
    let summary: Vec<String> = rows
        .iter()
        .map(|(name, station, queue)| {
            let busy = 100 * stats.busy_ticks[station.index] / ticks;
            format!("{name} {busy}% (q {})", queue.0)
        })
        .collect();
    info!(
        "t={ticks:>3}s shipped {:>2} | {}",
        shipped.0,
        summary.join(", ")
    );
    for (name, _, queue) in &rows {
        if queue.0 >= 3 {
            warn!("{name} is a bottleneck: {} parts waiting", queue.0);
        }
    }
}
```

`report_metrics` runs in `PostUpdate`, after the flow systems in `Update` have done
their work for the tick. It reports *utilization*, the share of time each station
was busy, one of the ingredients of OEE (overall equipment effectiveness).

### Plugin groups

`ProductionLinePlugins` bundles the three line plugins so they can be added, and
configured, as one:

```rust
/// Everything that makes up the simulated line, as one unit.
struct ProductionLinePlugins;

impl PluginGroup for ProductionLinePlugins {
    fn build(self) -> PluginGroupBuilder {
        PluginGroupBuilder::start::<Self>()
            .add(MetricsPlugin { report_every: 20 })
            .add(LayoutPlugin::default())
            .add(flow_plugin)
    }
}
```

A `PluginGroup` only has to produce a `PluginGroupBuilder`, an ordered list of
plugins. Because it is a group, `main` can replace its default `LayoutPlugin` with
`ProductionLinePlugins.set(LayoutPlugin { ... })`, exactly as you would configure
`DefaultPlugins`. (For larger groups, the `plugin_group!` macro generates the boilerplate
and documentation.)

### Stopping with a verdict

The last plugin ends the run and turns the result into an exit code:

```rust
/// Ends the run after `ticks` updates. The exit code reports whether the line
/// met its throughput target.
struct StopAfter {
    ticks: u32,
    min_shipped: u32,
}

#[derive(Resource)]
struct RunLimit {
    ticks: u32,
    min_shipped: u32,
}

impl Plugin for StopAfter {
    fn build(&self, app: &mut App) {
        app.insert_resource(RunLimit {
            ticks: self.ticks,
            min_shipped: self.min_shipped,
        })
        .add_systems(PostUpdate, stop_when_done.after(report_metrics));
    }
}

fn stop_when_done(
    frame: Res<FrameCount>,
    limit: Res<RunLimit>,
    shipped: Res<Shipped>,
    mut exit: MessageWriter<AppExit>,
) {
    // `FrameCount` counts completed updates: it is 0 during the first one.
    if frame.0 + 1 < limit.ticks {
        return;
    }
    if shipped.0 >= limit.min_shipped {
        info!(
            "target met ({} >= {}), exiting",
            shipped.0, limit.min_shipped
        );
        exit.write(AppExit::Success);
    } else {
        error!("target missed ({} < {})", shipped.0, limit.min_shipped);
        exit.write(AppExit::error()); // exit code 1
    }
}
```

`FrameCount` comes from `FrameCountPlugin` in `MinimalPlugins`. It counts *completed*
updates and is incremented in `Last`, so during the first update it is 0; hence the
`+ 1`. Note also `.after(report_metrics)`: both systems log in the final update, and
without an ordering constraint the two lines could appear in either order.

### The result

```text
 INFO line ready: 4 stations
 INFO t= 20s shipped  1 | Saw 75% (q 0), Drill 80% (q 1), Paint 55% (q 1), Pack 10% (q 0)
 INFO t= 40s shipped  4 | Saw 75% (q 0), Drill 90% (q 1), Paint 77% (q 2), Pack 20% (q 1)
 INFO t= 60s shipped  7 | Saw 75% (q 0), Drill 93% (q 1), Paint 85% (q 4), Pack 26% (q 0)
 WARN Paint is a bottleneck: 4 parts waiting
 INFO target met (7 >= 6), exiting
```

The log shows the startup message from `LayoutPlugin`, three utilization reports from
`MetricsPlugin`, a warning when parts pile up in front of the slowest station, and the
final verdict from `StopAfter`. Paint, with a cycle of 6 s against a part arriving
every 4 s, is the bottleneck: its queue keeps growing, and Pack after it starves at
26% utilization. Drill, whose cycle exactly matches the release interval, is close to
100% busy without building a queue. The process exit code is 0, which you can check
in the shell:

```sh
cargo run --example ch04_plugin_architecture; echo "exit code: $?"
```

```text
...
 INFO target met (7 >= 6), exiting
exit code: 0
```

Change `min_shipped` to 10 and the run ends with an `error!` line and exit code 1.

## Logging

Bevy logs through the `tracing` ecosystem. The macros `error!`, `warn!`, `info!`,
`debug!` and `trace!` are in the prelude and accept `format!`-style arguments.
`LogPlugin`, part of `DefaultPlugins` but not of `MinimalPlugins`, installs a
subscriber that prints log events to standard error. Without it, the macros compile
and do nothing.

`LogPlugin` has a few fields worth knowing:

- `level`: the minimum level to show, `Level::INFO` by default;
- `filter`: a filter in `EnvFilter` syntax that refines the level per crate or module,
  for example `"warn,ch04_plugin_architecture=debug"`; the default silences some
  noisy dependencies such as `wgpu`;
- `custom_layer` and `fmt_layer`: hooks to add your own `tracing` layers or replace
  the formatter. The example replaces the formatter to drop timestamps and module
  paths, so that the output printed in this book is short and reproducible:

```rust
/// Log lines without timestamps and module paths: short, stable output for the book.
fn log_without_timestamps(_app: &mut App) -> Option<BoxedFmtLayer> {
    Some(Box::new(
        tracing_subscriber::fmt::Layer::default()
            .without_time()
            .with_target(false)
            .with_writer(std::io::stderr),
    ))
}
```

At run time, the `RUST_LOG` environment variable overrides both `level` and
`filter`. Running the example with `RUST_LOG=debug` also shows the `debug!` messages
from `process_stations` and Bevy's own debug output, such as a line for every plugin
added after `LogPlugin` (plugins added before it are not reported, because the logger
did not exist yet):

```text
DEBUG added plugin: ch04_plugin_architecture::MetricsPlugin
...
 INFO line ready: 4 stations
DEBUG Saw starts a part
DEBUG Saw starts a part
DEBUG Drill starts a part
...
```

Set `NO_COLOR=1` to disable colors. Logging is global to the process: only the first
`LogPlugin` can install its subscriber, and a second one (in a second `App`, for
example) just reports an error. Add it to one app only when a program creates several
(Chapter 11 runs many apps in one process).

Should you use `println!` or `info!`? For output that *is* the program's result, a
report or a CSV line, `println!` to standard output is right. For diagnostics about
what the program is doing, use the log macros: they carry a level, a module path,
optional structured fields, and they can be filtered without touching the code.

## Sub-apps

The last piece of the `App` is one you will rarely touch directly, but it explains a
lot about how Bevy renders. A **sub-app** is a secondary application inside an `App`,
with its own `World`, its own schedules and its own plugins. On every
`app.update()`, after the main schedule has run, each sub-app gets two calls:

1. **extract**: a function that receives the main World and the sub-app's World and
   copies whatever the sub-app needs from one to the other;
2. **update**: the sub-app runs its own update schedule on its own World.

The renderer is the prime example. `RenderPlugin` creates a `RenderApp` sub-app whose
World holds GPU-side data: buffers, textures, pipelines. Extraction copies the
transforms, meshes and materials of visible entities from your World into the render
World, and the render schedule turns them into GPU commands. With
`PipelinedRenderingPlugin` (in `DefaultPlugins` on native platforms), the render
sub-app even runs on another thread, rendering frame *N* while the main World
simulates frame *N + 1*. Your simulation code never sees any of it; it just adds
components. Chapter 18 opens that box.

For your own programs, sub-apps are an advanced tool: a separate World makes sense
when a subsystem needs a different schedule, wants a strictly separated copy of the
data, or should eventually run elsewhere. Most applications never create one.

## Putting it together

The two examples of this chapter show the two ways to drive an `App`.

`ch04_plugin_architecture` is the conventional shape of a headless Bevy program:
`main` lists plugins and calls `run()`, `MinimalPlugins` provides the loop and the
frame counter, `LogPlugin` the output, and the program's own logic sits in a plugin
group made of a configurable plugin (`LayoutPlugin`), a function plugin
(`flow_plugin`), a plugin with a `finish` step (`MetricsPlugin`), and a stop condition
(`StopAfter`) that turns the simulation's verdict into the process exit code. Each
plugin can be understood, tested and replaced on its own, and `main` documents the
whole application in twenty lines.

`ch04_manual_stepping` turns this around: the loop belongs to your code, and Bevy is
a component you call. `finish()` and `cleanup()` replace what the runner would have
done, `app.update()` is one tick, `app.world_mut()` is the data interface in both
directions, `world.run_schedule(Report)` runs extra work on demand, and
`app.should_exit()` lets the app still have a say in when the loop ends.

Between them, these two shapes cover nearly every non-game deployment: a standalone
simulation or service on one side, Bevy embedded in a larger system on the other.

## Common pitfalls

- **Forgetting the runner.** `App::new()...run()` without `MinimalPlugins` or
  `DefaultPlugins` runs exactly one update and returns. If your app "does nothing",
  check that a runner plugin is present.
- **A busy loop.** `MinimalPlugins` loops as fast as it can. For a service that
  should idle, use `ScheduleRunnerPlugin::run_loop(Duration::from_millis(...))`.
- **Missing `finish`/`cleanup`.** When calling `app.update()` yourself, call them
  first; some plugins only complete their setup there.
- **Expecting logs without `LogPlugin`.** `MinimalPlugins` does not include it.
- **Adding a plugin twice.** Unique plugins panic on the second `add_plugins`, which
  often happens when a group you add already contains a plugin you add by hand.
  Configure it through the group with `.set(...)` instead.
- **Plugin order in `build`.** A plugin's `build` cannot see what later plugins add.
  Move such logic to `finish`, or into a system.
- **Changing `MainScheduleOrder` from a system.** Edit it while building the app.

## Summary

- An **`App`** holds sub-apps (each with a World and plugins), a runner and an error
  handler. Schedules are stored in the World's `Schedules` resource.
- **`app.run()`** hands the app to its **runner**: run once by default, a headless
  loop with `ScheduleRunnerPlugin`, the OS event loop with `WinitPlugin`.
- **`MinimalPlugins`** = task pools, frame count, time and the schedule runner;
  **`DefaultPlugins`** adds logging, input, windows, assets, rendering, UI, states
  and more. Customize groups with `.set(...)` and `.build().disable::<T>()`.
- Systems request an exit with the **`AppExit`** message; `run()` returns it, and
  `main` can return it as the process exit code.
- One update runs **`Main`**: the startup schedules once, then `First`, `PreUpdate`,
  `StateTransition`, `RunFixedMainLoop` (with `FixedMain`), `Update`, `SpawnScene`,
  `PostUpdate`, `Last`; then each sub-app extracts and updates.
- **Custom schedules** are labeled with `ScheduleLabel`, registered with
  `init_schedule`, and run with `world.run_schedule(label)` or inserted into
  `MainScheduleOrder`.
- To **drive an app yourself**, call `finish()` and `cleanup()` once, then
  `app.update()` in your loop, exchanging data through `app.world_mut()` and checking
  `app.should_exit()`.
- **Plugins** (`build`, `ready`, `finish`, `cleanup`) and **plugin groups** organize
  an application into configurable units; functions can be plugins.
- **Logging** uses `info!` and friends; `LogPlugin` prints them, configured by its
  fields or `RUST_LOG`.
- **Sub-apps** are separate Worlds updated after the main one; the renderer is one.

## Exercises

1. **Real-time pacing.** Make `ch04_plugin_architecture` run one tick every 50 ms
   instead of as fast as possible, and measure how long it takes.
   *Hint:* `MinimalPlugins.set(ScheduleRunnerPlugin::run_loop(...))`.
2. **A failing run.** Raise `min_shipped` until the run fails, and check the exit code
   in your shell (`echo $?` on Unix).
   *Hint:* `error!` is printed by `stop_when_done` just before the exit.
3. **A fifth station.** Add a station to the line *without* touching the plugin
   group's code, only `main`. Does `MetricsPlugin` cope?
   *Hint:* `MetricsPlugin` sizes its vector in `finish`, from the layout resource.
4. **A report on every update.** In `ch04_manual_stepping`, insert the `Report`
   schedule into `MainScheduleOrder` after `Update` instead of running it manually.
   What changes in the output, and which version do you prefer?
   *Hint:* `insert_after(Update, Report)` on the `MainScheduleOrder` resource.
5. **Two apps, one process.** Create two independent `App`s in `ch04_manual_stepping`
   (two conveyors with different targets) and step them alternately in the same loop.
   *Hint:* each `App` has its own World; only `LogPlugin` is process-global.
