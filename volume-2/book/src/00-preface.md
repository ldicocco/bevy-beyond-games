# Preface

Volume 1 taught Bevy itself, and on purpose it used almost nothing but Bevy. Where an
application needed a random stream per agent, a loader for a data file, a snapshot of
the world or a bridge to I/O on other threads, Volume 1 built a small version by hand,
so that you could see how it works. That was the right way to learn the engine. It is
not how you build the next application. For each of those jobs the Bevy ecosystem has
a crate that does it in full, and outside the engine there are protocol stacks,
firmware frameworks and log formats that real plants and laboratories already use.

This volume, *Simulation, Physics and Devices*, is about those crates, and about what
they make possible: a simulation that loads its plant from files, reproduces any run,
saves and branches scenarios, takes rules from a script, simulates bodies that
collide and mechanisms that move, and talks to real sensors and actuators through the
protocols and boards that engineers use. You will still not find a player character.
You will find light barriers, belt drives, heaters, temperature probes, PLCs, ESP32
microcontrollers and Raspberry Pi gateways, and a production line that a real
controller can drive.

## Who this volume is for

This volume assumes Volume 1, or equivalent experience: you know how the World,
systems, schedules, messages and observers, states, the fixed timestep, assets,
reflection and the Bevy Remote Protocol work, and you have seen the production-line
twin of Volume 1's capstone. The chapters refer back to Volume 1 by chapter number
whenever they build on something it taught.

You do not need a background in automation or embedded systems. Where a chapter
uses an idea from those fields (a tag map, a process image, a PLC scan, a Modbus
register, an interrupt-driven firmware task), it explains it from first principles,
in the same way Volume 1 explained the ECS.

## Two ideas

The volume follows two organizing ideas.

**Volume 1 built it by hand; this volume uses the crate.** Where Volume 1 built
something by hand (random streams, configuration loaders, world snapshots, the
reflection-based editor function, the thread-and-channel bridge to async I/O), the
chapter recalls that mechanism in a paragraph, introduces the crate that does the
job in full, explains how the crate works inside a Bevy application (which systems,
in which schedules, which components and resources it adds), builds an example, and
closes with when the hand-built version is enough. You learn to judge crates rather
than copy them, and each chapter survives the crate being replaced: the mechanism
stays the same even when the crate changes.

**From a simulated plant to a connected one.** Physics, signals, protocols and boards
are new ground rather than replacements. Those chapters start from the problem and
from the Volume 1 mechanisms they build on: the fixed timestep, observers, channels,
the Remote Protocol. The thread through them is one model of sensors and actuators
inside the ECS (Chapter 6). A sensor is an entity with a reading; an actuator is an
entity with a command and its feedback. Where the values come from, a device, the
simulation or a recording, is a source plugged in behind them. That is what lets one
application run against the real plant, against itself, or against yesterday's data.

## The twin, version 2

Volume 1 ended with a digital twin of a production line. This volume builds its
version 2, in crates of its own (`twin2-core`, `twin2-scenarios`, `twin2-signals`,
`twin2-io` and others), starting from a copy of Volume 1's code. Volume 1's code stays
exactly as Volume 1, Chapter 27 describes it.

Most chapters build one piece of version 2 next to their own smaller examples. The
line moves from code into TOML files with a loading state (Chapter 1); its random
streams come from a crate (Chapter 2); scenarios are saved and branched (Chapter 3);
the plant is separated from the logic that controls it, so that a script can take
that role (Chapter 4); every station gets sensors and actuators (Chapter 6); the twin
serves its signals over MQTT, OPC UA and Modbus (Chapter 13), measures a real station
with an ESP32 node (Chapter 14), runs headless on a Raspberry Pi next to the line
(Chapters 15 and 16), and records and replays its signals (Chapter 17). Part II adds
a physical mode with Avian next to the discrete one, and the capstone (Chapter 20)
assembles the pieces. Volume 3 starts from that twin and turns it into an engineering
tool.

## Hardware

Part III connects Bevy to real devices, mainly two families of boards:

- **ESP32 microcontrollers** as sensor and actuator nodes next to the machine. The
  examples use the RISC-V parts of the family (ESP32-C3 or C6), which build with
  upstream Rust; the firmware is `no_std` Rust with Embassy.
- **Raspberry Pi** boards of the Pi 4 or Pi 5 class as gateways and edge computers,
  running Linux, Rust services and a headless Bevy application.

You do not need either to read the volume or to run most of its programs. The message
types and the logic of the firmware also build for your computer, so a simulated
node can stand in for a board, and the Raspberry Pi programs run on any Linux machine
(or in a Linux container), with simulated GPIO and CAN interfaces where the kernel
provides them.

Bevy stays where it belongs throughout: supervising, displaying, simulating and
recording. Closed loops with hard deadlines, and anything that keeps people safe,
stay in the controllers and in hardware. Chapters that write to real actuators say so
and repeat the rules.

## How this volume is organized

**Part I — Foundations** (Chapters 1–6) adds what simulations need from the ecosystem:
data formats and loading flows, reproducible random streams, saved scenarios,
user-defined rules in a scripting language, tokio and its neighbors for asynchronous
work, and the signal model that the rest of the volume uses.

**Part II — Physics with Avian** (Chapters 7–12) adds rigid-body physics: the physics
step and its clock, conveyors and sensors, joints and motors in a robot cell, ray and
shape casts as sensors, reproducible physics, and vehicles that find their way through
a hall.

**Part III — Sensors and actuators** (Chapters 13–18) goes out along the wire:
industrial protocols, ESP32 nodes, terminal dashboards for machines without a screen,
Raspberry Pi gateways, recording and replay, and robots.

**Part IV — Closing the loop** (Chapters 19–20) lets a real controller drive the
simulated plant, in virtual commissioning and hardware in the loop, and assembles the
twin's version 2.

Read Part I first: later chapters use its configuration files, random streams and
signal model. Parts II and III are largely independent of each other; Part IV
assumes the whole volume.

## The status of this edition

This is a preliminary edition. Chapters 1–8 and 13–17 are written: their crates
support Bevy 0.20 or do not depend on Bevy at all, except those of Chapters 7 and 8,
which build Avian from the commit that ported it to Bevy 0.20 (see "A note on
versions"). The
other chapters wait to be written against the same commit (the rest of Part II and
Chapter 19) or for crates that had no Bevy 0.20 release when this edition was produced
(a navigation crate for Chapter 12, Copper for Chapter 18), and the capstone is
written last. Until they are written, those chapters appear as
**sketches**: a short plan of the chapter, with draft prose where the content was
already defined, the programs it will build, and the open questions to settle before
writing. Each sketch says so on its first lines.

Where a written chapter shows a result that can only come from real hardware (an
ESP32 on the bench, a Raspberry Pi next to the line), and that result has not been
captured yet, the text says so in a highlighted note starting with **Draft:**.

## Conventions

Everything said in Volume 1's preface about conventions holds here: listings are
copied from files that compile when the book is built, output is copied from real
runs, and the notes marked **Changed in 0.20:** tell you where older material differs.

The code is laid out a little differently. Every chapter keeps its programs in a crate
of its own, so that a crate that falls behind a Bevy release blocks one chapter, not
the whole volume:

```text
volume-2/code/
├── Cargo.toml        the workspace: Bevy and most shared dependencies
├── crates/
│   ├── ch01-data-formats/   one crate per chapter: examples/, assets/, tests/
│   ├── ch02-randomness/
│   ├── ...
│   └── twin2-*/             the twin, version 2
└── firmware/         the ESP32 firmware: its own workspace and target
```

All commands are run from `volume-2/code/`. You run a chapter's program by naming its
crate and example:

```sh
cargo run -p ch02-randomness --example ch02_streams
```

Paths in the text, such as `code/crates/ch02-randomness/examples/ch02_streams.rs`, are
relative to `volume-2/`. Name the crate with `-p`, and avoid `--workspace`: it would
unify Bevy's features across every crate, and Bevy would be recompiled whenever that
union changes (Volume 1, Chapter 28).

## A note on versions

This first edition of the series targets **Bevy 0.20** in all three volumes. Every
third-party crate is pinned, through `Cargo.lock`, to a release that supports it; most
are required in the workspace's `Cargo.toml`, the others in the crate of the chapter
that needs them. Published code uses only crates with a release on crates.io, with one
exception while this edition is preliminary: Avian's release for Bevy 0.20, 0.8, was
not out when Part II was written, so the workspace builds the commit of Avian's main
branch that merged the port, pinned by its hash, until the release replaces it.
Ecosystem crates change faster than Bevy itself: several of the crates in this volume
published a breaking release within days of Bevy's. The chapters therefore explain how
each crate works, not only how to call it, so that the next release is a matter of
renaming, not of relearning.
