# Bevy 0.20 Beyond Games

*Building Simulations, Visualizations and Tools with Rust's Data-Driven Engine*

by Luciano Di Cocco

[![CI](https://github.com/ldicocco/bevy-beyond-games/actions/workflows/ci.yml/badge.svg)](https://github.com/ldicocco/bevy-beyond-games/actions/workflows/ci.yml)

A complete, hands-on course on [Bevy](https://bevy.org) **0.20** for programmers who
want to use it for something other than games: simulation, scientific and data
visualization, digital twins, interactive tools and headless services. Concepts are
explained from first principles, and every chapter is built around programs that
compile and run.

- **Read the whole book:** [`book/Bevy-0.20-Beyond-Games.pdf`](book/Bevy-0.20-Beyond-Games.pdf)
- **Read chapter by chapter:** Markdown and PDF for every chapter in [`book/chapters/`](book/chapters/)
- **Run the code:** everything is in the Cargo workspace in [`code/`](code/)

## Contents

<!-- toc:start -->
[Preface](book/chapters/00-preface.md) ([PDF](book/chapters/00-preface.pdf))


**Part I — Thinking in Bevy**

| | Chapter | Markdown | PDF |
|---|---|---|---|
| 1 | Bevy Beyond Games | [md](book/chapters/01-bevy-beyond-games.md) | [pdf](book/chapters/01-bevy-beyond-games.pdf) |
| 2 | The World: Entities, Components and Archetypes | [md](book/chapters/02-world-entities-components.md) | [pdf](book/chapters/02-world-entities-components.pdf) |
| 3 | Systems and Queries | [md](book/chapters/03-systems-and-queries.md) | [pdf](book/chapters/03-systems-and-queries.pdf) |
| 4 | The App: Plugins, Schedules and the Main Loop | [md](book/chapters/04-app-plugins-schedules.md) | [pdf](book/chapters/04-app-plugins-schedules.pdf) |
| 5 | Resources, Commands and Change Detection | [md](book/chapters/05-resources-commands-change-detection.md) | [pdf](book/chapters/05-resources-commands-change-detection.pdf) |
| 6 | Ordering, System Sets and Run Conditions | [md](book/chapters/06-ordering-sets-run-conditions.md) | [pdf](book/chapters/06-ordering-sets-run-conditions.pdf) |
| 7 | Messages, Events and Observers | [md](book/chapters/07-messages-events-observers.md) | [pdf](book/chapters/07-messages-events-observers.pdf) |
| 8 | Relationships, Hierarchies and Hooks | [md](book/chapters/08-relationships-hierarchies.md) | [pdf](book/chapters/08-relationships-hierarchies.pdf) |
| 9 | Time, Timers and the Fixed Timestep | [md](book/chapters/09-time-and-fixed-timestep.md) | [pdf](book/chapters/09-time-and-fixed-timestep.pdf) |
| 10 | States: Modeling Application Modes | [md](book/chapters/10-states.md) | [pdf](book/chapters/10-states.pdf) |

**Part II — Headless and Data-Centric Applications**

| | Chapter | Markdown | PDF |
|---|---|---|---|
| 11 | Headless Simulations and Batch Experiments | [md](book/chapters/11-headless-simulation.md) | [pdf](book/chapters/11-headless-simulation.pdf) |
| 12 | Performance: Data-Oriented Design and Parallelism | [md](book/chapters/12-performance-parallelism.md) | [pdf](book/chapters/12-performance-parallelism.pdf) |
| 13 | Async Tasks and the Outside World | [md](book/chapters/13-async-and-io.md) | [pdf](book/chapters/13-async-and-io.pdf) |
| 14 | Errors, Testing and Debugging | [md](book/chapters/14-errors-testing-debugging.md) | [pdf](book/chapters/14-errors-testing-debugging.pdf) |
| 15 | Reflection, Serialization and BSN Scenes | [md](book/chapters/15-reflection-serialization-bsn.md) | [pdf](book/chapters/15-reflection-serialization-bsn.pdf) |
| 16 | Assets: Data Files as First-Class Citizens | [md](book/chapters/16-assets-data-files.md) | [pdf](book/chapters/16-assets-data-files.pdf) |
| 17 | The Bevy Remote Protocol | [md](book/chapters/17-remote-protocol.md) | [pdf](book/chapters/17-remote-protocol.pdf) |

**Part III — Visualization and Interactive Tools**

| | Chapter | Markdown | PDF |
|---|---|---|---|
| 18 | Rendering Fundamentals | [md](book/chapters/18-rendering-fundamentals.md) | [pdf](book/chapters/18-rendering-fundamentals.pdf) |
| 19 | Gizmos: Immediate-Mode Plots and Instruments | [md](book/chapters/19-gizmos-plots.md) | [pdf](book/chapters/19-gizmos-plots.pdf) |
| 20 | Procedural Meshes and Scientific Visualization | [md](book/chapters/20-procedural-meshes-sciviz.md) | [pdf](book/chapters/20-procedural-meshes-sciviz.pdf) |
| 21 | User Interfaces with bevy_ui | [md](book/chapters/21-bevy-ui.md) | [pdf](book/chapters/21-bevy-ui.pdf) |
| 22 | Picking and Direct Manipulation: A Node Editor | [md](book/chapters/22-picking-node-editor.md) | [pdf](book/chapters/22-picking-node-editor.pdf) |
| 23 | Immediate-Mode UI with bevy_egui | [md](book/chapters/23-bevy-egui.md) | [pdf](book/chapters/23-bevy-egui.pdf) |
| 24 | Offscreen Rendering, Screenshots and Image Export | [md](book/chapters/24-offscreen-export.md) | [pdf](book/chapters/24-offscreen-export.pdf) |
| 25 | Custom Shaders and GPU Compute | [md](book/chapters/25-shaders-gpu-compute.md) | [pdf](book/chapters/25-shaders-gpu-compute.pdf) |
| 26 | Desktop Applications | [md](book/chapters/26-desktop-applications.md) | [pdf](book/chapters/26-desktop-applications.pdf) |

**Part IV — Putting It All Together**

| | Chapter | Markdown | PDF |
|---|---|---|---|
| 27 | Capstone: A Production-Line Digital Twin | [md](book/chapters/27-capstone-digital-twin.md) | [pdf](book/chapters/27-capstone-digital-twin.pdf) |
| 28 | Shipping: Features, Build Times, WebAssembly and bevy_ecs Alone | [md](book/chapters/28-shipping.md) | [pdf](book/chapters/28-shipping.pdf) |

**Appendices**

| | Chapter | Markdown | PDF |
|---|---|---|---|
| A | Setting Up Your Environment | [md](book/chapters/A-setup.md) | [pdf](book/chapters/A-setup.pdf) |
| B | Bevy 0.20 Cheat Sheet | [md](book/chapters/B-cheat-sheet.md) | [pdf](book/chapters/B-cheat-sheet.pdf) |
| C | Reading Older Bevy Code | [md](book/chapters/C-migration.md) | [pdf](book/chapters/C-migration.pdf) |
| D | Cargo Features for Application Builds | [md](book/chapters/D-cargo-features.md) | [pdf](book/chapters/D-cargo-features.pdf) |
| E | The Ecosystem for Non-Game Applications | [md](book/chapters/E-ecosystem.md) | [pdf](book/chapters/E-ecosystem.pdf) |
| F | Glossary | [md](book/chapters/F-glossary.md) | [pdf](book/chapters/F-glossary.pdf) |
| G | Further Reading | [md](book/chapters/G-further-reading.md) | [pdf](book/chapters/G-further-reading.pdf) |
<!-- toc:end -->

## Running the examples

You need Rust 1.97.1 or newer and the platform dependencies listed in Appendix A
(on macOS: the Xcode Command Line Tools; on Linux: a few X11/Wayland/ALSA/udev
development packages; on Windows: the Visual Studio C++ build tools).

```sh
cd code
cargo run --example ch01_hello_headless      # single-file examples: chNN_*.rs
cargo run --example ch19_oscilloscope
cargo run -p twin-app --bin twin-app         # larger programs live in code/crates/
cargo test -p twin-core
```

The first build compiles Bevy and takes a few minutes; later builds take seconds.
Headless examples exit by themselves; windowed examples run until you close them.

## Repository layout

```text
book/
  src/            chapter sources (Markdown with {{#include}} directives) + SUMMARY.md
  chapters/       generated: one .md and one .pdf per chapter, code inlined
  images/         diagrams (generated from book/diagrams/*.dot) and screenshots
  Bevy-0.20-Beyond-Games.pdf   generated: the complete book
  OUTLINE.md      the course outline (scope of every chapter)
code/
  Cargo.toml      workspace (Bevy 0.20 defined once, dev-profile optimizations)
  examples/       package with the runnable examples (examples/chNN_*.rs) and assets
  crates/         multi-crate programs: sim-testing, egui-tools, the capstone twin-*, ...
tools/
  build_book.py   check / md / diagrams / pdf / readme / all
  run_examples.py build and run every program (headless ones to completion,
                  windowed ones with an automatic screenshot)
  screenshot.py   run one windowed example and capture a screenshot
  AUTHORING.md    conventions used to write the course
```

## Rebuilding the book

The chapter Markdown in `book/src/` includes code directly from the example sources,
so the text always shows the code that actually runs. To regenerate the per-chapter
Markdown, the PDFs and this README's table of contents:

```sh
python3 tools/build_book.py check    # validate includes, anchors and image links
python3 tools/build_book.py all      # diagrams + chapters/*.md + PDFs + README toc
```

Requirements: Python 3.11+, [pandoc](https://pandoc.org) 3.x,
[Typst](https://typst.app) 0.13+ and Graphviz (`dot`).

To verify every program (this opens windows briefly for the windowed examples):

```sh
python3 tools/run_examples.py            # add --screens to refresh the screenshots
python3 tools/run_examples.py --tests    # also run the crates' test suites
```

## License

- **Code** (`code/` and `tools/`): available under either the
  [MIT license](LICENSE-MIT) or the [Apache License 2.0](LICENSE-APACHE), at your
  option, like Bevy itself.
- **Book** (`book/`: text, diagrams, images and the generated Markdown and PDFs):
  licensed under [CC BY-NC-SA 4.0](book/LICENSE). Code excerpts in the book come
  from `code/` and are also available under the code license.
- **Fonts** in `code/examples/assets/fonts/`: SIL Open Font License 1.1.

This course is an independent work and is not affiliated with the Bevy project.
