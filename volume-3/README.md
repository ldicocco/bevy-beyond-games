# Bevy Beyond Games, Volume 3: Engineering Tools and Visualization

The third volume of [*Bevy Beyond Games*](../README.md) turns Volume 2's twin into an
engineering tool. Part I builds the tools around an application: inspectors from
reflection, a docked workbench, node graphs, cameras for inspection, input actions
and developer tooling. Part II is about what the screen can show: engineering
geometry, shapes, symbols and annotations, selection and highlighting, maps and large
worlds, GPU particles, realistic views with path-traced stills and scanned halls, and
a preview of real-time ray tracing on a Mac. Part III brings several users into one tool, and the capstone assembles the twin as an
engineering tool. Where Volume 1 built an interface by hand, this volume uses the crate
that does the job in full.

**Status:** preliminary edition, being written. Chapters 1 to 10 and 12 to 15 are
written, Chapter 11 in part, and Chapter 16, the capstone, in a preliminary
version that follows the chapters until the volume's cutoff.
Their crates depend on egui (`bevy-inspector-egui`, `egui_dock`, `egui_tiles`,
`egui_table`, `egui_extras`, `egui-snarl`), which works with Bevy 0.20 through
`bevy_egui`, on the developer tools released for Bevy 0.20 (`bevy_console`,
`bevy_mod_debugdump`, `bevy_brp_extras`), on neither egui nor Bevy (`rfd`,
`fluent-bundle`, and the mesh parsers `stl_io` and `tobj`), on input crates released
for Bevy 0.20 (`bevy_enhanced_input`, `leafwing-input-manager`), or, for Chapter 4, on
Bevy's built-in camera and on `bevy_panorbit_camera`, released for Bevy 0.20 on 20
October. Chapter 7 writes its own STL and OBJ loaders, since neither `bevy_obj` nor
`bevy_stl` had a Bevy 0.20 release when it was written; it compares them with
`bevy_obj`, released for Bevy 0.20 on 25 October (a development dependency of its
programs), and with `bevy_stl`, which still has none. Chapter 2 localizes through its
own loader over `fluent-bundle` and compares it with `bevy_fluent`, released for Bevy
0.20 on 26 October (a development dependency of one program). Chapters 6
and 7 use Avian 0.8, its release for Bevy 0.20, as Volume 2 does, and Chapter 12 uses
`bevy_hanabi` 0.20, released for Bevy 0.20 on 1 November.
Chapter 15 runs one line over `bevy_replicon` with its renet2 and quinnet transports and
over lightyear 0.31, all released for Bevy 0.20 (lightyear on 21 October), with Avian
on the server; its trial chose Replicon with renet2 for the twin. Chapter 11's tilemap
section uses `bevy_ecs_tilemap` 0.20.0, released on 21 October, and its map tiles come
from OpenStreetMap through `bevy_slippy_tiles` 0.13.0, released on 22 December; its
sections on `big_space` wait for their crate. Chapter 8 draws a line schematic with
`bevy_prototype_lyon` 0.18 and an instrument panel with `bevy_vector_shapes` 0.14, both
released for Bevy 0.20 (lyon on 10 November). Chapter 9 loads SVG symbols with its own
loader over `usvg` and lyon's tessellator, and rasterizes with `resvg` (both 0.51, which
do not depend on Bevy), because `bevy_vello`, the vector renderer the plan had chosen,
had no Bevy 0.20 release then; it draws the same symbols and labels with `bevy_vello`
0.15, released on 7 December, and measures both. The twin's
schematic uses the same loader, behind the feature `schematic` of `twin2-studio`. Chapter 10 picks Chapter 7's models by
their triangles and by Avian's colliders, and highlights them with gizmos and materials
and with outlines from `bevy_mod_outline` 0.14, released for Bevy 0.20 on 7 November.
Chapter 13 uses Bevy for physical
light, the sun placed by site and date, plant materials, and path-traced stills with
Bevy's Solari, which need a GPU with ray tracing (on a Mac, an M3 or newer); its section
on scanned halls uses `bevy_gaussian_splatting` 9.0, released for Bevy 0.20 on 25
October, with a stand-in scan made in code. Chapter 14 is a preview on an unreleased
Bevy, the head of Bevy's pull request #26306 (MetalFX ray reconstruction), and runs on a
Mac with an M3 or newer and macOS 26 or later. Chapter 11's sections on
`big_space` and map tiles wait for crates without a Bevy 0.20 release; until then the
book prints them as **sketches**, which fix their scope. The plan behind the volume, with the order in which its chapters are written, is
[`planning/volumes-2-3-plan.md`](../planning/volumes-2-3-plan.md).

The code is a Cargo workspace of its own in [`code/`](code/): one crate per chapter
(`crates/chNN-*`). Run the chapters' programs from `volume-3/code/`, for example
`cargo run -p ch02-workbench --example ch02_workbench`. The crates that turn the twin
into an engineering tool are a second workspace, [`code/twin/`](code/twin/), on a tagged
release of Volume 2's `twin2-*` crates, the first of which is `volume-2-twin-0.1.0`
(Volume 2, Chapter 20, preliminary): `twin2-commands`, `twin2-workbench`,
`twin2-viz-extras`, `twin2-schematic`, `twin2-net` and `twin2-studio`. They never build against Volume 2's
working tree: `python3 tools/twin_release.py` exports the release once, then
`cargo run -p twin2-studio` in `volume-3/code/twin/` runs the engineering tool. Chapter
14's preview is a third workspace, [`code/preview/`](code/preview/), with Bevy pinned to
a commit of its pull request #26306; run its programs from `volume-3/code/preview/`, for
example `cargo run -p ch14-ray-tracing-preview --example ch14_hall_realtime`.

## Contents

<!-- toc:start -->
[Preface](book/chapters/00-preface.md)


**Part I — Building Tools**

| | Chapter |
|---|---|
| 1 | [Inspectors from Reflection](book/chapters/01-inspectors-from-reflection.md) |
| 2 | [A Tool Workbench](book/chapters/02-a-tool-workbench.md) |
| 3 | [Node Graphs](book/chapters/03-node-graphs.md) |
| 4 | [Cameras for Inspection](book/chapters/04-cameras-for-inspection.md) |
| 5 | [Shortcuts and Input Actions](book/chapters/05-shortcuts-and-input-actions.md) |
| 6 | [Developer Tooling](book/chapters/06-developer-tooling.md) |

**Part II — Geometry and Visualization**

| | Chapter |
|---|---|
| 7 | [Engineering Geometry](book/chapters/07-engineering-geometry.md) |
| 8 | [Shapes as Entities](book/chapters/08-shapes-as-entities.md) |
| 9 | [Symbols and Annotations](book/chapters/09-symbols-and-annotations.md) |
| 10 | [Selection and Highlighting](book/chapters/10-selection-and-highlighting.md) |
| 11 | [Maps, Grids and Large Worlds](book/chapters/11-maps-grids-and-large-worlds.md) |
| 12 | [Flow Visualization with GPU Particles](book/chapters/12-flow-visualization-with-gpu-particles.md) |
| 13 | [Realistic Views](book/chapters/13-realistic-views.md) |
| 14 | [Real-Time Ray Tracing: A Preview](book/chapters/14-real-time-ray-tracing-preview.md) |

**Part III — Many Users, and a Capstone**

| | Chapter |
|---|---|
| 15 | [Multi-User Tools](book/chapters/15-multi-user-tools.md) |
| 16 | [Capstone: The Twin as an Engineering Tool](book/chapters/16-capstone-the-twin-as-an-engineering-tool.md) |
<!-- toc:end -->
