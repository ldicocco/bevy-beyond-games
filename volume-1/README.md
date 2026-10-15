# Bevy Beyond Games, Volume 1: Foundations

The first volume of [*Bevy Beyond Games*](../README.md) teaches Bevy itself, for
programmers who want to use it for something other than games. It starts from the
ECS and the app, goes through headless and data-centric applications, rendering,
user interfaces and interactive tools, and ends with a production-line digital twin
that ties everything together. It uses almost nothing but Bevy: where an application
needs more, the volume builds a small version by hand, and Volumes 2 and 3 take up
the crates that do the job in full.

- **Read the whole volume:** [`book/Bevy-Beyond-Games-Volume-1.pdf`](book/Bevy-Beyond-Games-Volume-1.pdf)
- **Read chapter by chapter:** every chapter as Markdown, code included, in [`book/chapters/`](book/chapters/)
- **Run the code:** everything is in the Cargo workspace in [`code/`](code/)

## Contents

<!-- toc:start -->
[Preface](book/chapters/00-preface.md)


**Part I — Thinking in Bevy**

| | Chapter |
|---|---|
| 1 | [Bevy Beyond Games](book/chapters/01-bevy-beyond-games.md) |
| 2 | [The World: Entities, Components and Archetypes](book/chapters/02-world-entities-components.md) |
| 3 | [Systems and Queries](book/chapters/03-systems-and-queries.md) |
| 4 | [The App: Plugins, Schedules and the Main Loop](book/chapters/04-app-plugins-schedules.md) |
| 5 | [Resources, Commands and Change Detection](book/chapters/05-resources-commands-change-detection.md) |
| 6 | [Ordering, System Sets and Run Conditions](book/chapters/06-ordering-sets-run-conditions.md) |
| 7 | [Messages, Events and Observers](book/chapters/07-messages-events-observers.md) |
| 8 | [Relationships, Hierarchies and Hooks](book/chapters/08-relationships-hierarchies.md) |
| 9 | [Time, Timers and the Fixed Timestep](book/chapters/09-time-and-fixed-timestep.md) |
| 10 | [States: Modeling Application Modes](book/chapters/10-states.md) |

**Part II — Headless and Data-Centric Applications**

| | Chapter |
|---|---|
| 11 | [Headless Simulations and Batch Experiments](book/chapters/11-headless-simulation.md) |
| 12 | [Performance: Data-Oriented Design and Parallelism](book/chapters/12-performance-parallelism.md) |
| 13 | [Async Tasks and the Outside World](book/chapters/13-async-and-io.md) |
| 14 | [Errors, Testing and Debugging](book/chapters/14-errors-testing-debugging.md) |
| 15 | [Reflection, Serialization and BSN Scenes](book/chapters/15-reflection-serialization-bsn.md) |
| 16 | [Assets: Data Files as First-Class Citizens](book/chapters/16-assets-data-files.md) |
| 17 | [The Bevy Remote Protocol](book/chapters/17-remote-protocol.md) |

**Part III — Visualization and Interactive Tools**

| | Chapter |
|---|---|
| 18 | [Rendering Fundamentals](book/chapters/18-rendering-fundamentals.md) |
| 19 | [Gizmos: Immediate-Mode Plots and Instruments](book/chapters/19-gizmos-plots.md) |
| 20 | [Procedural Meshes and Scientific Visualization](book/chapters/20-procedural-meshes-sciviz.md) |
| 21 | [User Interfaces with bevy_ui](book/chapters/21-bevy-ui.md) |
| 22 | [Picking and Direct Manipulation: A Node Editor](book/chapters/22-picking-node-editor.md) |
| 23 | [Immediate-Mode UI with bevy_egui](book/chapters/23-bevy-egui.md) |
| 24 | [Offscreen Rendering, Screenshots and Image Export](book/chapters/24-offscreen-export.md) |
| 25 | [Custom Shaders and GPU Compute](book/chapters/25-shaders-gpu-compute.md) |
| 26 | [Desktop Applications](book/chapters/26-desktop-applications.md) |

**Part IV — Putting It All Together**

| | Chapter |
|---|---|
| 27 | [Capstone: A Production-Line Digital Twin](book/chapters/27-capstone-digital-twin.md) |
| 28 | [Shipping: Features, Build Times, WebAssembly and bevy_ecs Alone](book/chapters/28-shipping.md) |

**Appendices**

| | Chapter |
|---|---|
| A | [Setting Up Your Environment](book/chapters/A-setup.md) |
| B | [Bevy 0.20 Cheat Sheet](book/chapters/B-cheat-sheet.md) |
| C | [Reading Older Bevy Code](book/chapters/C-migration.md) |
| D | [Cargo Features for Application Builds](book/chapters/D-cargo-features.md) |
| E | [The Ecosystem for Non-Game Applications](book/chapters/E-ecosystem.md) |
| F | [Glossary](book/chapters/F-glossary.md) |
| G | [Further Reading](book/chapters/G-further-reading.md) |
<!-- toc:end -->

## Running the examples

Run Cargo from this volume's workspace; Appendix A lists what you need installed.

```sh
cd volume-1/code
cargo run --example ch01_hello_headless      # single-file examples: chNN_*.rs
cargo run --example ch19_oscilloscope
cargo run -p twin-app --bin twin-app         # larger programs live in code/crates/
cargo test -p twin-core
```

The first build compiles Bevy and takes a few minutes; later builds take seconds.
Headless examples exit by themselves; windowed examples run until you close them.
To rebuild the book or verify every program, see the
[top-level README](../README.md#rebuilding-the-books).
