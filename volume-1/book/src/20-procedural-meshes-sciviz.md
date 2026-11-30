# Procedural Meshes and Scientific Visualization

Shape primitives (Chapter 18) and gizmos (Chapter 19) cover a lot of ground, but
scientific data comes with geometry of its own. A temperature field over a plate
is a surface whose height and color change every time step. A trajectory of a
dynamical system is a curve with tens of thousands of points. A finite-element
model, a point cloud from a scanner, an isosurface of a scalar field: none of
them is a cuboid or a sphere. For all of these you build the mesh yourself, from
arrays of numbers, and very often you keep rebuilding it while the simulation
runs.

This chapter shows how to do that well. We look inside `Mesh` (topologies,
vertex attributes, indices, normals), at where mesh data lives and what it costs
to change it every frame, at colormaps and why the choice of colormap matters,
and at the tools that make a 3D viewer pleasant to use: wireframes, an infinite
reference grid, and the camera controller that is new in Bevy 0.20. Two examples
tie it together: an animated heat-diffusion surface, and the Lorenz attractor
drawn as two diverging trajectories.

**In this chapter you will learn:**
- how a `Mesh` is put together from a topology, vertex attributes and indices,
  and how to compute normals
- what `RenderAssetUsages` controls and which setting suits static and dynamic
  meshes
- how to update a mesh every frame through `Assets<Mesh>::get_mut`, what each
  update costs, and how to keep the cost down
- how to color geometry by data with a perceptual colormap and vertex colors
- how to add wireframes, the `InfiniteGrid` and the built-in `PanOrbitCamera`
  (new in 0.20), including the input mapping it needs
- how to integrate a simulation in `FixedUpdate` and visualize it live

## Anatomy of a mesh

### Topology, attributes and indices

A `Mesh` is a container of per-vertex arrays plus instructions on how to connect
the vertices. You create it with `Mesh::new(topology, asset_usage)`:

| `PrimitiveTopology` | What the vertices form |
|---|---|
| `TriangleList` | every three vertices (or indices) form a triangle |
| `TriangleStrip` | each new vertex forms a triangle with the previous two |
| `LineList` | every two vertices form a segment |
| `LineStrip` | one polyline through all vertices |
| `PointList` | one point per vertex |

The per-vertex arrays are called **attributes**. Bevy defines constants for the
standard ones, each with a fixed GPU format:

| Attribute | Format | Used for |
|---|---|---|
| `Mesh::ATTRIBUTE_POSITION` | `Float32x3` | where the vertex is (required) |
| `Mesh::ATTRIBUTE_NORMAL` | `Float32x3` | lighting |
| `Mesh::ATTRIBUTE_UV_0` | `Float32x2` | texture coordinates |
| `Mesh::ATTRIBUTE_COLOR` | `Float32x4` | per-vertex color, *linear* RGBA |
| `Mesh::ATTRIBUTE_TANGENT` | `Float32x4` | normal mapping |

You add an attribute with `insert_attribute(attribute, values)` (or the builder
form `with_inserted_attribute`). The values convert from plain vectors such as
`Vec<[f32; 3]>` or `Vec<[f32; 4]>`, and inserting the wrong shape for an
attribute panics, so mistakes surface immediately. All attributes must have the
same length: the number of vertices. Your own attributes for custom shaders are
declared with `MeshVertexAttribute::new(name, id, format)`, using an id from
`Mesh::FIRST_AVAILABLE_CUSTOM_ATTRIBUTE` upwards, for a custom shader (Chapter
25) to read.

**Indices** let triangles share vertices. Without them, a triangle list needs
three vertices per triangle, and a grid of *n* by *n* cells repeats every interior
vertex six times. With `insert_indices(Indices::U32(...))` (or `Indices::U16`
for fewer than 65 536 vertices), each vertex is stored once and triangles refer
to it by number. For the 96 by 96 grid below that is 9 216 vertices instead of
54 150.

Here is the surface mesh of the heat example. It is a flat grid in the XZ plane;
the simulation will later move the vertices up and down:

```rust
{{#include ../../code/examples/examples/ch20_heat_surface.rs:build_mesh}}
```

### Winding order and faces

The order of a triangle's three indices matters. Seen from the side you want to be
the front, the vertices must go **counterclockwise**. `StandardMaterial` culls
back faces by default (`cull_mode: Some(Face::Back)`), so a triangle with the
wrong winding is invisible from the front and visible from behind, a classic
source of "my mesh has holes" confusion. In the grid above, a cell with corners
`i`, `right`, `below` and `below + 1` is split into `(i, below, right)` and
`(right, below, below + 1)`: viewed from +Y, looking down at the XZ plane with
+X to the right and +Z toward the bottom of the screen, both turn
counterclockwise.

For open surfaces that people will look at from both sides, such as a height
field seen from below or a sheet in a geometry tool, set `double_sided: true`
(which also flips the normal for back faces so lighting works) and `cull_mode:
None` on the material.

### Normals

Lighting needs a normal per vertex. `Mesh` can compute them for triangle lists:

- `compute_normals()` picks smooth normals for indexed meshes and flat ones
  otherwise;
- `compute_flat_normals()` gives each triangle its own normal (faceted look); it
  requires a non-indexed mesh, so call `duplicate_vertices()` first if needed;
- `compute_smooth_normals()` averages the normals of the triangles around each
  shared vertex, weighted by corner angle; `compute_area_weighted_normals()`
  weights by triangle area instead, which is faster;
- `compute_custom_smooth_normals(...)` lets you supply the weighting.

Each has a builder twin (`with_computed_smooth_normals()`, ...) and a `try_`
variant that returns a `Result` instead of panicking. When the geometry has
structure, an analytic normal is often both cheaper and better. For a height
field $y = h(x, z)$ the normal is proportional to $(-\partial h/\partial x,\ 1,\
-\partial h/\partial z)$, which central differences give in a single pass over
the grid. The heat example does exactly that.

## Where mesh data lives: RenderAssetUsages

Chapter 18 explained that assets are extracted to the render world when they
change. The second argument of `Mesh::new` decides what happens to the
main-world copy afterwards. `RenderAssetUsages` is a set of two flags:

| Setting | Main-world data | Typical use |
|---|---|---|
| `MAIN_WORLD \| RENDER_WORLD` (`default()`) | kept | meshes you modify, ray-cast or read |
| `RENDER_WORLD` only | moved out at extraction | large static meshes, to save memory |
| `MAIN_WORLD` only | kept, never sent to the GPU | collision or analysis geometry |

With `RENDER_WORLD` alone, extraction *takes* the vertex and index data instead of
cloning it, so the mesh exists only once, in GPU-side form. The main-world `Mesh`
keeps its metadata, including its bounding box, so frustum culling still works.
But reading or writing its attributes afterwards fails: the panicking accessors
panic with "Mesh has been extracted to RenderWorld", and the `try_` accessors
return `MeshAccessError::ExtractedToRenderWorld`. Mesh picking also needs the
vertex data in the main world, because it ray-casts against the triangles there.

The rule of thumb: keep the default for anything dynamic or interactive, and use
`RENDER_WORLD` for big, static, non-pickable geometry such as an imported plant
model in a digital twin.

## Updating meshes every frame

### get_mut returns a change-tracking guard

To change a mesh, borrow it mutably from `Assets<Mesh>`:

```rust,ignore
let Some(mut mesh) = meshes.get_mut(&handle) else { return };
if let Some(VertexAttributeValues::Float32x3(positions)) =
    mesh.attribute_mut(Mesh::ATTRIBUTE_POSITION)
{
    positions[0][1] += 0.1;
}
```

`Assets::get_mut` does not hand out a bare `&mut Mesh`; it returns an
`AssetMut<Mesh>` guard. The guard works like `Mut<T>` for components (Chapter
5): dereferencing it mutably marks the asset as modified, and when the guard is
dropped an `AssetEvent::Modified` is queued. That event is what tells the
renderer to re-extract the mesh. If you ever need to write without triggering
it (rare), the guard offers `bypass_change_detection()`.

`attribute_mut` returns the attribute as the `VertexAttributeValues` enum, whose
variants mirror the formats (`Float32x3(Vec<[f32; 3]>)`, `Float32x4(...)`, and so
on). Matching on the expected variant gives you the `Vec` to write into in place.

### What an update costs

It is worth following one modification through the engine, because the cost is
larger than the line of code that triggers it:

![Rewriting a mesh's attributes triggers AssetEvent::Modified, which leads to an AABB recomputation in the main world, a full copy of the mesh into the render world, and a full upload of its buffers to the GPU.](../images/ch20-mesh-update.svg)

1. **Your code** rewrites the attributes. For the heat surface that is 9 216
   positions, normals and colors.
2. **Bounding box.** In `PostUpdate`, Bevy recomputes the entity's `Aabb` for
   every mesh entity whose mesh asset changed, by scanning all positions, so
   culling stays correct as the surface grows.
3. **Extraction** clones the *entire* mesh into the render world: every
   attribute and the indices, not only the attribute you touched.
4. **Preparation** writes the entire vertex and index data into GPU buffers.

For the 96 by 96 surface, the vertex data is 9 216 vertices of 40 bytes (12 for
the position, 12 for the normal, 16 for the color), about 369 KB, and the 54 150
`u32` indices add another 217 KB. Updating every frame at 60 Hz moves roughly
35 MB per second through two copies and an upload. That is comfortable for a
modern machine, but it grows with the square of the grid resolution: a 1024 by
1024 surface would be about a hundred times more.

So, when meshes change continuously:

- **Write in place.** Reuse the attribute vectors through `attribute_mut` rather
  than building new `Vec`s and inserting them.
- **Update only when the data changed.** The heat surface checks
  `field.is_changed()`: on frames where `FixedUpdate` did not run, the mesh is
  left alone and nothing is re-uploaded.
- **Decouple resolutions.** The simulation grid and the display mesh do not have
  to match; a coarser mesh is often indistinguishable.
- **Split growing data into chunks.** Appending to one huge mesh re-uploads all
  of it every time. The Lorenz example appends to fixed-size chunks, so finished
  chunks are never touched again.
- **Move the work to the GPU** when the CPU path is not enough: upload only the
  scalar field (a texture or storage buffer) and displace and color the vertices
  in a shader. Chapter 25 introduces the machinery.

## Colormaps

Color is the second channel for data on a surface, and the choice of colormap is
not cosmetic. The old "rainbow" or "jet" maps have bright bands (yellow, cyan)
that the eye reads as features that are not in the data, and they are unreadable
for many color-blind viewers and in grayscale print. **Perceptually uniform**
colormaps such as *viridis* change lightness monotonically and in equal
perceptual steps: equal differences in the data look like equal differences in
color.

Bevy has no colormap library, but viridis is well approximated by a polynomial of
degree six per channel, which is cheap enough to evaluate per vertex per frame:

```rust
{{#include ../../code/examples/examples/ch20_heat_surface.rs:viridis}}
```

Two details matter. The polynomial produces **sRGB** values (the published
colormap is defined in sRGB), but the `COLOR` attribute is interpreted as
**linear** RGBA, so we convert with `Color::srgb(...).to_linear()`. Skipping that
step makes every color too bright and washed out. And `StandardMaterial`
multiplies the vertex color by its `base_color`, so the surface material is
white.

A lit surface shows its colors modified by lighting and by the camera's
tonemapping (Chapter 18), which is fine for seeing shapes and gradients. When the
exact color is the measurement, for example when you also show a color bar, make
the material `unlit` and set the camera's `Tonemapping` to `Linear` (no tone
curve), so that what you compute is what is displayed. (Since 0.20,
`Tonemapping::None` is a full pass-through that also skips dithering and color
grading; `Linear` is what older code meant by `None`.) The same advice applies to 2D: `ColorMaterial`
multiplies vertex colors too, and 2D cameras already use linear tonemapping.

## Tools for a 3D viewer

### Wireframes

Seeing the triangles of a mesh is useful for judging resolution and spotting
degenerate geometry. `WireframePlugin` (in `bevy::pbr::wireframe`) draws mesh
edges in a separate pass. Add the `Wireframe` component to an entity to show its
edges, or set `WireframeConfig::global` to show all meshes (with `NoWireframe` as
the per-entity opt-out). Per entity, `WireframeColor`, `WireframeLineWidth`,
`WireframeTopology` and `WireframeXray` override the defaults in
`WireframeConfig`. `WireframeTopology::Quads` tries to detect pairs of triangles
that form quads and draws only their outline, which suits grids.

Wireframes rely on two GPU features: line polygon mode, which WebGPU and WebGL do not
offer, and immediates (small blocks of data set inside a render pass). The plugin
checks for both at startup and logs a warning (and does nothing) when one is
missing. Requesting the features explicitly in the `RenderPlugin` settings, as the
heat example does, turns a silent absence into an error at startup on hardware that
cannot draw wireframes:

```rust
{{#include ../../code/examples/examples/ch20_heat_surface.rs:plugins}}
```

### The infinite grid

A ground grid gives a 3D view scale and orientation. `bevy_dev_tools` provides
one (since 0.19): spawn an entity with `InfiniteGrid` after adding
`InfiniteGridPlugin`. It is drawn by a full-screen shader on the plane defined by
the entity's transform (by default the XZ plane at the origin), fades out with
distance, and highlights the X axis in red and the Z axis in blue.
`InfiniteGridSettings` sets colors, fade distance, line scale and major-line
interval, on the grid entity or per camera. Like any annotation, keep it slightly
below coincident geometry to avoid z-fighting:

```rust
{{#include ../../code/examples/examples/ch20_heat_surface.rs:grid_and_light}}
```

The `dev` feature of the course's Bevy dependency enables `bevy_dev_tools`.

### The pan/orbit camera

> [!NOTE]
> **New in 0.20:** `bevy_camera_controller`, which since 0.19 has offered
> `FreeCamera` for fly-through navigation and `PanCamera` for 2D, gained
> `PanOrbitCamera` for inspecting 3D content (an upstreamed version of the
> `bevy_editor_cam` crate). The three are behind the cargo features
> `pan_orbit_camera`, `free_camera` and `pan_camera`; the course enables the first.

`PanOrbitCamera` is the controller you want for scientific and engineering
views. Its design goals are those of CAD software: the point under the cursor
stays under the cursor while panning, orbiting rotates around the point you
clicked on, the mouse wheel zooms *toward* what you point at and slows down as
you approach a surface, and all of this works in perspective and orthographic
projections. To know what is under the cursor it uses `bevy_picking` (Chapter
22): any picking backend works, and `MeshPickingPlugin`, which ray-casts against
meshes, is the usual choice.

Setting it up takes three things:

1. a picking backend: `MeshPickingPlugin`;
2. the plugins: `DefaultPanOrbitCameraPlugins`, which adds the controller and two
   extensions, `LookToPlugin` (smoothly rotate to face a direction) and
   `DollyZoomPlugin` (smoothly switch between perspective and orthographic);
3. the `PanOrbitCamera` component on a `Camera3d`.

```rust
{{#include ../../code/examples/examples/ch20_heat_surface.rs:camera}}
```

`with_initial_anchor_depth` tells the controller how far in front of the camera
to put the pivot when the cursor is over empty space and no earlier hit is
known.

> [!IMPORTANT]
> In 0.20, `DefaultPanOrbitCameraPlugins` does **not** map any input. The
> controller only reacts to calls on the component (`start_orbit`,
> `start_pan`, `start_zoom`, `send_screenspace_input`, `send_zoom_input`,
> `end_move`). Bevy's own `pan_orbit_camera_*` examples each include a custom
> input plugin for this. With only the setup from the release notes, the camera
> renders but does not move.

The course therefore provides a compact input plugin,
`code/examples/examples/ch20_support/pan_orbit_input.rs`, shared by both examples
of this chapter (they include it with `#[path = ...] mod pan_orbit_input;`). It
binds the right mouse button to orbit, the left to pan and the wheel to zoom.
It runs in `PreUpdate`, after picking has determined what is under each pointer
and before the controller moves the cameras:

```rust
{{#include ../../code/examples/examples/ch20_support/pan_orbit_input.rs:drive}}
```

Its first parameter, `RawMouseInput`, is a struct that derives `SystemParam`: it bundles
the mouse buttons with this frame's wheel and pointer messages.

The structure is the controller's protocol in four steps: read the frame's raw
input; end a motion when a button is released (the camera may keep gliding with
momentum); start a motion when a button is pressed or the wheel turns, with an
*anchor* taken from the nearest picking hit and converted to the camera's view
space; and, while a motion is active, feed it the mouse movement in logical
pixels and the zoom amount. A wheel-only zoom has no release event, so it ends
when the smoothed zoom velocity drops to zero. Because the binding is yours, you
can map it to whatever your tool needs: a modifier key for panning, a 3D mouse,
or touch gestures. Volume 3 writes an input plugin of its own, with touch input, and
compares the built-in camera with the `bevy_panorbit_camera` crate.

The component's public fields configure the behavior:

| Field | Controls |
|---|---|
| `enabled_motion` | which of pan, orbit and zoom may start |
| `orbit_constraint` | `Fixed { up, can_pass_tdc }` keeps an up direction; `Free` allows any rotation |
| `zoom_limits` | `min_size_per_pixel`, `max_size_per_pixel`, `zoom_through_objects` |
| `smoothing` | smoothing windows for pan, orbit and zoom inputs |
| `sensitivity` | multipliers for orbit and zoom |
| `momentum` | how motion decays after the button is released |

For a geometry tool, `OrbitConstraint::Free` is worth trying: with no fixed up
direction you can tumble an object into any orientation, which a fixed-up camera
cannot reach.

The two extensions are driven by messages. `LookToTrigger` rotates a camera
about its current anchor until it faces a given direction, which is exactly
what "view along X / Y / Z" buttons need; `auto_snap_up_direction` picks a
sensible up vector. `DollyZoomTrigger` animates to a new `Projection`, keeping
the anchor the same size on screen during the transition. The Lorenz example
(`code/examples/examples/ch20_lorenz_attractor.rs`) binds both to keys:

```rust
{{#include ../../code/examples/examples/ch20_lorenz_attractor.rs:keys}}
```

## Putting it together: a heat-diffusion surface

The first example simulates laser heating of a steel plate. A laser spot travels
over an 8 m by 8 m plate (a large plate, so that the surface reads well on
screen), the heat diffuses, and the edges are held at ambient temperature. The
plate is drawn as a surface whose height and color both show the temperature.
The full program is in `code/examples/examples/ch20_heat_surface.rs`:

```sh
cargo run --example ch20_heat_surface
```

![The heat surface after 2048 simulation steps: the temperature field as a height field colored with viridis, above the infinite grid; the camera is a PanOrbitCamera.](../images/screens/ch20_heat_surface.png)

### The model

The temperature $u(x, y, t)$ obeys the heat equation with a source $q$ and a
weak cooling term:

$$
\frac{\partial u}{\partial t} = \alpha \nabla^2 u + q - k u
$$

On a grid with spacing $\Delta x$ and time step $\Delta t$, the explicit
*forward-time, centered-space* (FTCS) scheme replaces the Laplacian with the
five-point stencil

$$
L_{i,j} = u^n_{i+1,j} + u^n_{i-1,j} + u^n_{i,j+1} + u^n_{i,j-1} - 4u^n_{i,j}
$$

and steps forward in time with

$$
u^{n+1}_{i,j} = u^n_{i,j} + r\,L_{i,j} + q_{i,j}\,\Delta t - k\,\Delta t\,u^n_{i,j}
$$

where $r = \alpha\Delta t/\Delta x^2$ is the *diffusion number*. The scheme is
simple and local, but only stable for $r \le 1/4$ in two dimensions: with a
larger time step, errors grow exponentially and the surface explodes into a
checkerboard. We use $r = 0.2$ and measure everything in grid units, so the
source amplitude and cooling rate are per step. The field is a resource with two
buffers, the current state and a scratch buffer for the next one:

```rust
{{#include ../../code/examples/examples/ch20_heat_surface.rs:heat_field}}
```

The step runs in `FixedUpdate` (default 64 Hz), with eight sub-steps per tick, so
the physics advances at a fixed 512 steps per second regardless of the frame
rate, as in Chapter 9:

```rust
{{#include ../../code/examples/examples/ch20_heat_surface.rs:step}}
```

Only interior nodes are written, so the boundary nodes of both buffers stay at
zero: that is the fixed-temperature (Dirichlet) boundary condition. Swapping the
two vectors costs nothing; no data is copied.

### The surface

The mesh is spawned once with a white, double-sided material. The wireframe
appearance is configured on the entity up front (black at half opacity, quad
topology) but only shown when the `Wireframe` component is added, with the W key
or the `--wireframe` command-line flag:

```rust
{{#include ../../code/examples/examples/ch20_heat_surface.rs:spawn_surface}}
```

Every frame in which the field changed, `update_surface_mesh` rewrites heights,
normals and colors in place. The height and color loops are one line each; the
normal loop uses central differences, falling back to one-sided differences at
the edges:

```rust
{{#include ../../code/examples/examples/ch20_heat_surface.rs:update_mesh}}
```

With the wireframe on, you can see the 95 by 95 cells deform around the hot spot:

![The same surface with the wireframe overlay in quad topology, showing the 96 by 96 grid deforming around the hot spot.](../images/screens/ch20_heat_surface_wireframe.png)

Try orbiting around the peak with the right mouse button: the pivot is the point
of the surface under the cursor, found by mesh picking against the very mesh we
rewrite every frame (this is one reason it keeps `MAIN_WORLD` in its usages).
Zoom with the wheel toward a detail and notice how the zoom slows as you
approach the surface.

## Putting it together: the Lorenz attractor

The Lorenz system is the textbook example of deterministic chaos:

$$
\dot x = \sigma(y - x), \qquad \dot y = x(\rho - z) - y, \qquad \dot z = xy - \beta z
$$

With $\sigma = 10$, $\rho = 28$ and $\beta = 8/3$, every trajectory settles onto
a butterfly-shaped attractor, but two trajectories that start almost together
separate exponentially fast. The example integrates two runs whose initial
conditions differ by $10^{-5}$ in $x$ and draws both. Run it with:

```sh
cargo run --example ch20_lorenz_attractor
```

![Two Lorenz trajectories started 1e-5 apart, drawn as line-strip meshes with speed-dependent vertex colors and bloom; at t = 30.72 they have separated completely.](../images/screens/ch20_lorenz_attractor.png)

### Integration

The integrator is the classic fourth-order Runge-Kutta method in double
precision. `DVec3` is glam's `f64` vector, and only the drawing converts to
`f32`:

```rust
{{#include ../../code/examples/examples/ch20_lorenz_attractor.rs:lorenz}}
```

Each fixed tick advances both runs by twelve steps of $\Delta t = 0.004$, which
at 64 ticks per second is about three time units per second of wall-clock time.
In the screenshot, taken after ten seconds, the simulation time is 30.72 and the
status line reports a separation of 4.42 between the runs, which started
$10^{-5}$ apart: the two colors no longer follow each other at all.

### Line strips in chunks

A trajectory is a polyline, so its mesh uses `PrimitiveTopology::LineStrip` with
positions and per-vertex colors, and no indices or normals. Line meshes are drawn
one pixel wide by the GPU (unlike gizmos, which draw quads); the example makes
them glow instead, with `Bloom`, a post-processing effect from
`bevy::post_process` that requires (and automatically adds) an HDR camera. The
material is `unlit`, since lines have no normals, and its base color is
"brighter than white", 2.0 in linear units, which the HDR target keeps and the
bloom spreads.

The trajectory grows by 768 vertices per second, forever. Appending to a single
mesh would re-upload the whole, ever-growing mesh every tick. Instead, each
trajectory appends to an *active chunk* of at most 2048 vertices; when it is
full, a new chunk entity is spawned and the old one is never modified again. A
trajectory component remembers the integrator state and its active chunk:

```rust
{{#include ../../code/examples/examples/ch20_lorenz_attractor.rs:trajectory}}
```

```rust
{{#include ../../code/examples/examples/ch20_lorenz_attractor.rs:new_chunk}}
```

The vectors are created with the full chunk capacity, so appending never
reallocates. The fixed-update system integrates, colors each new vertex by the
speed $|\dot{\mathbf{x}}|$ (blending between a "slow" and a "fast" color in
Oklab), and appends, rolling over to a new chunk when needed. Each tick borrows
the active chunk mutably once (twice at a rollover: the finishing chunk and its
successor), and since extraction happens once per frame, what is re-uploaded per
frame is at most a couple of chunks of at most 2048 vertices per trajectory:

```rust
{{#include ../../code/examples/examples/ch20_lorenz_attractor.rs:integrate}}
```

A new chunk starts with the last point of the previous one, so the strip has no
gaps. The status line counts the chunk entities: eight after ten seconds, four
per run.

### Data in its own frame

The Lorenz equations are written with $z$ up; Bevy's world is $y$ up. Rather than
swapping coordinates in the integrator, which would make the code disagree with
every textbook, the meshes are descendants of a `DataFrame` entity whose
transform maps data space to world space:

```rust
{{#include ../../code/examples/examples/ch20_lorenz_attractor.rs:data_frame}}
```

A rotation of -90 degrees about X takes the data's $z$ axis to the world's $Y$
axis (and the data's $y$ to the world's $-Z$, a proper rotation, so handedness is
preserved). The scale of 0.2 brings the attractor, which spans about 50 units in
$z$, to a 10 m object, and the translation centers it. The heads of the
trajectories are children of the same frame and are moved in data coordinates.
Even the gizmo axes use the frame: passing the parent's `GlobalTransform` to
`gizmos.axes` draws the data axes, and `transform_point` converts label positions
from data to world space:

```rust
{{#include ../../code/examples/examples/ch20_lorenz_attractor.rs:axes}}
```

This is the pattern to use whenever your data has its own coordinate system: a
robot's base frame, a CAD model in millimeters with Z up, or the basis in which a
geometric algebra tool expresses its multivectors. Keys 1, 2 and 3 use
`LookToTrigger` to view along the data axes (converted to world directions with
the frame's rotation): 2 shows the classic x-z "butterfly" view, 3 the view from
above. O switches to an orthographic projection with `DollyZoomTrigger`. Both
transitions are animated rather than instantaneous, which keeps the viewer
oriented.

## Common pitfalls

- **Mismatched attribute lengths.** Every attribute needs one value per vertex.
  A forgotten color or normal array of the wrong length breaks rendering.
- **Wrong winding.** Triangles wound clockwise are culled from the front. Flip
  the index order, or make the material double-sided with `cull_mode: None`.
- **sRGB colors in the COLOR attribute.** Vertex colors are linear; convert with
  `to_linear()` or the colors come out pale.
- **Accessing an extracted mesh.** Meshes created with `RENDER_WORLD` only cannot
  be read or modified later and cannot be picked.
- **Rebuilding instead of updating.** Creating a new `Mesh` asset every frame
  leaks work (and, if you keep the old handles, memory); rewrite the existing one.
- **Updating when nothing changed.** Guard mesh updates with change detection on
  the data; every `get_mut` write costs a copy and an upload.
- **Unstable explicit schemes.** FTCS diffusion needs $r \le 1/4$ in 2D. If a
  surface suddenly fills with a checkerboard, check your time step.
- **A pan/orbit camera that does not move.** `DefaultPanOrbitCameraPlugins` needs
  an input mapping and a picking backend.
- **Wireframes that never appear.** Check the log for "WireframePlugin not
  loaded"; the GPU or the web backend lacks line polygon mode or immediates.

## Summary

- A `Mesh` is a topology plus per-vertex attribute arrays (position, normal, UV,
  color, ...) and optional indices; triangles are front-facing when
  counterclockwise.
- Normals come from `compute_*_normals` helpers or, for structured geometry, from
  analytic formulas such as the gradient of a height field.
- `RenderAssetUsages` decides whether mesh data stays in the main world; keep the
  default for dynamic or pickable meshes, use `RENDER_WORLD` to save memory on
  static ones.
- `Assets::get_mut` returns an `AssetMut` guard that marks the asset modified;
  each modification costs a bounding-box update, a full copy into the render
  world and a full upload, so write in place, update only on change, and chunk
  growing data.
- Perceptual colormaps such as viridis, written to the linear `COLOR` attribute,
  make data readable; use unlit materials and `Tonemapping::Linear` when exact
  colors matter.
- `WireframePlugin`, `InfiniteGrid` and the new `PanOrbitCamera` (with a picking
  backend and an input mapping) turn a scene into a usable 3D viewer;
  `LookToTrigger` and `DollyZoomTrigger` add axis views and orthographic
  switching.
- Keep data in its own coordinate frame under a parent `Transform` instead of
  converting coordinates by hand.

## Exercises

1. **Color bar.** Add a vertical color bar with temperature tick labels to the heat
   example, and make the surface unlit with `Tonemapping::Linear` so the colors
   match the bar.
   *Hint:* the bar can be a small UI column of colored nodes, or a second
   procedural mesh in front of an orthographic camera with a higher `order`. Bevy's
   default font has no `°`: write `C`, or load one of the bundled fonts.
2. **Measure the cost.** Change `N` in the heat example to 32, 96, 192 and 384,
   and record the frame time for each, with and without the `is_changed()` guard.
   *Hint:* `FrameTimeDiagnosticsPlugin` and `LogDiagnosticsPlugin` (Chapter 14)
   print the frame time; use a release build for meaningful numbers.
3. **Contour lines.** Draw the isotherm $u = 0.5$ on the heat surface with gizmos.
   *Hint:* "marching squares": for each cell, find the edges where $u - 0.5$
   changes sign, interpolate the crossing points linearly, and connect them with
   `gizmos.line`.
4. **Time-colored trajectory.** Color the Lorenz trajectories by time instead of
   speed, using viridis, so that old parts are dark and recent parts are bright.
   *Hint:* the color of a vertex depends only on the time it was created, so
   finished chunks still never change.
5. **Free tumbling.** Give the Lorenz camera `OrbitConstraint::Free` and add a
   key that resets the view with `LookToTrigger`.
   *Hint:* `PanOrbitCamera { orbit_constraint: OrbitConstraint::Free,
   ..default() }`; for the reset, pick a facing direction and an explicit up
   vector in a `LookToTrigger` you build yourself.
