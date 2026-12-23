# Bevy Beyond Games

*Building Simulations, Visualizations and Tools with Rust's Data-Driven Engine*

by Luciano Di Cocco

[![CI](https://github.com/ldicocco/bevy-beyond-games/actions/workflows/ci.yml/badge.svg)](https://github.com/ldicocco/bevy-beyond-games/actions/workflows/ci.yml)

A hands-on course on [Bevy](https://bevy.org) in three volumes, for programmers
who want to use it for something other than games: simulation, scientific and data
visualization, digital twins, devices and robots, interactive tools and headless
services. Concepts are explained from first principles, and every chapter is built
around programs that compile and run. This first edition targets **Bevy 0.20**.

## The volumes

<!-- volumes:start -->
| Volume | Title | Contents | Read |
|---|---|---|---|
| [1](volume-1/README.md) | Foundations | 28 chapters, 7 appendices | [PDF](volume-1/book/Bevy-Beyond-Games-Volume-1.pdf) · [chapters](volume-1/README.md#contents) |
| [2](volume-2/README.md) | Simulation, Physics and Devices | 20 chapters | [PDF](volume-2/book/Bevy-Beyond-Games-Volume-2.pdf) · [chapters](volume-2/README.md#contents) |
| [3](volume-3/README.md) | Engineering Tools and Visualization | 16 chapters | [PDF](volume-3/book/Bevy-Beyond-Games-Volume-3.pdf) · [chapters](volume-3/README.md#contents) |
<!-- volumes:end -->

- **Volume 1, *Foundations*,** teaches Bevy itself: the ECS, the app and its
  schedules, headless and data-centric applications, rendering, user interfaces and
  interactive tools, and a production-line digital twin as its capstone. It uses
  almost nothing but Bevy.
- **Volume 2, *Simulation, Physics and Devices*,** adds the ecosystem crates that
  simulations need (data formats, random streams, saving, scripting, async I/O),
  physics with Avian, and real sensors and actuators on ESP32 and Raspberry Pi
  boards. Its capstone is version 2 of the twin, driven by a real controller.
- **Volume 3, *Engineering Tools and Visualization*,** turns the twin into an
  engineering tool: inspectors and a workbench, input, engineering geometry, vector
  graphics, large worlds, particles, realistic views with path-traced stills, reality
  capture and several users at once.

Each volume builds on the ones before it, has its own page with its contents, and
keeps its book and its Cargo workspace in its own directory.

## Running the examples

You need Rust 1.100 or newer and the platform dependencies listed in Volume 1,
Appendix A (on macOS: the Xcode Command Line Tools; on Linux: a few
X11/Wayland/ALSA/udev development packages; on Windows: the Visual Studio C++ build
tools). Each volume's code is a Cargo workspace of its own; run Cargo from it:

```sh
cd volume-1/code
cargo run --example ch01_hello_headless      # single-file examples: chNN_*.rs
cargo run -p twin-app --bin twin-app         # larger programs live in code/crates/
cargo test -p twin-core
```

Volumes 2 and 3 have no examples package: every chapter has a crate of its own, and
the twin's version 2 lives in Volume 2's `twin2-*` crates:

```sh
cd volume-2/code
cargo run -p ch02-randomness --example ch02_streams      # chapter crates: crates/chNN-*
cargo run -p twin2-app --bin twin2-headless -- --hours 8

cd ../../volume-3/code
cargo run -p ch03-node-graphs --example ch03_signal_graph
```

The first build of a workspace compiles Bevy and takes a few minutes; later builds
take seconds. Headless examples exit by themselves; windowed examples run until you
close them.

## Repository layout

```text
volume-N/
  README.md       the volume's page: its contents (generated) and how to run it
  book/
    src/          chapter sources (Markdown with {{#include}} directives) + SUMMARY.md
    chapters/     generated: one .md per chapter, code inlined
    diagrams/     Graphviz sources of the diagrams
    images/       rendered diagrams and screenshots
    OUTLINE.md    Volume 1 only: the volume's outline (scope of every chapter)
    Bevy-Beyond-Games-Volume-N.pdf   generated: the whole volume
  code/           the volume's Cargo workspace (Bevy 0.20 defined once)
    examples/     Volume 1 only: package with the runnable examples
                  (examples/chNN_*.rs) and assets
    crates/       multi-crate programs, such as the capstone's; in Volumes 2 and 3,
                  also one crate per chapter (crates/chNN-*/examples/chNN_*.rs)
    firmware/     Volume 2 only: the ESP32 firmware, a workspace of its own
  sketches/       chapter sketches, while a volume is planned (no volume has them now)
tools/
  build_book.py      check / md / diagrams / pdf / readme / all, per volume
  build_sketches.py  the sketches as PDFs
  run_examples.py    build and run every program (headless ones to completion,
                     windowed ones with an automatic screenshot)
  screenshot.py      run one windowed example and capture a screenshot
  AUTHORING.md       conventions used to write the course
  SKETCHES.md        what a chapter sketch contains, and how to build them
```

Paths in a volume's text, such as `code/examples/examples/ch01_hello_headless.rs`,
are relative to the volume's directory.

## Rebuilding the books

A chapter's Markdown in `book/src/` includes code directly from the example sources,
so the text always shows the code that actually runs. Every tool takes
`--volume N`; without it, it works on every volume:

```sh
python3 tools/build_book.py check              # validate includes, anchors and image links
python3 tools/build_book.py all --volume 1     # diagrams + chapters/*.md + READMEs + PDF
```

Requirements: Python 3.11+, [pandoc](https://pandoc.org) 3.x,
[Typst](https://typst.app) 0.13+ and Graphviz (`dot`).

### A PDF of a single chapter

The repository keeps one PDF per volume. When you need a single chapter as a PDF, to
check its layout while writing or to send it to a reviewer, build it on demand:

```sh
python3 tools/build_book.py pdf --volume 1 --only 05     # Volume 1, Chapter 5
python3 tools/build_book.py pdf --volume 1 --only 00     # Volume 1, the preface
python3 tools/build_book.py pdf --volume 1 --only E-     # Volume 1, Appendix E
python3 tools/build_book.py pdf --volume 3 --only 13     # Volume 3, Chapter 13 (sketch)
```

For the books, `--only` matches the beginning of the chapter's file name in `book/src/`,
so use two digits for a chapter (`05` for `05-resources-commands-change-detection.md`)
and a letter with a hyphen for an appendix; a prefix that matches several chapters
builds each of them. A chapter that is still a sketch builds the same way. The PDF goes
to the volume's build folder, `volume-N/book/.build/`, under the chapter's file name,
typeset like the volume: same title in the running header, same chapter number. Git
ignores that folder, so these PDFs are never committed, and the next build overwrites
them.

To verify every program (this opens windows briefly for the windowed examples):

```sh
python3 tools/run_examples.py --volume 1            # add --screens to refresh the screenshots
python3 tools/run_examples.py --volume 1 --tests    # also run the test suites (crates and examples)
```

## License

- **Code** (each volume's `code/`, and `tools/`): available under either the
  [MIT license](LICENSE-MIT) or the [Apache License 2.0](LICENSE-APACHE), at your
  option, like Bevy itself.
- **Books** (each volume's `book/` and `sketches/`: text, diagrams, images and the
  generated Markdown and PDFs): licensed under
  [CC BY-NC-SA 4.0](LICENSE-CC-BY-NC-SA). Code excerpts in the books come from the
  volumes' `code/` directories and are also available under the code license.
- **Fonts** in the `assets/fonts/` folders (Volume 1's examples, and Volume 3's
  Chapters 9 and 11 and `twin2-schematic`): SIL Open Font License 1.1, with each
  font's license beside it.
- **Map data** in Volume 3's `ch11_site_map.png`: © OpenStreetMap contributors,
  available under the Open Database License
  (<https://www.openstreetmap.org/copyright>); the books' license does not cover it.

This course is an independent work and is not affiliated with the Bevy project.
