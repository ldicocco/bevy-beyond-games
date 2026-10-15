# About These Sketches

This document sketches the 20 chapters of Volume 2 of *Bevy 0.20 Beyond Games*,
*Simulation, Physics and Devices*. They form four parts:

- **Part I. Foundations** (Chapters 1 to 6): data formats, randomness, saving,
  user-defined rules, async I/O, and the signal model the rest of the volume uses.
- **Part II. Physics with Avian** (Chapters 7 to 12).
- **Part III. Sensors and Actuators** (Chapters 13 to 18).
- **Part IV. Closing the Loop** (Chapters 19 and 20): virtual commissioning and the
  capstone.

The planned second volume had 34 chapters. On 15 October 2026 it was split in two
(decision 28): this volume, written first for Bevy 0.20, and Volume 3, *Engineering
Tools and Visualization*, with 15 chapters on inspectors and workbenches, input,
engineering geometry, vector graphics, large worlds and several users. Volume 3
builds on this one and comes after it; this volume stands on Volume 1 alone.

Volume 1 taught Bevy itself and, on purpose, used almost no crates from the
ecosystem: where an application needed per-agent random streams, data file loaders,
snapshots of the world or I/O on other threads, Volume 1 built a small version by hand
to show how it works. This volume keeps Volume 1's organizing idea where it applies
(random streams, configuration, saving, scripting, async I/O and physics): **Volume 1
built it by hand; this volume uses the crate.** Such a chapter recalls the mechanism
the reader built, introduces the crate that does the job in full, explains how the
crate works inside a Bevy application, and closes with when the hand-built version is
enough. The idea fits Volume 3 fully, where the hand-built parts of Volume 1's
interface (the inspector, the dashboard, the node editor, the camera mapping, the
keys) give way to crates.

This volume adds an idea of its own: **from a simulated plant to a connected one.**
Two threads run through it. The first is **version 2 of the production-line
twin** from Volume 1's capstone: it starts from a copy of that code, replaces what
was hand-built with the crates this volume teaches, adds configuration, scenarios,
physics, a signal layer and external control, and comes together in Chapter 20. The second is
**sensors and actuators**: Bevy applications in laboratories, test benches and plants
are connected to real devices, here mainly ESP32 microcontrollers and Raspberry Pi
boards. Part III is about that connection, on the signal model of Chapter 6, and the
twin is built so that a real controller can drive it.

## How to read a sketch

Every chapter has the same parts:

- a **chapter card** with the part, the chapters it builds on, the crates, and their
  Bevy 0.20 status on 15 October 2026;
- an **opening** in draft prose, meant to survive into the chapter;
- the **"In this chapter you will learn"** box;
- the **sections**, each either drafted as prose or planned as a list of points;
- **the example** programs, **the twin, version 2** (when the chapter builds a piece
  of it) and **when not to use** the crate;
- **open questions**: what to verify before writing, and the risks. These are
  planning notes, not book text.

The sketches are deliberately short. They fix the scope, the order and the voice of
each chapter; they do not yet contain checked API details or working code.

## Decisions behind the sketches

The full plan for both volumes, with the crate survey and its sources, is
`planning/volumes-2-3-plan.md`. The decisions that shape every sketch:

| Topic | Decision |
|---|---|
| Bevy version | The first edition targets Bevy 0.20, like Volume 1; only crates with a release for 0.20 go into published code. |
| Physics | Avian, with a part of its own and a role in several other chapters; Rapier only as the alternative. |
| Scope | Every candidate chapter, in two volumes: 20 chapters in four parts here, 15 in Volume 3. |
| Split | The planned second volume becomes two (decision 28): this one, written first, and Volume 3, *Engineering Tools and Visualization*, which builds on it. No chapter here depends on Volume 3. |
| Capstone | Version 2 of Volume 1's twin, in its own crates (Chapter 20); Volume 1's code stays unchanged. Volume 3 starts from it. |
| Hardware | ESP32 boards (RISC-V C3 or C6 by default, `no_std` firmware with Embassy) and classic Raspberry Pi boards (Linux; GPIO with `gpiocdev`, I²C and SPI with `linux-embedded-hal`). |
| Controllers | An ESP32 running the book's own control firmware, and OpenPLC as a soft PLC. |
| Robots | Zenoh and Copper; ROS 2 only for interoperability. |
| Cutoff | Crates have until mid-January 2027 to reach Bevy 0.20. |
| Code | Volume 2's own Cargo workspace; the twin's crates do not depend on Volume 1's. |
| The twin | TOML configuration; Volume 1's interface and camera (the workbench and touch input come in Volume 3); a physics step of 64 Hz; a packing line next to the robot cell. |

Still open for this volume: which repository holds the code (decision 9), and whether
agent behaviors join the scope (decision 10).

## Writing order

Chapters whose crates already support Bevy 0.20, or do not depend on Bevy at all, can
be written now: Chapters 1 to 6 and 13 to 17. Part II (Chapters 7 to 11) and
Chapter 19 follow Avian's 0.20 release. Chapters 12 and 18 wait for crates without a
0.20 release yet (a navigation crate, Copper) and name a fallback in their open
questions. The capstone comes last.
