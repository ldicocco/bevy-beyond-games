# Preface

Volume 1 taught Bevy itself and, on purpose, used almost no crates from the ecosystem.
Where an application needed an inspector, a dashboard, a node editor, a camera that
follows the mouse or a set of keyboard shortcuts, Volume 1 built a small version by
hand, so that you could see how it works. Volume 2 added the crates a simulation needs,
physics with Avian and real sensors and actuators, and ended with version 2 of the
production-line twin, driven by a real controller. Its interface, though, is still the
one Volume 1 built by hand.

This volume, *Engineering Tools and Visualization*, is about that interface and about
what the screen can show. It covers the tools around an application: inspectors
generated from reflection, docked workbenches, node graphs, cameras for inspecting
machines, input actions and developer tooling. It covers engineering geometry from CAD
files, vector shapes and scenes, selection and highlighting, maps and large worlds,
particles for flow fields, and realistic views of the hall, lit by its sun and its
luminaires. And it brings several users into one
tool. You will still not find a player character. You will find signal chains,
calibrations, station models, schematics, site maps and operators with roles, and a
twin that becomes an engineering tool.

## Who this volume is for

This volume assumes Volumes 1 and 2, or equivalent experience. From Volume 1 you need the
ECS, schedules, the fixed timestep, assets, reflection, picking, `bevy_egui` and the Bevy
Remote Protocol; from Volume 2, the loading flows of its configuration files, saved
scenarios, the signal model of its Chapter 6, physics with Avian and the twin's version
2. The chapters refer back to both volumes by chapter number whenever they build on
something they taught.

You do not need a background in CAD, geodesy or networking. Where a chapter uses an idea
from those fields (a mesh's units and frame, a map projection, a floating origin, an
authoritative server), it explains it from first principles, in the same way Volume 1
explained the ECS.

## One idea

**Volume 1 built it by hand; this volume uses the crate.** Each chapter recalls the
mechanism you built in Volume 1, introduces the crate that does the job in full,
explains how the crate works inside a Bevy application (which systems, in which
schedules, which components and resources it adds, and where its data lives), builds an
example, and closes with when the hand-built version is enough. You learn to judge
crates rather than copy them. Some of the most important questions turn out to be the
same in every chapter: does the crate keep its data in the ECS or beside it, who owns
the truth, and what happens when the crate falls behind a Bevy release.

Chapter 13 is the exception: realistic light and path tracing are Bevy's own, and
Volume 1 built nothing of the kind. It starts from the light and the exposure of Volume
1, Chapter 18 instead, and asks the same question of Bevy's own features that the other
chapters ask of crates: what they cost, and what they leave out.

## The twin as an engineering tool

Volume 2's twin has the interface it inherited from Volume 1: Feathers and BSN panels, a
hand-built inspector, a camera that knows only the mouse, keys read directly. Most
chapters of this volume build one piece of a new one, in crates beside Volume 2's, on a
tagged release of Volume 2's `twin2-*` crates (the first, `volume-2-twin-0.1.0`, is the
release that Volume 2, Chapter 20 describes):

- `twin2-commands`, one command layer for every front end: what a shortcut, a menu, the
  console, a BRP method or a remote operator asks, checked against the user's role and
  who controls the line (Chapters 5, 6 and 15);
- `twin2-workbench`, the docked workbench, with the inspector, tables and plots, file
  dialogs, localization, input actions and a recording of the signals on a timeline
  (Chapters 1, 2, 5 and 16);
- `twin2-schematic`, a 2D schematic of the line with lyon's shapes, symbols from SVG
  files and annotations (Chapters 8 and 9);
- `twin2-viz-extras`, additions to the 3D view: touch input for the camera, station
  models from CAD files with colliders, highlighting, and a realistic look beside the
  engineering one (Chapters 4, 7, 10 and 13);
- `twin2-net`, several operators with roles (Chapter 15);
- `twin2-studio`, the engineering tool's binaries, with a console and the developer
  tools (Chapters 6, 13 and 16).

Volume 2's crates stay exactly as Volume 2 describes them. The capstone (Chapter 16)
assembles the pieces, and closes the circle: every piece of interface Volume 1 built by
hand, next to the crate that replaced it, with what each cost in dependencies and in
waiting for releases.

## How this volume is organized

**Part I — Building Tools** (Chapters 1–6) replaces Volume 1's hand-built tools with the
crates the ecosystem maintains: an inspector generated from reflection, docked egui
workbenches, node graphs, cameras that work with mouse and touch, input actions instead
of hard-coded keys, and the developer tools that look inside a running application.

**Part II — Geometry and Visualization** (Chapters 7–14) is about what the screen can
show: meshes from CAD files, 2D shapes as entities, symbols and annotations, selection and
highlighting, maps, grids and worlds too large for `f32`, flow fields drawn with GPU
particles, and realistic views: physical light, a sky and a sun placed by site and date,
materials, path-traced stills and scanned halls. It ends with a preview of the next
step, the hall ray traced and denoised in real time on a Mac, on a Bevy that is not
released yet.

**Part III — Many Users, and a Capstone** (Chapters 15–16) brings several users into one
tool, and assembles the twin as an engineering tool.

Read Chapters 1 and 2 first: Chapter 2's workbench shows Chapter 1's inspector in a
tab, and later chapters put their tools into the workbench. Part II
is largely independent of Part I, and its chapters of each other, except where a chapter
says it builds on another. Chapter 15 assumes Volume 2's physics; Chapter 16 assumes the
whole volume.

## The status of this edition

This is a preliminary edition. Chapters 1 to 10 and 12 to 15 are written, and
Chapter 11 in part. Chapter 16, the capstone, is written in a preliminary version before
the volume's cutoff for crates, and follows the other chapters as they change. Chapters 6, 7, 10 and 15 use Avian 0.8, its release for Bevy 0.20. Chapter 12 uses
`bevy_hanabi` 0.20, its release for Bevy 0.20, Chapter 8 `bevy_prototype_lyon` 0.18 and
`bevy_vector_shapes` 0.14, and Chapter 10 `bevy_mod_outline` 0.14, released for Bevy 0.20
on 7 November. Chapter 7 writes its own loaders for
STL and OBJ files, because the crates that load them had no Bevy 0.20 release; it runs
`bevy_obj`, released for Bevy 0.20 on 25 October, next to its own loader. Chapter 2
loads its translations with a loader of its own over `fluent-bundle`, for the same
reason, and runs `bevy_fluent`, released for Bevy 0.20 on 26 October, next to it. Chapter
9 loads SVG symbols with a loader of its own over `usvg` and lyon's tessellator, and
rasterizes with `resvg`, because `bevy_vello`, the vector renderer the plan had chosen,
had no Bevy 0.20 release when the chapter was written; when 0.15.0 came, on 7 December,
the chapter added a section that draws the same symbols with it. Chapter
11 is written up to the crates that had none: its sections on `big_space` and map tiles
remain sketches. Chapter 13 uses nothing but Bevy, except in its last
section, on scanned halls, which draws a stand-in scan made in code with
`bevy_gaussian_splatting`. Chapter 14 is the one chapter not on Bevy 0.20: a preview on
Bevy at the head of its pull request #26306, which adds MetalFX ray reconstruction, in a
workspace of its own; it moves to Bevy 0.21 when that is released. The other chapters appear as **sketches**: a short plan of the chapter,
with draft prose where the content was already defined, the programs it will build, and
the open questions to settle before writing. Each sketch says so on its first lines.
Two sections of Chapter 11 wait for crates that had no Bevy 0.20 release when this
edition was produced (large worlds and map tiles); each of their sketches names a
fallback.
The pieces of the twin are built, on Volume 2's preliminary release
`volume-2-twin-0.1.0`, except the optional ones (the scanned hall, the node-graph
editor, the site map); the particles, the outlines and the schematic are built behind
cargo features. The capstone assembles
them as they are, and is revised after the cutoff.

## Conventions

Everything said in Volume 1's preface about conventions holds here: listings are copied
from files that compile when the book is built, output is copied from real runs, and the
notes marked **Changed in 0.20:** tell you where older material differs.

The code is laid out as in Volume 2. Every chapter keeps its programs in a crate of its
own, so that a crate that falls behind a Bevy release blocks one chapter, not the whole
volume:

```text
volume-3/code/
├── Cargo.toml        the workspace: Bevy and every shared dependency, defined once
├── crates/
│   ├── ch03-node-graphs/   one crate per chapter: src/, examples/, assets/, tests/
│   └── ...
└── twin/             the twin's pieces, a workspace of their own
    ├── Cargo.toml          names the release of Volume 2's twin it builds on
    ├── crates/twin2-*/     the pieces: commands, workbench, 3D extras, network, binaries
    └── volume-2-twin-0.1.0/  that release, exported by tools/twin_release.py
```

All commands are run from `volume-3/code/`. You run a chapter's program by naming its
crate and example:

```sh
cargo run -p ch03-node-graphs --example ch03_signal_graph
```

The twin's pieces depend on Volume 2's twin as it was tagged, never on Volume 2's
working tree, which moves on. Export the release once, then run the engineering tool
from `volume-3/code/twin/`:

```sh
python3 tools/twin_release.py     # from the repository's root
cargo run -p twin2-studio         # in volume-3/code/twin/
```

Paths in the text, such as `code/crates/ch03-node-graphs/src/compile.rs`, are relative to
`volume-3/`. Name the crate with `-p`, and avoid `--workspace`: it would unify Bevy's
features across every crate, and Bevy would be recompiled whenever that union changes
(Volume 1, Chapter 28).

## A note on versions

This first edition of the series targets **Bevy 0.20** in all three volumes. Every
third-party crate is pinned, through `Cargo.lock`, to a release that supports it: in the
workspace's `Cargo.toml` when several crates share it, in the chapter's crate otherwise.
Published code uses only crates with a release on crates.io. This volume leans on
the ecosystem more than the other two, and on one family of crates in particular: the
egui crates (`bevy_egui`, `egui_plot`, `egui-snarl`, the docking and table crates) must
all use the same version of egui, or the build contains two copies whose types do not
mix. The workspace pins them together. As in Volume 2, the chapters explain how each
crate works, not only how to call it, so that the next release is a matter of renaming,
not of relearning.
