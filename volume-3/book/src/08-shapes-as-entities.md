# Shapes as Entities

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
`bevy_vector_shapes`, and symbols, text and annotations are Chapter 9's job.

**In this chapter you will learn:**

- why a schematic needs shapes with identity, and what gizmos and hand-built meshes
  lack
- how tessellation turns paths into triangles, and what fill, stroke, joins and
  tolerance mean
- how to spawn, layer and recolor shapes as entities, and what a recolor and a change
  of geometry cost
- how to pick shapes, including thin lines that are hard to hit
- when immediate-mode shapes from `bevy_vector_shapes` fit better than entities
- how shapes and symbols share the work in one schematic view

## Five ways to draw a line

Volume 1 and this part together offer five ways to put a line on the screen. They differ
less in what they can draw than in what the line *is* once it is drawn:

| Tool | A shape is | Fills | Picking | Suits |
|---|---|---|---|---|
| Gizmos (Vol. 1, Ch. 19) | vertices, rebuilt each frame | no | custom backend | live plots, debugging |
| Meshes by hand (Vol. 1, Ch. 18) | an entity with a mesh | yes | mesh picking | simple primitives |
| `bevy_prototype_lyon` | an entity with a 2D mesh | yes, any path | mesh picking | schematic elements |
| `bevy_vector_shapes` | an instance, usually per frame | yes, built-in shapes | none | gauges, highlights |
| SVG symbols (Chapter 9) | an entity with meshes from a file | yes, solid colors | mesh picking | symbols, annotations |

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

`ch08_tessellation` measures how many. It tessellates three of this chapter's shapes
with lyon's tessellators, as the crate does, at three tolerances; the tolerance is in
the shape's own units, here pixels, and lyon's default is 0.1:

```rust
{{#include ../../code/crates/ch08-shapes/examples/ch08_tessellation.rs:tessellate}}
```

```sh
cargo run -p ch08-shapes --example ch08_tessellation
```

```text
tolerance  vertices  triangles      time   shape
        1        24         22     3.3 us   circle, r 100, filled
      0.1        76         74     8.3 us   circle, r 100, filled
     0.01       236        234    19.8 us   circle, r 100, filled
        1        50         46     3.1 us   station, 150 x 90, filled and stroked
      0.1        98         94     5.1 us   station, 150 x 90, filled and stroked
     0.01       266        262    11.8 us   station, 150 x 90, filled and stroked
        1        40         38     0.9 us   Bezier curve, 400 long, stroked 3
      0.1       124        122     2.6 us   Bezier curve, 400 long, stroked 3
     0.01       382        380     7.9 us   Bezier curve, 400 long, stroked 3
...
```

On a curve, each tenth of the tolerance costs about three times the vertices; the
station, mostly straight edges, costs less. That is the geometry of flattening: a segment of length $l$ on a circle of radius $r$ deviates from
the arc by about $l^2/8r$, so the number of segments grows with $\sqrt{r/t}$ for a
tolerance $t$. A circle of 100 pixels at the default tolerance is a polygon of 76
vertices, and its error is a tenth of a pixel, which nobody sees. The times are
microseconds, on the CPU, per shape.

Tessellation runs once, when a shape is created or changed. After that the GPU draws
an ordinary mesh, and the shape costs no more per frame than any other mesh. This cost
model decides where lyon fits: elements that change rarely, against a frame that comes
sixty times a second. A conveyor that turns red when it is full is ideal, as long as
the red does not have to be tessellated, which the section on recoloring arranges. A
trajectory that grows by one point every frame is not; that is a job for gizmos.

One consequence surprises readers who come from gizmos: a stroke's width is in world
units, so it scales with the camera's zoom like any mesh, while gizmo lines keep their
width in pixels.

## Shapes as entities

The chapter's crate is `code/crates/ch08-shapes/`. Both crates had their releases for
Bevy 0.20 by the time it was written: `bevy_vector_shapes` 0.14.0 four days after
Bevy's, `bevy_prototype_lyon` 0.18.0 on 10 November 2026, a month after it:

```toml
{{#include ../../code/crates/ch08-shapes/Cargo.toml:crates}}
```

### What a shape is

A shape starts as geometry: a rectangle, a circle, a polygon or polyline, an ellipse,
a regular polygon, an SVG path string, or a path built segment by segment with
`ShapePath` (`move_to`, `line_to`, `quadratic_bezier_to`, `cubic_bezier_to`, `arc`,
`close`). `ShapeBuilder` turns geometry into a component:

```rust,ignore
ShapeBuilder::with(&shapes::Circle { radius: 7.0, center: Vec2::ZERO })
    .fill(Color::WHITE)
    .stroke((Color::BLACK, 2.0))
    .build()
```

`build` returns a `Shape`, which holds the path and an optional `Fill` and `Stroke`,
each a color and lyon's options (tolerance, line width, joins, caps). `Shape` requires
`Mesh2d`, `MeshMaterial2d<ColorMaterial>`, `Transform` and `Visibility`, so spawning it
gives an ordinary 2D mesh entity, which Bevy's 2D camera draws like the meshes of Volume
1, Chapter 18. The mesh is empty at first. `ShapePlugin` adds one system,
`mesh_shapes_system`, in `PostUpdate`, after transforms are propagated: for every
`Changed<Shape>`, it tessellates the fill, then the stroke, into one vertex buffer and
replaces the entity's `Mesh2d` with a new mesh.

Two details of that mesh matter for everything that follows. The fill's and the
stroke's colors are *vertex colors*, one per vertex. And the material is the same for
every shape: one white `ColorMaterial`, which the plugin creates once, and which
multiplies the vertex colors by white. A test of the crate shows both:

```rust
{{#include ../../code/crates/ch08-shapes/tests/schematic.rs:entity_test}}
```

The station's 98 vertices are 32 for the fill and 66 for the stroke, which is a band
with an inner and an outer edge.

### The line as entities

`ch08_line_schematic` draws a line of five stations, Saw, Mill, Drill, Wash and
Inspect, with conveyors between them, a rework loop from Inspect back to the Mill, and
a light barrier at the end of each conveyor. The model is a handful of components in
`src/line.rs`, positions included, as a line's layout would give them (Volume 2,
Chapter 1):

```rust
{{#include ../../code/crates/ch08-shapes/src/line.rs:model}}
```

A script changes one thing every second: a station's status, a queue, a sensor. The
schematic, in `src/schematic.rs`, adds its shapes to the model's own entities instead
of spawning a drawing beside them. A station's body is a `Shape` on the station's
entity; its frame and its name are children:

```rust
{{#include ../../code/crates/ch08-shapes/src/schematic.rs:draw_stations}}
```

The systems find new elements with `Added<Station>` and `Added<Conveyor>`, the way
Volume 2's 3D view dresses its stations; an `Add` observer would do as well here, but
in the twin, a loaded scenario's components arrive one at a time, and an observer
would meet a station before its placement. The body is filled white and drawn with a
material of its own, whose color is the status: the reason comes with recoloring. The
name is Bevy's `Text2d`; symbols, and text that stays sharp under zoom, are Chapter 9's
job.

A conveyor gets more pieces: the polyline, with round joins at its bends, an
arrowhead, the slots of its buffer, the filled slots, and a hit area that the section
on picking explains:

```rust
{{#include ../../code/crates/ch08-shapes/src/schematic.rs:draw_conveyors}}
```

### Geometry of your own

A buffer is a row of slots, which no built-in shape draws. Any type that implements
`Geometry` can be built into a shape: its `add_geometry` receives lyon's path builder
and adds whatever subpaths it likes. `SlotRow` adds one closed rectangle per slot:

```rust
{{#include ../../code/crates/ch08-shapes/src/schematic.rs:slot_row}}
```

The row is one shape, one entity and one mesh for all its slots, stroked; the filled
slots are a second `SlotRow` with fewer slots, filled. The arrowhead is a `Geometry`
too, which builds a closed `shapes::Polygon` of three points from a tip, a direction,
a length and a width. Geometry types are plain values: `ShapeBuilder::with(&a).add(&b)`
combines several into one path, as long as they use the same kind of builder (the
built-in shapes and `SlotRow` use lyon's plain `Builder`; `ShapePath`, which takes SVG
arcs, uses its SVG variant).

### Layers

`ColorMaterial` blends by default, so every lyon shape is drawn in Bevy's transparent
2D phase, which sorts by the translation's `z`: higher in front, as Volume 1, Chapter
18 taught. The schematic keeps its layers in one place, the transforms in the code
above: conveyors at 0, their hit areas at 0.05, arrowheads at 0.1, filled slots at
0.15 and their frames at 0.2, sensors at 0.5, stations at 1 with their frames and
names 0.1 and 0.2 above. A child's `z` is added to its parent's, so a station's frame
and name stay in front of its body wherever the station is.

### What a recolor costs

A status changes a few times an hour, and a schematic of a plant may have a few
thousand elements. The obvious way to recolor one is to change its `Shape`:

```rust,ignore
shape.fill = Some(Fill::color(status_color(status)));
```

Since the colors are in the vertices, that changes the `Shape`, and `ShapePlugin`
tessellates the whole path again and makes a new mesh. The second part of
`ch08_tessellation` measures it: a thousand stations, each with its own material, in
a headless app with `ShapePlugin`, recolored every frame one way or the other:

```rust
{{#include ../../code/crates/ch08-shapes/examples/ch08_tessellation.rs:recolor}}
```

```text
1000 stations, median of 60 frames
  nothing changes:           0.05 ms a frame
  recolor through Shape:     3.88 ms a frame (3.83 us a station; 2000 meshes)
  recolor through material:  0.05 ms a frame (0.00 us a station)
```

Through the `Shape`, each station costs about 3.8 µs of tessellation and a new mesh
asset, and the old mesh is freed only a frame later, so a thousand stations keep two
thousand meshes alive. Through the material, the frame costs what a frame without
changes costs. The headless app leaves out the render world, where a new mesh is also
uploaded to the GPU and a changed material only rewrites a few bytes, so the real
difference is larger.

The material works because Bevy's `ColorMaterial` multiplies its color by the vertex
colors. Fill a shape in white, give it a material of its own, and the material's color
*is* the shape's color. The schematic recolors its stations that way:

```rust
{{#include ../../code/crates/ch08-shapes/src/schematic.rs:recolor}}
```

The test pins down the difference: the material leaves the mesh alone, the shape's
color makes a new one.

```rust
{{#include ../../code/crates/ch08-shapes/tests/schematic.rs:recolor_test}}
```

A material multiplies everything its shape draws, fill and stroke alike, so a shape
that needs two colors that change independently becomes two shapes; the station's
body and its frame are separate entities for that reason. What cannot go through a
material is geometry: a queue that grows by a slot, a frame that thickens when its
station is selected, a sensor whose circle is filled while it is blocked. Those
rebuild the `Shape`, which is what lyon is for, as long as it happens rarely:

```rust
{{#include ../../code/crates/ch08-shapes/src/schematic.rs:rebuild}}
```

The program's panel counts the shapes tessellated in each frame, with a system that
counts `Changed<Shape>` just before `ShapePlugin`'s set, `BuildShapes`. In the first
frame it is 40, every element's pieces; after that it is 0 in most frames and 1 when
the script changes a queue or a sensor.

### Strokes and zoom

The wheel zooms, by changing the orthographic projection's `scale`, and every stroke
scales with it: a 3-pixel conveyor is 6 pixels wide at twice the size. For a drawing
that is often right. Where lines should stay thin, the only remedy in lyon is to
tessellate again, at the width in pixels times the projection's scale. The W key
switches the schematic to that:

```rust
{{#include ../../code/crates/ch08-shapes/src/schematic.rs:pixel_strokes}}
```

The cost is the one this chapter keeps returning to: every zoom step rebuilds every
stroke with a `StrokePx`, 25 shapes here. A schematic of thousands of elements would
pay thousands of tessellations per step of the wheel. `bevy_vector_shapes` has widths
in pixels built in, because it draws every frame anyway.

## Picking shapes

A lyon shape is a `Mesh2d`, and Bevy's mesh picking backend ray casts against `Mesh2d`
as well as `Mesh3d` entities. With `MeshPickingPlugin` added, which `DefaultPlugins`
does not do, shapes are pickable with no further code:

```rust
{{#include ../../code/crates/ch08-shapes/examples/ch08_line_schematic.rs:plugins}}
```

Since the station's body is on the station's entity, a click on it is a click on the
station; a click on its frame bubbles up to the station (Chapter 10). The selection is
Chapter 10's: a `Selected` marker, one station at a time, cleared by a click on the
background, where the window is the hit:

```rust
{{#include ../../code/crates/ch08-shapes/src/schematic.rs:select}}
```

Thin lines are hard to hit: a conveyor 3 pixels wide gives the pointer 3 pixels. Each
conveyor therefore has a child with the same polyline stroked 18 pixels wide in
`Color::NONE`. It is drawn, so it is pickable, and fully transparent, so it is never
seen. A hidden shape would not do: by default the backend ray casts only against
entities that are visible in the view. Hovering the hit area hovers the conveyor,
because `Hovered`, which the schematic gives each conveyor, covers its descendants
(Chapter 10):

```rust
{{#include ../../code/crates/ch08-shapes/src/schematic.rs:hover}}
```

Decoration that should never take a hit, the names and the slots, gets
`Pickable::IGNORE`. The arrowhead shares the conveyor's material, so it turns blue with
its line.

## Immediate shapes with bevy_vector_shapes

Some shapes on a schematic are not things. The arc of a gauge that shows a station's
utilization, or a ring that pulses around a station in alarm, is recomputed every
frame, like the oscilloscope traces of Volume 1, Chapter 19; as an entity, it would be
tessellated every frame. `bevy_vector_shapes` draws such shapes the gizmo way, with
what gizmos lack: filled, antialiased in the fragment shader, instanced on the GPU, in
2D and 3D, and optionally turned to face the camera, so that a marker above a 3D
station is always readable.

It has two plugins: `Shape2dPlugin` for 2D cameras, and `ShapePlugin`, which adds the
3D pipeline as well. A system draws with `ShapePainter`, a system parameter that
carries a `ShapeConfig`, like a pen: the color, a transform, `hollow` for an outline
instead of a fill, `thickness`, `cap`, `corner_radii`, and `thickness_type`, which
measures thickness in world units, in pixels or in percent of the screen. Each call,
`painter.circle(r)`, `painter.arc(r, from, to)`, `painter.rect(size)`,
`painter.line(a, b)`, `painter.ngon(sides, r)`, sends one instance for this frame;
`reset` restores the configuration to the plugin's default.

`ch08_gauges` draws an instrument panel for five stations twice, with the painter on
the left and with Bevy's gizmos on the right: an arc gauge for each station's
utilization, a bar for its buffer, and a ring that pulses around the Wash, which is in
alarm:

```rust
{{#include ../../code/crates/ch08-shapes/examples/ch08_gauges.rs:painter}}
```

The painter's arcs run clockwise from straight up. Bevy's gizmo arcs start at $+Y$ and
run counterclockwise, so the gizmo side turns its arcs into place:

```rust
{{#include ../../code/crates/ch08-shapes/examples/ch08_gauges.rs:gizmos}}
```

```sh
cargo run -p ch08-shapes --example ch08_gauges
```

![The same panel twice. Left, bevy_vector_shapes: each gauge is a filled band with round caps over a darker track, each buffer a rounded bar, and the Wash's alarm a smooth red ring. Right, gizmos: a band can only be drawn as lines, here three concentric arcs, and a bar as a frame with a line across it.](../images/screens/ch08_gauges.png)

Gizmos draw lines. A band is three arcs side by side, a bar a frame with a line, and
anything filled would be built from lines too. The painter's shapes are what a panel
needs, and each costs one instance, every frame.

**Retained shapes.** `ShapeCommands` has the painter's API but spawns entities, with a
component per shape (`DiscComponent`, `RectangleComponent` and the others) that the
crate turns into instances every frame. That gives a shape a lifecycle, a transform
and children, but no picking: the crate draws with a pipeline of its own, not with
meshes, and has no picking backend, so neither mesh picking nor anything else sees
its shapes. Anything the user clicks stays with lyon. A `Canvas` draws shapes into a
texture, for a panel that is drawn once and shown many times.

## Shapes and symbols: a division of labor

A schematic has two kinds of content, and the twin's needs both. Lyon's shapes enter
Bevy's own 2D pipeline. Layers, cameras, render layers, transforms, visibility and
picking behave exactly as Volume 1 taught, and each element is an entity that can carry
components: the station it stands for, its `Selected` marker, a reference to its signal.
That makes lyon the right tool for everything in the schematic that the model also has.

The rest has an appearance and a meaning but no state: a standard symbol for each kind
of station, labels, dimension lines, a legend. Someone designed it, often in a drawing
program, and it should be loaded from a file and stay sharp at any zoom. Hence the rule
for the twin's schematic: **lyon for what the model has, symbols and annotations for what
the drawing says.** The plan gave the second half to Vello, a vector renderer. Chapter 9
draws symbols from SVG files as meshes, tessellated by the same lyon, so that both halves
sort, pick and recolor alike, and then draws them with Vello too, to show what each
road gives.

## Putting it together: the line schematic

```sh
cargo run -p ch08-shapes --example ch08_line_schematic
cargo run -p ch08-shapes --example ch08_line_schematic -- --demo
```

The program adds lyon's plugin, mesh picking, the line and the schematic, a 2D
camera, and a panel. With `--demo`, a script drives the mouse's own pointer with
`PointerInput` messages, as Chapter 10's did, so its click goes through mesh picking
and the observer like a real one:

```rust
{{#include ../../code/crates/ch08-shapes/examples/ch08_line_schematic.rs:demo}}
```

![The line after the demo's script: the Wash selected, with a thick blue frame; the rework loop from Inspect back to the Mill under the pointer, blue with its arrowhead; the stations in their status colors, the buffers as rows of slots with the waiting parts filled in, and the light barriers as circles, one of them outlined in red for a bad reading. The panel names the selection and the conveyor, and counts the shapes tessellated in the last frame.](../images/screens/ch08_line_schematic.png)

The Wash, down, is selected; the click landed on its body, the station's own entity.
The pointer rests on the rework loop, 6 pixels beside its center line, where the
3-pixel line itself is not: the hit area caught it. Three parts wait on the Saw's
conveyor, one before the Wash and two on the rework loop, and the light barrier before
the Wash, blocked, is outlined in red, its reading bad. In this frame nothing was
tessellated.

## The twin, version 2

The twin's schematic, `twin2-schematic`, is a crate beside Volume 2's for this chapter
and the next (plan, Sections 9.5 and 9.7), built on 12 November behind a cargo feature,
`schematic`. Its lyon half is this chapter's design: colors that follow the model go
through materials of the elements' own, geometry is rebuilt only when it changes, and
belts get hit areas wider than their lines. Positions come from the layout in the line's
configuration (Volume 2, Chapter 1).

One part of the design did not survive the twin. This chapter put each shape on the
model's own entity, so that picking the shape picked the station. A station of Volume
2's twin already has a transform, at its footprint in the hall, which its 3D models
hang below, and an entity has one transform; so in the twin each drawing is an entity of
its own, related to its station or belt, and a click maps back in one step (Chapter 9).
The drawing reads the model and never writes it. A belt's filled slots follow its load,
and are rebuilt only when the number of parts on it changes:

```rust
{{#include ../../code/twin/crates/twin2-schematic/src/draw.rs:rebuild}}
```

A belt's load changes many times a minute at the twin's speeds, and its count much less
often, so the check keeps lyon's tessellations to the frames that need them. The
schematic does not draw the parts themselves or the line's sensors yet; Exercise 3 shows
how the parts would go. Chapter 9's section on the twin shows the whole piece, with its
symbols and annotations.

## When not to use lyon

**Geometry that changes every frame.** A trajectory, a trace, a rubber-band selection:
each frame would tessellate the shape again and make a new mesh. Gizmos or
`bevy_vector_shapes` draw it for an instance's price.

**Colors that change every frame, through the shape.** Use a material per element, or
per group of elements that always share a color.

**Hundreds of thousands of elements.** Each shape is an entity and a mesh. A field of
that size is one mesh or a shader (Volume 1, Chapters 20 and 25).

**Symbol libraries, drawings made in a drawing program, text under zoom.** Chapter 9
loads SVG files as meshes, draws labels as outlines and rasterizes what a mesh cannot
show, such as gradients. Plots with axes and legends are `egui_plot`'s (Chapter 2).

**3D.** Lyon's shapes are flat. A marker above a 3D station is a
`bevy_vector_shapes` billboard, and a highlight is an outline (Chapter 10).

## Common pitfalls

- **Recoloring through the `Shape`.** The colors are in the vertices: every recolor
  tessellates the path again and makes a new mesh. Fill in white and color through a
  material of the shape's own.
- **One material for two colors.** A material tints fill and stroke alike. Split a
  shape whose fill and stroke change independently into two.
- **Forgetting `MeshPickingPlugin`.** `DefaultPlugins` has no mesh picking; without
  it, shapes are drawn but never hit.
- **Hiding a hit area.** A shape that is not visible is not picked. Make it fully
  transparent instead.
- **Expecting pixel widths.** A stroke's width is in world units and zooms with the
  view; keeping it in pixels means tessellating again at every zoom step.
- **An empty shape.** A path with nothing in it, such as a row of zero filled slots,
  becomes a mesh without vertices, and Bevy warns once per mesh ("contains no
  vertices"). It is harmless; hide the entity if the warning bothers you.
- **A headless app without `Assets<ColorMaterial>`.** `ShapePlugin` stores its shared
  material when it is added; initialize the asset before adding it.

## Summary

- A schematic's elements have an identity: a station's shape is the station. Lyon
  makes them entities with 2D meshes, drawn and picked like any other.
- Tessellation flattens curves within a tolerance and fills or strokes the result
  with triangles; on a curve, each tenth of the tolerance costs about three times the
  vertices.
- A `Shape` holds a path, a fill and a stroke; `ShapePlugin` tessellates it into a
  `Mesh2d` whenever the component changes, with its colors in the vertices.
- Recolor through a material of the shape's own, which multiplies white vertex colors:
  a recolor through the shape cost 3.8 µs and a new mesh per station, through the
  material nothing measurable.
- Geometry that changes rarely is rebuilt; geometry that changes every frame belongs
  to `bevy_vector_shapes` or gizmos. Pixel-wide strokes in lyon cost a tessellation
  per zoom step.
- Mesh picking sees lyon's shapes; a wide, transparent child makes a thin line easy to
  hit, and `Hovered` covers it.
- `bevy_vector_shapes` draws filled, antialiased shapes in immediate mode, with widths
  in pixels if you like, but nothing picks them.

## Exercises

1. **A blinking alarm.** Make a station in `Down` blink between its status color and
   red twice a second, without tessellating anything.
   *Hint:* the station's `OwnMaterial`; check the panel's count stays at zero.

2. **Rounded corners for the rework loop.** Replace the rework conveyor's polyline
   with a path whose corners are arcs of 20 pixels, and compare the vertex counts.
   *Hint:* `ShapePath` with `line_to` and `quadratic_bezier_to`, or lyon's own
   rounded polygon, `shapes::RoundedPolygon`.

3. **Parts on the conveyors.** Draw each waiting part as a small circle moving along
   its conveyor's route, without tessellating per frame.
   *Hint:* one circle shape per part, built once; move it with its `Transform`.

4. **A legend.** Add a legend of the four status colors in the corner of the screen
   that does not zoom or pan with the schematic.
   *Hint:* a second camera with a higher `order` and its own `RenderLayers`, or Bevy's
   UI.

5. **Gauges on the schematic.** Draw each station's utilization as a
   `bevy_vector_shapes` arc above its box, so that the arcs pan and zoom with the
   schematic.
   *Hint:* the painter's transform in world units, from the station's `Place`; widths
   in pixels with `ThicknessType::Pixels`.
