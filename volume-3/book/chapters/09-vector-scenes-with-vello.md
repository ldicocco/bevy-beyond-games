# Chapter 9 · Vector Scenes with Vello

> [!NOTE]
> **Sketch, 15 October 2026.** Part II, third chapter. Builds on Volume 1, Chapters
> 18 (2D scenes, `Text2d`, world and UI space) and 19 (immediate-mode drawing), on
> Chapter 8 (lyon's shapes), and on Volume 2, Chapter 1 (the configuration). Crates:
> `bevy_vello`, with its `svg` (`vello_svg`), `lottie` (`velato`) and `text`
> (`parley`) features; `bevy_svg` as the fallback. Bevy 0.20 status: `bevy_vello`
> 0.14.0 is on 0.19 (21 August), no 0.20 work found; `bevy_svg` 0.19.0 is on 0.19,
> and a contributor's port (#63) was merged on 25 October but not released, so it is
> no safe fallback yet. Plan: Sections 2.1 (decision 3), 5.1, 5.4, 9.5 and 10.

Some drawings are not made of things. The symbol for a pump in a process diagram, the
legend in the corner of a plan, the dimension line between two stations, a label with
a subscript, a note in a callout box: none of these has state in the model. They have
an appearance that someone designed, often in a drawing program, and they must look
right: thin lines crisp at any zoom, text properly shaped, curves that are curves.

Volume 1's tools, and Chapter 8's lyon, get close for simple cases. Gizmos draw
lines, meshes draw filled shapes, `Text2d` draws labels, and lyon draws any path as a
mesh. What none of them is meant to do is render a drawing as a whole: gradients,
clipping, text and curves together, loaded from a file someone else made. That is the
job of a vector renderer, and this chapter uses Vello.

Vello is a 2D renderer from the Linebender project that does the expensive work on
the GPU, in compute shaders: you give it a *scene*, a list of fills, strokes, clips,
images and glyphs, and it rasterizes the scene with antialiasing. `bevy_vello` brings
it into Bevy. A scene can live in world space or in UI space; SVG files, Lottie
animations and text are rendered through optional features; and scenes can be picked.
The mental model is closer to gizmos than to lyon: you describe a drawing, and the
renderer paints it. The elements inside a drawing are not entities, which is why the
twin's schematic uses both crates (decision 3).

**In this chapter you will learn:**
- what a vector scene is, and how it differs from a Bevy scene of entities
- how `bevy_vello` places scenes in world space and in UI space
- how to load standard symbols from SVG files and animations from Lottie files
- how to draw text and annotations that stay sharp at every zoom level
- what picking means for a drawing that is not made of entities
- how Vello's output combines with Bevy's own 2D content and lyon's shapes
- when `bevy_svg`, `Text2d` or gizmos are enough

## Two meanings of "scene"

Volume 1, Chapter 18 opened with "a scene, not a sequence of draw calls": in Bevy, a
scene is the set of entities with meshes, materials and transforms that exist right
now. Vello's scene is something else. It is a recorded list of drawing commands, like
a page of a PDF file or a recording of an HTML canvas: fill this path with this brush,
stroke that curve with this width, clip to this rectangle, draw these glyphs. Its
geometry comes from `kurbo` (paths, rectangles, circles, affine transforms) and its
colors and gradients from `peniko`; `bevy_vello` re-exports both.

In a Bevy application the two meet in one place: a Vello scene is a value held by a
component on one entity. The entity's transform, visibility and layer apply to the
whole drawing. Inside the drawing there is no ECS: no queries, no change detection
per line, no observers. That is the right trade for a legend or a symbol, and the
wrong one for a conveyor whose color follows the model (Chapter 8).

## How Vello renders

Plan:
- Compute-centric rendering: Vello encodes the scene on the CPU and rasterizes it in
  compute shaders, the machinery of Volume 1, Chapter 25, explained at that level.
- Resolution independence: the scene is rasterized at the size it covers on screen,
  so curves and text stay sharp when the camera zooms.
- Cost: rebuilding a scene every frame is normal, as with gizmos; measure the CPU
  encoding. Compute shaders are required: check the consequences for the web.

## Scenes in world space and UI space

Plan:
- `VelloPlugin`; the scene components `VelloScene2d` (world space) and
  `UiVelloScene` (inside a UI node), names from the 0.14 prelude (check 0.20).
- `VelloRenderSettings` and `VelloView`: what they configure (check).
- Building a scene in a system: fill and stroke calls on a Vello `Scene` with kurbo
  shapes and peniko brushes (check the signatures in the matching `vello` version).
- World space follows the camera's zoom and pan: drawings that belong to the plant,
  such as a dimension line. UI space stays in pixels: a legend, a title block, a
  scale bar.

## Standard symbols from SVG

Plan:
- The `svg` feature: an SVG file loads as an asset and renders through `vello_svg`
  (component and handle names: check).
- The README warns that "the support of SVG and Lottie is limited". Fix a subset for
  the book's symbols (paths, fills, strokes, simple groups) and test every file.
- Where symbols come from: which standard for production-line and process symbols,
  and a symbol set whose license allows the book to ship it.
- Recoloring a symbol for its station's status: whether `bevy_vello` can tint an SVG
  (check); otherwise the status color stays on lyon's shape behind the symbol. The
  symbol is a child entity of its station, so it moves with the layout.

## Animated symbols with Lottie

Plan:
- The `lottie` feature renders Lottie files (JSON exported from animation tools)
  through `velato`: a turning impeller, a running fan, a blinking warning.
- Playback driven by the model: run while the station is busy, stop when idle, a
  fault segment when it is down (check what `bevy_vello` exposes: playhead, speed,
  segments).
- Use motion sparingly. Movement draws the eye, so reserve it for states that need
  attention.

## Text and annotations

A technical drawing is full of text: station names, values with units, notes,
dimension labels. `Text2d` (Volume 1, Chapter 18) is fine for a label that stays at
one size on screen. On a schematic that operators zoom into, labels are part of the
drawing and should scale with it, and text rasterized at a fixed size does not stay
sharp when magnified (check how `Text2d` behaves under a zoomed 2D camera in 0.20).
Vello draws glyphs as vector outlines, rasterized at the size they cover, so a label
is as sharp at four times the zoom as at one. The `text` feature lays text out with
`parley`, which handles shaping and line breaking.

Plan:
- Fonts: the `text` and `default_font` features; the book's OFL fonts
  (`code/examples/assets/fonts/`).
- An annotation layer: dimension lines with arrowheads and centered values, leader
  lines from a note to a station, a legend that explains the status colors.
- Labels that follow the world but keep their screen size, with
  `Camera::world_to_viewport` as in Volume 1, Chapter 22, drawn in a UI-space scene.

## Picking a drawing

Plan:
- The `picking` feature enables "picking events for render entities with AABBs": a
  drawing is hit by its bounding box.
- Fine for a symbol or a legend entry; wrong for a diagonal dimension line or a ring,
  whose bounding box covers empty space.
- Precise hits stay with lyon's shapes (Chapter 8), or with a small backend as in
  Volume 1, Chapter 22.

## Layering with Bevy's 2D content

A schematic mixes three kinds of content: lyon's meshes for the line elements,
Vello's scenes for symbols and annotations, and perhaps Bevy text or UI. In Bevy's 2D
pipeline the `z` of a transform decides what is drawn on top (Volume 1, Chapter 18).
The decisive question is whether Vello's output takes part in that order, scene by
scene, or whether Vello paints all of its scenes into one layer that is composited
above or below everything else. In the first case a symbol can sit between a
conveyor's outline and the part moving along it. In the second it cannot, and the
schematic must be designed in bands: lyon's elements in one, Vello's in another.

Plan:
- Build the test scene of `ch09_layering` before designing the twin's schematic
  (decision 3's check) and report what it shows.
- If Vello composes as one layer: annotations on top of everything, background
  drawings (hall outline, zones) underneath, and lyon in between.
- Render layers and several cameras (Volume 1, Chapter 18) to order whole layers
  (check whether `bevy_vello` honors them); screenshots (Volume 1, Chapter 24): check
  that Vello's content is captured.

## The fallback: bevy_svg

Plan:
- `bevy_svg` tessellates SVG files with lyon into meshes (plan, Section 5.4), so
  symbols become ordinary meshes, layered by `z` and pickable like lyon's shapes.
  Lost: Lottie and Vello's text; labels then use `Text2d`.

## The example

Plan:
- `ch09_symbol_sheet` (window): a sheet of SVG process symbols in world space, each
  with its name in Vello text, and the same names in `Text2d` next to them; zoom in to
  compare sharpness.
- `ch09_annotated_line` (window): Chapter 8's schematic with a symbol on every
  station, dimension lines between stations, a legend in UI space, and a Lottie fan
  at the wash station that runs only while the station is busy.
- `ch09_layering` (window): lyon shapes, Vello scenes and `Text2d` interleaved at
  different `z` values, to show how they compose.

## The twin, version 2

Plan:
- In `twin2-schematic`, new in this volume, Vello draws the standard symbols for
  station types (SVG) and the annotation layer: names, per-station KPIs, dimension
  lines and the legend (plan, Section 9.5). Chapter 16 assembles it.
- The view configuration (Chapter 7) names a symbol file per station type, so
  a new symbol is a data change, hot reloaded.
- The annotation layer is a switch in the view, like Volume 1's gizmo config groups.
- Lyon keeps the line elements (Chapter 8); the layering check decides the order.

## When not to use Vello

Plan:
- Elements with identity and state: lyon (Chapter 8).
- Debug overlays and live traces: gizmos (Volume 1, Chapter 19).
- A handful of labels at a fixed screen size: `Text2d` or UI text.
- Plots: `egui_plot` (Chapter 2).
- Static symbols in a scene that is otherwise all meshes: `bevy_svg` keeps one
  pipeline.

> [!IMPORTANT]
> **Open questions.** `bevy_vello` has no 0.20 work yet, and it moves with Vello's
> own releases. Most important check: how its output layers with Bevy's own 2D
> content and with lyon's meshes (decision 3); do it before designing the schematic
> around both crates. Also check: the component names for scenes, SVG, Lottie and
> text in the 0.20 release; how SVG recoloring and Lottie playback are controlled;
> the bounding-box picking; whether screenshots capture Vello content; the claim about
> `Text2d` sharpness under zoom. Choose a symbol standard and a freely licensed symbol
> set. Fallback (plan, Section 10): the schematic in lyon only (Chapter 8), and
> `bevy_svg` for SVG if its port (#63, merged on 25 October) is released by then.
