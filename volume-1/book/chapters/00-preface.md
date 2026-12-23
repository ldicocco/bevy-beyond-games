# Preface

Bevy describes itself as "a refreshingly simple data-driven game engine and app
framework". Most people only ever read the first half of that sentence. Search for
Bevy tutorials and you will find platformers, space shooters and tower-defense
games. This course is about the second half.

Underneath the games, Bevy is a carefully engineered runtime for programs that
manage *many pieces of state that change over time*. Bevy gives you:

- an in-memory data model that scales to millions of objects;
- a scheduler that runs your logic on every CPU core without data races;
- a modern GPU renderer;
- a UI toolkit, input handling and asset loading;
- reflection, serialization and a remote-control protocol.

All of it is written in Rust, and all of it is open source. Those capabilities are
exactly what you need for simulations, digital twins, scientific and engineering
visualization, robotics viewers, interactive editors and data-processing services.
Games are just the most visible customers.

*Bevy Beyond Games* teaches Bevy from the ground up with those applications in
mind, in three volumes. This is the first, *Foundations*: it teaches Bevy itself. You
will not find a single player character in it. You will find thermostats, power
grids, epidemics, production lines, oscilloscopes, vector fields, heat equations,
node editors and a complete digital twin.

## Who this course is for

The course is written for programmers who:

- are comfortable with Rust: ownership and borrowing, traits and generics, closures,
  iterators, `Result`-based error handling and Cargo. You do not need to be an expert,
  but the course does not teach the language. If Rust is new to you, read *The Rust
  Programming Language* first.
- have little or no experience with Bevy, with the Entity Component System (ECS)
  pattern, or with graphics programming. Everything Bevy-specific is explained from
  first principles.
- want to *understand* the framework rather than copy snippets: why it is designed
  the way it is, what happens under the hood, and how to reason about it when
  something does not behave as expected.
- care about applications rather than games: simulation, visualization, tools,
  monitoring and automation.

If you already have a Bevy project but feel you only half understand how it works,
this course is for you too. Part I in particular is designed to replace a collection
of half-understood idioms with a coherent mental model.

## Three volumes

The course has three volumes, and each one builds on the ones before it.

- **Volume 1, *Foundations*** (this volume) teaches Bevy itself, and uses almost
  nothing but Bevy, on purpose. Where an application needs a random stream per
  agent, an inspector, a node editor or a bridge to async I/O, this volume builds a
  small version by hand, so that you see how it works.
- **Volume 2, *Simulation, Physics and Devices*** starts where this volume built
  something by hand and uses the crates that do the job in full: configuration files
  and loading flows, random streams, saved scenarios, scripting, tokio. It adds
  physics with Avian, and real sensors and actuators: industrial protocols, ESP32
  microcontrollers, Raspberry Pi boards, recordings and robots. Its capstone is
  version 2 of this volume's digital twin, which a real controller can drive.
- **Volume 3, *Engineering Tools and Visualization*** turns that twin into an
  engineering tool: inspectors and a docked workbench, node graphs, input actions,
  engineering geometry, vector graphics, large worlds, GPU particles, realistic views
  with path-traced stills, reality capture and several users at once.

This volume stands on its own: nothing in it depends on the other two. Where a
chapter stops at the edge of the engine, it tells you where a later volume
continues.

## What you will build

Every chapter is organized around runnable programs. In this volume, they include:

- headless simulations that run thousands of times faster than real time: an oven
  with a PI controller, an agent-based epidemic model with parameter sweeps, a
  warehouse, a power grid with failure propagation;
- data-processing services: a TCP telemetry ingestor, background statistics jobs,
  hot-reloadable configuration, and an application you can inspect and control over
  HTTP with the Bevy Remote Protocol;
- visualizations: 2D and 3D charts, a live multi-channel oscilloscope, a 3D vector
  field, an animated heat-equation surface, the Lorenz attractor, and GPU-computed
  reaction-diffusion patterns;
- interactive tools: a production-line dashboard, a dataflow node editor with drag
  and drop, an egui inspector, and a desktop CSV viewer with drag-and-drop file
  loading and persistent settings;
- offscreen pipelines that render figures straight to PNG files without opening a
  window;
- a capstone **digital twin of a production line**, split into a pure simulation core,
  a 3D visualization with a dashboard, and a headless server, ready to be tested,
  fast-forwarded and remote-controlled.

## How this volume is organized

**Part I — Thinking in Bevy** (Chapters 1–10) builds the foundation: what Bevy is,
then the ECS data model (the World, entities, components), systems and queries, the
App with its plugins and schedules, resources and commands, change detection, system
ordering, messages, events and observers, relationships and hierarchies, time and the
fixed timestep, and state machines. Most examples in Part I are headless, so you
can focus on the model without any graphics.

**Part II — Headless and data-centric applications** (Chapters 11–17) uses that
foundation for programs without a window: batch simulations and parameter studies,
performance and parallelism, async tasks and I/O, error handling, testing and
debugging, reflection and serialization (including Bevy's new BSN scene notation),
assets, and the Bevy Remote Protocol.

**Part III — Visualization and interactive tools** (Chapters 18–26) adds the
screen: rendering fundamentals, gizmo-based plots, procedural meshes for scientific
visualization, user interfaces with `bevy_ui` and with egui, picking and direct
manipulation, offscreen rendering and image export, custom shaders and GPU compute,
and the concerns of real desktop applications.

**Part IV — Putting it all together** (Chapters 27–28) builds the capstone digital
twin and then covers shipping: trimming features, build times, WebAssembly, and
using `bevy_ecs` on its own.

The **appendices** cover environment setup, a cheat sheet of the 0.20 API, a guide
to reading code written for older Bevy versions, Cargo features, the wider ecosystem,
a glossary and further reading.

Read Part I in order: each chapter builds on the previous ones. After that, Parts II
and III can be read selectively, although later chapters occasionally refer back.
Part IV assumes the whole volume, and Volumes 2 and 3 assume all of it.

Every chapter starts with a short list of what you will learn. It then explains the
concepts, walks through complete examples, discusses common pitfalls, and ends with
a summary and a few exercises with hints.

## Conventions

Code that you can run is always part of the course repository. When a listing comes
from a file, the text names the file the first time, for example
`code/examples/examples/ch01_hello_headless.rs` (paths are relative to this volume's
directory in the repository, as the next section explains). Excerpts are copied
verbatim from these files when the book is built, so the code you read is the code
that runs.

Commands you type in a terminal look like this:

```sh
cargo run --example ch01_hello_headless
```

Output of a program is shown in a plain block:

```text
time   | Corridor        | Lab             | Office
00:05  |  14.2 C -       |  21.0 C heating |  17.6 C heating
```

Throughout the text you will find a few kinds of highlighted notes:

> [!NOTE]
> Background information, or **Changed in 0.20:** remarks. Bevy evolves quickly,
> and code you find online is often written for an older version. These notes tell
> you what changed so that older material does not confuse you.

> [!TIP]
> A practical shortcut or a good habit.

> [!WARNING]
> A common mistake and how to avoid it.

## The code and how to run it

The course repository has one directory per volume, each with its own book and its
own Cargo workspace:

```text
bevy-beyond-games/
├── volume-1/          this volume
│   ├── book/          the chapters: Markdown sources, generated Markdown, the PDF
│   └── code/          a Cargo workspace with every program in this volume
│       ├── examples/  package with one runnable example per file (chNN_*.rs)
│       └── crates/    larger programs split into several crates (capstone, ...)
├── volume-2/          Volume 2: the same, with a crate per chapter, no examples/
├── volume-3/          Volume 3: the same, with a crate per chapter, no examples/
└── tools/             scripts that build the books and verify the examples
```

Paths in this volume, such as `code/examples/examples/ch01_hello_headless.rs`, are
relative to `volume-1/`, and all its commands are run from `volume-1/code/`. The
first build compiles Bevy itself and takes a few minutes; after that, rebuilding an
example takes seconds. Appendix A explains how to set up Rust and the platform
dependencies on macOS, Linux and Windows, and how to make builds faster.

Every program in this volume was compiled and run against **Bevy 0.20.1** with Rust
1.99 and 1.100 on macOS while the book was produced. Headless examples were run to completion
and their output was copied into the text. Windowed examples were run automatically
and the screenshots you see were captured from those runs.

## A note on versions

Bevy has not reached 1.0. A new minor version appears every few months, and each one
contains breaking changes, along with a detailed migration guide. This first edition
of the course targets **Bevy 0.20**, released on 8 October 2026, in all three
volumes. The concepts you learn here (the ECS model, schedules, messages and
observers, the render-world split) have been stable for several releases and will
outlast the details. The details will change. When you move to a newer version, the
official migration guides on <https://bevy.org> are the place to go. Appendix C
helps in the other direction: it explains the older idioms you will meet in blog
posts, videos and existing code.

## Acknowledgements

Bevy is the work of hundreds of contributors. The official examples that ship with
every release were an invaluable reference while writing this course. When you want
to see how a feature is meant to be used, they are the first place to look. The
release notes and migration guides written by the Bevy community made it possible to
target a version released only a day before this volume was written.
