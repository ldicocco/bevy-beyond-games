# Selection and Highlighting

Selecting something has two halves. The first is finding out what the pointer is over,
which Volume 1, Chapter 22 answered with `bevy_picking`: backends report hits, the hover
map decides, observers react. The second is showing the answer. The user must see at a
glance, and without doubt, which machine is under the pointer, which ones are selected,
and which one is raising an alarm. Volume 1 showed it with what it had: the hovered
machine glowed through its material's emissive color, a gizmo ring on the floor marked
the selection, and the twin drew a gizmo box around the selected station.

Those work for boxes. A machine loaded from CAD files, as Chapter 7 loads them, is less
obliging. It is not one mesh but several, in two models, arriving when their files have
loaded. Its material may be shared with every other machine of its type. Its status
already has a color that means something. And the pointer's ray must find it among
hundreds of thousands of triangles, every frame, while the camera moves.

The usual answer in 3D tools is an outline that traces the silhouette, and the crate
for it, `bevy_mod_outline`, is what this chapter was planned around. It had no release
for Bevy 0.20 when the chapter was written, so the chapter builds its highlighting from
what Bevy and Avian have first; the crate's release for Bevy 0.20 followed on 7 November
2026, and the outlines come after the channels. That turns out to be a useful order.
The hard questions of highlighting are not about drawing a line around a mesh: they are
about which state wins, where it comes from, what a machine made of parts is, and what
it costs to ask which one is under the pointer. The outlines inherit those answers.

**In this chapter you will learn:**

- what makes a highlight readable, and why color alone is not enough
- how to show status, hover, selection and alarm at once, each in a channel of its own
- how to derive a highlight from state that several sources change, removals included
- how outlines are drawn, by vertex extrusion or jump flood, and what CAD meshes need
  for them
- how to select by click, toggle and rectangle when a machine is made of loaded parts
- what mesh picking and collider picking cost on CAD meshes, and where their hits land
- whether colliders can serve picking while the physics is paused

## What a highlight must do

An engineering tool has more states to show than a web page. **Hover** is transient and
follows the pointer. **Selection** is persistent, may include several objects, and
survives a camera move. **Status** comes from the model: running, idle, blocked, down.
**Alarm** demands attention until someone acknowledges it. If all four use the surface
color, they overwrite each other: a selected station that breaks down either loses its
selection color or hides its failure.

The way out is to give each state its own visual channel:

| State | Changes | Source | Channel |
|---|---|---|---|
| Status | with the model | the model | surface color |
| Hover | every pointer move | picking | thin dashed box |
| Selection | on a click | the user | thick box |
| Alarm | until acknowledged | the model, the signals | marker that pulses |

Channels that differ in thickness, style or motion, not only in hue, also keep the view
usable for the many operators who cannot tell red from green: the alarm's marker pulses,
the selection's box is thick, the hover's is dashed. Where two states must share one
channel, as they will on an outline, the order in which they win has to be decided once,
in one place, and not by whichever system ran last.

## A machine made of parts

The chapter's crate is `code/crates/ch10-selection/`. It uses Chapter 7's crate for its
loaders and sample models, Avian with its picking backend, and, for the outlines at the
end of the highlighting, `bevy_mod_outline`:

```toml
{{#include ../../code/crates/ch10-selection/Cargo.toml:crates}}
```

Its windowed program, `ch10_select_cell`, shows a machining cell of six machines. Each is
an entity of its own with two models below it, Chapter 7's station housing and, on the
housing's base plate, its shaft fixture:

```rust
{{#include ../../code/crates/ch10-selection/examples/ch10_select_cell.rs:spawn_cell}}
```

The hierarchy is three levels deep: the machine, its two models, and the models' parts,
which `CadModelRoot` spawns as children once the files are loaded (Chapter 7). The
housing is one part; the fixture has six, the base plate, two V-blocks, the end stop and
two pins. The loader builds a triangle-mesh collider for every part, on its own
thread: the housing's `.meta` file asks for it, and the fixture's load asks for it with
`with_settings`.

Picking reports the part it hit, never the machine. Two features of `bevy_picking` make
the machine answer for its parts. Pointer events bubble up the `ChildOf` hierarchy
(Volume 1, Chapter 22), so a click on a pin reaches the machine two levels up. And the
`Hovered` component is true while the pointer is over the entity *or any of its
descendants*, like the CSS `:hover` rule; `DirectlyHovered` is the variant for the
entity alone. Both are updated only when they change, and only for the mouse's pointer.
The machine's state is four components, `Hovered` among them:

```rust
{{#include ../../code/crates/ch10-selection/src/highlight.rs:state}}
```

`#[require(Hovered, ...)]` inserts `Hovered(false)` on every machine, which is how a
machine tells picking it wants its hover tracked; picking replaces the value when the
pointer enters or leaves (the component is immutable, so every change is an insertion).
`Status` comes from the model. `Selected` is Volume 1's marker component. `Alarm` comes
from the model or the signal layer and carries whether someone has acknowledged it.

## Deriving the highlight

Four components from three sources are awkward for the views that draw them. Each view
would have to know every source, and each would decide on its own which state wins. So
the crate derives one component from the four, the machine's `Highlight`:

```rust
{{#include ../../code/crates/ch10-selection/src/highlight.rs:highlight}}
```

`Highlight::of` is a pure function of the state, and `strongest` is the precedence, in
one place: an active alarm over selection over hover. An acknowledged alarm gives a
shared channel back, since its job of getting attention is done, but keeps its own
marker until the alarm is cleared. The variants of `Level` are declared in the order of
precedence, so they compare in it too. A test pins the rules down:

```rust
{{#include ../../code/crates/ch10-selection/tests/highlight.rs:precedence_test}}
```

How should the highlight follow the state? The obvious answer is a system with a
`Changed` filter on the four components. It misses removals. When the user deselects a
machine, `Selected` is removed, and the machine has no changed component left for the
filter to find; the highlight would stay selected. Bevy reports removals separately, as
`RemovedComponents` or `Remove` observers, which would make the derivation three code
paths for one rule. The crate does something simpler:

```rust
{{#include ../../code/crates/ch10-selection/src/highlight.rs:derive}}
```

Every frame, every machine's highlight is computed again, and written only if it
differs. `set_if_neq` is what makes this cheap for everything downstream: change
detection fires only on a real change, so the views can filter on
`Changed<Highlight>` and do nothing in a quiet frame. The derivation itself is a loop
over the machines with four component reads each; for the few hundred machines of a
plant it costs microseconds. A second test checks both halves, that a removal is seen
and that an unchanged frame writes nothing:

```rust
{{#include ../../code/crates/ch10-selection/tests/highlight.rs:removal_test}}
```

![Hover, selection, alarm and status come from picking, the user and the model; one system derives each machine's highlight from them, and each channel draws what it needs.](../images/ch10-channels.svg)

`HighlightPlugin` runs the derivation in `Update`, before the set the views run in.
Picking updates `Hovered` in `PreUpdate`, and the click observers, which run while
picking sends its events, change `Selected` there too, so the views see this frame's
pointer.

## Highlighting without outlines

`ChannelsPlugin` draws the four channels with two of Bevy's tools: the machine's
material for status (and, optionally, for a tint), and gizmos for the boxes and the
alarm's marker.

### Status as the surface color

Status is the slowest state and the most important to read from across a hall, so it
gets the largest area, the surface:

```rust
{{#include ../../code/crates/ch10-selection/src/channels.rs:status_color}}
```

The colors are muted on purpose, so that the interaction channels, drawn in saturated
blue, white and red, stand out against any of them. The system writes the color into
`MachineMaterial`, the material of the machine's body, which must be *the machine's
own*. That is easy to get wrong. A `Handle<StandardMaterial>` refers to one asset, and
every entity that holds the handle draws with it. Chapter 7's spawn gives every STL part
the same gray material unless it is given another, and every machine that loads
`fixture.obj` shares the materials of the file's MTL library, because they are
sub-assets of one loaded asset. Color one through its handle and every machine that
shares it changes color. So the cell gives each machine a copy:

```rust
{{#include ../../code/crates/ch10-selection/src/channels.rs:own_material}}
```

The test shows the trap and the remedy:

```rust
{{#include ../../code/crates/ch10-selection/tests/highlight.rs:shared_material_test}}
```

The fixtures keep their shared materials. Nothing in this chapter changes them; a
highlight that tinted them would need a copy per machine, made when the highlight
starts and dropped when it ends.

### Boxes for hover and selection

The interaction channels are boxes around the machine: thin and dashed for hover, thick
for selection. A box needs the machine's extent, which no component holds: the machine
has no mesh, and its parts arrive when their files are loaded. Bevy computes an `Aabb`
for every mesh entity, in the mesh's own space, in `PostUpdate` of the frame the entity
appears in. The union of the parts' boxes, moved into the machine's space, is the
machine's box:

```rust
{{#include ../../code/crates/ch10-selection/src/bounds.rs:union}}
```

Transforming the eight corners of each part's box, not only its center and size, keeps
the result a box around the part when the part is turned inside the machine. Until the
parts exist and their boxes are computed, `machine_bounds` returns `None`, and the views
draw nothing; a machine whose files are still loading cannot be highlighted, which is
also true of what it would look like.

> [!NOTE]
> **Changed in 0.20:** the bounding volumes and primitive shapes moved from `bevy_math`
> to a new crate, `bevy_shape`. `Aabb3d` is `bevy::shape::Aabb3d` (or in the prelude)
> where older code imports `bevy::math::bounding::Aabb3d`.

Each channel gets a gizmo group of its own, so that each has its own line width, style
and depth behavior:

```rust
{{#include ../../code/crates/ch10-selection/src/channels.rs:groups}}
```

The fourth group answers a question every highlight must answer: what happens behind
another machine? The selection box is drawn with depth, so a machine in front hides part
of it, as it hides the machine. Drawn without depth, it would float over everything and
lose the sense of which machine is where. The crate does what engineering drawings do
with hidden edges: it draws the box twice, solid with depth, and dashed and thinner over
everything, with a `depth_bias` of -1. Where the box is visible, the solid line covers
the dashes; where a machine hides it, only the dashes show. The drawing system reads
each machine's highlight:

```rust
{{#include ../../code/crates/ch10-selection/src/channels.rs:draw_frames}}
```

Gizmos are immediate mode: the boxes are drawn again every frame from the parts' boxes,
so a machine that moves or whose parts arrive late needs no bookkeeping. The cost is a
walk over the highlighted machines' descendants per frame, a few dozen entities for the
few machines a user highlights at once.

A box also shows what boxes cannot do. Around the housing, an almost box-shaped part,
it says exactly which machine is meant. Around an L-shaped bracket or a robot arm it
encloses empty space, and neighboring boxes overlap; the outline of the planned section
follows the silhouette instead.

### A marker for alarms

An alarm gets a channel that moves: a marker above the machine, a ring with an
exclamation mark on a stem, turned to face the camera:

```rust
{{#include ../../code/crates/ch10-selection/src/channels.rs:draw_markers}}
```

`Quat::from_rotation_arc` turns the ring's plane so that its normal points at the
camera, which makes the ring a billboard drawn with gizmo lines. An active alarm pulses
twice a second in size and opacity; an acknowledged one stays, amber, smaller and
steady, until the alarm is cleared. The marker's group has a depth bias of -1 too: an
alarm behind another machine must still be seen.

### A tint, and precedence

Volume 1's hover glow is still available, as the crate's `HoverStyle::Tint`, which
`ch10_select_cell` switches to with T:

```rust
{{#include ../../code/crates/ch10-selection/src/channels.rs:tint}}
```

A tint is one channel for three states, so it must use `strongest`. It writes the
emissive color of the machine's own material, which is the material that carries the
status: the base color and the emissive color are different fields, so the code does not
conflict, but the eye sees one color. A blue glow on a green machine reads as a
different green, and an alarm's red glow on a machine whose status is already "down"
adds little. That is the case against color for interaction, seen on the screen; the
tint stays useful where status is not shown by color.

## Outlines with bevy_mod_outline

A box says which machine is meant by enclosing it; an outline says it by tracing it. The
line follows the silhouette, so it fits an L-shaped bracket as well as a housing, and two
neighbors never overlap. `bevy_mod_outline` draws such lines around meshes. Its release
for Bevy 0.20, 0.14.0, came on 7 November 2026, a month after Bevy's, from a port its
owner opened on 31 October. The chapter's crate takes it with its default features, of
which `flood` matters here (the manifest is in the section on machines made of parts).

### Volume and stencil

An outline has two parts, each a component. `OutlineVolume` is what you see: on its own
it would cover the whole object in the outline's color, widened by the outline's width,
which is in logical pixels (`visible`, `width`, `colour`; the crate spells it the
British way). `OutlineStencil` is the object's own shape, drawn first, which masks the
interior so that only the rim of the volume remains. The crate draws both in a pass of
its own, after Bevy's main 3D pass and tone mapping, with a depth buffer of its own. The
outline therefore lies on top of the finished image: the floor, or anything else
without a stencil, does not cut it. What can hide an outline is another stencil, which is
the second job of `OutlineStencil`, and the subject of a section below.

`ch10_outline_modes` shows the parts on their own: with `--no-stencils`, or the S key,
each outlined machine becomes a flat blue silhouette, the volume with nothing masking
it.

### Two ways to draw one

The crate has two methods, chosen by the `OutlineMode` component or, for entities
without one, by the `GlobalOutlineMode` resource. Since 0.13, `OutlinePlugin` makes you
choose that default: you add `OutlinePlugin::EXTRUDE_VERTEX` or
`OutlinePlugin::JUMP_FLOOD`.

**Vertex extrusion** draws the mesh a second time, as the volume, with every vertex
pushed outward. The push happens in clip space: the vertex shader turns the vertex's
*outline normal* into a direction on the screen, normalizes it, and moves the vertex that
many pixels along it. It costs one more draw of the mesh, and it is only as good as the
outline normals. Where the mesh has none, the shader takes the ordinary normals, and on a
CAD mesh that is wrong. Chapter 7's loader keeps a hard edge sharp by giving each face
its own vertex at the edge, with that face's normal, so a corner of the housing is three
vertices at one position with three normals. Pushed along their own normals, the three
move apart, and the volume opens at every edge.

`OutlineMeshExt::generate_outline_normals` closes it. It groups the vertices of a mesh by
their exact position, adds up their normals, each weighted by the angle of its triangle
at that corner, and stores the normalized sum as a separate vertex attribute,
`ATTRIBUTE_OUTLINE_NORMAL`, so the normals that light the mesh stay as they were. The
crate's test of the housing shows both halves:

```rust
{{#include ../../code/crates/ch10-selection/tests/outlines.rs:normals_test}}
```

The price is in the crate's documentation: an averaged normal is not perpendicular to
the faces it leans away from, so the outline's width varies with the angle. The function
needs triangle lists, and it needs the mesh's data in the main world. A mesh created
with `RenderAssetUsages::RENDER_WORLD` only, as Chapter 7's loader does with
`keep_main_world` off, stays in `Assets<Mesh>` once it is on the GPU, but with only its
metadata: there are no vertices left to read. For every
mesh at once there is `AutoGenerateOutlineNormalsPlugin`, which generates them whenever a
mesh asset is added or modified; it does not ask whether the mesh will ever be outlined.

**Jump flood** works on the screen instead of the mesh. It renders the object's coverage
into a texture, marks the pixels on its edge, and then runs passes in which every pixel
looks at eight neighbors at a step that halves from pass to pass, keeping the offset to
the nearest edge pixel it has heard of. After the last pass, each pixel knows its
distance to the silhouette, and the pixels outside it within the width get the color. The
number of passes grows with the base-2 logarithm of the width in physical pixels (six
for 16 logical pixels on a display that doubles them), and each pass covers the
outline's bounding box on the screen. It needs no outline normals at all, and its width is the
same everywhere, since it is measured on the screen. In this crate it exists in one
variant, `OutlineMode::FloodFlat`.

`ch10_outline_modes` puts the three choices next to each other: the same machine, built
in memory three times so that only one copy has outline normals:

```rust
{{#include ../../code/crates/ch10-selection/examples/ch10_outline_modes.rs:spawn_machines}}
```

```sh
cargo run -p ch10-selection --example ch10_outline_modes -- --width 16
```

![The housing and its fixture three times, outlined 16 pixels wide. Left, extrusion along the mesh's own normals: the outline breaks into pieces at the edges and floats beside the stack light. Middle, extrusion along generated outline normals: closed, but thinner along the top edge than at the sides. Right, jump flood: closed, of even width, with rounded corners. Each also outlines the cable slot in the back wall, seen through the open front.](../images/screens/ch10_outline_modes.png)

At 3 pixels, key 1, the three are hard to tell apart: the cracks are as wide
as the outline, a pixel or two. At 16 they are not. Extrusion along the mesh's normals
breaks at every edge of the housing and leaves pieces floating beside the stack light;
the generated normals close the outline, which is visibly thinner along the roof's front
edge than at the sides; jump flood draws an even band with rounded corners. All three
also outline a small rectangle inside the housing, the cable slot in its back wall,
which the camera sees through the open front. An outline traces every edge of what the
machine covers on the screen, and a hole is an edge.

For the cell, extrusion with generated outline normals is the choice: CAD meshes are
regular enough, the outlines are thin, and one more draw of a mesh is the cheapest
outline there is. Jump flood earns its passes with thick outlines, or with meshes whose
normals cannot be fixed.

### One outline for a machine of parts

An outline belongs to a machine, and the machine has no mesh: its housing and fixture
are two models, the fixture six parts. The crate lets an entity take its outline from
its parent, with `InheritOutline`. `PropagateOutline` on the machine does that for the
whole subtree: observers mark every descendant, including the parts that arrive later,
when their files have loaded, and `StopPropagateOutline` would keep a subtree out. A
parent without a mesh is fine; it only carries the settings.

Inheriting the components would still give each part an outline of its own. What makes
it one is the default mode's *flat* depth. `ExtrudeFlat` and `FloodFlat` do not draw the
outline at the depth of each vertex but on a plane facing the camera, through the
entity's origin, and an inheriting part uses its parent's plane. The machine's parts
share one plane, their volumes merge there, and their stencils mask each other's
interiors: one outline around the union. Jump flood floods the parts of one plane, width
and color together, as one shape. `OutlineMode::ExtrudeReal` extrudes at the vertices'
real depths instead.

### Behind other machines

A flat outline at its machine's depth also answers the question the selection box had to
answer: what happens behind another machine? Every machine of the cell has a stencil,
and a stencil writes the outline pass's depth. A machine in front, on a nearer plane,
hides the outline of a machine behind it, as it hides the machine:

![The three machines seen along the row, all outlined. The nearest one, on the right, hides the outline of the middle one where they overlap, and the middle one hides the far one's; each outline shows only where its machine does.](../images/screens/ch10_outline_along.png)

`OutlineStencil` has a second setting for the other choice.
`OutlineStencilEnabled::IfVolume` draws a machine's stencil only while its own outline is
visible. Machines that are not highlighted then hide nothing, and a selected machine's
outline shows through every one of them, like an X-ray. A trial of this chapter with
only the far machine outlined drew its outline straight across the middle machine's
front. The box did both at once, a solid line where the box is visible and dashes where
it is hidden; an outline is either hidden or shown, and you choose per machine. The cell
keeps the default, `Always`: a selection is something you look at, and a machine in
front of it is something you would orbit around.

### Outlines as the shared channel

An outline is one channel, as a tint is. Hover, selection and an active alarm can all
want it, so `Highlight::strongest` decides, and the outline only maps the winner to a
width and a color:

```rust
{{#include ../../code/crates/ch10-selection/src/outlines.rs:outline_of}}
```

The widths grow with precedence, so that the eye reads the order as well as the color.
`OutlinesPlugin`, in `code/crates/ch10-selection/src/outlines.rs`, does three things.
It gives every machine an outline, invisible at first, a stencil, and propagation, when
the machine appears:

```rust
{{#include ../../code/crates/ch10-selection/src/outlines.rs:prepare}}
```

It gives the parts' meshes outline normals when Chapter 7's `CadModelSpawned` says a
model's parts exist. The six machines load the same two files and share their meshes,
so the first one does the work:

```rust
{{#include ../../code/crates/ch10-selection/src/outlines.rs:outline_normals}}
```

And it sets each machine's outline from its highlight, when outlines are the chosen
style:

```rust
{{#include ../../code/crates/ch10-selection/src/outlines.rs:apply}}
```

`OutlineVolume` does not implement `PartialEq`, so the system compares the fields it
sets before writing, for the same reason the derivation uses `set_if_neq`: the crate
recomputes an outline when its components change. A test drives the plugin without a
window; `OutlinePlugin`, which needs the GPU, is not in it, and nothing in the plugin
needs it:

```rust
{{#include ../../code/crates/ch10-selection/tests/outlines.rs:follow_test}}
```

`HoverStyle` gained a third variant, `Outline`, and in `ch10_select_cell` the T key now
cycles from the boxes to the tint to the outlines (`--outlines` starts with them). The
status colors and the alarm's marker stay as they are: they are channels of their own.

![The cell after the demo's script, with outlines: M2 and M6 selected in blue, M4 under the pointer in thin white, M5 in alarm in red, with its marker above it. The outlines follow the housings and their stack lights; the small rectangles inside are the cable slots.](../images/screens/ch10_select_cell_outlines.png)

The precedence shows when two states meet. Hover over a selected machine, and the
outline stays blue, where the box turned light blue; raise an alarm on it, and the
outline turns red, and the selection is no longer visible in the scene, only in the
panel. That is the cost of a shared channel, and the reason the alarm keeps its marker:
acknowledged, the alarm gives the outline back to the selection, and the marker stays
until the alarm is cleared.

## Selecting

`SelectPlugin` turns pointer events and keys into `Selected` markers: a click selects
one machine, Ctrl (Cmd on a Mac) and a click toggles one, Shift and a drag selects by
rectangle, and Escape or a click on the background clears the selection.

### A click

A click arrives at the part that was hit and bubbles up. The crate observes clicks
globally and acts at the first `Machine` on the way, then stops the bubbling there:

```rust
{{#include ../../code/crates/ch10-selection/src/select.rs:click}}
```

Two details make this work in a 3D view. The first is telling a click from a drag.
`bevy_picking` sends `PointerClick` whenever the button goes down and up over the same
entity, even if the pointer moved in between, and in this view the left button also
orbits the camera (Chapter 4). A drag that starts and ends on the same machine would
select it. So an observer records where the primary button went down, and
`is_plain_click` accepts a release within four pixels of it.

The second is the background. Picking has a window backend that reports the window as
hit behind everything else, so a click on nothing is a click on the window entity. The
floor of `ch10_select_cell` has `Pickable::IGNORE`, so clicks on it reach the window too,
and `click_background` clears the selection. A click on a machine does not reach the
window, because `click_machine` stopped its propagation.

### A rectangle

Selecting several machines by dragging a rectangle has a convention in CAD tools worth
keeping, because engineers know it: dragged from left to right, the rectangle is a
*window* and selects what lies entirely inside; dragged from right to left, it is a
*crossing* and selects what it touches. The overlay shows which, blue for a window and
green for a crossing:

```rust
{{#include ../../code/crates/ch10-selection/src/select.rs:box_mode}}
```

The test is on the screen. Each machine's box is projected corner by corner with
`Camera::world_to_viewport`, and the rectangle around the projected corners is the
machine's footprint on the screen:

```rust
{{#include ../../code/crates/ch10-selection/src/bounds.rs:screen_rect}}
```

The footprint is generous. A crossing that passes near an L-shaped part, inside its box
but outside its shape, takes it; and a machine hidden behind another is selected by a
rectangle over it, since nothing asks what the pointer could hit. Both are what CAD tools
do too. The system that drags the rectangle reads the mouse directly, not picking,
because a rectangle is about the screen, not about what lies under one point. Its
`Footprints` parameter is a `SystemParam` struct with the camera, the machines and the
two queries that `machine_bounds` reads:

```rust
{{#include ../../code/crates/ch10-selection/src/select.rs:drag_box}}
```

The left button that drags the rectangle also orbits the camera. Chapter 4's camera input
starts no gesture while its `PointerGate` is closed, the gate that Chapter 4's egui view
closes while egui has the pointer, so `ch10_select_cell` closes it while Shift is held:

```rust
{{#include ../../code/crates/ch10-selection/examples/ch10_select_cell.rs:gate}}
```

A test checks the two modes:

```rust
{{#include ../../code/crates/ch10-selection/tests/select.rs:box_test}}
```

### One selection, several views

`Selected` sits on the machine's entity, not in a resource and not in a view. Every view
reads it from there: the 3D view draws its boxes, the panel of `ch10_select_cell` lists
the selected machines, Chapter 1's inspector shows the selected machine's components,
and Chapter 8's schematic, when it is written, will change the stroke of the machine's
symbol. None of them knows about the others, and a selection made in one shows in all.
The same is true of the other direction: a list that selects a machine when its row is
clicked only inserts `Selected`.

In a session with several users (Chapter 15), selection is the one piece of this state
that stays local. Each operator selects for themselves; replicating `Selected` would
make one operator's click change every screen. Status and alarms come from the
authority, hover and selection never leave the client.

## Mesh picking or collider picking

Volume 1's mesh backend answers the picking question exactly: it casts the pointer's ray
against the triangles of the meshes in view and reports the nearest hit on the visible
surface. Avian's `PhysicsPickingPlugin`, which Volume 2, Chapter 10 used for the twin's
station boxes, answers a slightly different question: which *collider* does the ray hit?
Volume 2 measured one ray against a ball of 81,920 triangles, 162 microseconds through
its triangles and 80 nanoseconds through its sphere collider. A CAD model is not a ball,
and its collider is not a sphere. `ch10_pick_cost` measures what matters for a hall of
them:

```sh
cargo run -p ch10-selection --example ch10_pick_cost
```

It casts pointer rays as a camera would, 400 of them from one eye point, aimed at a grid
of points on a square across the model, so that some pass beside it:

```rust
{{#include ../../code/crates/ch10-selection/examples/ch10_pick_cost.rs:rays}}
```

and casts them the way each backend does, through `MeshRayCast` and through
`SpatialQuery`, timing the casts inside the system that makes them:

```rust
{{#include ../../code/crates/ch10-selection/examples/ch10_pick_cost.rs:cast}}
```

The models are built in memory from Chapter 7's samples, in the crate's `models`
module: the housing with every face of its shell split into $k \times k$ pairs of
triangles, as Chapter 7's `ch07_cad_viewer --heavy` does, and the fixture's six parts.
The colliders are Chapter 7's three kinds, built with its `ColliderShape`.

### What a ray costs

The first experiment puts one housing at four levels of detail and times the rays
through its triangles, its convex hull and a triangle-mesh collider:

```rust
{{#include ../../code/crates/ch10-selection/examples/ch10_pick_cost.rs:by_detail}}
```

```text
-- 400 pointer rays at one housing: microseconds per ray
detail  triangles    mesh     hull   trimesh   (trimesh built in)
k = 1         560     3.47     0.66     0.17   (0.3 ms)
k = 4        7484    16.19     1.37     0.15   (2.3 ms)
k = 16     113660   121.75     4.05     0.20   (33.4 ms)
k = 34     508364   497.98     4.70     0.23   (168.5 ms)
```

That is the dev profile on an Apple M4 Pro. In five runs the larger figures varied by a
few percent, the smallest by up to a third. The mesh column grows with the triangles,
about a nanosecond each: Bevy's `MeshRayCast` tests a mesh's box first and then every
one of its triangles. At Chapter 7's detailed housing, half a millisecond per ray is a
thirtieth of a 60 Hz frame, for one pointer over one machine. The hull grows more
slowly, with its points: parry intersects a convex shape by an iterative method (GJK)
that searches its points at every step, and the detailed stack light puts more of them
on the hull's outline.

The triangle-mesh collider does not grow at all. It holds the same triangles, but parry
keeps a bounding volume hierarchy over them, and a ray descends the hierarchy to the few
triangles it can hit. A quarter of a microsecond, at half a million triangles, is less
than the hull, which has no hierarchy inside. The price is paid
once, when the collider is built: 168 milliseconds for the detailed housing, which is
why Chapter 7's loader builds it on the IO pool and not in a frame.

### What a hall costs

The second experiment keeps the light housing and fills a hall with copies of it, 1.2
meters apart, all sharing one mesh and one collider, and aims the rays at the machine in
the middle:

```rust
{{#include ../../code/crates/ch10-selection/examples/ch10_pick_cost.rs:by_count}}
```

```text
-- the same rays in a hall of light housings: microseconds per ray
housings      mesh   trimesh
       1      2.99      0.14
      10      4.03      0.15
     100      7.02      0.30
    1000     13.25      0.42
```

Each ray touches the triangles of a machine or two, but the mesh backend's first pass
tests every mesh's box against it: `MeshRayCast` iterates all of them, in parallel, and
only then sorts the few whose box the ray crosses. Avian keeps its colliders' boxes in a
bounding volume hierarchy of its own. A thousand machines cost a collider ray three times
what one machine does, and a mesh ray four and a half times; in absolute terms, 0.4
microseconds against 13.

### Where the hits land

Speed is half of it. A collider is not the visible surface, and the third experiment
asks how far apart the two answers are, for the same 400 rays, through each kind of
collider:

```rust
{{#include ../../code/crates/ch10-selection/examples/ch10_pick_cost.rs:where_hits_land}}
```

```text
-- where 400 rays hit: colliders against the visible triangles
model    collider       hits  false hits  misses  off by > 1 mm: rays  median    max
housing  hull            199          12       0                  165     387    418 mm
housing  decomposition   199           2       0                  147     390    418 mm
housing  trimesh         199           0       0                    0       0      0 mm
fixture  hull             68           4       0                   11      12     85 mm
fixture  decomposition    68           0       0                    5       1      6 mm
fixture  trimesh          68           0       0                    0       0      0 mm
```

"Hits" are the rays that hit the triangles; a "false hit" hits the collider but not the
triangles, a "miss" the other way round. No collider missed: each contains its part.
But the housing is open at the front, and its hull closes the opening. Of the 199 rays
that hit the housing, 165 meet the hull in the opening, a median 387 mm before the back
wall or the base they would have met; 12 more hit the hull where there is no housing at
all. Convex decomposition, Chapter 7's answer for parts that a hull fits badly, does no
better here: its pieces are convex too, and at Avian's default parameters some of them
still span the opening. On the fixture, the hulls of the V-blocks fill their grooves,
and a ray at a flat angle travels up to 85 mm through a filled groove; the decomposition
follows the grooves to within 6 mm.

The triangle mesh is exact, because it is the visible surface: the same triangles, with
the corners merged. For picking, then, a triangle-mesh collider gives mesh picking's
answer at a hierarchy's cost. For the solver, Chapter 7's advice stands: triangle meshes
for static bodies, primitives or hulls for moving parts. The machines of a twin are
static, so their triangle meshes serve both.

### Both backends in one app

`ch10_select_cell` switches between the two backends with P. Both plugins stay in the
app; each backend's settings switch it off:

```rust
{{#include ../../code/crates/ch10-selection/src/picking.rs:mode}}
```

`require_markers` is meant to make picking opt-in: with it, a backend considers only
cameras and entities that carry its marker, `MeshPickingCamera` and `Pickable` for
Bevy's, `PhysicsPickable` for Avian's. Here no camera has a marker, so the backend that
requires them tests nothing. The same markers serve an app that needs both at once,
say the station housings by their colliders and a measuring tool's points by the
triangles: give each entity one backend's marker, and never both, or both report it
(Volume 2, Chapter 10).

The program also shows what the chosen backend costs per frame. Avian's backend times
itself, in `PhysicsPickingDiagnostics`. Bevy's does not, and a pair of systems around it
would also count whatever the scheduler runs in between. But `MeshPickingPlugin` is two
lines, a settings resource and one system, `update_hits`, so the crate adds them itself,
with the clock around the call. `MeshBackend` is a `SystemParam` struct with the eight
parameters of `update_hits`:

```rust
{{#include ../../code/crates/ch10-selection/src/picking.rs:timing}}
```

Avian resets its diagnostics at the start of every physics step, and the physics step
runs in `FixedPostUpdate`, between `PreUpdate` and `Update`; a reader in `Update` would
see zeros. So both clocks are read in `PreUpdate`, right after the backends. With the
pointer resting on a machine, `ch10_select_cell --demo` prints the median of the last
frames when it exits:

```text
picking by triangles: median 36.2 us per frame
```

In six runs the figure was 35 to 42 µs with the triangles, and in two runs with
`--colliders` 3.8 and 4.3 µs. With `--detail 34`, the housings of half a million
triangles each, one run of each gave 1,277 µs with the triangles and 5.3 µs with the
colliders: over a millisecond of every frame for one pointer, against five
microseconds.

The light cell's 36 µs are more than `ch10_pick_cost` predicts, about 4 µs for a dozen
meshes. The difference is the parallel pass over the meshes' boxes. A probe added to the
program for one run timed the same kind of pass over the cell's 43 mesh boxes: a
`par_iter` took a median 47.5 µs, a plain `iter` 0.5 µs. In the running app, handing
out the tasks of a parallel pass over a few dozen items costs a hundred times the work
they split. That overhead is per frame, not per triangle, and the collider backend's
descent of its hierarchy, on one thread, does not pay it.

### Colliders without the solver

Volume 2's twin runs Avian only in its physical mode. Its discrete mode, which moves
parts along conveyors by their transit times and not by forces, has no physics, and the
plan left open whether colliders could serve picking there without running the solver.
Avian's source and the fourth experiment answer it:

```rust
{{#include ../../code/crates/ch10-selection/examples/ch10_pick_cost.rs:without_the_solver}}
```

```text
-- colliders with physics paused
spawned while paused:  199 of 400 rays hit it, 0 where it is not
moved 3 m, 3 frames:   0 rays hit it where it is now, 0 where it was
after one physics step: 199 where it is now, 0 where it was
```

A collider enters Avian's query trees in an observer, the moment the component is
inserted, with a box computed from its position then. No physics step is needed, so a
static collider spawned while the physics clock is paused is found at once. Moving it is
another matter, and the middle line is the surprising one. Avian copies `Transform` to
its `Position` in the schedule the physics plugins run in, `FixedPostUpdate`, even while
paused; but the collider's box in the tree is refreshed only inside the physics step
(`update_moved_collider_aabbs`, in `PhysicsSchedule`), which does not run while the
clock is paused. A ray then descends the tree to the old box, and the shape test looks at
the new position: the machine is found nowhere. A test keeps the behavior in view, so
that a future Avian release that changes it is noticed:

```rust
{{#include ../../code/crates/ch10-selection/tests/paused.rs:paused_test}}
```

The last experiment asks what running the step costs when nothing moves: a hundred
machines, each a static housing collider, and no bodies:

```rust
{{#include ../../code/crates/ch10-selection/examples/ch10_pick_cost.rs:idle_step}}
```

```text
an update with 100 static colliders: 153 us paused, 167 us running
```

About 15 µs per step, in three of four runs; under load, 25. So the discrete twin can
keep `PhysicsPlugins` with only static colliders and let it run: the step finds nothing
to solve, and moved colliders stay pickable. Pausing works too, as long as nothing moves
while paused. Volume 2's twin rebuilds its line when its configuration changes or a
scenario is loaded (Volume 2, Chapters 1 and 3), which spawns the colliders again in
their new places, but a
station dragged in an editor would need a step, or a respawn, before it can be picked
where it now stands.

## Putting it together: the machining cell

```sh
cargo run -p ch10-selection --example ch10_select_cell
cargo run -p ch10-selection --example ch10_select_cell -- --detail 34 --colliders
cargo run -p ch10-selection --example ch10_select_cell -- --outlines
```

The program adds both backends, Avian's physics for the colliders, the outline crate's
plugin with vertex extrusion as its default, and the chapter's plugins:

```rust
{{#include ../../code/crates/ch10-selection/examples/ch10_select_cell.rs:plugins}}
```

The models are loaded from Chapter 7's assets directory (`AssetPlugin::file_path`), so
the chapter keeps no copies of them. With `--demo`, a script plays a short session. Its
`ScriptTargets` parameter is a `SystemParam` struct with the camera, the machines and the
two queries that `machine_bounds` reads:

```rust
{{#include ../../code/crates/ch10-selection/examples/ch10_select_cell.rs:demo}}
```

The script drives the mouse's own pointer, `PointerId::Mouse`, with `PointerInput`
messages, the messages Bevy's picking input writes from the mouse, because `Hovered`
follows only the mouse pointer (Volume 1, Chapter 22). Its click on M2 therefore goes
through the chosen backend, the hover map, the bubbling and `click_machine`, like a real
one. M6 joins the selection directly, as a Ctrl and a click would do; the script holds
no keys. The screenshot tool runs it unattended. The keys of the program are one
system:

```rust
{{#include ../../code/crates/ch10-selection/examples/ch10_select_cell.rs:keys}}
```



![The cell after the demo's script: M2 and M6 selected, with thick boxes whose hidden edges show dashed, M4 under the pointer with a thin dashed box, M5 in alarm with its marker, and the statuses as surface colors.](../images/screens/ch10_select_cell.png)

M2 and M6 are selected; the edges of their boxes that the housings themselves hide, at
the back and below, show dashed. M4, blocked, is under the pointer. M5's alarm has
turned it red, its status "down", and its marker pulses above it. The panel names the
machines in each state and the cost of the chosen backend.

## The twin, version 2

The highlighting is in `twin2-viz-extras`, beside Chapter 4's touch input and Chapter 7's
station models. Every station becomes a machine whose parts are its model's. Status is the
surface color of the station's own material, in the engineering look of Chapter 13; alarms
are the marker that pulses until acknowledged; hover and selection are this chapter's
boxes. The alarm is new: Volume 2's twin logs breakdowns but keeps no state that anyone
could acknowledge, so `twin2-commands` raises a `StationAlarm` on the station when it
breaks down and keeps it until it is both repaired and acknowledged, the usual rule in
plant alarm systems. Acknowledging is a command, and a client of Chapter 15 receives the
alarm with the station.

Stations are picked by their models' triangle-mesh colliders in both modes: the discrete
mode adds Avian's plugins, with static colliders only. Selection is the `Selected` marker,
by click, toggle and box, and the first station selected is also Volume 2's
`SelectedStation`, which its views, the workbench's tables and the inspector read. When
something else sets it, a click on a body of the physical mode or a row of the station
table, the markers follow:

```rust
{{#include ../../code/twin/crates/twin2-viz-extras/src/highlight.rs:follow}}
```

Each window keeps its own selection; a client of Chapter 15 replicates none.

Outlines are in `twin2-viz-extras` too, behind its `outlines` feature, as
`StationOutlinesPlugin`. It is this chapter's plugin with the twin's names: the same
`outline_of`, the same precedence, which the twin's `Highlight` gained as `strongest`,
and a resource, `HighlightStyle`, that turns the boxes off while the outlines are on.
The stations need outline normals in more places than the cell's machines: a station
that the view configuration gives no model is a box, and every station has a stack lamp.
So the plugin gives them to every mesh below a station, when it appears:

```rust
{{#include ../../code/twin/crates/twin2-viz-extras/src/outlines.rs:outline_normals}}
```

Each part exists twice, once for each look of Chapter 13, on that look's render layer.
The crate takes an outline's layers from `OutlineRenderLayers` or, without one, from the
entity's own `RenderLayers`, so each look's camera draws the outline of its own parts.
The feature is on by default in the crate, and `cargo run -p twin2-viz-extras --example
twin2_view -- --outlines` shows it. The twin's workspace takes the crate without it: the
engineering tool has outlines only when it is built with `--features outlines`, like
Chapter 12's particles, so the build that Chapter 16 measures is unchanged. In the view's
warm start, the Saw and the Mill carry breakdown alarms that nobody has acknowledged, and
the selected Mill's outline is red, not blue: the alarm wins the outline, the station
inspector names the selection, and a tablet without the inspector would not show it.
That is the case for keeping the boxes as an option.

## When not to use these techniques

**A few simple boxes.** Volume 1's tint or gizmo box is enough when machines are boxes,
statuses are not colors, and one thing is selected at a time.

**2D views.** A schematic changes a symbol's stroke and fill (Chapter 8); boxes
and markers are for 3D, where the object's own drawing cannot change shape.

**Thousands of objects at once.** Highlighting every part of a lot, or every pallet in a
warehouse, is a color change, ideally in one material or one instance buffer. Gizmo boxes
are drawn again every frame, from a walk over each object's descendants, and an outline
draws every outlined mesh a second time or floods its box on the screen: work that grows
with every object highlighted.

**Exact points on the surface.** A measuring tool that reports where the user clicked
needs the visible surface. A triangle-mesh collider gives it too; a hull or a primitive
does not. Without Avian in the application, mesh picking is the answer, with a
`SimplifiedMesh` as a coarser proxy where the triangles cost too much.

**No physics at all.** If the application has no other use for Avian, its picking backend
alone is a large dependency for faster hover on heavy meshes. Measure first: on light
meshes, the mesh backend costs tens of microseconds per frame.

## Common pitfalls

- **Tinting a shared material.** Every entity that holds the handle changes. Give each
  machine its own material for the state it shows, and leave shared materials alone.
- **Deriving with `Changed` filters.** A removal leaves nothing changed to find. Derive
  every frame with `set_if_neq`, or handle removals separately.
- **Selecting the part instead of the machine.** Picking reports the part that was hit.
  Act at the first `Machine` up the hierarchy and stop the bubbling there; use `Hovered`,
  which covers descendants, not `DirectlyHovered`.
- **Selecting on the release of a drag.** `PointerClick` fires after a drag that ends on
  the entity where it began. Compare the release with the press.
- **Boxes before the parts.** A machine's parts arrive with its files, and their `Aabb`
  one frame later. Expect no bounds until then.
- **Hulls for picking hollow parts.** A hull closes openings and fills grooves; rays stop
  hundreds of millimeters short. Use a triangle-mesh collider for picking.
- **Reading Avian's diagnostics in `Update`.** The physics step has reset them by then.
  Read them in `PreUpdate`, after the backend.
- **Moving colliders while physics is paused.** They are found nowhere until the next
  step. Let the step run, or step once after moving them.
- **Extruding a CAD mesh along its own normals.** The vertices of a sharp edge move
  apart, and the outline cracks. Generate outline normals, from mesh data the main world
  still has, or use jump flood.
- **Expecting the floor to hide an outline.** Outlines are drawn after the main pass,
  with a depth buffer of their own; only stencils hide them.

## Summary

- Hover, selection, status and alarm each need a channel of their own, differing in
  more than hue: a surface color, thin and thick boxes, a marker that moves. Where they
  must share a channel, one precedence decides: alarm over selection over hover.
- A machine made of loaded parts is one entity above them. Pointer events bubble up to
  it, and `Hovered` covers its descendants.
- One system derives each machine's `Highlight` from its state every frame and writes it
  only when it differs; the views react to `Changed<Highlight>`, and removals are not
  missed.
- A material handle is shared state: give each machine its own material for its status.
- Gizmo groups give each channel its width, style and depth; a second, dashed pass with
  a depth bias of -1 shows a selection's hidden edges.
- Click selection acts at the machine, ignores drags, and clears on the window; box
  selection projects each machine's box to the screen, as a window from left to right
  and a crossing from right to left.
- A ray through triangles costs about a nanosecond per triangle, after a pass over every
  mesh's box; through a triangle-mesh collider it costs a quarter of a microsecond at any
  detail, and the hit is on the visible surface. Hulls and decompositions stop short in
  openings and grooves.
- Static colliders serve picking with the physics paused, until one moves; running the
  step with no bodies costs about 15 µs.
- `bevy_mod_outline` traces the silhouette. Vertex extrusion draws the mesh again with
  its vertices pushed out along outline normals, which CAD meshes must have generated;
  jump flood needs none and costs a few passes over the outline's box on the screen.
- On the flat plane of the default modes, a machine's parts share one outline; a
  stencil hides the outlines behind it, always or only while its own outline shows.
- As the shared channel, the outline shows the strongest state, and the alarm keeps its
  marker.

## Exercises

1. **Hover for touch.** `Hovered` follows only the mouse. Make a finger resting on a
   machine on a touch screen show the hover box.
   *Hint:* `PointerEnter` and `PointerLeave` observers on the machine work for every
   pointer (Volume 1, Chapter 22); keep a count of the pointers over each machine.

2. **The parallel pass.** Reproduce the probe: time a `par_iter` and an `iter` over the
   cell's mesh boxes in a system of `ch10_select_cell`, and then in a headless app.
   *Hint:* `Query<(&GlobalTransform, &Aabb)>`, `std::hint::black_box` in the closure, and
   the median of a few hundred frames.

3. **A simplified mesh.** Run the cell with `--detail 34`, and give each housing a
   `SimplifiedMesh` with the light housing's mesh. Compare the cost of mesh picking and
   where its hits land.
   *Hint:* `SimplifiedMesh(handle)` on the entity with the detailed `Mesh3d`; the hit
   distances against the detailed triangles come from `ch10_pick_cost`'s `compare`.

4. **Select by status.** Add a key that selects every blocked machine, and one that
   frames the camera on the selection.
   *Hint:* a query over `(Entity, &Status)`; for the framing, the union of the selected
   machines' boxes in world space, and the camera's anchor and distance (Chapter 4).

5. **A tighter crossing.** Make a crossing rectangle take a machine only if it touches
   one of its parts' boxes, not the machine's box.
   *Hint:* project each part's `Aabb` with its own `GlobalTransform`; `screen_rect` takes
   any box and transform.
