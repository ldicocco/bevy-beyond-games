# About These Sketches

This document sketches the 15 chapters planned for the third volume of *Bevy 0.20
Beyond Games*: *Engineering Tools and Visualization*. The plan for a second volume had
34 chapters; on 15 October 2026 it was split in two (decision 28). Volume 2,
*Simulation, Physics and Devices*, has 20 chapters and comes first: it builds the
second version of the production-line twin and stands on Volume 1 alone. This volume
takes the remaining chapters, adds a capstone of its own, and builds on both: on
Volume 1 for the mechanisms it replaces, and on Volume 2 for its physics, its signals
and its twin.

Volume 1 taught Bevy itself and, on purpose, used almost no crates from the
ecosystem: where an application needed an inspector, a dashboard, a node editor, a
camera mapping or keyboard shortcuts, Volume 1 built a small version by hand to show
how it works. This volume starts from those places. Its organizing idea is short:
**Volume 1 built it by hand; this volume uses the crate.** Each chapter recalls the
mechanism the reader built, introduces the crate that does the job in full, explains
how the crate works inside a Bevy application, and closes with when the hand-built
version is enough.

The thread through the volume is **the twin as an engineering tool**. Volume 2's twin
still has Volume 1's interface: Feathers and BSN panels, a hand-built inspector, a
camera that knows only the mouse, keys read directly. Most chapters here build one
piece of a new one, and the capstone assembles them on a tagged release of Volume 2's
twin. The chapters are in three parts: **Part I, Building Tools** (Chapters 1 to 6),
the tools around an application; **Part II, Geometry and Visualization** (Chapters 7
to 13), what the screen can show; and **Part III, Many Users, and a Capstone**
(Chapters 14 and 15).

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

"Chapter 7" always means a chapter of this volume; chapters of the other volumes name
their volume, as in "Volume 1, Chapter 22" or "Volume 2, Chapter 6".

The sketches are deliberately short. They fix the scope, the order and the voice of
each chapter; they do not yet contain checked API details or working code.

## Decisions behind the sketches

The full plan, with the crate survey and its sources, is
`planning/volumes-2-3-plan.md`; its Section 6.2 lists this volume's chapters. The
decisions that shape every sketch:

| Topic | Decision |
|---|---|
| Bevy version | Bevy 0.20, like Volumes 1 and 2 (decision 29). Crates have until spring 2027; the choice is reviewed at Volume 2's cutoff in mid-January 2027. |
| Physics | Avian, taught in Volume 2; here it builds colliders from CAD meshes and appears in the developer tools, selection and replication. |
| Vector graphics | Both lyon (shapes as entities) and Vello (vector scenes). |
| Scope | 15 chapters in three parts: 14 from the original plan and a new capstone. |
| Split | The planned second volume became Volumes 2 and 3 (decision 28). No Volume 2 chapter depends on this volume. |
| Capstone | The twin as an engineering tool, built from a tagged release of Volume 2's twin. |
| Code | This volume's own Cargo workspace, depending on a tagged release of Volume 2's crates (decision 30); new crates beside them, and a view configuration of its own. |
| The twin | A docked workbench; touch input for the built-in camera (decision 23); station models from CAD files; a schematic view; several operators. |

Still open: the replication crate and transport (decision 4, Chapter 14), the input
crate (decision 5, Chapter 5), which repository holds the code (decision 9), whether
XR joins this volume (decision 10).

## Writing order

Chapters whose crates already support Bevy 0.20 can be written now: Chapters 2
(except its localization section) and 3, and Chapter 5 if decision 5 picks
`bevy_enhanced_input`. The others wait for their crates. The inspector (Chapter 1) and
`bevy_mod_debugdump` (Chapter 6) are the weakest: both have the same maintainer, and
neither repository has had a push since June. Lyon, Vello, `bevy_mod_outline`,
`bevy_hanabi` and `bevy_gaussian_splatting` had no 0.20 release on 15 October.
Chapters that wait for a crate name a fallback in their open questions, and the
capstone is written last.
