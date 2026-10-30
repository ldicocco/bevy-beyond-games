# Chapter 1 · Bevy Beyond Games

Imagine you are asked to build a monitoring and simulation tool for a small factory.
It must track a few hundred machines and sensors and update their state many times
per second. It needs to run what-if simulations faster than real time, draw a live 3D
view of the line, and offer a control panel. And it should also run headless on a
server, so that a nightly job can replay yesterday's data.

You could assemble this from a dozen libraries. Or you could notice that the
requirements read like the feature list of a game engine: lots of objects, a
real-time loop, a fixed-rate simulation clock, rendering, UI, input, asset loading,
parallelism. Bevy is such an engine, built from the start as a general,
data-driven application framework. This chapter explains what that means, which
problems Bevy is good at outside games (and which it is not), and the mental model
the rest of the course builds on. At the end you will run your first two Bevy
programs: one that never opens a window, and one that does.

**In this chapter you will learn:**

- what Bevy is, and which of its parts matter for non-game software;
- for which kinds of applications Bevy is a good fit, and when it is the wrong tool;
- the core mental model: World, entities, components, systems, schedules, App and plugins;
- why the Entity Component System is organized like an in-memory database, and why
  that makes simulations fast and safely parallel;
- how Bevy 0.20 is split into crates;
- how to write, run and read a headless Bevy program and a windowed one.

## What Bevy is

Bevy is an open-source engine written entirely in Rust, dual-licensed under MIT and
Apache 2.0. It is developed in the open by a large community and stewarded by the
non-profit Bevy Foundation. At its core are three ideas:

1. **All application state lives in one data structure, the `World`**, organized
   according to the *Entity Component System* (ECS) pattern. Your objects are not Rust
   structs with methods. They are rows of plain data that any part of the program can
   query.
2. **All behavior is written as ordinary Rust functions, called systems**, which
   declare in their signatures which data they read and write. Bevy uses those
   declarations to run systems in parallel automatically, with no locks in your code.
3. **Everything is a plugin.** Windowing, rendering, UI, input, audio, assets and time
   are plugins you can add, configure, replace or leave out. Your own code is
   organized the same way.

On top of this core, Bevy ships a large toolbox:

- a GPU renderer for 2D and 3D, built on `wgpu`, which runs on Vulkan, Metal and
  DirectX 12 and, in the browser, on WebGPU or WebGL2;
- a UI system with flexbox and grid layout, plus a growing set of widgets;
- text rendering, an asset system with hot reloading, input and picking;
- gizmos for debug and plot drawing;
- reflection and serialization, a scene format (BSN), diagnostics, and a JSON-RPC
  remote protocol.

Two properties of Bevy matter a lot for the applications in this course.

**It is modular all the way down.** The ECS lives in its own crate, `bevy_ecs`, which
you can use without the rest of the engine (Chapter 28 does exactly that). A server
that never renders anything simply does not add the rendering plugins, or does not
even compile them.

**It is pre-1.0 and moves fast.** A new minor version appears every few months, each
with breaking changes and a migration guide. The core concepts are stable, but names
and signatures change. This course targets Bevy 0.20, released on 8 October 2026, in
its patch release 0.20.1 (28 October); Appendix C explains the idioms you will meet in
older code.

## Why use a game engine for software that is not a game?

Strip away the art and the gameplay, and a game is a program with a peculiar set of
technical requirements. The table below pairs each requirement with a non-game
situation that has the same need.

| Technical need | In a game | In other software |
|---|---|---|
| Thousands of similar objects updated every tick | units, particles | sensors, simulated agents, parts on a conveyor |
| A fixed-rate clock independent of frame rate | physics | numerical integration of a model |
| Real-time 2D/3D visualization | the game world | digital twins, surface plots, robot arms |
| Interactive UI and direct manipulation | menus, HUD | dashboards, parameter panels, editors |
| Use all CPU cores without data races | AI, physics | simulating 100k agents, processing sensor streams |
| Data files, loaded and hot reloaded | levels, textures | datasets, configuration, shaders |
| Inspection of a running program | debug consoles | remote monitoring and automation |

Because these needs coincide, so does the engineering. A game engine has been
optimized for exactly these access patterns, and Bevy in particular has been
designed so that its pieces can be used independently.

### Where Bevy fits well

- **Simulation and agent-based modeling.** Epidemics, traffic, logistics, markets,
  ecosystems: anything made of many interacting entities stepped through time. The
  ECS gives you a fast, flexible data model; schedules give you a deterministic step
  function; the same model can run headless for batch experiments or with
  visualization for exploration (Chapters 9, 11, 12).
- **Digital twins and industrial visualization.** A live, interactive 3D model of a
  plant or machine that mirrors real sensor data, or replays and fast-forwards it
  (Chapter 27; Volume 2 connects the twin to real devices and controllers).
- **Scientific and engineering visualization.** Fields, surfaces, trajectories and
  point clouds, computed on the CPU or the GPU and rendered interactively
  (Chapters 18–20, 24, 25).
- **Robotics and geometry viewers.** Kinematic chains, coordinate frames, sensor
  overlays, and mathematical objects such as vectors, planes and rotations
  (Chapters 18–20; Volume 2 adds physics, mechanisms and robots).
- **Editors and tools.** Node editors, inspectors and layout tools. Bevy's own
  upcoming editor is being built with Bevy, and its editor-oriented widget set,
  Feathers, already ships with the engine (Chapters 21–23, 26).
- **Headless services.** Bevy without a window is an excellent event-driven runtime
  for stateful services: telemetry ingestion, rule engines, simulation back ends,
  with a built-in remote protocol for inspection (Chapters 13, 17).
- **Interactive teaching material.** Explorable explanations of physics, math or
  algorithms, which can also run in a browser via WebAssembly (Chapter 28).

### Where Bevy is the wrong tool

Be honest about the trade-offs before committing to Bevy:

- **Form-heavy business applications.** If your program is mostly text fields,
  tables and dialogs, use a web stack or a native GUI toolkit. Bevy's UI is capable
  and improving quickly, but rich text editing, complex tables and accessibility are
  much more mature elsewhere.
- **A native look and feel.** Bevy draws everything itself on the GPU, so it does
  not look like a native macOS or Windows application.
- **Long-term API stability.** Each Bevy release breaks some code. If you cannot
  budget a little migration work every few months, pin a version and accept that you
  will fall behind, or choose something else.
- **Tiny binaries and fast cold builds.** A full Bevy application compiles in minutes
  from scratch and produces binaries of tens of megabytes. Trimming features helps a
  lot (Chapter 28), but Bevy is not a lightweight dependency.
- **Problems with very little state.** A command-line tool that transforms one file
  into another does not need an ECS.

> [!TIP]
> A useful rule of thumb: if you find yourself describing your program as "a lot of
> things that change over time, which I want to see and poke at", Bevy is worth a
> serious look.

## The mental model

Before writing any code, it helps to see the whole picture. Every Bevy application,
from a three-line headless tool to a full 3D editor, is made of the same few parts.

![The parts of a Bevy application. Plugins configure the App; the runner calls app.update() repeatedly; each update runs schedules of systems that query and modify the World; an optional render sub-app extracts what it needs to draw.](../images/ch01-architecture.svg)

**The World holds all the data.** It contains *entities*, which are just unique IDs.
Each entity has a set of *components* attached: plain Rust values such as
`Temperature(21.5)` or `Name::new("Lab")`. The World also holds *resources*: global,
one-of-a-kind values such as the current time or the outdoor temperature. Chapter 2
looks at the World in detail.

**Systems hold all the logic.** A system is an ordinary Rust function whose
parameters say what it needs. For example, "every entity that has a `Temperature` and
a `Heater`" or "the `Time` resource, read-only". Bevy fetches that data from the World
and calls the function. Systems are the subject of Chapter 3.

**Schedules decide when systems run.** A schedule is a collection of systems plus
ordering constraints. Bevy has a `Startup` schedule that runs once and an `Update`
schedule that runs every frame or tick, among others. Chapters 4 and 6 cover
schedules and ordering.

**The App ties it together.** You build an `App` by adding plugins, systems and
resources. Calling `run()` hands control to a *runner*: for a windowed program, the
operating system's event loop; for a headless one, a simple loop. The runner calls
`app.update()` over and over, and each update runs the schedules once. Chapter 4 is
about the App.

**Plugins package everything.** A plugin is a piece of code that configures an App:
it adds systems, resources and other plugins. Bevy's own features are plugins, and
`DefaultPlugins` is simply a bundle of the usual ones.

**The render world is optional.** When you add the rendering plugins, Bevy creates a
second World inside a *sub-app*. Each frame, it copies ("extracts") the data it needs
for drawing from your World and then talks to the GPU. Most of the time you never
touch it directly; you add components such as a sprite, a mesh or a text label to
your entities and the renderer takes care of the rest. Chapter 18 opens that box.

The key insight for non-game work: **visualization is just more components and
more systems.** The simulation does not know or care whether anybody is looking at
it. You will see this concretely at the end of this chapter, where the same
simulation runs first headless and then with a window.

## ECS from first principles

If you come from object-oriented programming, the Entity Component System pattern can
feel backwards at first. It is worth understanding *why* it is designed this way,
because every other Bevy feature builds on it.

### The trouble with class hierarchies

Suppose you model a production line with classes. You start with a `Machine` base
class, then derive `Press`, `Oven` and `Conveyor`. Then the plant adds a vibration
sensor to some presses and some conveyors, but not to ovens. Where does the vibration
logic go? Into `Machine`, where most subclasses ignore it? Into a mix-in or interface,
duplicated across two branches? Next, ovens and some presses get a heater with a
thermostat. A few months later, a new machine is both an oven and a conveyor.

Class hierarchies force you to decide *in advance* how capabilities are grouped, and
real systems rarely respect that decision. A second, less visible problem: behavior is
attached to objects (`machine.update()`). Each object updates itself, touching its own
fields and perhaps its neighbors' through pointers. That makes it very hard to know
what can safely run in parallel, and objects scattered across the heap are slow to
iterate.

### Entities, components and systems

The ECS answers both problems by pulling the three concerns apart:

- An **entity** is only an identity, a number. It has no data and no behavior of its
  own.
- A **component** is a small piece of plain data attached to an entity: a
  `Temperature`, a `Heater`, a `VibrationSensor`, a `Name`. What an entity *is* follows
  from which components it has. A "heated conveyor with a vibration sensor" is simply
  an entity with `Conveyor`, `Heater` and `VibrationSensor`. No new type is required.
- A **system** is a function that operates on *all* entities that have a given
  combination of components. The thermostat system processes everything with a
  `Temperature` and a `Heater`, whether it is an oven, a press or a room.

Capabilities become composable at runtime: add a `Heater` component to an entity and
the thermostat system starts controlling it on the next tick; remove it and the entity
quietly stops being heated. Nothing else has to change.

### A database you can iterate at full speed

If you have worked with relational databases, much of the ECS will feel familiar.

| ECS concept | Relational analogy |
|---|---|
| World | an in-memory database |
| Entity | a row ID (primary key) |
| Component type | a column |
| Archetype | a table holding all entities with exactly the same set of components |
| Query | `SELECT temperature, heater WHERE has(temperature) AND has(heater)` |
| System | a stored procedure that runs on every tick |
| Resource | a single-row configuration table |
| Commands | writes queued in a transaction, applied at a commit point |
| Change detection | an `updated_at` column, maintained automatically |

The analogy goes deeper than vocabulary. Bevy groups entities that have exactly the
same set of components into an **archetype**, and stores each archetype's components
column by column in contiguous arrays, much like a column-oriented database.

![The rooms of this chapter's example, stored as two archetype tables (entity IDs are illustrative). A query visits every table whose columns match it; entities without a Heater show up with Heater = None.](../images/ch01-ecs-tables.svg)

There are differences, of course. There is no SQL: queries are Rust types checked
by the compiler. Everything is in memory. The layout is tuned for one thing above
all, *iterating over many rows very quickly*. Walking down a contiguous array of
`Temperature` values is about the friendliest thing you can ask of a modern CPU's
caches. Chapter 2 explains archetypes in detail, and Chapter 12 measures what they
buy you.

### Why this makes parallelism safe

Because a system declares its data access in its signature, Bevy knows before running
anything which systems might conflict. A system that reads `Temperature` and writes
`Heater` cannot run at the same time as one that writes `Temperature`. It can run at
the same time as a system that only touches `Position`. Bevy's scheduler uses this
information to run non-conflicting systems in parallel on all cores.

The borrow checker then guarantees the rest: inside a system you hold ordinary Rust
references, so data races are impossible by construction. You write sequential code
and get parallelism for free, as long as you let systems declare precisely what they
need. Chapter 6 shows how the scheduler makes these decisions and how you can
control them.

## A map of Bevy 0.20

You normally depend on a single crate, `bevy`, and import most things through
`use bevy::prelude::*`. Internally, `bevy` re-exports several dozen smaller crates.
You do not need to know them all, but knowing roughly what lives where makes error
messages and documentation much easier to navigate.

| Area | Main crates | Used in |
|---|---|---|
| Core | `bevy_ecs`, `bevy_app`, `bevy_tasks`, `bevy_reflect`, `bevy_platform` | everywhere |
| Time and state | `bevy_time`, `bevy_state` | Ch. 9, 10 |
| Math | `bevy_math`, `bevy_shape`, `bevy_curve`, `bevy_color` | Part III |
| Data | `bevy_asset`, `bevy_scene` (BSN), `bevy_world_serialization`, `bevy_settings` | Ch. 15, 16, 26 |
| Windows and input | `bevy_window`, `bevy_winit`, `bevy_input`, `bevy_picking`, `bevy_clipboard` | Ch. 22, 26 |
| Rendering | `bevy_render`, `bevy_camera`, `bevy_mesh`, `bevy_pbr`, `bevy_sprite`, `bevy_gizmos`, `bevy_text` | Ch. 18–20, 24, 25 |
| UI | `bevy_ui`, `bevy_ui_widgets`, `bevy_feathers` | Ch. 21 |
| Tooling | `bevy_log`, `bevy_diagnostic`, `bevy_dev_tools`, `bevy_remote`, `bevy_camera_controller` | Ch. 14, 17, 20 |

> [!NOTE]
> **Changed in 0.20:** geometric primitives such as `Circle` and `Cuboid` moved from
> `bevy_math` into the new `bevy_shape` crate. Curves moved into `bevy_curve`.
> Extraction (the copying of data into the render world) moved into `bevy_extract`.
> **Changed in 0.19:** scene serialization, formerly `DynamicScene` in `bevy_scene`,
> moved to `bevy_world_serialization`, while `bevy_scene` became the home of the BSN
> scene system. If you import everything through `bevy::prelude::*`, most of this is
> invisible.

Which crates end up in your program is controlled by Cargo features. By default,
`bevy` enables a full 2D, 3D, UI and audio stack. The course workspace adds a few
optional extras (developer tools, the remote protocol, the built-in pan/orbit camera
and the Feathers widgets). Chapter 28 and Appendix D show how to build much smaller
binaries, for example for a headless server.

## Your first Bevy program: a headless simulation

Time to write code. The first program simulates three rooms of a small building on a
cold day: an office and a lab with heaters controlled by thermostats, and a corridor
without heating. It prints a table of temperatures and stops after one simulated
hour. There is no window, and the program would run just as well on a server
without a GPU.

The complete program is in `code/examples/examples/ch01_hello_headless.rs`. Run it
from the `code/` directory:

```sh
cargo run --example ch01_hello_headless
```

### Components: plain data

First, the data. Each room will be an entity, and we describe it with components:

```rust
/// The air temperature of a room, in degrees Celsius.
#[derive(Component)]
struct Temperature(f32);

/// How quickly a room loses heat to the outside (fraction of the temperature
/// difference lost per minute).
#[derive(Component)]
struct Insulation {
    loss_per_minute: f32,
}

/// A heater that a thermostat switches on and off.
#[derive(Component)]
struct Heater {
    on: bool,
    gain_per_minute: f32, // degrees per minute when running
}
```

A component is any Rust type that derives `Component`. There is nothing else to
implement: no constructor, no update method, no trait objects. Some components carry
a single value (`Temperature` is a "newtype" around an `f32`), others carry several
fields. Notice that nothing says "room": a room will be an entity that happens to have
a temperature and an insulation value, and perhaps a heater.

### Resources: global data

Some data is not attached to any particular entity. The outdoor temperature is shared
by all rooms, and the simulation clock is global. That kind of data goes into
**resources**:

```rust
/// Global data: the outdoor temperature shared by all rooms.
#[derive(Resource)]
struct Outdoor {
    temperature: f32,
}

/// Global data: simulated time since the start.
#[derive(Resource, Default)]
struct SimClock {
    minutes: u32,
}
```

A resource is a type that derives `Resource`. There is at most one value of each
resource type in the World, a bit like a typed global variable, but owned by the World
and accessed through the same mechanism as everything else. Chapter 5 covers
resources in depth.

### The App

Now the program's entry point:

```rust
fn main() {
    App::new()
        // The bare minimum: task pools, time and a loop that calls our systems.
        .add_plugins(MinimalPlugins)
        .insert_resource(Outdoor { temperature: 4.0 })
        .init_resource::<SimClock>()
        // Startup systems run once, before the first tick.
        .add_systems(Startup, (spawn_rooms, print_header).chain())
        // Update systems run on every tick, here in a fixed order.
        .add_systems(
            Update,
            (
                thermostat,
                heat_flow,
                advance_clock,
                report,
                stop_after_one_hour,
            )
                .chain(),
        )
        .run();
}
```

Read it top to bottom; it is a description of the application:

- `App::new()` creates an empty application with an empty World.
- `add_plugins(MinimalPlugins)` adds the bare minimum for a headless program: task
  pools for parallelism, time keeping, a frame counter, and a *schedule runner* that
  calls `app.update()` in a loop. With no window, something has to drive the loop,
  and this is it. (By default it loops as fast as possible; Chapter 4 shows how to
  slow it down or run it once.)
- `insert_resource` and `init_resource` put our two resources into the World.
  `init_resource` uses the type's `Default` implementation.
- `add_systems(Startup, ...)` registers systems that run once, before the first
  update. `.chain()` says "run them in this order".
- `add_systems(Update, ...)` registers the systems that run on every update, again
  in a fixed order.
- `run()` hands control to the runner, which only returns when the application asks
  to exit.

There is no `loop`, and no code calls `thermostat` or `heat_flow` directly. You
describe *what* exists and *which* functions should run *when*. Bevy does the calling.

### Spawning entities

The first startup system creates the rooms:

```rust
fn spawn_rooms(mut commands: Commands) {
    // An entity is just an ID; what it *is* follows from its components.
    commands.spawn((
        Name::new("Office"),
        Temperature(16.0),
        Insulation {
            loss_per_minute: 0.010,
        },
        Heater {
            on: false,
            gain_per_minute: 0.45,
        },
    ));
    commands.spawn((
        Name::new("Lab"),
        Temperature(19.5),
        Insulation {
            loss_per_minute: 0.020,
        },
        Heater {
            on: false,
            gain_per_minute: 0.60,
        },
    ));
    // The corridor has no heater at all: it simply has no `Heater` component.
    commands.spawn((
        Name::new("Corridor"),
        Temperature(15.0),
        Insulation {
            loss_per_minute: 0.015,
        },
    ));
}
```

`Commands` is a system parameter that lets a system queue changes to the World, such
as spawning entities. `commands.spawn(...)` takes a tuple of components and creates
one entity with all of them attached. `Name` is a component that Bevy provides for
human-readable labels.

The corridor has no `Heater` component, and that is the whole difference between a
heated and an unheated room. There is no `is_heated: bool` field and no subclass.
(Why "queue" changes instead of applying them immediately? Because systems may run in
parallel, a spawn that happened in the middle of other systems' work would be unsafe.
Chapter 5 explains when queued commands are applied.)

### Systems: plain functions

The thermostat is a system:

```rust
/// Switch heaters with a little hysteresis: on below 20 C, off above 21 C.
fn thermostat(mut rooms: Query<(&Temperature, &mut Heater)>) {
    for (temperature, mut heater) in &mut rooms {
        if temperature.0 < 20.0 {
            heater.on = true;
        } else if temperature.0 > 21.0 {
            heater.on = false;
        }
    }
}
```

The single parameter, `Query<(&Temperature, &mut Heater)>`, is a request: "give me
every entity that has *both* a `Temperature` and a `Heater`; I will read the
temperature and modify the heater." Iterating over `&mut rooms` yields one tuple per
matching entity. The corridor has no `Heater`, so it is simply not part of this query.

The heat-flow system applies Newton's law of cooling: each minute, a room loses a
fraction of the difference between its temperature and the outdoor temperature, and
gains heat if its heater is on:

```rust
/// Newton's law of cooling plus the heater's contribution, integrated with a
/// simple explicit Euler step of one tick.
fn heat_flow(
    outdoor: Res<Outdoor>,
    mut rooms: Query<(&mut Temperature, &Insulation, Option<&Heater>)>,
) {
    let dt = MINUTES_PER_TICK as f32;
    for (mut temperature, insulation, heater) in &mut rooms {
        let loss = insulation.loss_per_minute * (temperature.0 - outdoor.temperature);
        let gain = match heater {
            Some(heater) if heater.on => heater.gain_per_minute,
            _ => 0.0,
        };
        temperature.0 += (gain - loss) * dt;
    }
}
```

Two new things appear here:

- `Res<Outdoor>` gives read-only access to a resource. (`ResMut<T>` would give
  mutable access.)
- `Option<&Heater>` in a query means "the `Heater` if the entity has one, `None`
  otherwise". This query therefore matches *all* rooms, heated or not. Compare it
  with the thermostat's `&mut Heater`, which *requires* the component.

The update is a single explicit Euler step: the new temperature is the old one plus
the rate of change times the time step. Chapter 9 discusses time steps and numerical
integration properly.

The report system shows another common pattern: collect query results, then process
them like any Rust data:

```rust
fn report(clock: Res<SimClock>, rooms: Query<(&Name, &Temperature, Option<&Heater>)>) {
    // Query iteration order is an implementation detail: sort for a stable table.
    let mut rows: Vec<_> = rooms.iter().collect();
    rows.sort_by_key(|(name, _, _)| name.as_str().to_owned());

    let mut line = format!("{:02}:{:02}  ", clock.minutes / 60, clock.minutes % 60);
    for (_name, temperature, heater) in rows {
        let status = match heater {
            Some(h) if h.on => "heating",
            Some(_) => "idle",
            None => "-",
        };
        line.push_str(&format!("| {:5.1} C {:<8}", temperature.0, status));
    }
    println!("{line}");
}
```

The order in which a query visits entities is an implementation detail; it depends
on how the data is laid out in the archetype tables. When order matters to you, as it
does for a printed table, sort explicitly.

### Stopping the application

Finally, a headless application has to decide when it is done:

```rust
fn stop_after_one_hour(clock: Res<SimClock>, mut exit: MessageWriter<AppExit>) {
    if clock.minutes >= 60 {
        exit.write(AppExit::Success);
    }
}
```

`AppExit` is a *message*, a value that systems can send and other systems can read.
The runner checks for `AppExit` after each update and stops the loop when it finds
one. Messages are the subject of Chapter 7. For now, `MessageWriter<AppExit>` is "the
way to say: please stop".

### Running it

```text
time   | Corridor        | Lab             | Office
00:05  |  14.2 C -       |  21.0 C heating |  17.6 C heating
00:10  |  13.4 C -       |  22.3 C heating |  19.2 C heating
00:15  |  12.7 C -       |  20.4 C idle    |  20.7 C heating
00:20  |  12.1 C -       |  18.8 C idle    |  22.1 C heating
00:25  |  11.4 C -       |  20.3 C heating |  21.2 C idle
00:30  |  10.9 C -       |  21.7 C heating |  20.4 C idle
00:35  |  10.4 C -       |  19.9 C idle    |  19.5 C idle
00:40  |   9.9 C -       |  21.3 C heating |  21.0 C heating
00:45  |   9.5 C -       |  19.6 C idle    |  20.2 C idle
00:50  |   9.0 C -       |  21.0 C heating |  19.4 C idle
00:55  |   8.7 C -       |  19.3 C idle    |  20.8 C heating
01:00  |   8.3 C -       |  20.8 C heating |  22.2 C heating
```

The unheated corridor cools steadily toward the outdoor temperature. The two heated
rooms oscillate around the thermostat's band, overshooting a little because the
thermostat only looks at the temperature every five simulated minutes. That is a
real property of sampled control systems, and a hint that time steps matter.

The whole simulated hour takes a few milliseconds of real time. The schedule runner
does not wait between updates, and nothing in this program refers to wall-clock
time. Simulated time is just a number in a resource. Faster-than-real-time
simulation is the natural state of a headless Bevy program.

## Adding a window

Now let's look at the same rooms. The second program,
`code/examples/examples/ch01_hello_window.rs`, keeps the simulation and adds a window
in which each room is a rectangle colored by its temperature, with a label:

```sh
cargo run --example ch01_hello_window
```

![The windowed version of the room simulation after 25 simulated minutes: heated rooms are orange, the unheated corridor has cooled to blue.](../images/screens/ch01_hello_window.png)

Here is its `main` function:

```rust
fn main() {
    App::new()
        // DefaultPlugins = MinimalPlugins minus the runner + window, renderer, UI, ...
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: "Chapter 1 - Rooms and thermostats".into(),
                ..default()
            }),
            ..default()
        }))
        .insert_resource(ClearColor(Color::srgb(0.08, 0.09, 0.11)))
        .insert_resource(Outdoor { temperature: 4.0 })
        .init_resource::<SimClock>()
        .add_systems(
            Startup,
            (load_font, spawn_rooms, spawn_camera_and_clock).chain(),
        )
        // The simulation: the same logic as the headless version.
        .add_systems(Update, (advance_clock, thermostat, heat_flow).chain())
        // The visualization: extra systems that only *read* the simulation data.
        .add_systems(
            Update,
            (color_rooms, update_labels, update_clock).after(heat_flow),
        )
        .run();
}
```

The differences from the headless version are small:

- `DefaultPlugins` replaces `MinimalPlugins`. It contains everything in
  `MinimalPlugins` except the schedule runner, plus windowing, input, the renderer,
  text, UI, assets and more. The `.set(WindowPlugin { ... })` part configures one of
  those plugins, here to give the window a title. Chapter 4 explains plugin
  configuration.
- The schedule runner is gone. With a window, the operating system's event loop
  drives the application, so updates happen once per displayed frame.
- There is a second group of systems, the visualization, ordered `.after(heat_flow)`
  so that it always shows the latest simulation state.

The simulation systems are the same as before. The only change is that time now
comes from the `Time` resource, so the simulation advances with real time (sped up
by a constant factor) instead of a fixed five minutes per update:

```rust
fn advance_clock(time: Res<Time>, mut clock: ResMut<SimClock>) {
    clock.minutes += time.delta_secs() * SIM_MINUTES_PER_SECOND;
}

fn thermostat(mut rooms: Query<(&Temperature, &mut Heater)>) {
    for (temperature, mut heater) in &mut rooms {
        if temperature.0 < 20.0 {
            heater.on = true;
        } else if temperature.0 > 21.0 {
            heater.on = false;
        }
    }
}

fn heat_flow(
    time: Res<Time>,
    outdoor: Res<Outdoor>,
    mut rooms: Query<(&mut Temperature, &Insulation, Option<&Heater>)>,
) {
    // Simulated minutes elapsed during this frame.
    let dt = time.delta_secs() * SIM_MINUTES_PER_SECOND;
    for (mut temperature, insulation, heater) in &mut rooms {
        let loss = insulation.loss_per_minute * (temperature.0 - outdoor.temperature);
        let gain = match heater {
            Some(heater) if heater.on => heater.gain_per_minute,
            _ => 0.0,
        };
        temperature.0 += (gain - loss) * dt;
    }
}
```

The rooms get a few extra *visual* components when they are spawned:

```rust
fn spawn_rooms(mut commands: Commands, font: Res<UiFont>) {
    let rooms = [
        ("Office", 16.0, 0.010, Some(0.45), -320.0),
        ("Lab", 19.5, 0.020, Some(0.60), 0.0),
        ("Corridor", 15.0, 0.015, None, 320.0),
    ];
    for (name, temperature, loss, heater, x) in rooms {
        let mut room = commands.spawn((
            Name::new(name),
            Temperature(temperature),
            Insulation {
                loss_per_minute: loss,
            },
            // Visual components: a colored rectangle at a position on screen.
            Sprite::from_color(Color::WHITE, Vec2::new(280.0, 220.0)),
            Transform::from_xyz(x, 0.0, 0.0),
            // A child entity holds the text label; children move with their parent.
            children![(
                RoomLabel,
                Text2d::new(""),
                TextLayout::justify(Justify::Center),
                TextFont {
                    font: FontSource::Handle(font.0.clone()),
                    font_size: FontSize::Px(26.0),
                    ..default()
                },
                TextColor(Color::srgb(0.05, 0.05, 0.08)),
                Transform::from_xyz(0.0, 0.0, 1.0),
            )],
        ));
        if let Some(gain) = heater {
            room.insert(Heater {
                on: false,
                gain_per_minute: gain,
            });
        }
    }
}
```

`Sprite::from_color` makes the entity draw as a colored rectangle, and `Transform`
places it in the 2D world. `children![...]` spawns a second entity, a text label,
as a *child* of the room, so that it moves with its parent. Chapter 8 covers
hierarchies, and Chapter 18 covers sprites, transforms and text in detail. Note
that the visual components sit on the *same entities* as the simulation components.
An entity is not "a model object" or "a view object"; it is whatever its components
say it is.

Finally, the visualization systems only *read* the simulation data and write to
visual components:

```rust
/// Map 14 C (cold, blue) .. 22 C (warm, orange) onto the rectangle's color.
fn color_rooms(mut rooms: Query<(&Temperature, &mut Sprite)>) {
    let cold = Color::srgb(0.35, 0.55, 0.95);
    let warm = Color::srgb(0.98, 0.55, 0.25);
    for (temperature, mut sprite) in &mut rooms {
        let t = ((temperature.0 - 14.0) / 8.0).clamp(0.0, 1.0);
        sprite.color = cold.mix(&warm, t);
    }
}

/// Rewrite each label from its parent room's components.
fn update_labels(
    rooms: Query<(&Name, &Temperature, Option<&Heater>, &Children)>,
    mut labels: Query<&mut Text2d, With<RoomLabel>>,
) {
    for (name, temperature, heater, children) in &rooms {
        let status = match heater {
            Some(h) if h.on => "heating",
            Some(_) => "idle",
            None => "no heater",
        };
        for child in children.iter() {
            if let Ok(mut text) = labels.get_mut(child) {
                text.0 = format!("{name}\n{:.1} °C\n{status}", temperature.0);
            }
        }
    }
}

fn update_clock(clock: Res<SimClock>, mut text: Single<&mut Text, With<ClockText>>) {
    let minutes = clock.minutes as u32;
    text.0 = format!(
        "Simulated time {:02}:{:02}   (outdoor 4.0 °C)",
        minutes / 60,
        minutes % 60
    );
}
```

`color_rooms` maps temperature to a color with `Color::mix`. `update_labels` walks
from each room to its child label entity and rewrites the text. `update_clock` uses
`Single<...>`, a parameter for "exactly one entity matches this query", to update the
on-screen clock.

This separation is the pattern you will use again and again in this course: a
simulation that knows nothing about rendering, plus a visualization layer of extra
components and read-only systems. Later chapters turn it into separate plugins, and
the capstone in Chapter 27 turns it into separate crates, so that the same core can
run in a test, in a headless batch job and in an interactive 3D application.

> [!NOTE]
> Bevy's built-in default font only covers ASCII characters, so `°C` would render as
> an empty box. The windowed example therefore loads a font that ships with the course
> (`code/examples/assets/fonts/MonaSans-VariableFont.ttf`) and uses it for all text.
> The headless version prints to the terminal, which has no such limitation.

## Running the course examples

All programs in this volume live in its Cargo workspace, under `code/` in the
volume's directory (`volume-1/` in the course repository):

- `code/examples/examples/chNN_name.rs`: single-file examples, run with
  `cargo run --example chNN_name`;
- `code/crates/...`: larger programs split into several crates, run with
  `cargo run -p <crate>` (the chapter tells you the exact command).

A few practical notes:

- **The first build is slow.** Cargo compiles Bevy and its dependencies once, which
  takes a few minutes. After that, rebuilding an example takes seconds.
- **The workspace optimizes dependencies even in debug builds.** `code/Cargo.toml`
  sets `opt-level = 1` for the course code and `opt-level = 3` for all dependencies,
  including Bevy. Unoptimized Bevy is very slow at runtime; this setting keeps your
  own code quick to compile while the engine runs at full speed. Appendix A explains
  this and other build-time tricks.
- **Windowed examples run until you close the window.** Headless examples stop by
  themselves.
- **Assets** (fonts, data files, shaders) live in `code/examples/assets/`. When you
  run through Cargo, Bevy finds them automatically.

## Reading Bevy's compiler errors

Bevy relies heavily on Rust's trait system to turn functions into systems, and when
something does not fit, the compiler errors can be intimidating. The most common
one for newcomers looks like this. Here a system tried to take a component directly
instead of through a query:

```rust
// Wrong: a system cannot take a component directly.
fn warm_up(temperature: &mut Temperature) {
    temperature.0 += 1.0;
}
```

```text
error[E0277]: `for<'a> fn(&'a mut Temperature) {warm_up}` does not describe a valid
system configuration
   --> src/main.rs:12:36
    |
 12 |     App::new().add_systems(Update, warm_up).run();
    |                -----------         ^^^^^^^ invalid system configuration
    |
    = help: the trait `IntoSystem<(), (), _>` is not implemented for fn item
      `for<'a> fn(&'a mut Temperature) {warm_up}`
help: the following other types implement trait `IntoSystem<In, Out, Marker>`
...
```

The first line is the useful one: "does not describe a valid system configuration".
It almost always means that **one of the function's parameters is not a valid system
parameter**. Check each parameter in turn. Data from entities comes through
`Query<...>`, global data through `Res<T>`/`ResMut<T>`, structural changes through
`Commands`. You will meet the full list of system parameters in Chapter 3. The long
list of "other types that implement the trait" that follows can be ignored.

Two other errors you will likely see early on:

- *the trait `Component` is not implemented for `X`*: you forgot
  `#[derive(Component)]` (or `#[derive(Resource)]` for a resource).
- A **runtime** panic when a system's queries conflict, for example two queries that
  both access `&mut Temperature`. Bevy detects this when the system is first
  initialized and explains which parameters conflict. Chapter 3 explains why this
  is forbidden and how to fix it.

## Summary

- Bevy is a data-driven engine *and* application framework. Its ECS, scheduler,
  renderer, UI, assets, reflection and remote protocol are as useful for
  simulations, visualizations and tools as they are for games.
- Use Bevy when your problem has many pieces of state changing over time that you
  want to compute, see and interact with. Avoid it for form-heavy business apps, when
  you need a native look, or when you cannot afford regular API migrations.
- All data lives in the **World**: entities (IDs) with components (plain data), plus
  resources (global data).
- All logic lives in **systems**: ordinary functions whose parameters declare exactly
  what data they access.
- **Schedules** decide when systems run; the **App** and its **runner** drive the
  loop; **plugins** package everything; an optional **render world** draws the
  results.
- The ECS stores components in column-oriented archetype tables. This makes
  iteration fast and lets Bevy run non-conflicting systems in parallel safely.
- Visualization is just more components and more systems. Keep simulation and
  presentation separate and the same model runs headless or windowed.

## Exercises

1. **A fourth room.** Add a "Server room" with excellent insulation, a strong
   heater, and a thermostat band of 18–19 °C instead of 20–21 °C.
   *Hint:* make the thermostat thresholds a component (`ThermostatBand { on, off }`)
   instead of constants, and give every heated room one.
2. **Weather.** Make the outdoor temperature drop by 0.1 °C every simulated minute in
   the headless example. Which room's heater cannot keep up first?
   *Hint:* add a system that changes `ResMut<Outdoor>` and run it before `heat_flow`.
3. **Energy meter.** Track how many minutes each heater has been on, and print the
   total at the end of the run.
   *Hint:* add a field to `Heater`, or a separate `EnergyMeter` component that you
   only add to heated rooms. Which feels more "ECS"?
4. **Smaller steps.** Change `MINUTES_PER_TICK` to 1 and run for the same simulated
   hour. How does the overshoot change, and why?
   *Hint:* the thermostat samples the temperature once per tick.
5. **Pause.** In the windowed example, stop the simulation while the space bar is
   held down.
   *Hint:* a system can take `Res<ButtonInput<KeyCode>>` and check
   `pressed(KeyCode::Space)`. Chapter 9 shows Bevy's built-in way to pause time.
