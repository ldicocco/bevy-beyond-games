# Symbols and Annotations

Some drawings are not made of things. The symbol for a saw in a process diagram, the
legend in the corner of a plan, the dimension line between two stations, a note on a
leader that says when a sensor was last cleaned: none of these has state in the model.
They have an appearance that someone designed, often in a drawing program, and they
must look right: thin lines crisp at any zoom, text properly shaped, curves that are
curves.

Chapter 8 drew the line itself, the parts that the model has: stations, conveyors,
buffers and sensors, each a lyon shape on the model's own entity. This chapter adds
what the drawing *says*: standard symbols loaded from SVG files, labels that stay sharp
when an operator zooms in, dimension lines and notes, a legend and a scale bar. The
twin's schematic needs both halves.

The plan for this chapter was a vector renderer, Vello, through the `bevy_vello` crate.
It had no release for Bevy 0.20 when the chapter was written, and no work toward one,
so the chapter took another road, which needs no Bevy crate besides the one Chapter 8
already uses: `usvg` parses and simplifies SVG files, lyon's tessellator turns their
paths into meshes, and `resvg` rasterizes what a mesh cannot show. None of the three
depends on Bevy, and you will see that the road has advantages of its own: the symbols
are ordinary meshes, so they layer, pick and recolor exactly like Chapter 8's shapes.
`bevy_vello` was released for Bevy 0.20 on 7 December 2026, and the chapter now takes
both roads: the meshes first, since the twin's schematic is built on them, and then the
same symbols and labels drawn by Vello, with what that changes and what it costs.

**In this chapter you will learn:**

- what a vector renderer, a tessellator and a rasterizer each do with a drawing, and
  what each costs in resolution
- how `usvg` simplifies an SVG file to groups and paths, and how an asset loader turns
  those paths into meshes
- how to place, recolor, animate and pick symbols, with parts that are entities of
  their own
- why `Text2d` blurs under a zoomed camera, and two ways to keep labels sharp
- when to rasterize instead, with `resvg`, and what that costs
- how to draw annotations in world space and keys in screen space
- how to draw the same symbols and labels with Vello, where Vello's drawings stand
  among Bevy's, and what a frame costs either way

## Three ways to draw a vector drawing

A vector drawing is a list of shapes: paths made of lines and curves, filled or stroked
with a color or a gradient, perhaps clipped, blurred or masked, and text, which is
paths too, once a font has turned the letters into outlines. A screen shows pixels,
so at some point every shape becomes pixels. *When* that happens is the difference
between three kinds of tools.

- A **vector renderer** keeps the drawing as a list and rasterizes it every frame, at
  exactly the size it covers on the screen. Vello does this on the GPU, in compute
  shaders: you give it a *scene*, a recording of fill, stroke, clip and glyph commands,
  and it computes each pixel's coverage. Every feature the renderer supports survives,
  gradients included, and the result is sharp at any zoom, because the zoom is part of
  every frame's work.
- A **tessellator** turns each path into triangles once, as Chapter 8 showed with lyon.
  The GPU then draws those triangles like any mesh, at any size. Straight edges stay
  straight at any zoom; curves stay within the tessellation's tolerance; edges are
  antialiased by the camera's multisampling. What a triangle cannot hold is lost: a
  color can vary only from vertex to vertex, so gradients, blurs and masks have no
  place in a mesh.
- A **rasterizer** turns the drawing into an image once, on the CPU. `resvg` does this
  with every SVG feature. The image is sharp at one size, and blurs or turns blocky
  when magnified beyond it, as any texture does.

| Tool | Becomes pixels | Sharp under zoom | SVG features | In Bevy, a symbol is |
|---|---|---|---|---|
| Vello | every frame, on the GPU | yes | most; not filters, masks or patterns | drawn over its camera's meshes |
| lyon (tessellation) | every frame, from fixed triangles | yes, within a tolerance | paths, fills, strokes | a mesh entity |
| resvg (rasterization) | once, on the CPU | up to its resolution | all | a sprite with an image |

The last column matters as much as the others, and it is where this chapter's road
differs most from Vello's. A tessellated symbol is a `Mesh2d` like Chapter 8's shapes:
it sorts by `z` among them, mesh picking hits its triangles, and a material tints it.
How `bevy_vello` places its drawings among Bevy's own is the question the plan asked
first about using both; the section on Vello near the end of this chapter answers it,
with the chapter's symbols drawn both ways.

## SVG, simplified by usvg

SVG is the drawing format every drawing program exports: an XML document with shapes
(`rect`, `circle`, `polygon`, `path`), groups (`g`) with transforms and opacity, styles
written as attributes or as CSS, references (`use`), gradients, patterns, clip paths,
masks, filters, embedded images and text. Its full specification is large, and a file
from a drawing program uses more of it than you would think: a rectangle with rounded
corners, a style inherited from a group three levels up, a transform on a `use` of a
symbol defined elsewhere.

`usvg` is a parser that does that work once: it reads an SVG document and returns a
*simplified* tree with four kinds of node. A **group** has a transform, an opacity and,
optionally, a clip path, a mask and filters, and keeps the `id` of the element it came
from. A **path** has its geometry (lines and quadratic and cubic Bézier curves only:
every rectangle, circle and arc has become path segments), a resolved fill and stroke,
and its absolute transform. An **image** is an embedded picture. A **text** node has its
spans, and also its glyphs laid out with a font and converted to paths. Styles, CSS,
`use` references and units are resolved. What is left is easy to walk.

The chapter's crate is `code/crates/ch09-symbols/`:

```toml
{{#include ../../code/crates/ch09-symbols/Cargo.toml:crates}}
```

`usvg` and `resvg` share their version, 0.51.0, of 7 December 2026; neither depends on
Bevy, so neither waits for a Bevy release. Since 0.51, usvg asks for fonts through a
trait, `FontResolver`, and only when a text needs one: `select_font` picks a face for a
text's font (its families, weight, style and stretch), `select_fallback` a face for a
character the chosen one lacks, and `load` returns a face's data, by a key the resolver
chose, a `FontKey`. The resolver over a font database, `FontdbResolver`, and with it the
system's fonts, comes with the default features (`fontdb`, which `system-fonts`
implies); the crate turns them off, and usvg then has no fonts at all. A drawing whose
labels changed with the machine that opens it is a poor engineering document, so the
crate's resolver knows one font, Fira Mono, compiled into the program, and nothing
else:

```rust
{{#include ../../code/crates/ch09-symbols/src/lib.rs:fonts}}
```

The one face stands for its family's name and for the generic families `monospace` and
`sans-serif`, and for nothing else: text in a serif family, or in a font the program
does not have, is left out with a warning in the log ("No match for 'serif'
font-family."), not drawn in a font nobody chose. `load` hands usvg the compiled-in
bytes without copying them, and usvg asks for a face's data at most once per document.
Fira Mono is also the family of Bevy's built-in default font (a subset of it), which
keeps the comparisons in this chapter fair. Parsing is one call, with the options, in
which the crate names the family for text that names none, and the resolvers, through
which usvg reaches what a document refers to outside itself, fonts and the files of
`<image>` elements:

```rust
{{#include ../../code/crates/ch09-symbols/src/svg.rs:parse}}
```

### The book's symbols

Standard symbols for production equipment exist: ISO 14617 for diagrams in general, ISO
10628 for flow diagrams of process plants, and most companies keep a library of their
own. The standards' drawings cannot be shipped with a book, so the chapter draws its
own: a saw, a mill, a drill, a washer and an inspection, one per station type of the
twin, in `assets/symbols/`, plus a tank that uses what a mesh cannot show. Each is a
64-unit square of line art in one ink. The washer's file shows the conventions:

```xml
{{#include ../../code/crates/ch09-symbols/assets/symbols/wash.svg}}
```

Two things in it matter to the loader. The spray lines are dashed (`stroke-dasharray`),
which lyon's stroke tessellator cannot do by itself. And the fan's blades are in a group
whose `id` starts with `part-`: the convention by which the loader makes a part of a
symbol into an entity of its own, so that a system can turn it. The inspection symbol
has text, the letters QC, which usvg converts to outlines with the book's font.

## A loader for symbols

The loader follows Chapter 7's: it reads the file through the asset server, builds
meshes as labeled sub-assets, and keeps a little information about what it did. Its
settings say how fine the curves are and whether the symbol keeps its colors:

```rust
{{#include ../../code/crates/ch09-symbols/src/svg.rs:settings}}
```

The tolerance is in the drawing's units, as in Chapter 8. A symbol 64 units wide shown
at 64 pixels has an error of a fiftieth of a pixel at the default, 0.02; magnified to
400 pixels, an eighth, which nobody sees.

The asset holds the meshes, the drawing's size, a few numbers, the list of features it
could not draw as written, and the parsed tree, which a rasterizer can use later:

```rust
{{#include ../../code/crates/ch09-symbols/src/svg.rs:asset}}
```

### From paths to triangles

`tessellate` walks the tree and fills two kinds of buffer: one for the symbol's body,
and one per part. Groups are walked recursively; a group named `part-...` starts a new
part, whose pivot is the middle of its bounding box; text is walked through its
flattened outlines; an image is reported and skipped:

```rust
{{#include ../../code/crates/ch09-symbols/src/svg.rs:walk}}
```

`check` is where the loader admits its limits. A filter, a clip path, a mask or a blend
mode is something a mesh with vertex colors cannot do, and rather than fail, the loader
draws the group without it and records a line. A group's opacity is multiplied into
each path's color, which is exact as long as the group's paths do not overlap: SVG
composites a translucent group as a whole, and two overlapping paths of one group would
otherwise show their overlap.

A path is filled, then stroked, or the other way around if its `paint-order` says so,
each tessellated by lyon into the layer's buffers with the paint's color in every
vertex, as lyon's own shapes do:

```rust
{{#include ../../code/crates/ch09-symbols/src/svg.rs:path}}
```

Three details deserve a word. The fill rule, nonzero or even-odd, decides which parts of
a self-intersecting path are inside; lyon has both. Dashes come from tiny-skia, the
geometry library usvg brings along: `Path::dash` cuts a path into its dashes, and lyon
strokes each as a short open path. And a stroke's width scales with its transform, as in
SVG; the loader multiplies it by the square root of the transform's determinant, which is
exact for the uniform scales symbols use.

Colors are where a mesh shows its nature:

```rust
{{#include ../../code/crates/ch09-symbols/src/svg.rs:color}}
```

The GPU interpolates vertex colors linearly across each triangle, which could show a
linear gradient between two stops exactly, if the tessellation put vertices where the
gradient starts and ends; lyon puts them where the geometry needs them. The loader keeps
it simple and honest: a gradient becomes the average of its stops, and the asset says
so. With `monochrome`, every color becomes white with its opacity kept, so that a
material's color is the symbol's color, the trick of Chapter 8's stations.

The last step converts usvg's path segments into a lyon path, through the node's
absolute transform, around the layer's origin, and with SVG's downward y turned up:

```rust
{{#include ../../code/crates/ch09-symbols/src/svg.rs:to_lyon}}
```

### The asset loader

The loader itself parses, tessellates, logs each approximation as a warning, and adds
the meshes as labeled sub-assets, `Body` and `Part/<name>`:

```rust
{{#include ../../code/crates/ch09-symbols/src/svg.rs:loader}}
```

Two tests pin down its behavior. The saw's blade is a part, centered on its hub, two
units above the drawing's middle because the hub is two units above it in the file:

```rust
{{#include ../../code/crates/ch09-symbols/tests/symbols.rs:parts_test}}
```

And the tank, drawn with two gradients and a drop shadow, is reported, not silently
flattened:

```rust
{{#include ../../code/crates/ch09-symbols/tests/symbols.rs:approximations_test}}
```

### What it costs

`ch09_symbol_costs` parses each symbol and tessellates it at three tolerances, then
rasterizes it and builds labels, which the later sections use:

```sh
cargo run -p ch09-symbols --example ch09_symbol_costs
```

```text
1. Parse with usvg, tessellate with lyon (median of 50)
   symbol   parse  tolerance  paths  vertices  triangles  tessellate
   saw       0.02 ms        0.1      6       265        247    0.011 ms
   saw       0.02 ms       0.02      6       405        387    0.015 ms
   saw       0.02 ms      0.005      6       713        695    0.022 ms
   ...
   wash      0.02 ms        0.1      9       386        326    0.018 ms
   wash      0.02 ms       0.02      9       724        664    0.027 ms
   wash      0.02 ms      0.005      9      1374       1314    0.045 ms
   ...

   What the tessellation could not draw as written:
   saw      parts: blade
   wash     parts: fan
   tank     a filter (blur, shadow): left out
   tank     a linear gradient: drawn in the average of its stops
```

A symbol costs a few hundred vertices and a few hundredths of a millisecond to parse
and tessellate, once, when it loads. After that it costs what any small mesh costs. A
quarter of the tolerance adds 75 to 90 % more vertices, a little less than the doubling
that Chapter 8's square-root rule predicts for curves, because straight segments cost the
same at any tolerance. The washer is the largest: its dashed spray lines become eighteen
short strokes, each with two round caps.

## Symbols in the world

A symbol is placed by an entity with a `Symbol` component, a handle to the asset. When
the asset is loaded, or reloaded because its file changed, a system gives the entity
its meshes as children, each with a material of its own:

```rust
{{#include ../../code/crates/ch09-symbols/src/svg.rs:spawn}}
```

The material per mesh costs little and buys two things: a color per instance, and, with
the asset's parts, a transform per part. Hot reloading comes with the asset server
(Volume 1, Chapter 16): edit `wash.svg` in a drawing program while the program runs, and
the `Modified` event replaces the meshes. A test checks the shape of the result:

```rust
{{#include ../../code/crates/ch09-symbols/tests/symbols.rs:spawn_test}}
```

### On the line

`ch09_annotated_line` puts a symbol above every station of Chapter 8's line. The station
types are the stations' names here; the twin takes them from its view configuration. The
symbols are loaded monochrome, through a load builder with settings:

```rust
{{#include ../../code/crates/ch09-symbols/examples/ch09_annotated_line.rs:add_symbols}}
```

Since every symbol is white in its vertices, its materials decide its color: ink, and
red while the station is down. A status change rewrites a few material colors, the cost
Chapter 8 measured as nothing measurable:

```rust
{{#include ../../code/crates/ch09-symbols/examples/ch09_annotated_line.rs:tint_symbols}}
```

The station's body already shows the status in its fill, so the red symbol is a second,
redundant cue, which is good practice for a drawing that some readers see without color.

### Parts that move

The plan for this chapter animated symbols with Lottie files, animations exported from
design tools, which `bevy_vello` plays through `velato` (its `lottie` feature, which this
chapter leaves off). A mesh-based symbol has a
simpler mechanism, and in a twin a better one: a part is an entity centered on its
pivot, so turning it is a rotation of its transform, driven by the model:

```rust
{{#include ../../code/crates/ch09-symbols/examples/ch09_annotated_line.rs:turn_parts}}
```

The saw's blade and the washer's fan turn while their station runs and stop when it
does not. That is less than an animation tool can do: no easing curves designed by
someone else, no shapes morphing into others. For a process display it is usually what
you want. Motion draws the eye, so it should say something about the process, and here
it says exactly one thing.

### Picking

A symbol is meshes, so Bevy's mesh picking sees it, triangle by triangle: a click
between the saw's teeth misses, a click on a tooth hits. The meshes are children of the
symbol's entity, itself a child of the station, so the click bubbles up to the station,
and Chapter 8's observer selects it. `bevy_vello`'s picking, by comparison, tests an
entity's bounding box, which for a ring or a diagonal line covers mostly empty space.
Decoration that should never take a hit, labels and dimension lines here, gets
`Pickable::IGNORE`.

### Layers

Symbols, conveyors, stations and labels are all meshes whose material blends, so they
are all drawn in Bevy's transparent 2D phase and sorted by their `z` (Chapter 8). The
annotated line puts each symbol 0.3 above its station's body, in front of the station's
frame (0.1) and name (0.2), and a part goes 0.001 above its symbol's body. There is no layer of its
own to fit in between, which is the question a vector renderer raises (the section on
Vello shows its answer).

## Text that stays sharp

A schematic is full of text: names, values with units, dimension labels, notes. Volume
1, Chapter 18 drew labels with `Text2d`, and Chapter 8 named its stations that way. In a
drawing that operators zoom into, `Text2d` has a limit that its documentation does not
make obvious: it rasterizes its glyphs into a font atlas at its font size times the
*render target's* scale factor, the window's, and never looks at the camera's
projection. In Bevy 0.20, `update_text2d_layout` takes the scale factor from
`Camera::target_scaling_factor`. Zoom the camera in four times, and each glyph's pixels
are magnified four times, smoothed by the texture filter into a blur.

`ch09_symbol_sheet` shows it with two cameras on one world. The left view, at a zoom of
1, shows every symbol of the chapter with its name, and a framed cell; the right view
shows the cell four times as large:

```rust
{{#include ../../code/crates/ch09-symbols/examples/ch09_symbol_sheet.rs:zoom_camera}}
```

```sh
cargo run -p ch09-symbols --example ch09_symbol_sheet
```

![Left, at a zoom of 1: the six symbols as meshes, each named in outline text, and the tank once more as resvg draws it, with its metal gradient, its blue level gauge and a soft shadow; the tessellated tank beside it is flat gray. Below, the framed cell. Right, the cell four times as large: the saw as a mesh is crisp, the same saw as a 64-pixel image is blurred; of the three labels "Mill 87.5 %", the first, Text2d, is blurred, the second, Text2d rasterized for the zoom, and the third, outlines, are sharp.](../images/screens/ch09_symbol_sheet.png)

The cell holds the saw twice, as a mesh and as an image of 64 pixels, and one label three
ways. The first is plain `Text2d`, blurred at four times its size. The other two are
the two remedies.

### Rasterize again for the zoom

The first remedy keeps `Text2d` and asks it for more pixels. If a label's font size is
multiplied by the zoom and its transform scaled down by the same factor, it covers the
same part of the world, and Bevy rasterizes its glyphs at the size they appear:

```rust
{{#include ../../code/crates/ch09-symbols/src/text.rs:sharp_text}}
```

The zoom is rounded up to a power of two, 1, 2, 4 or 8, for a reason in Bevy's font
atlas: glyphs are cached by font, size and a few other properties (`FontAtlasKey`), so
every distinct size gets its own atlas, and a label whose size followed the zoom
continuously would fill memory with sizes used for one frame. With four levels, each
glyph is rasterized at most four times. Every level change also lays out every such
label again, so a drawing with thousands of labels pays a noticeable frame when the zoom
crosses a power of two. Below a level's zoom the glyphs are a little larger than their
pixels, which the texture filter handles well.

### Draw the glyphs as outlines

The second remedy treats a label like a symbol: lay the text out, turn the glyphs into
paths, tessellate the paths. usvg does the first two steps for SVG text, with shaping
(kerning, ligatures, any script the font covers), so a label becomes a one-line SVG
document:

```rust
{{#include ../../code/crates/ch09-symbols/src/text.rs:outline_text}}
```

A system builds the mesh whenever the label changes, with a material of the label's
own, white outlines tinted by its color:

```rust
{{#include ../../code/crates/ch09-symbols/src/text.rs:build_outline_text}}
```

Part 3 of `ch09_symbol_costs` measures it:

```text
3. Outline labels: layout, outlines and tessellation (median of 50)
    4 characters    143 vertices   0.030 ms   Mill
   20 characters   1028 vertices   0.194 ms   Mill  87.5 %  55.0 s
   39 characters   2171 vertices   0.675 ms   Nozzle 3 replaced on 11 November, 60 °C
```

About 50 vertices per character, and 8 to 17 µs, more per character in longer lines. A dimension
label that never changes costs that once. A value that changes every second costs it
every second, which is fine for dozens of values and not for thousands; Chapter 8's rule
about geometry that changes every frame applies to text as geometry too.

### Which to use

At the size it was set for, a label looks the same all three ways: in the figure's left
view, the cell's labels are hard to tell apart. Outlines are not hinted and their edges
are antialiased by the camera's multisampling, four samples per pixel, rather than by
the rasterizer's exact coverage, so at the smallest sizes Bevy's own glyphs have the
edge in principle. Under zoom the choice is clear:

- **`Text2d`** for labels at a fixed size on the screen, or in a view that does not zoom.
  Panels, keys and the legend below are Bevy UI, which has the same property.
- **`SharpText`** for many labels in a zoomable view whose text changes often: values
  that update every second. The text stays Bevy's, with its layout and its atlas.
- **`OutlineText`** for labels that belong to the drawing: names, dimensions, notes.
  They zoom without limit, rotate with the drawing, sort and pick like the rest of it,
  and cost a few microseconds per character when they change.

Vello's `VelloText2d` is a fourth way, sharp at any zoom like outlines and laid out
again in every frame; the section on Vello shows it and measures it.

## When a mesh is not enough: resvg

The tank in the figure is the case tessellation cannot handle: a metal gradient across
the vessel, a gradient in the level gauge, and a soft shadow beneath. The loader draws it
flat and gray and says so. For drawings like that, an illustration, a logo, a photo-like
icon, a rasterizer is the right tool. resvg renders the very tree usvg parsed, with every
feature, into a tiny-skia pixmap:

```rust
{{#include ../../code/crates/ch09-symbols/src/raster.rs:rasterize}}
```

A `RasterSymbol` component shows a symbol as a sprite of its image, at a chosen number of
pixels per unit, rasterized again when that changes:

```rust
{{#include ../../code/crates/ch09-symbols/src/raster.rs:raster_symbol}}
```

Part 2 of `ch09_symbol_costs` shows what images cost:

```text
2. Rasterize with resvg (median of 20)
   symbol    64 px            256 px           1024 px
   saw        0.10 ms    16 KiB    0.42 ms   256 KiB    2.99 ms  4096 KiB
   mill       0.04 ms    16 KiB    0.20 ms   256 KiB    2.29 ms  4096 KiB
   ...
   tank       0.10 ms    16 KiB    0.70 ms   256 KiB    8.77 ms  4096 KiB
```

Time and memory grow with the square of the size. At 64 pixels a symbol takes a twentieth
to a tenth of a millisecond and 16 KiB; at 1024 pixels, enough for a 64-unit symbol at a
zoom of 16, it is 4 MiB each, and the tank, with its blur, takes 9 ms, more than half a
frame. With resvg 0.50 it took 34 ms there, two frames: 0.51 hands filters to a new
crate, filtra, which runs them with the processor's SIMD instructions (NEON on this
Mac), and draws the other symbols in the same time as before. Rasterizing again at every
zoom step, as `SharpText` does, works for a few images; the [R] key of the symbol sheet
does it for the cell's saw, which comes out as sharp as the mesh. For a drawing of
hundreds of symbols, keep rasterized images for what needs them and tessellate the rest.
Vello, at the end of the chapter, draws the tank's gradients at any zoom, but not its
shadow.

## Annotations

Annotations are what a technical drawing adds to the picture: dimensions, notes, a
legend, a scale. Two kinds of space are involved, as in Volume 1, Chapter 18. A dimension
or a note belongs to the drawing: it pans and zooms with it, so it is lyon shapes and
outline text in world space. A legend or a scale bar belongs to the window: it stays in a
corner at a fixed size, so it is Bevy UI.

### Dimension lines

A dimension in a technical drawing has a recognizable form: two extension lines that
start a little off the measured element and run a little past the dimension line, the
dimension line itself with an arrowhead at each end, and the value above its middle,
readable from below or from the right:

```rust
{{#include ../../code/crates/ch09-symbols/src/annotate.rs:dimension}}
```

The shapes are combined with `ShapeBuilder::add`, as Chapter 8 combined its geometry:
one entity for the thin lines, one for the arrowheads, and the label. A dimension that
changes, because its stations moved, despawns its children and draws them again.

### Leaders

A leader points from a note to what it is about: a dot on the element, a line, a short
horizontal shoulder, and the note's text beside it, on the side away from the element:

```rust
{{#include ../../code/crates/ch09-symbols/src/annotate.rs:leader}}
```

The annotated line spawns its annotations from data: dimensions between neighboring
stations, from the tops of their symbols, and the whole line above; notes on a light
barrier and on the rework loop:

```rust
{{#include ../../code/crates/ch09-symbols/examples/ch09_annotated_line.rs:annotations}}
```

### Keys in screen space

The legend is a column of swatches and names in a bordered box, built from a list:

```rust
{{#include ../../code/crates/ch09-symbols/src/annotate.rs:legend}}
```

A scale bar is the one key that must know the camera: its width in pixels is its length
in world units divided by the projection's scale, the world units per logical pixel:

```rust
{{#include ../../code/crates/ch09-symbols/src/annotate.rs:scale_bar}}
```

The annotated line puts both in the window's lower corners:

```rust
{{#include ../../code/crates/ch09-symbols/examples/ch09_annotated_line.rs:ui}}
```

## Putting it together: the annotated line

```sh
cargo run -p ch09-symbols --example ch09_annotated_line
cargo run -p ch09-symbols --example ch09_annotated_line -- --demo
```

The program adds Chapter 8's line and schematic, lyon's plugin, mesh picking and the
chapter's plugins, and a camera that zooms with the wheel and pans with the right
button. With `--demo`, the mouse's own pointer clicks the Wash's symbol, on the left wall
of its basin, as Chapter 8's demo clicked its body.

![The line of Chapter 8 with a symbol above every station: a saw, a mill, a drill, a washer and an inspection lens with QC. The Wash is down, so its body is red and its symbol is drawn in red; it is selected, with a thick blue frame, by the demo's click on its symbol. Dimension lines in blue run above the symbols, 5.00 m between neighbors and 20.00 m over the whole line. Leaders point at the light barrier before the Wash ("B3 cleaned on 11 Nov") and at the rework loop. A legend of the four status colors sits in the lower left corner, a 2 m scale bar in the lower right.](../images/screens/ch09_annotated_line.png)

The click landed on a mesh of the washer's symbol, bubbled up through the symbol's
entity to the station, and selected it: the panel names the Wash. The Wash is down, so
its symbol is red; the Saw runs, and its blade has turned since the start, which the
still image can only show as teeth at a different angle from the sheet's. Seven outline
labels were built when the annotations appeared, in about 1.4 ms together, and none since:
nothing in the annotations changes.

Zoom in with the wheel. Everything in the drawing stays sharp, the symbols, the
dimension labels and the notes, while the stations' names, which are Chapter 8's
`Text2d`, blur. The scale bar grows with the zoom and the legend does not.

## The twin, version 2

The twin's schematic, `twin2-schematic`, is the piece Chapters 8 and 9 planned together:
Chapter 8's shapes for the line and this chapter's symbols and annotations, in a tab of
the workbench. It was built on 12 November, the day this chapter stopped waiting for
Vello, behind a cargo feature, `schematic`, which the engineering tool leaves off by
default, as it does the particles and the outlines, so that Chapter 16's measured build
is unchanged:

```sh
cargo run -p twin2-schematic --example twin2_schematic -- --demo
cargo run -p twin2-studio --features schematic
```

The first command, from `volume-3/code/twin/`, runs the twin with nothing but the
schematic; the second, the engineering tool with it in a tab. The crate copies this
chapter's loader, as the twin's workspace copies Chapter 7's: without the parsed tree,
since the twin rasterizes nothing, and with one addition, since render layers are not
inherited: a symbol's meshes take their symbol's layers and pickability.

### Drawings beside the model

Chapter 8 put each shape on the model's own entity, so that the shape *was* the
station. In the twin that cannot work. Volume 2's view gives every station a transform
at its footprint in the hall, and every belt and part meshes and transforms of their
own in 3D, and an entity has one transform. So each drawing is an entity of its own,
one relationship away from what it stands for:

```rust
{{#include ../../code/twin/crates/twin2-schematic/src/draw.rs:relationship}}
```

Systems draw every station and belt that has no `Drawings` yet, at 40 units to the meter
of the line's layout: the hall's x is the drawing's x, and its z, across the hall, is
the drawing's y, downward. The relationship keeps what Chapter 8 wanted from shapes on
the model: a drawing despawns with its station (`linked_spawn`), the systems that recolor
and rebuild read the model through `DrawingOf`, and a click maps back to the station in
one step:

```rust
{{#include ../../code/twin/crates/twin2-schematic/src/draw.rs:select}}
```

The click sets Chapter 10's `Selected` marker and Volume 2's `SelectedStation`, so the
scene, the station table and the inspector follow, and a selection made in any of them
thickens the station's frame in the schematic. Recoloring is Chapter 8's: a status
change writes the body's material, and a test checks that nothing is tessellated and that
a breakdown turns the symbol red through its materials too.

### Symbols from the view configuration

The view configuration of Chapter 7 names a model file per station type; it now names a
symbol file per type too:

```toml
{{#include ../../code/twin/crates/twin2-viz-extras/assets/views/line1.view.toml:symbols}}
```

A new symbol is a change of data, hot reloaded like the models. The symbols load
monochrome, are inked or red as in the annotated line, and their parts turn at half a
turn per second of wall-clock time while their station works, whatever the twin's speed:
at 60 times real time, a turning blade at the simulation's pace would only flicker.

### Annotations

Each station shows its name and its utilization, "67.3 % busy", as outline labels; the
utilization is formatted at most once a second of wall-clock time and rebuilt only when
its text changes, which keeps the twin's labels within the cost the chapter measured.
Each belt gets a dimension between the centers of its stations, "7.00 m" on line 1, from
the layout. The program `twin2_schematic` adds a legend of the status colors in Bevy UI;
in the workbench, the station table says the same in words.

### One more camera in the window

The schematic has its own render layer, 3, and its own 2D camera, drawn after the 3D
view and before the workbench's egui. Fitting it to the tab is Chapter 2's
`fit_scene_camera` again, for a `SchematicTab`. Two cameras with viewports in one window
held a surprise. They share the window's textures, and only the first camera of a frame
clears them, all of them, whatever its viewport. And a camera with a viewport that
renders second gets no multisample writeback by default (`MsaaWriteback::Auto` writes
back only for a full-window camera), so its multisampled pass replaced what the 3D view
had drawn. The symbol sheet's two 2D cameras showed nothing of the kind; a 2D camera
after a 3D one did. The schematic's camera therefore writes back always, clears to
transparent, and draws its own sheet of paper:

```rust
{{#include ../../code/twin/crates/twin2-schematic/src/camera.rs:camera}}
```

The twin picks stations in 3D by their colliders (Chapter 10), and mesh picking would make
every 3D mesh pickable a second time. The schematic's plugin therefore restricts mesh
picking to what carries a marker, its camera and its shapes:

```rust
{{#include ../../code/twin/crates/twin2-schematic/src/lib.rs:plugin}}
```

![The twin's schematic of line 1 at 03:30 of simulated time, at ten times real time: five stations seven meters apart, with dimension lines along the top. The Saw is blocked, ochre, with all four places of its belt filled; the Mill is down, its body and its symbol red; the Drill and the Wash work, green; Inspect is starved, gray. Each station shows its utilization below, from 51.1 % at Inspect to 92.1 % at the Mill. The Wash is selected by the demo's click, with a thick blue frame, and a legend of the status colors stands in the lower left corner.](../images/screens/ch09_twin_schematic.png)

Five tests, on line 1 loaded as Volume 2 loads it, pin the piece down: every station and
belt is drawn, with only the blade and the fan as parts; a status change recolors without
a new mesh; a change of a belt's load rebuilds only its slots, and only when the count
changes; every station type of the view configuration has a symbol that loads with no
approximation; and a click on a symbol selects its station.

## Vello beside the meshes

`bevy_vello` is the integration of Vello with Bevy, from the Linebender project, which
maintains Vello, usvg and resvg too. Its release for Bevy 0.20, 0.15.0, came on
7 December 2026, with Vello 0.12. The chapter adds it to its crate with two features,
`svg` for files and `text` for labels, and leaves `lottie` and `picking` off:

```toml
{{#include ../../code/crates/ch09-symbols/Cargo.toml:vello_crates}}
```

On Linux, the `text` feature finds system fonts through fontconfig, which the build
links: install `libfontconfig1-dev` (Debian, Ubuntu) or `fontconfig-devel` (Fedora)
first. macOS and Windows need nothing.

`VelloPlugin` renders, and a camera shows Vello's drawings if it carries `VelloView`. The
drawings are components on entities with a transform, like Bevy's own:

- **`VelloScene2d`** holds a Vello scene, built by a system with kurbo shapes and peniko
  brushes, which the crate re-exports. `UiVelloScene` holds one inside a UI node.
- **`VelloSvg2d`** shows a `VelloSvg` asset, an SVG file encoded once as a scene by
  `vello_svg`, centered on its entity, and given a bounding box.
- **`VelloText2d`** lays out a text with parley, in a `VelloFont`, and draws the glyphs
  as outlines.
- **`VelloLottie2d`**, with `lottie`, plays a Lottie animation through `velato`.
- With `picking`, a pointer hits an entity's axis-aligned bounding box.

Vello renders all of them every frame at the size they cover: no tessellation tolerance,
no atlas, gradients included. The rest of this section draws the chapter's symbols and
labels with it, and shows what that keeps, what it loses, where the drawings stand among
the meshes, and what a frame costs.

### Three loaders for one file

The chapter's mesh loader reads `.svg` files, and so does `bevy_vello`'s, and so does a
third, below. Bevy
chooses among loaders of one extension by the asset type the handle asks for, so
`asset_server.load::<VectorSymbol>` and `asset_server.load::<VelloSvg>` on one file give
two assets, one per loader. Two loaders of the *same* asset type for one extension would
conflict, and need a `.meta` file per asset to choose.

`bevy_vello`'s loader parses with `usvg::Options::default()`, whose font database is
empty. The inspection symbol's letters "QC" then have no font, and they vanish, with a
warning in the log ("No match for 'Fira Mono'"). The chapter therefore loads symbols for
Vello as an asset of its own, parsed with the book's font, as the mesh loader parses:

```rust
{{#include ../../code/crates/ch09-symbols/src/vello.rs:asset}}
```

`vello_svg` 0.12 brings its own usvg, 0.48, beside the chapter's 0.51, and 0.48 takes
its fonts as usvg did up to 0.50, as a fontdb database in its options
(`Options::fontdb`). The chapter's `BookFont` cannot serve it, so the Vello loader gets
the same choice in 0.48's terms, a database with the book's font and nothing else, in
which the generic families `monospace` and `sans-serif` name Fira Mono:

```rust
{{#include ../../code/crates/ch09-symbols/src/vello.rs:fontdb}}
```

A test checks what the font changes: the inspection symbol has one more path with it,
the outlines of "QC":

```rust
{{#include ../../code/crates/ch09-symbols/tests/vello.rs:font_test}}
```

Vello draws more of SVG than a mesh can, but not everything. `vello_svg` skips filters
and masks without a word, leaves embedded images to its sink, which a scene ignores, and
marks a pattern with a translucent red box. The loader looks for them and reports them,
as the mesh loader reports its approximations:

```rust
{{#include ../../code/crates/ch09-symbols/src/vello.rs:omissions}}
```

```rust
{{#include ../../code/crates/ch09-symbols/src/vello.rs:loader}}
```

Of the chapter's symbols, only the tank is reported: its gradients Vello draws exactly,
and its shadow, a blur filter, it leaves out.

### One ink, one scene

A Vello scene is a recording of drawing commands, and `vello_svg` writes into anything
that implements its `RenderSink` trait: a scene does, and so can a type of your own. The
chapter's `Inked` sink sits between the two and replaces every paint with one ink,
keeping its opacity, which is what `monochrome` and a material's color do for a mesh:

```rust
{{#include ../../code/crates/ch09-symbols/src/vello.rs:inked}}
```

```rust
{{#include ../../code/crates/ch09-symbols/src/vello.rs:scene}}
```

A scene cannot be tinted after it is encoded, so a red symbol is a scene of its own. The
obvious component for a scene made in code is `VelloScene2d`, one per entity. It is also
the expensive one. `bevy_vello` copies every `VelloScene2d` into the render world in every
frame, and with 5,000 symbols that copy took a frame from 6.2 ms to 10.3 ms. A
`VelloSvg` is an asset, which the render world reaches by its handle. So
`VelloSymbol2d`, the component a symbol entity carries, keeps one `VelloSvg` per symbol
and ink and gives each entity a `VelloSvg2d` with it, as meshes share a material:

```rust
{{#include ../../code/crates/ch09-symbols/src/vello.rs:shared}}
```

A file that is saved again, with hot reloading, drops every scene made from it, and each
entity gets a new one. A test loads the washer through the asset server and checks the
sharing:

```rust
{{#include ../../code/crates/ch09-symbols/tests/vello.rs:scene_test}}
```

### Labels

`VelloText2d` takes a `VelloFont` handle, and here the crate has a trap. `VelloFont` has
a constructor, `VelloFont::new`, that takes the font's bytes, and the chapter compiles
the book's font in already. A label in a font made that way draws nothing: only the
crate's font loader registers a font with parley, the layout engine. So the font is
loaded from its file, the same file the chapter compiles in:

```rust
{{#include ../../code/crates/ch09-symbols/src/vello.rs:label}}
```

### Where Vello's drawings stand

`ch09_vello_sheet` draws the symbols three ways, and the symbol sheet's framed cell twice
as large again, with Vello beside the meshes:

```sh
cargo run -p ch09-symbols --example ch09_vello_sheet
```

Both cameras get `VelloView`:

```rust
{{#include ../../code/crates/ch09-symbols/examples/ch09_vello_sheet.rs:cameras}}
```

The three rows load each file three times, and the handle's type picks the loader:

```rust
{{#include ../../code/crates/ch09-symbols/examples/ch09_vello_sheet.rs:rows}}
```

The cell puts the saw in it twice, as a mesh and as a Vello scene, side by side at
`z` = 0, and in front of each a translucent blue square at `z` = 5, a mesh like the
frame and the labels around it:

```rust
{{#include ../../code/crates/ch09-symbols/examples/ch09_vello_sheet.rs:cell}}
```

![Left, at a zoom of 1, the six symbols in three rows. The meshes, first, draw the tank flat and gray. The second row, through bevy_vello's own loader, draws the tank's gradients but not its shadow, and the inspection symbol without its letters "QC". The third row, through the chapter's loader, has "QC" and draws the washer in red ink. Below, the framed cell. Right, the cell four times as large: the mesh saw lies under its blue square, while the Vello saw stands above its own; the label "Mill 87.5 %" is sharp both as outlines and as Vello text.](../images/screens/ch09_vello_sheet.png)

The second row shows the two losses of `bevy_vello`'s loader that the chapter's loader
repairs or reports: the inspection symbol has lost its letters, and the tank its shadow,
which the third row cannot bring back either. The tank's gradients, which a mesh cannot
hold, are back in both.

The cell answers the question the plan asked first. The blue square in front of the mesh
saw covers it, as `z` says. The square in front of the Vello saw does not: the saw is
drawn over it, though the square's `z` is 5 and the saw's 0. `bevy_vello` renders a
camera's Vello drawings into a texture of its own, the size of the camera's viewport, and
draws that texture over the camera's image after Bevy's 2D pass, which has drawn every
mesh of the camera, sorted by `z`, and before post-processing. Vello's drawings are
sorted by `z` among themselves, and stand above all of the camera's meshes. A
schematic that used both would be drawn in two bands: the meshes, then everything Vello
draws. A selection frame, a highlight or a slot of the conveyor drawn as a mesh would
lie under every Vello symbol.

What must stand in front of Vello's drawings needs a later camera, as the twin's
schematic already has one camera after another (the section on the twin), or Bevy UI,
which a camera draws after its 2D pass and Vello's texture. Within one camera there is no
`z` that puts a mesh in front of a Vello drawing.

The right view's labels are the second answer. Zoomed four times, the Vello label is as
sharp as the outline label, with no atlas level to choose: parley lays it out, and Vello
draws its glyphs at the size they cover, every frame. With [Z] the right view zooms to
2, 4 or 8 times, and both stay sharp at every zoom.

### What a frame costs

The mesh road pays when a symbol loads and when a label changes; Vello pays in every
frame, at the size the drawings cover. `ch09_vello_costs` puts 100 to 5,000 symbols and
100 or 1,000 labels in a grid that fills the view, as meshes and by Vello. It renders
offscreen at 1280 by 720 pixels with four samples per pixel, without a window, which
would pace the frames to the display, and waits for the GPU at the end of every frame,
as Chapter 12's particle budget does, so that a frame's time includes the GPU's work:

```sh
cargo run -p ch09-symbols --example ch09_vello_costs
```

```text
drawn              count   frame time: mean    worst
nothing                0        1.33 ms     1.61 ms
symbols, meshes      100        1.41 ms     1.93 ms
symbols, Vello       100        2.20 ms     2.65 ms
symbols, meshes     1000        1.48 ms     1.87 ms
symbols, Vello      1000        2.74 ms     3.40 ms
symbols, meshes     5000        2.00 ms     2.85 ms
symbols, Vello      5000        6.23 ms     6.71 ms
labels, outlines     100        1.50 ms     1.90 ms
labels, Vello        100        2.44 ms     3.00 ms
labels, outlines    1000        2.33 ms     2.94 ms
labels, Vello       1000        6.37 ms     7.67 ms
```

The figures are from the M4 Pro the book was measured on, the mean of 120 frames after 60
of warm-up; three runs agreed within 0.15 ms in the means, 0.25 ms for 1,000 Vello labels.
Vello costs about 0.9 ms a frame before it draws anything, its compute passes and the
canvas, and then about 0.8 µs per symbol per frame. A mesh symbol costs about 0.1 µs:
5,000 symbols take 0.7 ms as meshes and 4.9 ms through Vello. Labels differ more:
`VelloText2d` is laid out by parley in every frame, about 4.4 µs per label per frame,
5 ms a frame for 1,000 of them. An outline label costs about 0.9 µs per frame once it is
built; its price is the 8 to 17 µs per character it takes to build, paid when the text
changes. A value that changes every frame costs Vello nothing more; one that changes
once a second is far cheaper as outlines.

None of it is much for a schematic of a few hundred elements: Vello's frame stays under
3 ms up to a thousand symbols. The difference grows with the drawing, and with the zoom
too: Vello's work follows the area its drawings cover, while a mesh's barely changes.

### Which road for the schematic

The twin's schematic stays on meshes, for four reasons this section measured or showed:

- **Layering.** The schematic's selection frame, the conveyors' slots and the status
  fills are meshes that must stand in front of or behind a symbol, by `z`. With Vello
  every symbol would stand above all of them.
- **Parts that move.** A Vello symbol is one scene; turning the saw's blade would need a
  sink that writes each part into a scene of its own, and an entity per part, which is
  the mesh loader again with Vello's encoding in place of lyon's.
- **Picking.** Mesh picking hits a symbol's triangles; `bevy_vello`'s picking, its
  bounding box.
- **Cost.** Every frame against once, at a size of drawing where neither matters yet.

Vello is the better tool for what the meshes cannot do: gradients and drawings made by
designers, a view that is mostly vector artwork, text that stays sharp at any zoom
without atlas levels, and Lottie animations. With both in one program, draw the model's
elements as meshes, and give Vello what lies above them all, or a camera of its own.

## When not to use these tools

**Elements with identity and state.** A station's body, a conveyor, a sensor: those are
lyon shapes on the model's entities (Chapter 8). A symbol decorates them.

**Drawings that are mostly gradients, blurs and images.** Draw the gradients with Vello;
rasterize blurs and images with resvg, at the resolution the view needs.

**Labels at a fixed screen size.** `Text2d` or UI text is simpler and has the best small
text.

**Debug overlays and live traces.** Gizmos (Volume 1, Chapter 19) or
`bevy_vector_shapes` (Chapter 8).

**Plots.** `egui_plot` (Chapter 2).

**Thousands of changing values.** Neither outline text nor a layout per level scales to
that; a text atlas of your own, or values shown in a table, do.

## Common pitfalls

- **Expecting `Text2d` to follow the zoom.** It rasterizes for the window's scale factor,
  never the camera's projection; magnified, it blurs.
- **Following the zoom continuously.** Every font size is an atlas of its own; round the
  size to a few levels.
- **Loading SVG files with the system's fonts.** Labels then depend on the machine. Give
  usvg the fonts the drawing needs, and nothing else.
- **Assuming every SVG feature survives.** Gradients, filters, masks, clip paths and
  images do not become triangles, and Vello skips filters and masks too. Read the
  loaders' warnings, or rasterize.
- **Loading symbols with `bevy_vello`'s SVG loader.** It parses without fonts, and the
  text in a drawing vanishes. Parse with the fonts the drawing needs, as the chapter's
  `VelloSymbol` loader does.
- **Putting a mesh in front of Vello with `z`.** Vello draws over every mesh of its
  camera, whatever their `z`. Use a later camera, or UI.
- **Making a `VelloFont` with `new`.** Its labels draw nothing; load the font through the
  asset server.
- **A `VelloScene2d` per entity for many copies of a drawing.** Every one is copied to the
  render world in every frame; share a `VelloSvg` asset instead.
- **Tinting a colored symbol.** A material multiplies the vertex colors: black stays
  black. Load symbols you want to recolor with `monochrome`.
- **Rotating a part around the wrong point.** A part turns around its pivot, the middle
  of its group's bounding box. Draw a turning part symmetric around its axis, or give it
  an invisible circle that centers its box.
- **Rasterizing large images every zoom step.** Time and memory grow with the square of
  the size: a 1024-pixel image is 4 MiB.
- **Forgetting `-- --demo`.** Program arguments go after `--` with `cargo run`, and with
  the book's screenshot tool too.

## Summary

- A vector renderer rasterizes a drawing every frame at its size; a tessellator turns it
  into triangles once; a rasterizer into an image once. Only the first two stay sharp
  under any zoom; a rasterizer keeps every SVG feature, Vello all but filters, masks and
  patterns, a tessellator paths and flat colors.
- usvg simplifies an SVG file to groups and paths, with styles, references, transforms
  and text resolved; give it the fonts the drawing needs, through a font resolver of
  your own.
- The chapter's loader tessellates the paths with lyon into a body and named parts, with
  colors in the vertices; what a mesh cannot show is averaged or left out, and reported.
  A symbol costs a few hundred vertices and a few hundredths of a millisecond, once.
- Symbols are meshes: they sort by `z`, pick by their triangles, recolor through
  materials, and move their parts by transforms, driven by the model.
- `Text2d` blurs under a zoomed camera. Rasterize it again per power-of-two zoom level,
  or draw labels as outlines at about 10 µs per character.
- resvg draws what tessellation cannot, at a resolution fixed when it rasterizes, with
  time and memory growing with the square of the size.
- Annotations in the drawing are lyon shapes and outline text in world space; keys are
  Bevy UI in screen space; a scale bar follows the projection's scale.
- `bevy_vello` 0.15 draws the same symbols and labels, with gradients and sharp text at
  any zoom, for about 0.9 ms a frame plus 0.8 µs per symbol and 4.4 µs per label. Parse
  its symbols with your fonts, share one scene per symbol and ink, and remember that it
  draws over every mesh of its camera.

## Exercises

1. **A symbol of your own.** Draw a symbol for a robot cell in a drawing program, export
   it as plain SVG, and put it above a station. Edit it while the program runs.
   *Hint:* hot reloading; save with a `part-arm` group, and turn it.

2. **Exact gradients.** Draw a two-stop linear gradient exactly with vertex colors.
   *Hint:* tessellate the path, then cut it with lyon or by hand along the lines where
   the gradient starts and ends, so that every triangle lies in one piece, and compute
   each vertex's color from its position.

3. **Values that change.** Show each station's queue length under its body, updated
   every second, first with `OutlineText`, then with `SharpText`, and compare the frame
   times with a hundred stations.
   *Hint:* `OutlineCost`; and `bevy::diagnostic::FrameTimeDiagnosticsPlugin`.

4. **Mipmapped symbols.** Rasterize the tank at 64, 128, 256 and 512 pixels once, and
   show the image that matches the current zoom.
   *Hint:* four images, one sprite, `ZoomLevel`.

5. **A dimension that follows.** Make a dimension line between two stations that you can
   drag, so that its value updates as the stations move.
   *Hint:* `Dimension` redraws on `Changed<Dimension>`; Volume 1, Chapter 22 drags
   entities.

6. **Parts for Vello.** Turn the saw's blade in a Vello symbol: write a `RenderSink` that
   sends what lies inside a `part-*` group into a scene of its own, and give each part an
   entity, centered on its pivot as the mesh loader does.
   *Hint:* `RenderSink` has two more methods, `begin_group` and `end_group`, which
   `vello_svg` calls around every group; a usvg group has an `id` and an
   `abs_bounding_box`.

7. **A frame in front.** Draw a selection frame around a Vello symbol that stands in
   front of it.
   *Hint:* a second camera with a higher `order`, the same projection and transform, no
   clear color, and a render layer of its own for the frame.
