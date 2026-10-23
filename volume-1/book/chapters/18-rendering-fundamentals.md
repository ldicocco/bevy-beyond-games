# Chapter 18 · Rendering Fundamentals

Everything so far ran without a window. The World held machines, sensors and
agents; systems updated them; results went to the terminal or to CSV files. That
is a perfectly good way to use Bevy, and Part II showed how far it goes. But the
moment you want to *see* a simulation, inspect a dataset in 3D, or build a tool
that people interact with, you need the renderer.

The good news is that rendering in Bevy is not a separate world with separate
rules. It is driven by the same entities and components you already know. You do
not issue draw calls. You put entities with a mesh, a material and a transform
into the World, add a camera and a light, and the renderer draws whatever exists,
every frame. If you have used a scene graph (VTK, Three.js, a game engine editor)
or a retained-mode GUI toolkit, this will feel familiar. If you come from
matplotlib or OpenGL's immediate mode, it is the opposite model: you describe
*what is there*, not *how to paint it*.

This chapter builds the mental model you need for everything in Part III: how
data travels from your World to the GPU, how positions, orientations and
visibility are represented, what a camera really is, and how meshes, materials and
lights fit together. We finish with two small but complete visualizations: a lit
3D bar chart of production output and a 2D scatter plot with fitted trend lines.

**In this chapter you will learn:**
- how a frame travels from the main world through extraction to the render world,
  and what pipelined rendering means for your code
- Bevy's coordinate conventions, `Transform` versus `GlobalTransform`, and how
  transforms propagate through hierarchies
- the difference between `Visibility`, `InheritedVisibility` and `ViewVisibility`
- how cameras, projections, scaling modes, viewports and camera ordering work
- how to turn shape primitives into meshes and combine them with
  `StandardMaterial`, `ColorMaterial` and lights
- two ways to label data: `Text2d` in 2D scenes and UI text pinned to 3D points

## A scene, not a sequence of draw calls

Here is the smallest useful 3D scene, taken from the bar chart example at the end
of this chapter (the full program is in
`code/examples/examples/ch18_bar_chart_3d.rs`). It creates one shared box mesh
and spawns a bar for every value in a table:

```rust
fn spawn_scene(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    // One mesh for all 48 bars: a box 1 m tall, stretched per bar with Transform.
    let bar_mesh = meshes.add(Cuboid::new(BAR_WIDTH, 1.0, BAR_WIDTH));

    for (line_index, values) in OUTPUT.iter().enumerate() {
        // One material per line, shared by its 12 bars.
        let material = materials.add(StandardMaterial {
            base_color: LINE_COLORS[line_index],
            perceptual_roughness: 0.6,
            ..default()
        });
        // The parent carries the line's Z offset; the bars only know their month.
        let z = line_z(line_index);
        commands
            .spawn((
                Name::new(LINE_NAMES[line_index]),
                ProductionLine(line_index),
                Transform::from_xyz(0.0, 0.0, z),
                Visibility::default(),
            ))
            .with_children(|line| {
                for (month, value) in values.iter().enumerate() {
                    let height = value / UNITS_PER_METER;
                    line.spawn((
                        Mesh3d(bar_mesh.clone()),
                        MeshMaterial3d(material.clone()),
                        Transform::from_xyz(month_x(month), height / 2.0, 0.0)
                            .with_scale(Vec3::new(1.0, height, 1.0)),
                    ));
                }
            });
    }
```

Nothing in this code talks to the GPU. `meshes.add(...)` stores a `Mesh` asset
and returns a `Handle<Mesh>` (assets were the topic of Chapter 16). `Mesh3d` and
`MeshMaterial3d` are ordinary components that hold handles. `Transform` says where
the bar is. From that moment on, the renderer draws the bars every frame until
you despawn them or change them. Moving a bar means changing its `Transform`;
recoloring it means changing the material asset; hiding it means changing its
`Visibility`. Your simulation systems and your visualization systems communicate
through the World, exactly as in the headless chapters.

This design has two consequences worth stating up front:

1. **The renderer is a consumer of your data, not an owner.** You can add
   rendering to an existing headless simulation by adding components (or by
   spawning separate "view" entities that mirror the model), without touching
   the simulation systems.
2. **Rendering happens later than your systems.** Your `Update` systems change
   components; the renderer reads them afterwards. To understand when "afterwards"
   is, we need to look at the two worlds.

## From the main world to the GPU

### Two worlds

A Bevy application with `DefaultPlugins` contains *two* ECS worlds. The one you
have used so far is the **main world**: your entities, resources and schedules.
The second is the **render world**, owned by a sub-app labeled `RenderApp`
(Chapter 4 introduced sub-apps). The render world holds GPU-oriented data:
buffers, textures, pipelines, sorted lists of things to draw. It runs its own
schedule, `Render`, with its own systems.

Why not render straight from the main world? Because the two jobs have different
needs. The main world is organized around *your* model, and your systems want to
mutate it freely. The renderer needs a stable snapshot while it encodes GPU
commands, and it wants that data in a shape that suits the GPU (packed uniform
buffers, batches of identical meshes). Keeping a separate world gives the
renderer its snapshot and frees the main world to move on to the next frame,
which is what makes pipelined rendering possible.

![Each frame, sync and extraction copy what drawing needs from the main world into the render world, whose Render schedule prepares and submits GPU work.](../images/ch18-render-pipeline.svg)

### Sync and extract

The bridge between the worlds has two steps, both run on the main thread at the
end of a frame:

- **Sync.** Entities that the renderer tracks one by one, such as cameras and
  lights, carry a `SyncToRenderWorld` marker (added automatically as a required
  component). For each of them, Bevy keeps a twin entity in the render world.
  The main entity stores a `RenderEntity` pointing to its twin; the twin stores a
  `MainEntity` pointing back. Despawning the main entity despawns the twin at the
  next sync.
- **Extract.** The `ExtractSchedule` runs systems *in the render world* that can
  read the main world through the `Extract<...>` system parameter. They copy the
  few components that drawing needs, such as global transforms, light settings
  and asset handles, onto the twins. Meshes take a faster path, because a scene
  can contain hundreds of thousands of them: instead of twin entities, extraction
  writes each *visible* mesh instance into render-world tables keyed by its
  `MainEntity`. Extraction should be short, because it is the only moment when
  the two worlds are locked together.

You will rarely write extraction code yourself (custom GPU work needs it), but
reading one makes the model concrete. This is the entire extraction step of the
`InfiniteGrid` from `bevy_dev_tools`, which we use in Chapter 20:

```rust
fn extract_infinite_grids(
    mut commands: Commands, // commands for the *render* world
    grids: Extract<Query<(RenderEntity, &InfiniteGridSettings, &GlobalTransform)>>,
) {
    let extracted: Vec<_> = grids
        .iter()
        .map(|(entity, grid, transform)| (entity, (*grid, *transform)))
        .collect();
    commands.try_insert_batch(extracted);
}
```

The query runs against the main world (`Extract`), `RenderEntity` gives the
twin's id, and the commands insert copies of the settings and transform on the
twins. Under the hood Bevy temporarily moves the whole main world into a
`MainWorld` resource of the render world for the duration of the schedule, which
is why the access is cheap and why the main world cannot run at the same time.

Assets travel differently. Meshes, images and materials are not copied every
frame; the renderer watches `AssetEvent`s and extracts an asset only when it was
added or modified, then uploads it to the GPU in the `PrepareAssets` step. Keep
that in mind: *modifying a mesh asset costs a copy and an upload*, a fact that
becomes central in Chapter 20.

> [!NOTE]
> **Changed in 0.20:** extraction moved into its own crate, `bevy_extract`, and
> became generic over the target sub-app. If you implement the extraction traits
> yourself, you now name the target: `#[derive(ExtractComponent)]` needs
> `#[extract_app(RenderApp)]`, and `SyncComponent` becomes
> `SyncComponent<RenderApp>`. `bevy_render` re-exports the familiar names
> (`Extract`, `ExtractSchedule`, `RenderEntity`, `SyncToRenderWorld`), so most
> code only notices this in trait implementations.

### Pipelined rendering

On native platforms with multithreading enabled, `DefaultPlugins` includes
`PipelinedRenderingPlugin`. With it, the render world is sent to a dedicated
render thread after extraction, and the main world immediately starts the next
frame. While your systems simulate frame *N + 1*, the render thread encodes and
submits frame *N*:

![With pipelined rendering, the main schedule of the next frame runs in parallel with the rendering of the previous one; only sync and extraction are sequential.](../images/ch18-pipelined.svg)

For a simulation this is free parallelism: a heavy `Update` and a heavy render no
longer add up, the slower of the two sets the frame rate. The price is one frame
of extra latency between changing a component and seeing it on screen, which
matters for VR or competitive input handling and almost never for visualization.
It also explains a rule you will meet again: your systems never touch the render
world directly. Everything the renderer needs must be in the main world by the
end of `PostUpdate`, ready to be extracted.

### Inside the render schedule

The `Render` schedule is organized as an ordered chain of system sets,
`RenderSystems`. The ones worth knowing by name are:

| Set | What happens |
|---|---|
| `ExtractCommands` | apply the commands queued during extraction |
| `PrepareAssets` | upload new or modified meshes, images, materials |
| `Queue` | decide which entities each camera draws, with which pipeline |
| `PhaseSort` | sort draw items (for example transparent ones back to front) |
| `Prepare` | write per-frame buffers and bind groups |
| `Render` | record and submit GPU commands, per camera |
| `Cleanup` | clear per-frame render-world state |

> [!NOTE]
> **Changed in 0.19:** the old "render graph" of nodes and edges was replaced by
> ordinary schedules and systems (`Core3d`, `Core2d`, ...) running in the render
> world. Tutorials that call `add_render_graph_node` describe the pre-0.19 API.
> Chapter 25 comes back to this when it adds GPU work of its own.

That is all the machinery you need for now. The rest of this chapter stays in the
main world, where you describe the scene.

## Coordinates and transforms

### Bevy's coordinate system

Bevy uses a **right-handed, Y-up** coordinate system:

- +X points right, +Y points up, +Z points *toward the viewer*;
- a camera, like every entity, "looks" along its local **-Z** axis (its
  `forward()` direction), with local +Y as its up direction;
- angles are in radians, and positive rotations are counterclockwise when you
  look down the rotation axis toward the origin (the right-hand rule).

This is the same convention as OpenGL, glTF and most physics texts that use "y
up". If your data comes from a z-up world (CAD, robotics, geographic data, the
Lorenz system in Chapter 20), do not rewrite every coordinate: put the data under
a parent entity whose `Transform` rotates z-up into y-up, as Chapter 20 does.

2D uses the same axes: +X right, +Y up, and the 2D camera looks down -Z, so the
`z` translation of 2D entities acts as a **layer**: larger z is drawn on top.
Screen coordinates are different: window and viewport positions are measured in
*logical pixels* from the **top-left** corner with +Y pointing **down**. Bevy's
camera methods (`world_to_viewport`, `viewport_to_world`, and friends) convert
between the two, and we will use them for labels and for mouse picking in the
scatter plot.

### Transform and GlobalTransform

Every renderable entity has two transform components:

- `Transform` holds `translation: Vec3`, `rotation: Quat` and `scale: Vec3`. It is
  **local**: relative to the parent entity if there is one (`ChildOf`, Chapter
  8), otherwise relative to the world. This is the one you write.
- `GlobalTransform` holds the resulting world-space affine transform (an
  `Affine3A`). It is **computed** by Bevy, and it is what the renderer extracts.
  Read it when you need the true world position of a child entity; never write
  it.

`Transform` requires `GlobalTransform`, so inserting one inserts both. The
convenience constructors make most transforms one-liners:
`Transform::from_xyz(x, y, z)`, `.with_rotation(q)`, `.with_scale(s)`, and
`.looking_at(target, up)`, which rotates the entity so its -Z axis points at
`target`, perfect for cameras and directional lights. `Quat::from_rotation_arc(a,
b)` builds the shortest rotation taking unit vector `a` to `b`; you will use it
whenever you want to align a mesh (an arrow, a disc) with a direction.

The bars of the chart show why hierarchies are convenient. Each production line is
a parent entity whose `Transform` carries the line's position along Z; each bar
is a child that only knows its month along X and its height. The bar's
`GlobalTransform` is the product of the two:

$$
\text{GlobalTransform}_{\text{bar}} = \text{GlobalTransform}_{\text{line}} \cdot \text{Transform}_{\text{bar}}
$$

Moving a whole production line is one write to the parent. The same idea models a
robot arm (each joint a child of the previous one) or a coordinate frame in a
geometry tool (vectors as children of the frame they are expressed in).

### When propagation happens

`GlobalTransform` is updated by the systems in `TransformSystems::Propagate`,
which run in `PostUpdate`. Bevy only walks the parts of the hierarchy that
changed, so a scene of static objects costs almost nothing per frame. Two
consequences:

- If you change a `Transform` in `Update` and read the entity's
  `GlobalTransform` in the same `Update`, you read last frame's value.
- If you need fresh global positions (for example to project a point onto the
  screen), schedule your system in `PostUpdate` with
  `.after(TransformSystems::Propagate)`. The label system in this chapter does
  exactly that.

## Visibility: three components, three questions

Visibility is split over three components that answer three different questions.
This trips up many newcomers, so it is worth getting straight.

| Component | Question | Who writes it |
|---|---|---|
| `Visibility` | Do *I* want this entity shown? | you |
| `InheritedVisibility` | Is it shown, taking its ancestors into account? | Bevy |
| `ViewVisibility` | Was it inside at least one camera's view this frame? | Bevy |

`Visibility` has three values. `Inherited` (the default) means "do what my parent
does", `Hidden` hides the entity *and every descendant that inherits*, and
`Visible` forces the entity visible even under a hidden parent. Bevy computes
`InheritedVisibility` from these in `PostUpdate`, right after transform
propagation. Then each camera tests every candidate entity's axis-aligned
bounding box (`Aabb`, computed automatically from the mesh) against its view
frustum, and sets `ViewVisibility` for the ones it can see. Only entities with
`ViewVisibility` set are extracted and drawn: that is *frustum culling*, and it
is why a chart with ten thousand bars mostly off-screen still renders quickly.

In the bar chart, the number keys hide a whole production line by toggling the
parent's `Visibility`. The twelve bars keep `Visibility::Inherited` and simply
follow:

```rust
/// Hiding the parent hides all twelve bars: `Visibility::Inherited` on the
/// children makes them follow the parent's `InheritedVisibility`.
fn toggle_lines(
    keys: Res<ButtonInput<KeyCode>>,
    mut lines: Query<(&ProductionLine, &mut Visibility)>,
) {
    const KEYS: [KeyCode; 4] = [
        KeyCode::Digit1,
        KeyCode::Digit2,
        KeyCode::Digit3,
        KeyCode::Digit4,
    ];
    for (line, mut visibility) in &mut lines {
        if keys.just_pressed(KEYS[line.0]) {
            visibility.toggle_inherited_hidden();
        }
    }
}
```

When you need to know whether something is *actually* on screen, read
`InheritedVisibility` (shown at all) or `ViewVisibility` (seen by a camera), not
`Visibility`. The label system below reads the parent's `InheritedVisibility` to
hide a line's name together with its bars.

> [!TIP]
> If you move vertices on the GPU or generate geometry in a shader, the CPU-side
> bounding box no longer matches and objects can be culled while still on screen.
> Add `NoFrustumCulling` to such entities to opt out.

## Cameras

### A camera is an entity

A camera is an entity with a `Camera` component, a `Transform` that places it,
and a projection. You almost never spawn `Camera` directly. Instead you spawn a
marker that selects a rendering pipeline and pulls in everything else as required
components:

- `Camera2d` selects the 2D pipeline (sprites, `Mesh2d`, `Text2d`) and an
  orthographic projection whose near plane is at -1000, so that entities with
  positive or negative z layers are visible.
- `Camera3d` selects the 3D pipeline (`Mesh3d`, PBR materials, lights, shadows)
  and a perspective projection by default.

The `Camera` component carries the settings that apply to any camera: `order`,
`viewport`, `clear_color`, `is_active`, and computed values such as the viewport
size. Multiple cameras are normal. The bar chart uses two, and Chapter 24 renders
cameras into images instead of windows.

### Projections

A projection maps the camera's view space onto the image. Bevy stores it in the
`Projection` component, an enum:

- `Projection::Perspective(PerspectiveProjection)`: distant objects look smaller.
  The fields are the vertical field of view `fov` (radians, default 45 degrees),
  `aspect_ratio` (maintained for you), `near` (default 0.1) and `far`.
  Internally Bevy uses a reversed-Z, infinite-far-plane projection matrix for
  depth precision, so `far` mostly matters for culling and shadows.
- `Projection::Orthographic(OrthographicProjection)`: parallel projection, sizes
  do not depend on distance. Essential for engineering views, plots and
  geometric diagrams, where you want parallel lines to stay parallel and angles
  in a plane facing the camera to be preserved.
- `Projection::Custom(...)` for anything else (oblique views, off-axis stereo).

An orthographic projection needs to know how many world units the image spans.
That is the job of `scaling_mode` (combined multiplicatively with `scale`, which
is the natural knob for zooming):

| `ScalingMode` | World area shown |
|---|---|
| `WindowSize` (default) | one world unit per logical pixel |
| `FixedVertical { viewport_height }` | fixed height, width follows aspect ratio |
| `FixedHorizontal { viewport_width }` | fixed width, height follows aspect ratio |
| `AutoMin { min_width, min_height }` | at least this area, keep aspect ratio |
| `AutoMax { max_width, max_height }` | at most this area, keep aspect ratio |
| `Fixed { width, height }` | exactly this area, stretched |

`WindowSize` is convenient for pixel-exact 2D. For charts, `AutoMin` is often
better: you lay the chart out on a virtual canvas of, say, 1150 by 720 units,
and it scales to any window without being cropped. `FixedVertical` suits 3D
orthographic views, where you think in meters rather than pixels.

### Viewports, clear colors and several cameras

Each camera renders into a render target (by default the primary window). By
default it fills the whole target; setting `Camera::viewport` restricts it to a
rectangle given in **physical** pixels, from the top-left corner. Physical
pixels differ from the logical pixels used by the UI and the cursor on HiDPI
screens (a factor of 2 on most Mac displays), so compute viewports from
`Window::physical_size()`, not from hard-coded numbers.

When several cameras render to the same target, `Camera::order` decides the
sequence: higher orders render later, on top. Each camera clears its viewport
first according to `clear_color`: `ClearColorConfig::Default` uses the global
`ClearColor` resource, `Custom(color)` uses its own color, and `None` keeps what
lower cameras drew (the way to overlay one camera's output on another's).

The bar chart uses two cameras. The main one keeps the default perspective
projection but narrows the field of view to 30 degrees and stands farther back,
like a telephoto lens: the chart fills the same part of the screen with less
perspective distortion, which makes bar heights easier to compare. The second
camera is orthographic and shows the same scene from the front left, as an
isometric-style engineering view, in the top-right corner:

```rust
fn spawn_cameras(mut commands: Commands) {
    // The main view: a perspective camera with a narrow field of view (30
    // degrees instead of the default 45), like a telephoto lens: less distortion.
    commands.spawn((
        Camera3d::default(),
        MainCamera,
        // UI goes to the highest-order camera unless we say otherwise.
        IsDefaultUiCamera,
        Projection::Perspective(PerspectiveProjection {
            fov: 30f32.to_radians(),
            ..default()
        }),
        Transform::from_xyz(6.0, 17.0, 20.0).looking_at(CHART_CENTER, Vec3::Y),
    ));

    // An inset in the top right corner: the same scene through an orthographic
    // camera from the front left, i.e. an isometric-style engineering view.
    commands.spawn((
        Camera3d::default(),
        InsetCamera,
        Camera {
            order: 1, // rendered after (on top of) the main camera
            clear_color: ClearColorConfig::Custom(Color::srgb(0.13, 0.14, 0.17)),
            ..default()
        },
        Projection::Orthographic(OrthographicProjection {
            // Show 12 m vertically, whatever the inset's size in pixels.
            scaling_mode: ScalingMode::FixedVertical {
                viewport_height: 12.0,
            },
            ..OrthographicProjection::default_3d()
        }),
        Transform::from_xyz(-14.0, 13.0, 16.0).looking_at(CHART_CENTER, Vec3::Y),
    ));
}
```

Both cameras see the same entities; nothing is duplicated. The inset's viewport
is recomputed from the window's physical size, and written only when it changes
so that change detection on `Camera` stays meaningful:

```rust
/// Keeps the inset in the top-right corner. Viewports are in *physical* pixels,
/// so we recompute them from the window size (which also covers HiDPI screens).
fn fit_inset_viewport(
    window: Single<&Window, With<PrimaryWindow>>,
    mut inset: Single<&mut Camera, With<InsetCamera>>,
) {
    let size = window.physical_size();
    let inset_size = UVec2::new(size.x / 4, size.y / 4);
    let margin = size.y / 40;
    let viewport = Viewport {
        physical_position: UVec2::new(size.x - inset_size.x - margin, margin),
        physical_size: inset_size,
        ..default()
    };
    // Only write when something changed, so change detection stays meaningful.
    if inset
        .viewport
        .as_ref()
        .map(|v| (v.physical_position, v.physical_size))
        != Some((viewport.physical_position, viewport.physical_size))
    {
        inset.viewport = Some(viewport);
    }
}
```

> [!WARNING]
> UI is drawn by exactly one camera. Unless told otherwise, Bevy picks the
> *highest-order* camera that renders to the primary window, which here is the
> small inset: all UI would be laid out inside the corner viewport. Mark the
> intended camera with `IsDefaultUiCamera`, or give individual UI roots a
> `UiTargetCamera(entity)`.

## Meshes and materials

### Meshes from shape primitives

A `Mesh` is a bag of per-vertex attributes (positions, normals, texture
coordinates, colors, ...) plus optional indices and a primitive topology
(triangles, lines or points). Chapter 20 builds meshes by hand. For everyday
shapes you start from a **shape primitive**: a small mathematical description
such as `Cuboid::new(w, h, d)`, `Sphere::new(r)`, `Cylinder::new(r, h)`,
`Cone`, `Capsule3d`, `Torus`, `Plane3d::new(normal, half_size)`, and in 2D
`Circle`, `Rectangle`, `Annulus`, `RegularPolygon`, `Triangle2d` and more.

Primitives are plain data (they are also used for collision tests and sampling).
They implement `Meshable`, which gives a configurable mesh builder, and every
builder converts into a `Mesh`. That is why `meshes.add(Cuboid::new(1.0, 1.0,
1.0))` works directly. Use the builder when you need control over tessellation:

```rust
let smooth = meshes.add(Sphere::new(0.5).mesh().uv(64, 32));
// `ico` returns a Result: the number of subdivisions is capped.
let ico = meshes.add(Sphere::new(0.5).mesh().ico(5).unwrap());
let floor = meshes.add(Plane3d::default().mesh().size(20.0, 20.0).subdivisions(10));
```

> [!NOTE]
> **New in 0.20:** the geometric primitives moved from `bevy_math` into a new
> crate, `bevy_shape` (`bevy::shape`). With `use bevy::prelude::*` nothing
> changes; code importing `bevy::math::primitives::*` must switch to
> `bevy::shape::*`.

Share mesh handles whenever you can. The bar chart creates *one* cuboid mesh and
scales it per bar instead of creating 48 meshes. Entities that use the same mesh
and the same material can be drawn together in a single batched (instanced) draw
call, which is a large part of why Bevy handles tens of thousands of objects
comfortably.

### Mesh3d, MeshMaterial3d and StandardMaterial

A 3D renderable is an entity with `Mesh3d(Handle<Mesh>)`,
`MeshMaterial3d(Handle<M>)` for some material type `M`, and a `Transform`. The
material decides how the surface responds to light. Bevy's default,
`StandardMaterial`, is a physically based material with the usual knobs:

- `base_color` (and an optional `base_color_texture`),
- `perceptual_roughness` from 0 (mirror-like) to 1 (matte) and `metallic`,
- `emissive` for surfaces that glow on their own,
- `unlit: true` to ignore lighting entirely (useful for annotations, grid lines
  and colormaps that must not be shaded),
- `alpha_mode` (`Opaque`, `Blend`, `Mask(cutoff)`, ...) for transparency,
- `double_sided` and `cull_mode` for surfaces seen from both sides.

`materials.add(Color::srgb(...))` is a shortcut for a `StandardMaterial` with
that base color. Like meshes, materials are assets: one material shared by many
entities is one object to update. Changing the shared material's color recolors
every bar of a line at once.

### Mesh2d, MeshMaterial2d and ColorMaterial

The 2D pipeline mirrors this with `Mesh2d` and `MeshMaterial2d<M>`. The usual
material is `ColorMaterial`: a `color`, an optional `texture` and an
`alpha_mode` (`AlphaMode2d::Opaque`, `Blend` or `Mask`). There is no lighting in
2D, so what you specify is what you get. Draw order between overlapping 2D
entities comes from their `z` translation.

> [!NOTE]
> **Changed in 0.20:** `Sprite` is now rendered through the same `Mesh2d` and
> material machinery (with a `SpriteMaterial`). The `Sprite` component itself is
> unchanged apart from a new `alpha_mode` field, but sprites at the *same* z may
> now be drawn in a different order than before: always give overlapping 2D
> entities distinct z values.

## Lights

A `StandardMaterial` surface is only as visible as the light that reaches it.
Lights are entities too:

- `DirectionalLight`: a light infinitely far away, like the sun. Only the
  entity's *rotation* matters: light travels along its local -Z axis, which is
  why the example spawns it with `Transform::from_xyz(...).looking_at(...)`.
  Intensity is `illuminance` in lux (the default, 10 000 lux, is full daylight
  without direct sun).
- `PointLight`: radiates in all directions from the entity's position, with
  `intensity` in lumens and a `range` beyond which it has no effect.
- `SpotLight`: a point light restricted to a cone.

All three can cast shadows; set `shadow_maps_enabled: true` (shadows cost GPU
time, so they are off by default).

Surfaces that face away from every light would be pitch black, which is
unrealistic and useless for visualization. **Ambient light** adds a uniform base
level. In 0.20 there are two forms: the `GlobalAmbientLight` *resource* sets it
for all cameras, and an `AmbientLight` *component* on a camera entity overrides
it for that camera only:

```rust
.insert_resource(GlobalAmbientLight {
    brightness: 400.0,
    ..default()
})
```

```rust
// A "sun" shining from the upper left front, casting shadows.
commands.spawn((
    DirectionalLight {
        illuminance: 6_000.0,
        shadow_maps_enabled: true,
        ..default()
    },
    Transform::from_xyz(-4.0, 10.0, 6.0).looking_at(Vec3::ZERO, Vec3::Y),
));
```

Bevy's lighting uses physical units and a camera exposure calibrated to match
Blender's default, followed by a *tonemapping* curve that maps the high dynamic
range result to the screen (`TonyMcMapface` by default on 3D cameras). The
practical consequence for data visualization: lit colors on screen are not
exactly the colors you specified. For a categorical bar chart that is fine. When
color *is* the data (a colormap you want to match a legend), use `unlit`
materials, or set the camera's `Tonemapping` to `Linear`, which applies no tone
curve (2D cameras already use `Linear`; `Tonemapping::None` is a full pass-through
since 0.20).

The opposite need, a view that looks like the real place, builds on the same units:
Volume 3 lights a production hall with a physical sky and a sun placed by site and
date, area lights in lumens and an exposure chosen for the interior, keeps a flat
engineering view of the same world beside it, and renders still images with a path
tracer.

## Text labels

Charts need text, and Bevy offers three tools. Which one fits depends on whether
the label lives in the 2D world, the 3D world or on the screen.

### Text2d: text as a 2D world object

`Text2d` is text that lives in a 2D scene: it has a `Transform`, so it moves,
rotates and scales with the world, and the camera's projection applies to it.
Its companions are `TextFont` (font and size), `TextColor`, `TextLayout`
(justification) and `Anchor`, which says which point of the text block sits at
the transform's position. A tick label below an axis is anchored at its
`TOP_CENTER`; a label left of an axis at its `CENTER_RIGHT`:

```rust
commands.spawn((
    Text2d::new("40"),
    TextFont {
        font: FontSource::Handle(font.clone()),
        font_size: FontSize::Px(18.0),
        ..default()
    },
    Anchor::TOP_CENTER, // the text hangs below its position
    Transform::from_xyz(x, y - 10.0, 4.0),
));
```

Because `Text2d` is in world units, zooming the camera scales the text with the
data. That is right for labels that belong to the data, and wrong for UI chrome
such as a legend box that should stay readable at any zoom.

Bevy's built-in default font covers ASCII only: characters such as the degree
sign or Greek letters render as boxes. For anything else, load a font file as an
asset and pass it as `FontSource::Handle(...)`, as the scatter plot does.

### Labels for 3D points

`Text2d` belongs to the 2D pipeline; a `Camera3d` does not draw it. For labels on
3D data you have two good options:

- **UI text pinned to a 3D point.** Project the point to the screen with
  `Camera::world_to_viewport` every frame and move an absolutely positioned UI
  `Text` node there. The text stays crisp, constant in size, always faces the
  viewer and is never hidden behind geometry. This is how the bar chart labels
  its axes.
- **Text gizmos.** Chapter 19 introduces gizmos, which can draw simple stroke-font
  text directly in 3D space (`gizmos.text(...)`). That text has depth and
  perspective, which suits annotations attached to objects.

Here is the projection step. Note where it is scheduled: after transforms are
propagated and cameras updated (so positions and the projection are current), but
before the UI computes its layout (so the new positions take effect this frame):

```rust
.add_systems(
    PostUpdate,
    place_labels
        .after(TransformSystems::Propagate)
        .after(CameraUpdateSystems)
        .before(bevy::ui::UiSystems::Layout),
)
```

```rust
/// Projects each label's 3D anchor into the main camera's viewport and moves
/// the UI node there. Runs after transforms are propagated, before UI layout.
fn place_labels(
    camera: Single<(&Camera, &GlobalTransform), With<MainCamera>>,
    mut labels: Query<(&WorldLabel, &mut Node, &mut Visibility)>,
    followed: Query<&InheritedVisibility>,
) {
    let (camera, camera_transform) = *camera;
    for (label, mut node, mut visibility) in &mut labels {
        let owner_visible = label
            .follows
            .is_none_or(|owner| followed.get(owner).is_ok_and(|v| v.get()));
        match camera.world_to_viewport(camera_transform, label.anchor) {
            // Viewport coordinates are logical pixels, origin top-left: exactly
            // what absolute UI positioning expects.
            Ok(position) if owner_visible => {
                node.left = px(position.x - LABEL_WIDTH / 2.0);
                node.top = px(position.y - 8.0);
                visibility.set_if_neq(Visibility::Inherited);
            }
            // Behind the camera, outside the frustum, or owner hidden.
            _ => {
                visibility.set_if_neq(Visibility::Hidden);
            }
        }
    }
}
```

`world_to_viewport` returns a `Result` because a point may be behind the camera
or outside the near/far range; in that case the label is hidden. The returned
position is in logical pixels from the viewport's top-left corner, which is
exactly the coordinate system of absolutely positioned UI nodes. (The UI itself
is the topic of Chapter 21; here we only need `Node { position_type:
PositionType::Absolute, left, top, .. }`.)

## Putting it together: a 3D bar chart

The first example shows a year of monthly output for four production lines.
Run it with:

```sh
cargo run --example ch18_bar_chart_3d
```

![The 3D bar chart: four production lines over twelve months, lit by a directional light with shadows, labeled with UI text projected from 3D points; the inset is an isometric-style orthographic view rendered by a second camera.](../images/screens/ch18_bar_chart_3d.png)

The data is a plain constant table, and the layout constants express the chart
in world units, which you can read as meters: a bar of 1000 units is 4 m tall.

```rust
/// Units produced per month (Jan..Dec) by each production line.
#[rustfmt::skip]
const OUTPUT: [[f32; 12]; 4] = [
    [820., 860., 910., 880., 940., 990., 1020., 760., 980., 1050., 1080., 1010.],
    [640., 650., 700., 720., 710., 760.,  790., 800., 830.,  820.,  860.,  900.],
    [900., 870., 850., 820., 800., 780.,  750., 400., 760.,  790.,  810.,  830.],
    [300., 380., 450., 520., 600., 660.,  720., 780., 830.,  880.,  920.,  960.],
];
const LINE_NAMES: [&str; 4] = ["Line A", "Line B", "Line C", "Line D"];
const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];
/// One categorical color per line (Tableau 10 palette).
const LINE_COLORS: [Color; 4] = [
    Color::srgb(0.30, 0.47, 0.66),
    Color::srgb(0.96, 0.52, 0.09),
    Color::srgb(0.33, 0.64, 0.29),
    Color::srgb(0.89, 0.34, 0.34),
];

/// Chart geometry, in world units (think "meters").
const UNITS_PER_METER: f32 = 250.0; // a bar of 1000 units is 4 m tall
const MONTH_SPACING: f32 = 1.0; // along +X
const LINE_SPACING: f32 = 1.5; // along +Z
const BAR_WIDTH: f32 = 0.6;
const CHART_CENTER: Vec3 = Vec3::new(1.2, 1.4, 0.0);
```

`spawn_scene`, shown at the start of the chapter, creates the bars: one material
per line, one shared mesh, a parent per line. Then it adds a floor, a back wall
with grid lines and a light:

```rust
// The floor: a 2D plane primitive turned into a mesh (normal +Y).
let floor_size = Vec2::new(14.0, 7.8);
commands.spawn((
    Mesh3d(meshes.add(Plane3d::new(Vec3::Y, floor_size / 2.0))),
    MeshMaterial3d(materials.add(StandardMaterial {
        base_color: Color::srgb(0.17, 0.18, 0.21),
        perceptual_roughness: 0.95,
        ..default()
    })),
    Transform::from_xyz(0.3, 0.0, 0.0),
));

// A back wall with horizontal grid lines every 250 units. The lines are thin
// boxes placed slightly in front of the wall so the two never z-fight.
let back_z = line_z(0) - 1.0;
commands.spawn((
    Mesh3d(meshes.add(Cuboid::new(floor_size.x, 4.6, 0.05))),
    MeshMaterial3d(materials.add(StandardMaterial {
        base_color: Color::srgb(0.16, 0.17, 0.20),
        perceptual_roughness: 1.0,
        ..default()
    })),
    Transform::from_xyz(0.3, 2.3, back_z - 0.05),
));
let grid_mesh = meshes.add(Cuboid::new(floor_size.x, 0.02, 0.02));
let grid_material = materials.add(StandardMaterial {
    base_color: Color::srgb(0.45, 0.47, 0.52),
    unlit: true, // grid lines should not be shaded by the lights
    ..default()
});
for step in 1..=4 {
    let y = step as f32 * 250.0 / UNITS_PER_METER;
    commands.spawn((
        Mesh3d(grid_mesh.clone()),
        MeshMaterial3d(grid_material.clone()),
        Transform::from_xyz(0.3, y, back_z),
    ));
}
```

Three details deserve comment. The floor is a `Plane3d` primitive, a rectangle
with a normal, here +Y. The grid lines are thin boxes placed a centimeter or
two in front of the wall: two surfaces at exactly the same depth *z-fight*, flickering
between each other as rounding decides which one wins, so annotation geometry
should never be coplanar with what it annotates. And the grid lines are `unlit`,
so they keep their color regardless of where the light comes from.

The cameras and the inset viewport were shown in the camera section. The main
camera sways slowly around the chart (`sway_camera` recomputes its position from
the elapsed time and calls `look_at`), which demonstrates that the labels follow
the projection. Each label is a UI `Text` with a `WorldLabel` component holding
its 3D anchor point, and `place_labels` moves it every frame. Month names sit in
front of the first row of bars, tick values on the back wall, and the line names
at the right end of each row, in the line's color.

Try the keys 1 to 4. Hiding a line hides its bars through the hierarchy, and
its name label follows because `place_labels` checks the parent's
`InheritedVisibility`. Compare the two views while you do it. In the
perspective view, a bar in the back row looks shorter than an equally tall bar
in the front row, and bar tops cannot be read against the back wall's grid lines
because they are at different depths. In the orthographic inset, equal heights
look equal at any depth and parallel edges stay parallel, which is exactly why
engineering drawings use orthographic projections.

## Putting it together: a 2D scatter plot

The second example plots 240 vibration measurements against spindle temperature
for two machines, one with a new bearing and one with a worn one, and fits a
trend line to each. Run it with:

```sh
cargo run --example ch18_scatter_2d
```

![The 2D scatter plot: two clusters of samples with least-squares trend lines, tick labels and axis titles in Text2d, and the most extreme sample highlighted with a tooltip.](../images/screens/ch18_scatter_2d.png)

### Data space and world space

A chart has its own coordinates, here degrees Celsius and millimeters per second.
A small resource maps them to world coordinates, so that the rest of the code
never mixes the two:

```rust
/// Maps data coordinates (degrees C, mm/s) to world coordinates.
#[derive(Resource)]
struct PlotArea {
    /// World position of the lower-left corner of the plot.
    origin: Vec2,
    /// World size of the plot.
    size: Vec2,
    x_range: (f32, f32),
    y_range: (f32, f32),
}

impl PlotArea {
    fn to_world(&self, data: Vec2) -> Vec2 {
        let tx = (data.x - self.x_range.0) / (self.x_range.1 - self.x_range.0);
        let ty = (data.y - self.y_range.0) / (self.y_range.1 - self.y_range.0);
        self.origin + Vec2::new(tx, ty) * self.size
    }
}
```

The camera shows a virtual canvas of at least 1150 by 720 world units; the plot
area occupies 880 by 500 of them, leaving margins for labels:

```rust
fn spawn_camera(mut commands: Commands) {
    commands.spawn((
        Camera2d,
        // Whatever the window size, show at least 1150 x 720 world units:
        // the chart is laid out in this fixed "virtual canvas".
        Projection::Orthographic(OrthographicProjection {
            scaling_mode: ScalingMode::AutoMin {
                min_width: 1150.0,
                min_height: 720.0,
            },
            ..OrthographicProjection::default_2d()
        }),
    ));
}
```

### Lines from rectangles

The 2D pipeline draws triangles. A line with a thickness is therefore a thin
rectangle: we create a single 1 by 1 `Rectangle` mesh and use the `Transform` to
stretch, rotate and place it between two points. The rotation is about the Z
axis, by the angle of the segment:

```rust
/// A transform that stretches a 1x1 rectangle into a line segment from `a` to `b`.
fn segment(a: Vec2, b: Vec2, thickness: f32, z: f32) -> Transform {
    let delta = b - a;
    Transform {
        translation: ((a + b) / 2.0).extend(z),
        rotation: Quat::from_rotation_z(delta.to_angle()),
        scale: Vec3::new(delta.length(), thickness, 1.0),
    }
}
```

The grid, the axes and the two trend lines are all instances of that one mesh.
Chapter 19 offers a much more convenient tool for lines (gizmos), but it is worth
seeing once that 2D shapes are nothing but meshes plus transforms.

### Axes, ticks and titles

`spawn_axes` draws one grid line per tick and a `Text2d` label next to it. The
labels show `Anchor` at work, and the y-axis title is rotated a quarter turn
about Z, the same way the trend lines are rotated:

```rust
fn spawn_axes(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<ColorMaterial>>,
    plot: Res<PlotArea>,
    asset_server: Res<AssetServer>,
) {
    let unit_square = meshes.add(Rectangle::new(1.0, 1.0));
    let grid_color = materials.add(Color::srgb(0.20, 0.22, 0.26));
    let axis_color = materials.add(Color::srgb(0.65, 0.67, 0.72));
    let font = TextFont {
        font: FontSource::Handle(asset_server.load(FONT)),
        font_size: FontSize::Px(18.0),
        ..default()
    };
    let label_color = TextColor(Color::srgb(0.75, 0.77, 0.82));

    // Vertical grid lines and x tick labels every 10 degrees.
    for i in 0..=5 {
        let x = 30.0 + 10.0 * i as f32;
        let bottom = plot.to_world(Vec2::new(x, 0.0));
        let top = plot.to_world(Vec2::new(x, 6.0));
        commands.spawn((
            Mesh2d(unit_square.clone()),
            MeshMaterial2d(grid_color.clone()),
            segment(bottom, top, 1.5, Z_GRID),
        ));
        commands.spawn((
            Text2d::new(format!("{x:.0}")),
            font.clone(),
            label_color,
            Anchor::TOP_CENTER, // the text hangs below its position
            Transform::from_translation((bottom - Vec2::Y * 10.0).extend(Z_TEXT)),
        ));
    }
    // Horizontal grid lines and y tick labels every 1 mm/s.
    for i in 0..=6 {
        let y = i as f32;
        let left = plot.to_world(Vec2::new(30.0, y));
        let right = plot.to_world(Vec2::new(80.0, y));
        commands.spawn((
            Mesh2d(unit_square.clone()),
            MeshMaterial2d(grid_color.clone()),
            segment(left, right, 1.5, Z_GRID),
        ));
        commands.spawn((
            Text2d::new(format!("{y:.0}")),
            font.clone(),
            label_color,
            Anchor::CENTER_RIGHT, // the text ends at its position
            Transform::from_translation((left - Vec2::X * 12.0).extend(Z_TEXT)),
        ));
    }
    // The two axes on top of the grid.
    let corner = plot.origin;
    for end in [
        corner + Vec2::X * plot.size.x,
        corner + Vec2::Y * plot.size.y,
    ] {
        commands.spawn((
            Mesh2d(unit_square.clone()),
            MeshMaterial2d(axis_color.clone()),
            segment(corner, end, 2.5, Z_GRID + 0.5),
        ));
    }

    // Axis titles. The y title is rotated a quarter turn about Z.
    let title_font = font.clone().with_font_size(FontSize::Px(20.0));
    commands.spawn((
        Text2d::new("Spindle temperature (°C)"),
        title_font.clone(),
        label_color,
        Transform::from_translation(
            (plot.origin + Vec2::new(plot.size.x / 2.0, -55.0)).extend(Z_TEXT),
        ),
    ));
    commands.spawn((
        Text2d::new("Vibration RMS (mm/s)"),
        title_font.clone(),
        label_color,
        Transform::from_translation(
            (plot.origin + Vec2::new(-65.0, plot.size.y / 2.0)).extend(Z_TEXT),
        )
        .with_rotation(Quat::from_rotation_z(std::f32::consts::FRAC_PI_2)),
    ));
    commands.spawn((
        Text2d::new("Bearing wear shows up as vibration rising with temperature"),
        title_font.with_font_size(FontSize::Px(24.0)),
        TextColor(Color::WHITE),
        Transform::from_translation(
            (plot.origin + Vec2::new(plot.size.x / 2.0, plot.size.y + 45.0))
                .extend(Z_TEXT),
        ),
    ));
}
```

The z values (`Z_GRID`, `Z_TREND`, `Z_POINTS`, `Z_TEXT`) are the layering
discipline of 2D scenes: grid at the back, data in the middle, text on top.

### Samples and trend lines

The samples come from a seeded random generator (the data is synthetic but
reproducible). Each sample is an entity with a `Sample` component that keeps its
data coordinates, a shared circle mesh, and a shared semi-transparent material
per machine. Semi-transparency makes overlapping samples add up, so dense parts
of a cluster show as more saturated color:

```rust
fn spawn_samples(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<ColorMaterial>>,
    plot: Res<PlotArea>,
    asset_server: Res<AssetServer>,
) {
    let mut rng = ChaCha8Rng::seed_from_u64(7);
    let dot = meshes.add(Circle::new(5.0));
    let unit_square = meshes.add(Rectangle::new(1.0, 1.0));

    for (machine, (name, color)) in MACHINES.iter().enumerate() {
        // Semi-transparent dots make overlapping clusters readable.
        let dot_material = materials.add(ColorMaterial {
            color: color.with_alpha(0.75),
            alpha_mode: bevy::sprite_render::AlphaMode2d::Blend,
            ..default()
        });
        // Synthetic data: the worn bearing runs hotter and vibrates more per degree.
        let (t_mean, t_std, slope, offset) = match machine {
            0 => (47.0, 5.0, 0.035, 0.3),
            _ => (60.0, 6.0, 0.085, -1.6),
        };
        let mut points = Vec::new();
        for _ in 0..120 {
            let t = gaussian(&mut rng, t_mean, t_std);
            let v = (offset + slope * t + gaussian(&mut rng, 0.0, 0.25)).max(0.05);
            points.push(Vec2::new(t, v));
            commands.spawn((
                Sample {
                    machine,
                    data: Vec2::new(t, v),
                },
                Mesh2d(dot.clone()),
                MeshMaterial2d(dot_material.clone()),
                Transform::from_translation(
                    plot.to_world(Vec2::new(t, v)).extend(Z_POINTS),
                ),
            ));
        }

        // The fitted trend line, clipped to the data's temperature span.
        let (a, b) = fit_line(&points);
        let x0 = points.iter().map(|p| p.x).fold(f32::MAX, f32::min);
        let x1 = points.iter().map(|p| p.x).fold(f32::MIN, f32::max);
        let start = plot.to_world(Vec2::new(x0, a + b * x0));
        let end = plot.to_world(Vec2::new(x1, a + b * x1));
        commands.spawn((
            Mesh2d(unit_square.clone()),
            MeshMaterial2d(materials.add(*color)),
            segment(start, end, 3.0, Z_TREND),
        ));

        // Legend entry in the top-left corner of the plot.
        let legend =
            plot.origin + Vec2::new(25.0, plot.size.y - 25.0 - 30.0 * machine as f32);
        commands.spawn((
            Mesh2d(dot.clone()),
            MeshMaterial2d(materials.add(*color)),
            Transform::from_translation(legend.extend(Z_POINTS)),
        ));
        commands.spawn((
            Text2d::new(format!("{name}: {b:.3} mm/s per °C")),
            TextFont {
                font: FontSource::Handle(asset_server.load(FONT)),
                font_size: FontSize::Px(18.0),
                ..default()
            },
            Anchor::CENTER_LEFT,
            Transform::from_translation((legend + Vec2::X * 15.0).extend(Z_TEXT)),
        ));
    }

    // Highlight ring and tooltip, positioned by `inspect_nearest_sample`.
    commands.spawn((
        Highlight,
        Mesh2d(meshes.add(Annulus::new(8.0, 10.5))),
        MeshMaterial2d(materials.add(Color::WHITE)),
        Transform::from_xyz(0.0, 0.0, Z_HIGHLIGHT),
    ));
    commands.spawn((
        Tooltip,
        Text2d::default(),
        TextFont {
            font: FontSource::Handle(asset_server.load(FONT)),
            font_size: FontSize::Px(17.0),
            ..default()
        },
        Anchor::BOTTOM_LEFT,
        Transform::from_xyz(0.0, 0.0, Z_TEXT),
    ));
}
```

Keeping the data on the entity (`Sample`) and the presentation in standard
components (`Transform`, `Mesh2d`, `MeshMaterial2d`) is the ECS way of doing
model/view separation. A system that filters, recolors or animates samples
queries `Sample` and writes presentation components; nothing else needs to know.

### From the cursor back to the data

The inverse of `world_to_viewport` is `viewport_to_world_2d`: it turns a cursor
position (logical pixels, origin top-left, Y down) into world coordinates. With
it, finding the sample under the mouse is a nearest-neighbor search:

```rust
/// Finds the sample nearest to the cursor (or the most extreme one when the
/// cursor is outside the window) and moves the highlight and tooltip there.
fn inspect_nearest_sample(
    window: Single<&Window, With<PrimaryWindow>>,
    camera: Single<(&Camera, &GlobalTransform)>,
    samples: Query<(&Sample, &Transform), Without<Highlight>>,
    mut highlight: Single<&mut Transform, (With<Highlight>, Without<Tooltip>)>,
    mut tooltip: Single<
        (&mut Text2d, &mut Transform),
        (With<Tooltip>, Without<Sample>),
    >,
) {
    let (camera, camera_transform) = *camera;
    // Window (logical pixels, origin top-left) -> world (origin center, Y up).
    let cursor_world = window
        .cursor_position()
        .and_then(|cursor| camera.viewport_to_world_2d(camera_transform, cursor).ok());

    let nearest = match cursor_world {
        Some(cursor) => samples.iter().min_by(|(_, a), (_, b)| {
            let da = a.translation.truncate().distance_squared(cursor);
            let db = b.translation.truncate().distance_squared(cursor);
            da.total_cmp(&db)
        }),
        None => samples
            .iter()
            .max_by(|(a, _), (b, _)| a.data.y.total_cmp(&b.data.y)),
    };
    let Some((sample, sample_transform)) = nearest else {
        return;
    };

    let position = sample_transform.translation.truncate();
    highlight.translation = position.extend(Z_HIGHLIGHT);
    let (text, transform) = &mut *tooltip;
    text.0 = format!(
        "{}\n{:.1} °C, {:.2} mm/s",
        MACHINES[sample.machine].0, sample.data.x, sample.data.y
    );
    transform.translation = (position + Vec2::new(12.0, 10.0)).extend(Z_TEXT);
}
```

When the cursor is outside the window, as in the screenshot, the system
highlights the sample with the highest vibration instead. The tooltip is a
`Text2d` like the tick labels, so it lives in world space and is drawn above
the points because of its z value.

Finally, zooming is a change of the projection, not of the data:

```rust
/// Mouse wheel zoom: scale the orthographic projection (smaller = closer).
fn zoom(
    scroll: Res<AccumulatedMouseScroll>,
    mut projection: Single<&mut Projection, With<Camera2d>>,
) {
    if scroll.delta.y == 0.0 {
        return;
    }
    if let Projection::Orthographic(ortho) = &mut **projection {
        ortho.scale =
            (ortho.scale * (1.0 - 0.1 * scroll.delta.y.signum())).clamp(0.25, 2.0);
    }
}
```

Since the tick labels are `Text2d` in world space, they grow and shrink with the
zoom. Whether that is what you want is a design decision; the bar chart's UI
labels behave the other way.

## Common pitfalls

- **Nothing on screen.** Check, in this order: is there a camera; does the camera
  look at the objects (remember it looks along its -Z); are 3D objects lit (no
  light and no ambient means black on a dark background); is the mesh inside the
  near/far range; is `Visibility` or a parent's `Visibility` `Hidden`.
- **Reading `GlobalTransform` too early.** It is updated in `PostUpdate`. Systems
  in `Update` see last frame's value for entities whose `Transform` just changed.
- **Viewport in the wrong units.** `Viewport` uses physical pixels; cursor and UI
  positions are logical pixels. Multiply by `Window::scale_factor()` when
  converting.
- **UI on the wrong camera.** With several cameras, mark one with
  `IsDefaultUiCamera`.
- **Z-fighting.** Coplanar surfaces flicker. Offset annotations slightly, or use
  `StandardMaterial::depth_bias`.
- **One asset per entity.** Creating a new mesh or material for every entity
  prevents batching and multiplies GPU memory. Create once, clone the handle.
- **Non-ASCII text shows boxes.** The default font is ASCII-only; load a font
  file for anything else.
- **Colors look washed out in 3D.** Lighting and tonemapping transform your
  colors. Use `unlit` materials or adjust `Tonemapping` when color encodes data.

## Summary

- Rendering is driven by components: you describe the scene (meshes, materials,
  transforms, cameras, lights) and Bevy draws it every frame.
- A separate render world receives the data it needs through sync and
  extraction at the end of each frame; with pipelined rendering, frame *N* renders
  while frame *N + 1* simulates. Assets are re-extracted only when they change.
- Bevy is right-handed and Y-up; cameras look along -Z; screen coordinates start
  at the top-left with Y down.
- `Transform` is local and yours to write; `GlobalTransform` is computed in
  `PostUpdate` by propagating through the hierarchy.
- `Visibility` is your intent, `InheritedVisibility` the hierarchy's result,
  `ViewVisibility` the culling result.
- Cameras combine a `Camera` (order, viewport, clear color) with a `Projection`;
  orthographic projections use a `ScalingMode` to decide how much world they show.
- Shape primitives become meshes with `meshes.add(...)`; `StandardMaterial` and
  `ColorMaterial` color them; lights, including `GlobalAmbientLight`, make 3D
  surfaces visible.
- Use `Text2d` for labels in 2D worlds, and UI text positioned with
  `world_to_viewport` (or text gizmos) for labels on 3D data.

## Exercises

1. **Sorted bars.** Add a key that reorders the production lines by total yearly
   output (largest at the front). Animate the reordering by moving the parent
   entities' `Transform` over half a second.
   *Hint:* store a target Z per line and move `translation.z` toward it a
   fraction every frame; the bars and labels follow automatically.
2. **Highlight on hover.** In the bar chart, brighten the bar under the cursor
   and show its value.
   *Hint:* `Camera::viewport_to_world` gives a `Ray3d`; test it against each
   bar's box, or wait for Chapter 22, where `MeshPickingPlugin` does this for you.
3. **Top view.** Turn the inset camera into a top-down orthographic view showing
   the chart as a heat map (bar colors by value instead of by line).
   *Hint:* look along -Y with `looking_at(target, Vec3::NEG_Z)`, and create one
   `StandardMaterial` per value bucket.
4. **Live scatter.** Make the scatter plot append one new sample every 100 ms and
   despawn the oldest when there are more than 300, refitting the trend lines
   each time.
   *Hint:* use `on_timer` (Chapter 9) and keep the samples in spawn order in a
   `VecDeque<Entity>` resource.
5. **Screen-space legend.** Replace the scatter plot's `Text2d` legend with UI
   text in a fixed corner of the window, so it stays readable when zooming.
   *Hint:* UI nodes are positioned in logical pixels and ignore the camera's
   projection.
