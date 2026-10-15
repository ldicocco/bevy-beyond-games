# About These Sketches

This document sketches the 34 chapters planned for the second volume of *Bevy 0.20
Beyond Games*. Volume 1 taught Bevy itself and, on purpose, used almost no crates
from the ecosystem: where an application needed an inspector, a node editor, an input
mapping or per-agent random streams, Volume 1 built a small version by hand to show
how it works. Volume 2 starts from those places. Its organizing idea is short:
**Volume 1 built it by hand; Volume 2 uses the crate.** Each chapter recalls the
mechanism the reader built, introduces the crate that does the job in full, explains
how the crate works inside a Bevy application, and closes with when the hand-built
version is enough.

Two threads run through the volume. The first is **version 2 of the production-line
twin** from Volume 1's capstone: it starts from a copy of that code, replaces what
was hand-built with the crates this volume teaches, adds physics, scenarios, several
users and external control, and comes together in Chapter 34. The second is
**sensors and actuators**: Bevy applications in laboratories, test benches and plants
are connected to real devices, here mainly ESP32 microcontrollers and Raspberry Pi
boards. Part VI is about that connection, and the twin is built so that a real
controller can drive it.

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

The full plan, with the crate survey and its sources, is
`planning/volume-2-ecosystem.md`. The decisions that shape every sketch:

| Topic | Decision |
|---|---|
| Bevy version | The first edition targets Bevy 0.20, like Volume 1; only crates with a release for 0.20 go into published code. |
| Physics | Avian, with a part of its own and a role in several other chapters; Rapier only as the alternative. |
| Vector graphics | Both lyon (shapes as entities) and Vello (vector scenes). |
| Scope | Every candidate chapter: 34 chapters in seven parts. |
| Capstone | Version 2 of Volume 1's twin, in its own crates; Volume 1's code stays unchanged. |
| Hardware | ESP32 boards (RISC-V C3 or C6 by default, `no_std` firmware with Embassy) and classic Raspberry Pi boards (Linux; GPIO with `gpiocdev`, I²C and SPI with `linux-embedded-hal`). |
| Controllers | An ESP32 running the book's own control firmware, and OpenPLC as a soft PLC. |
| Robots | Zenoh and Copper; ROS 2 only for interoperability. |
| Cutoff | Crates have until mid-January 2027 to reach Bevy 0.20. |
| Code | Volume 2's own Cargo workspace; the twin's crates do not depend on Volume 1's. |
| The twin | TOML configuration; the built-in camera with touch input; a physics step of 64 Hz; a packing line next to the robot cell. |

Still open: the replication crate and transport (Chapter 33), the input crate
(Chapter 5), which repository holds Volume 2's code, and whether XR and agent
behaviors join the scope.

## Writing order

Chapters whose crates already support Bevy 0.20, or do not depend on Bevy at all, can
be written first: Chapters 2, 3, 7, 8, 9, 11, 12, 25 and most of Part VI (26 to 30).
Part IV follows Avian's 0.20 release. Chapters that wait for a crate name a fallback
in their open questions.
