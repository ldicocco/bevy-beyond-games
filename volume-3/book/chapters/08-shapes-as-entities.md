# Chapter 8 · Shapes as Entities

> [!NOTE]
> **Sketch, 15 October 2026.** Part II, second chapter. Builds on Volume 1,
> Chapters 18 (meshes and 2D scenes), 19 (gizmos) and 22 (picking), and on Volume 2,
> Chapters 1 (the layout in the configuration) and 6 (the signal layer). Crates:
> `bevy_prototype_lyon`, with `bevy_vector_shapes` for immediate-mode drawing. Bevy
> 0.20 status: `bevy_vector_shapes` 0.14.0 supports 0.20 (12 October);
> `bevy_prototype_lyon` is on 0.19 (0.17.0) with no 0.20 work found. Plan: Sections
> 2.1 (decision 3), 5.1, 9.3, 9.5 and 10.

Before anyone builds a 3D model of a production line, someone draws it as a
schematic: a box for each station, a line with an arrow for each conveyor, a small
circle for each sensor, colors for their states. Operators read such a drawing faster
than any 3D view, because it shows the structure of the line and nothing else. It is
also the view Volume 1 never built. Its 2D tools were meshes, such as the scatter
plot's lines made from stretched rectangles (Volume 1, Chapter 18), and gizmos
(Volume 1, Chapter 19), which are lines only: no filled surfaces, no picking, and
redrawn every frame.

A schematic needs more than either gives. A station is a rounded rectangle with a
fill and an outline; a conveyor is a polyline that ends in an arrowhead; a buffer is a
row of slots. Turning such shapes into triangles by hand is the work of a
*tessellator*, and `bevy_prototype_lyon` brings one: you describe a shape as a path
with a fill and a stroke, the `lyon` library turns it into triangles, and the result
is drawn through Bevy's own 2D pipeline. Each shape is an entity like any other. It
has a transform and a layer, the camera draws it, picking can hit it, and a system can
recolor it when the station it stands for breaks down.

That is the point of the title. In a schematic, most elements have an identity: this
box *is* the Mill. Volume 1's twin decorated its model entities with 3D meshes
(Volume 1, Chapter 27); this chapter decorates them with 2D shapes. Values that change
every frame, such as a gauge needle, are drawn in immediate mode with
`bevy_vector_shapes`, and symbols and text are Chapter 9's job, with Vello.

**In this chapter you will learn:**
- why a schematic needs shapes with identity, and what gizmos and hand-built meshes
  lack
- how tessellation turns paths into triangles, and what fill, stroke, joins and
  tolerance mean
- how to spawn, layer and recolor shapes as entities, and what changing a shape's
  geometry costs
- how to pick shapes, including thin lines that are hard to hit
- when immediate-mode shapes from `bevy_vector_shapes` fit better than entities
- how lyon and Vello share the work in one schematic view

## Five ways to draw a line

Volume 1 and this part together offer five ways to put a line on the screen. They differ
less in what they can draw than in what the line *is* once it is drawn:

| Tool | A shape is | Fills | Picking | Suits |
|---|---|---|---|---|
| Gizmos (Vol. 1, Ch. 19) | vertices, rebuilt each frame | no | custom backend | live plots, debugging |
| Meshes by hand (Vol. 1, Ch. 18) | an entity with a mesh | yes | mesh picking | simple primitives |
| `bevy_prototype_lyon` | an entity, tessellated | yes, any path | to check | schematic elements |
| `bevy_vector_shapes` | an instance, often per frame | yes, built-in shapes | not documented | gauges, highlights |
| Vello (Chapter 9) | part of a vector scene | yes, with text and SVG | bounding box | symbols, annotations |

The question to ask is the one Volume 1, Chapter 19 asked about gizmos: does this
shape have a lifecycle? A station box exists as long as the station does, changes
color a few times an hour, and is clicked. A hover ring exists while the pointer is
over something and moves with it. The first is an entity; the second is a drawing.

## How tessellation works

A GPU draws triangles (Volume 1, Chapter 18), so a circle, a Bézier curve or a
rounded corner must first become triangles. That step is tessellation, and lyon does
it in two parts. It *flattens* curves into straight segments, close enough to the
true curve that the difference stays below a **tolerance**. Then it either fills the
enclosed area with triangles (fill tessellation) or builds a band of triangles along
the path (stroke tessellation), with **joins** where segments meet (miter, round or
bevel) and **caps** at open ends. A smaller tolerance means smoother curves and more
triangles.

Tessellation runs on the CPU, once, when a shape is created or its geometry changes.
After that the GPU draws an ordinary mesh, and the shape costs no more per frame than
any other mesh. This cost model decides where lyon fits: elements whose *appearance*
changes often and whose *geometry* changes rarely. A conveyor that turns red when it
is full is ideal. A trajectory that grows by one point every frame is not; that is a
job for gizmos.

One consequence surprises readers who come from gizmos: a stroke's width is in world
units, so it scales with the camera's zoom like any mesh, while gizmo lines keep their
width in pixels.

## Shapes as entities

Plan:
- Building a shape: a geometry (rectangles, circles, regular polygons, lines, and
  paths with Bézier segments from the crate's `shapes` and `path` modules), a fill and
  a stroke. In 0.17 a builder combines them:
  `ShapeBuilder::with(&shape).fill(...).stroke(...).build()` returns what you spawn
  (from the README; check the 0.20 port).
- What ends up in the World: the shape component, the components the crate adds for
  drawing (check which; the README calls it "a variation of Bevy's Mesh2d"), and a
  `Transform` whose `z` is the layer (Volume 1, Chapter 18).
- Recoloring: change the fill or the stroke. Whether that re-tessellates or only
  updates a color (check). Status colors come from change detection, as in the
  `recolor` system of Volume 1's twin.
- Changing geometry: a conveyor whose length is edited in the configuration
  (Volume 2, Chapter 1) re-tessellates once; shapes changing every frame do not
  belong here.
- Composite elements: a station body with infeed and outfeed ports as children
  (Volume 1, Chapter 22). Custom geometry through the crate's `Geometry` trait, such
  as a buffer drawn as a row of slots.

## Picking shapes

Plan:
- If lyon's shapes are seen by Bevy's mesh picking backend, which considers every
  `Mesh2d` (Volume 1, Chapter 22), they are pickable with no extra code (check, given
  the README's "variation of Bevy's Mesh2d").
- Thin strokes are hard to hit: give a conveyor an invisible, wider hit shape as a
  child, or a distance test in a small backend, as Volume 1 did for wires.
- Hover and selection with observers and a `Selected` marker (Volume 1, Chapter 22);
  the highlight swaps the stroke. `Pickable::IGNORE` for decoration.

## Immediate shapes with bevy_vector_shapes

Some shapes on a schematic are not things. The arc of a gauge that shows a station's
utilization, or a ring that pulses around a station in alarm, is recomputed every
frame, like the oscilloscope traces of Volume 1, Chapter 19; as an entity, it would be
re-tessellated every frame. `bevy_vector_shapes` draws such shapes the gizmo way, with
what gizmos lack. A system takes a `ShapePainter` parameter and calls, for example,
`painter.circle(...)`; the shape appears for one frame. Unlike gizmos, its shapes
(lines, rectangles, circles, arcs, regular polygons) can be filled, are antialiased
and instanced on the GPU, and work in 2D and 3D, optionally billboarded so that a
marker above a 3D station always faces the camera.

Plan:
- The plugins: `Shape2dPlugin` for 2D cameras, `ShapePlugin` for 2D and 3D. The
  painter carries its settings (color, thickness, transform) between calls (check the
  0.14 API).
- Retained mode (the README lists "immediate and retained mode", with
  `ShapeCommands`): when it competes with lyon. Picking is not documented: treat these
  shapes as non-pickable. The `Canvas` API draws shapes into a texture.

## Lyon and Vello: a division of labor

Decision 3 of the plan uses both lyon and Vello, and the schematic shows why. Lyon's
output enters Bevy's own 2D pipeline. Layers, cameras, render layers, transforms,
visibility and (once checked) picking behave exactly as Volume 1 taught, and each
element is an entity that can carry components: the station it stands for, its
`Selected` marker, a reference to its signal. That makes lyon the right tool for
everything in the schematic that the model also has.

Vello (Chapter 9) is a vector renderer of its own. It draws text, gradients and
whole SVG files with print quality, but what it draws is a *scene*, one value held by
one entity; the lines inside it are not entities. That suits whatever has an
appearance and a meaning but no state: symbols, labels, dimension lines, a legend.
Hence the rule for the twin's schematic: **lyon for what the model has, Vello for
what the drawing says.** Whether the two interleave in one view is Chapter 9's check.

## The example

Plan:
- `ch08_line_schematic` (window): a five-station line drawn with lyon. Stations are
  rounded rectangles, conveyors polylines with arrowheads, buffers rows of slots,
  sensors small circles. A small simulated model changes station states; shapes are
  recolored through change detection. Clicking selects a station, hovering a conveyor
  works through its wider hit shape, and a 2D camera pans and zooms.
- `ch08_gauges` (window): an instrument panel drawn with `bevy_vector_shapes`: arc
  gauges for utilization, buffer bars and a pulsing alarm ring, next to the same
  panel drawn with gizmos (Volume 1, Chapter 19) to compare fills and antialiasing.
- `ch08_tessellation` (headless): tessellates a circle, a rounded rectangle and a
  Bézier path at several tolerances and prints vertex counts, triangle counts and
  time (with lyon directly or through the crate's re-export; check).

## The twin, version 2

Plan:
- `twin2-schematic`, new in this volume (plan, Sections 9.5 and 9.6): lyon draws
  stations, conveyors, buffers and sensors as pickable entities. Like `twin2-viz` in
  3D, it adds its components to the model's entities instead of spawning copies: with
  `Added` systems for stations and conveyors, since a loaded scenario's components
  arrive one at a time and an observer would meet a station without its placement,
  and with lifecycle observers for parts. Chapter 15 assembles it.
- Positions come from the layout in the configuration (plan, Section 9.3, item 3;
  Volume 2, Chapter 1). Parts are placed from the `Transform` the transport writes in
  both modes (item 4), so the schematic is a top view of the same positions.
- Sensors from the signal layer (Volume 2, Chapter 6) show reading and quality in
  their fill. Selection is shared with the 3D view (Chapter 10); symbols and
  annotations come from Vello (Chapter 9).

## When not to use lyon

Plan:
- Geometry that changes every frame (trajectories, traces, rubber-band selections):
  gizmos or `bevy_vector_shapes`.
- Hundreds of thousands of elements: one mesh or a shader (Volume 1, Chapters 20, 25).
- Text, symbol libraries, gradients, drawings made in a drawing program: Vello
  (Chapter 9). Plots with axes and legends: `egui_plot` (Chapter 2).
- 3D: lyon's shapes are 2D.

> [!IMPORTANT]
> **Open questions.** `bevy_prototype_lyon` has no 0.20 work yet; follow the
> repository and decide at the cutoff. Before writing, check in the 0.20 release: the
> builder API and the component it returns, which drawing components a shape gets
> (the README's "variation of Bevy's Mesh2d") and therefore whether mesh picking sees
> it, whether recoloring re-tessellates, and whether strokes can keep a width in
> pixels. For `bevy_vector_shapes`, check retained mode and whether its shapes can be
> picked at all. Risk: if Vello's output cannot be layered with lyon's meshes
> (Chapter 9), the division of labor above changes. Fallback (plan, Section 10):
> `bevy_vector_shapes` alone in this chapter, and the schematic in Vello only
> (Chapter 9).
