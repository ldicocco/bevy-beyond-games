# Chapter 25 · Custom Shaders and GPU Compute

So far the GPU has been a black box behind `StandardMaterial`, `ColorMaterial`,
gizmos and the UI. You described *what* to draw and Bevy decided *how*. That
covers a lot, but sooner or later a visualization needs something the built-in
materials cannot express: a scalar field colored by a colormap that the user can
change without recomputing anything on the CPU, contour lines that stay one pixel
wide at any zoom level, a heat map of a million cells updated every frame. And a
simulation may outgrow the CPU: a grid of a few hundred thousand cells, updated
thousands of times per second, is a small job for a GPU and a big one for a CPU.

This chapter opens the box, just far enough. You do not need to become a graphics
programmer to write a useful shader; you need a correct mental model of how data
gets from your Rust structs into GPU memory, how the GPU runs your code on it,
and where Bevy lets you plug in. We build two examples: a material that maps a
scalar field to colors, and a reaction-diffusion simulation that runs entirely on
the GPU in a compute shader.

**In this chapter you will learn:**
- the GPU pipeline for non-graphics programmers: vertex, fragment and compute
  shaders, workgroups, bind groups, uniforms versus storage buffers and textures
- WESL, the shader language of Bevy 0.20, and how it extends WGSL with imports,
  conditional compilation and constants
- how to write a custom `Material2d` (and when to use `Material`,
  `ExtendedMaterial` or `ExtendedMaterial2d`), with `#[derive(AsBindGroup)]`
- how pipelines are specialized with shader defs, and how shader hot reloading
  behaves
- how render-world systems replaced render-graph nodes in 0.19, and how to
  write a compute pass with them
- ping-pong textures, workgroup dispatch and reading GPU results back to the CPU

## The GPU pipeline for non-graphics programmers

### A GPU program is a batch job

The most useful analogy for a programmer coming from the CPU side is a batch
system with a job queue. The CPU never calls the GPU like a function. It records
commands into a *command buffer* ("use this program, with this data, on this
many items, then copy this to that"), submits the buffer to a queue, and moves
on. The GPU works through the queue on its own schedule, typically a frame
behind. This is why Bevy has a render world that runs in parallel with your
systems (Chapter 18), why screenshots and readbacks arrive in callbacks
(Chapter 24), and why all data the GPU needs must already be in GPU memory when
the commands run.

The programs themselves are called *shaders*. A shader is a function that is
executed many times in parallel, once per item, with no shared mutable state
except what you explicitly put in GPU memory. If you have used `par_iter`
(Chapter 12) you already know the shape: write the body of a loop, and let the
hardware run thousands of iterations at once.

### Vertex, fragment and compute shaders

There are three kinds of shaders you will meet in Bevy:

- A **vertex shader** runs once per vertex of a mesh. Its main job is to compute
  where the vertex lands on the screen (its *clip-space position*) and to pass
  values, such as UV coordinates or normals, on to the next stage. Bevy's default
  mesh vertex shaders are almost always what you want; you rarely write one.
- The **rasterizer** is not programmable. It takes the triangles formed by the
  transformed vertices and determines which pixels each triangle covers. For each
  covered pixel it produces a *fragment* and interpolates the vertex shader's
  outputs across the triangle.
- A **fragment shader** runs once per fragment and returns its color. This is
  where visualization code lives: look up a data value, map it to a color, draw a
  contour line. A 1280 by 720 window has almost a million pixels, so the fragment
  shader runs about a million times per frame per full-screen layer.
- A **compute shader** is not part of drawing at all. It is a parallel `for`
  loop over a 1D, 2D or 3D grid of *invocations* that reads and writes buffers
  and textures. Simulations, image processing and reductions are compute work.

The first three form the *render pipeline*: vertex shader, rasterizer, fragment
shader, output texture. A compute shader forms a *compute pipeline* on its own.

### Workgroups and invocations

Compute invocations are organized in *workgroups*. The shader declares the size
of a workgroup, for example 8 by 8 invocations, and the CPU *dispatches* a grid
of workgroups, for example 48 by 48 of them for a 384 by 384 grid. Each
invocation learns its position from built-in inputs such as
`global_invocation_id` (its coordinates in the whole grid). Invocations of one
workgroup run on the same hardware unit and can share fast workgroup memory;
different workgroups are independent and run in any order.

Two consequences matter for simulations. First, there is no ordering between
invocations: a stencil update that reads neighbors must not read a buffer that
other invocations are writing in the same dispatch, which is why grid
simulations keep two copies of the state (we will "ping-pong" between them).
Second, the grid size is rounded up to whole workgroups, so the shader must
ignore invocations outside the data:

```wgsl
if id.x >= size.x || id.y >= size.y {
    return; // the last workgroups may stick out of the grid
}
```

Typical workgroup sizes are 64 or 256 invocations in total (8 by 8, 16 by 16).
Smaller groups waste hardware; larger ones may exceed device limits.

### Getting data in: bind groups

A shader cannot see your Rust variables. It sees *resources* that you bind to
numbered slots before a draw or dispatch. In WGSL, a declaration such as

```wgsl
@group(2) @binding(0) var<uniform> settings: ColormapSettings;
```

says "slot 0 of bind group 2 holds a uniform buffer whose contents look like this
struct". A **bind group** is a set of resources bound together, and a **bind
group layout** describes the shape of a set (which slot holds what kind of
resource). The layout is part of the pipeline; the bind group is the concrete set
of buffers and textures you plug in. Bevy reserves the first groups for its own
data (the view with the camera matrices, the mesh transforms) and gives
materials their own group: group 2 for 2D materials and group 3 for 3D
materials in 0.20.

The kinds of resources you will use:

| Resource | In WGSL | Use it for |
|---|---|---|
| uniform buffer | `var<uniform> x: T` | small, read-only parameters (ranges, colors, flags) |
| storage buffer | `var<storage, read> x: array<T>` | large arrays, any length, optionally writable |
| texture + sampler | `texture_2d<f32>`, `sampler` | images with filtering and wrap-around addressing |
| storage texture | `texture_storage_2d<F, A>` | textures that a compute shader writes (or reads) by index |

Uniform buffers are small (the guaranteed minimum limit is 64 KiB) and read
through a fast path, so they suit parameters. Storage buffers can be very large
and hold runtime-sized arrays, so they suit data. Textures add hardware filtering
and 2D/3D addressing; storage textures let compute shaders write images that
other passes then sample.

![Data flows from main-world assets into GPU buffers, which are collected in a bind group; the pipeline runs Bevy's vertex shader, the rasterizer and our fragment shader, which reads the bind group, into the render target.](../images/ch25-gpu-dataflow.svg)

### Pipelines and the pipeline cache

A *pipeline* is a compiled shader together with everything fixed about how it
runs: the bind group layouts, the vertex format, blending, the output format.
Creating one means compiling the shader for the specific GPU, which takes
milliseconds to seconds, so Bevy keeps them in a `PipelineCache` in the render
world. You *queue* a pipeline description and get an id back; the cache compiles
it (in a background task on most platforms) and you check each frame whether it
is ready. Until then, whatever uses it is skipped. You saw the effect in
Chapter 24: the first frames of an app may be incomplete.

## WGSL and WESL

### WGSL in five minutes

WGSL is the shading language of WebGPU, which Bevy uses through `wgpu`. It
reads like a small, strict Rust:

- Scalar types `f32`, `i32`, `u32`, `bool`; vectors `vec2<f32>` through
  `vec4<f32>` (with shorthand constructors such as `vec3(1.0)`); matrices
  `mat4x4<f32>`; fixed arrays `array<f32, 10>` and runtime-sized arrays
  `array<f32>` (only in storage buffers); structs.
- `let` is an immutable value, `var` a mutable variable, `const` a compile-time
  constant. There is no implicit conversion: `f32(i)`, `u32(x)` convert.
- Vector components are accessed as `.x .y .z .w` or `.r .g .b .a`, and can be
  swizzled: `v.xy`, `color.rgb`.
- Entry points are functions marked `@vertex`, `@fragment` or `@compute`;
  built-in values arrive through parameters such as
  `@builtin(global_invocation_id) id: vec3<u32>`.
- A rich library of math functions works component-wise on vectors: `mix`,
  `clamp`, `fract`, `select`, `distance`, `pow`, and, in fragment shaders only,
  the derivatives `dpdx`, `dpdy` and `fwidth`.

### What WESL adds

Plain WGSL has no way to split code into modules or to compile variants of a
shader. Bevy used to fill that gap with its own preprocessor, `naga_oil`. In 0.20
it switched to **WESL**, a community extension of WGSL that adds exactly these
features with a syntax designed for them. A `.wesl` file is WGSL plus:

- **Imports.** `import bevy_sprite_render::mesh2d::vertex_output::VertexOutput;`
  imports an item from an engine module, and `import super::colormaps::colormap;`
  imports from another file in the same assets folder (`super` is the folder of
  the current file). Imports end with a semicolon and come first in the file.
  Engine module paths follow the shader's location in its crate, so
  `bevy_pbr::render::forward_io` lives at `bevy_pbr/src/render/forward_io.wesl`.
- **Conditional compilation.** `@if(FLAG)`, `@elif` and `@else` attach to a whole
  declaration, a struct member, an import or a statement (including a block),
  and remove it when the flag is false. Flags come from *shader defs* that Rust
  code sets on the pipeline.
- **Constants from Rust.** Integer shader defs are available as
  `constants::NAME`. Bevy uses this for the material bind group:
  `@group(constants::MATERIAL_BIND_GROUP)`.

Plain `.wgsl` files still work, and Bevy passes them to `wgpu` unchanged. That
is the difference that matters in practice: a `.wgsl` file cannot import
anything, cannot use `@if`, and cannot read `constants::...`. A self-contained
compute shader can be plain WGSL; a material shader in practice needs WESL,
because it imports Bevy's vertex output struct and reads the material bind group
index.

> [!NOTE]
> **Changed in 0.20:** shaders are WESL; the `naga_oil` dialect is gone. Older
> code uses `#import bevy_pbr::forward_io::VertexOutput`, `#ifdef`/`#endif` and
> `@group(#{MATERIAL_BIND_GROUP})`. In 0.20 these become
> `import bevy_pbr::render::forward_io::VertexOutput;`, `@if(...)` and
> `@group(constants::MATERIAL_BIND_GROUP)`, and such files are renamed from
> `.wgsl` to `.wesl`. `#define_import_path` no longer exists: a shader is
> importable at its asset path (or, for embedded shaders, its crate path). GLSL
> support was removed. Some doc comments in the 0.20 sources still show the old
> `#{MATERIAL_BIND_GROUP}` syntax.

Both examples of this chapter share one WESL module, `assets/ch25/colormaps.wesl`.
Its colormap tables are WGSL constant arrays of sRGB samples:

```wgsl
// All tables have 11 slots; 10-sample maps repeat their last color.
alias ColorTable = array<vec3<f32>, 11>;

const VIRIDIS = ColorTable(
    vec3(0.267, 0.004, 0.329), vec3(0.282, 0.157, 0.471), vec3(0.243, 0.290, 0.537),
    vec3(0.192, 0.408, 0.557), vec3(0.149, 0.510, 0.557), vec3(0.122, 0.620, 0.537),
    vec3(0.208, 0.718, 0.475), vec3(0.427, 0.804, 0.349), vec3(0.706, 0.871, 0.173),
    vec3(0.992, 0.906, 0.145), vec3(0.992, 0.906, 0.145),
);

const INFERNO = ColorTable(
    vec3(0.000, 0.000, 0.016), vec3(0.106, 0.047, 0.259), vec3(0.294, 0.047, 0.420),
    vec3(0.471, 0.110, 0.427), vec3(0.647, 0.173, 0.376), vec3(0.812, 0.267, 0.275),
    vec3(0.929, 0.412, 0.145), vec3(0.984, 0.604, 0.024), vec3(0.969, 0.816, 0.235),
    vec3(0.988, 1.000, 0.643), vec3(0.988, 1.000, 0.643),
);
```

and the lookup interpolates between them and converts the result to linear RGB,
which is what a shader must output (the conversion to sRGB happens when the
color is written to an sRGB texture):

```wgsl
// Piecewise-linear interpolation between the first `count` entries of `table`.
fn sample_table(table: ColorTable, count: u32, t: f32) -> vec3<f32> {
    // A function-local copy can be indexed with a run-time index.
    var stops = table;
    let x = clamp(t, 0.0, 1.0) * f32(count - 1u);
    let i = min(u32(x), count - 2u);
    return mix(stops[i], stops[i + 1u], x - f32(i));
}

// Maps `t` in [0, 1] to linear RGB using colormap number `which`.
fn colormap(which: u32, t: f32) -> vec3<f32> {
    var srgb: vec3<f32>;
    switch which {
        case COLORMAP_INFERNO: { srgb = sample_table(INFERNO, 10u, t); }
        case COLORMAP_DIVERGING: { srgb = sample_table(DIVERGING, 11u, t); }
        case COLORMAP_GRAY: { srgb = vec3(clamp(t, 0.0, 1.0)); }
        default: { srgb = sample_table(VIRIDIS, 10u, t); }
    }
    return srgb_to_linear(srgb);
}
```

One detail of `sample_table`: it copies the table into a function-local
variable (`var stops = table;`) before indexing it with a run-time index.
Indexing a variable dynamically is always allowed in WGSL, while dynamic
indexing of array *values* was rejected by older versions of naga, the shader
translator behind wgpu, so the copy is the portable way. (`srgb_to_linear`, defined in
the same file, applies the standard sRGB transfer curve.) The material imports
`colormap` with `import super::colormaps::colormap;`, and so does the compute
shader later in this chapter.

## Materials: shaders that draw meshes

### The material traits

A *material* in Bevy is an asset that pairs shaders with the data they need. You
have used `StandardMaterial` and `ColorMaterial`; custom materials work the same
way, through a trait:

- `Material2d` (in `bevy::sprite_render`) for `Mesh2d` entities, used with
  `MeshMaterial2d<M>` and registered with `Material2dPlugin::<M>`.
- `Material` (in `bevy::pbr`) for `Mesh3d` entities, used with
  `MeshMaterial3d<M>` and registered with `MaterialPlugin::<M>`.

Both traits have default methods for everything; you override what you need.
For a 2D material that is usually `fragment_shader()` (return the asset path of
your shader), sometimes `alpha_mode()`, `depth_bias()` or `vertex_shader()`, and
`specialize()` when the pipeline needs adjusting. The 3D trait has more hooks
(prepass and deferred shaders, shadows, opaque render method), because 3D
materials take part in more rendering passes.

`Material2dPlugin::<M>` (or `MaterialPlugin::<M>`) is what makes a type usable:
it registers `M` as an asset, extracts changed materials to the render world,
converts each one into a bind group, specializes and caches the pipelines, and
queues every entity with a `MeshMaterial2d<M>` for drawing. All you supply is the
data and the shader.

### AsBindGroup: from struct fields to bindings

The bridge from a Rust struct to a bind group is `#[derive(AsBindGroup)]`. Field
attributes say which fields become bindings and of what kind:

| Attribute | Field type | Binding in the shader |
|---|---|---|
| `#[uniform(N)]` | anything `ShaderType`, e.g. `f32`, `Vec4`, `LinearRgba` | `var<uniform>` |
| `#[texture(N)]` | `Handle<Image>` or `Option<Handle<Image>>` | `texture_2d<f32>` (configurable) |
| `#[sampler(N)]` | the same image handle | `sampler` |
| `#[storage(N, read_only)]` | `Handle<ShaderBuffer>` | `var<storage, read>` |
| `#[storage_texture(N)]` | `Handle<Image>` | `texture_storage_2d<...>` |

`N` is the `@binding` number. Several fields with the same `#[uniform(N)]` are
packed into one uniform struct, in field order. `texture` takes arguments such as
`dimension = "3d"`, `sample_type = "u_int"` or `filterable = false`; a `None`
texture binds Bevy's fallback image (white). Fields without an attribute are
ignored by the bind group, but stay available to your code, which is how the
example passes a flag to `specialize`. A struct-level `#[bind_group_data(T)]`
names a type that is computed from the material and handed to `specialize` as
part of the pipeline key; `#[bindless]` opts into bindless resources, an
optimization for scenes with very many materials that we do not need here.

The uniform types must implement `ShaderType`, from the `encase` crate that Bevy
re-exports. It knows the WGSL memory layout rules: a `vec3<f32>` is aligned
to 16 bytes, structs are padded to their alignment, and so on.
Deriving `ShaderType` on your own struct handles this for you; your part is to
declare the WGSL struct with the same fields in the same order.

> [!NOTE]
> **Changed in 0.20:** `AsBindGroup::unprepared_bind_group` is now
> `build_bind_group`, writing into a reusable `BindGroupBuilder` (previously
> `UnpreparedBindGroup`). This only matters if you implement `AsBindGroup` by
> hand; the derive is unchanged. `ShaderBuffer::new` now takes a `Vec<T>` of
> plain-old-data elements, and the typed accessors `cast_slice` /
> `cast_slice_mut` are new.

### Extending instead of replacing

If you want a standard material with a twist (the full PBR lighting of
`StandardMaterial`, but with your own color logic), write a *material extension*
instead of a whole material. `ExtendedMaterial<B, E>` combines a base material
`B` with an extension `E: MaterialExtension`; the extension's bindings live in
the same bind group as the base's, so they must use binding numbers the base
does not (the official example starts at 100). The extension's fragment shader
calls the base material's functions, for example
`pbr_input_from_standard_material` and `apply_pbr_lighting`, and changes the
inputs or the output.

New in 0.20, the same exists for 2D: `ExtendedMaterial2d<B, E>` with
`E: MaterialExtension2d`, typically over `ColorMaterial`. The release notes show
the shape:

```rust
#[derive(AsBindGroup, Reflect, Clone)]
struct MyExtension {
    #[uniform(20)] // well above the base material's bindings
    important_binding: Vec4,
}

impl MaterialExtension2d for MyExtension {
    fn fragment_shader() -> Option<ShaderRef> {
        Some("shaders/my_extension.wesl".into()) // None keeps the base shader
    }
}

app.add_plugins(
    Material2dPlugin::<ExtendedMaterial2d<ColorMaterial, MyExtension>>::default(),
);
```

0.20 also introduced *sprite materials*: a `MaterialExtension2d` used through the
`SpriteMaterial<M>` component and `SpriteMaterialPlugin::<M>` customizes how a
`Sprite` is shaded (see the official `sprite_material` example). For our
colormap, which replaces the color logic completely, a plain `Material2d` is the
simplest choice.

## Putting it together: a colormap material

The first example, `code/examples/examples/ch25_colormap_material.rs`, computes a
wave-interference field on the CPU, two point sources on a 240 by 150 grid, and
shows it in two panels. Both panels read *the same* storage buffer through two
materials that differ only in a few bytes of uniforms: the left one uses the
diverging RdBu colormap over a symmetric range, the right one shows only the
crests with inferno, clipped to [0, 1.2], with twelve contour lines. Each panel
has a colorbar that uses the same material type with a tiny 0..1 ramp buffer.

![Two views of one storage buffer: the same interference field colored by two instances of the colormap material, with different colormaps, ranges and contour settings, and colorbars drawn by the same material.](../images/screens/ch25_colormap_material.png)

Why do the colormapping on the GPU at all, when Chapter 20 colored vertices on
the CPU? Because then the data and its presentation are decoupled. The CPU
uploads 36,000 floats per frame, and that is all; changing the colormap, the
range or the contours is a change of a few bytes of uniforms, with no
recomputation. Interpolation happens per pixel, on the data, before
colormapping, so the result stays faithful to the colormap at any zoom, and the
contour lines are computed per pixel, so they are always about one pixel wide.

### The data: a storage buffer

`ShaderBuffer` is Bevy's asset for storage buffers. The beginning of `setup`
creates two of them:

```rust
fn setup(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut buffers: ResMut<Assets<ShaderBuffer>>,
    mut materials: ResMut<Assets<ColormapMaterial>>,
) {
    commands.spawn(Camera2d);

    // One storage buffer for the field, shared by both panels.
    let cells = (GRID.x * GRID.y) as usize;
    let field = buffers.add(ShaderBuffer::from(vec![0.0f32; cells]));
    // A second, tiny buffer: a 0..1 ramp that the colorbars display.
    let ramp: Vec<f32> = (0..256).map(|i| i as f32 / 255.0).collect();
    let ramp = buffers.add(ShaderBuffer::from(ramp));
```

`ShaderBuffer::from(Vec<f32>)` takes the vector by value. In 0.20 a
`ShaderBuffer` keeps its bytes in an allocation aligned for the element type,
which is what makes the typed access below safe. Every frame, `update_field`
writes new values in place:

```rust
/// Two point sources emit circular waves; their separation drifts slowly.
/// Writing through `get_mut` marks the asset as changed, so Bevy re-uploads
/// the buffer (in place, with `write_buffer`) before the next frame is drawn.
fn update_field(
    time: Res<Time>,
    mut field: ResMut<Field>,
    mut buffers: ResMut<Assets<ShaderBuffer>>,
) {
    if !field.paused {
        field.time += time.delta_secs();
    }
    let t = field.time;
    let Some(mut buffer) = buffers.get_mut(&field.buffer) else {
        return;
    };
    let values = buffer
        .cast_slice_mut::<f32>()
        .expect("buffer holds f32 data");

    let separation = 2.5 + 1.0 * (0.3 * t).sin();
    let sources = [Vec2::new(-separation, -3.5), Vec2::new(separation, -3.5)];
    let (wave_number, angular_frequency) = (2.2, 3.0);
    for row in 0..GRID.y {
        for col in 0..GRID.x {
            // Row 0 is the top of the panel (UV v = 0), so y decreases with row.
            let p = Vec2::new(
                -8.0 + 16.0 * (col as f32 + 0.5) / GRID.x as f32,
                5.0 - 10.0 * (row as f32 + 0.5) / GRID.y as f32,
            );
            let value: f32 = sources
                .iter()
                .map(|s| {
                    let r = p.distance(*s);
                    (wave_number * r - angular_frequency * t).cos()
                        / (1.0 + 0.5 * r).sqrt()
                })
                .sum();
            values[(row * GRID.x + col) as usize] = value;
        }
    }
}
```

`cast_slice_mut::<f32>()` gives a typed view of the buffer's bytes. Because
`get_mut` returns a change-tracking guard (Chapter 20 used the same mechanism for
meshes), the asset is marked as modified, extracted and re-uploaded. In 0.20 the
upload is in place: if the buffer's size and usage are unchanged, the render
world writes the new bytes into the existing GPU buffer with `write_buffer`
instead of allocating a new one. The bind groups of the two materials keep
pointing at that buffer, so nothing else has to be rebuilt.

### The material

The material struct is the Rust half of the shader's interface:

```rust
/// Everything the fragment shader needs. `AsBindGroup` turns the annotated
/// fields into GPU bindings: binding 0 is a uniform buffer, binding 1 a
/// read-only storage buffer. The plain `bool` is not a binding: it selects a
/// pipeline variant (see `specialize`).
#[derive(Asset, TypePath, AsBindGroup, Clone)]
#[bind_group_data(ColormapMaterialKey)]
struct ColormapMaterial {
    #[uniform(0)]
    settings: ColormapSettings,
    #[storage(1, read_only)]
    field: Handle<ShaderBuffer>,
    contours: bool,
}

/// Uniform data; the layout must match the WESL struct `ColormapSettings`.
/// `ShaderType` (from the `encase` crate) handles GPU alignment rules.
#[derive(Clone, Copy, ShaderType)]
struct ColormapSettings {
    range_min: f32,
    range_max: f32,
    colormap: u32,
    contour_levels: f32,
    grid_size: UVec2,
}
```

`#[uniform(0)]` puts the `ColormapSettings` struct into a uniform buffer at
binding 0; `#[storage(1, read_only)]` binds the field buffer at binding 1. The
derive also implements the code that turns the asset into a GPU bind group when
it is first used or modified. Note that `ColormapSettings` derives `ShaderType`
and that `UVec2` maps to `vec2<u32>` in WGSL.

### The shader

Here is the whole fragment shader, `assets/ch25/colormap_material.wesl`:

```wgsl
// Fragment shader of `ColormapMaterial` (example ch25_colormap_material).
// It reads a scalar field from a storage buffer, interpolates it bilinearly,
// normalizes it with the range from the uniform and looks up a colormap.

// Engine module: the data the 2D mesh vertex shader passes to us.
import bevy_sprite_render::mesh2d::vertex_output::VertexOutput;
// Our own module, next to this file in the assets folder.
import super::colormaps::colormap;

// Must match `ColormapSettings` in Rust, field by field.
struct ColormapSettings {
    range_min: f32,
    range_max: f32,
    colormap: u32,
    contour_levels: f32,
    grid_size: vec2<u32>,
}

// Bevy sets the material bind group index; WESL exposes it as a constant.
@group(constants::MATERIAL_BIND_GROUP) @binding(0)
var<uniform> settings: ColormapSettings;
@group(constants::MATERIAL_BIND_GROUP) @binding(1)
var<storage, read> field: array<f32>;

fn value_at(cell: vec2<u32>) -> f32 {
    return field[cell.y * settings.grid_size.x + cell.x];
}

// Interpolate the *data*, then color it: the result is a smooth field that
// stays faithful to the colormap, whatever the zoom level.
fn sample_field(uv: vec2<f32>) -> f32 {
    let size = vec2<f32>(settings.grid_size);
    let p = clamp(uv * size - 0.5, vec2(0.0), size - 1.0);
    let c0 = vec2<u32>(floor(p));
    let c1 = min(c0 + 1u, settings.grid_size - 1u);
    let f = p - floor(p);
    let top = mix(value_at(c0), value_at(vec2(c1.x, c0.y)), f.x);
    let bottom = mix(value_at(vec2(c0.x, c1.y)), value_at(c1), f.x);
    return mix(top, bottom, f.y);
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let value = sample_field(in.uv);
    let t = (value - settings.range_min) / (settings.range_max - settings.range_min);
    var rgb = colormap(settings.colormap, t);

    // Compiled in only for materials whose pipeline was specialized with the
    // CONTOURS shader def (see `ColormapMaterial::specialize`).
    @if(CONTOURS) {
        // Distance to the nearest contour, measured in pixels thanks to fwidth
        // (how much `level` changes from one pixel to the next).
        let level = t * settings.contour_levels;
        let pixels = abs(fract(level + 0.5) - 0.5) / max(fwidth(level), 1e-5);
        let line = 1.0 - clamp(pixels - 0.5, 0.0, 1.0);
        // No lines where the value is clipped to the ends of the range.
        let inside = t > 0.0 && t < 1.0;
        rgb = mix(rgb, vec3(0.0), select(0.0, 0.65 * line, inside));
    }

    return vec4(rgb, 1.0);
}
```

Reading it from top to bottom:

- The two imports bring in Bevy's `VertexOutput` for 2D meshes (the fragment
  receives the interpolated UV coordinates of the rectangle, from (0, 0) at the
  top-left to (1, 1) at the bottom-right) and our shared `colormap` function.
- The struct mirrors the Rust `ColormapSettings`. The bindings use the material
  group from `constants::MATERIAL_BIND_GROUP` and the binding numbers from the
  `AsBindGroup` attributes.
- `sample_field` turns the UV into continuous grid coordinates and interpolates
  the four surrounding values bilinearly. Interpolating the *values* and then
  coloring gives smooth, correct gradients; interpolating *colors* would mix,
  say, blue and red into purple where the data never had a purple value.
- `fragment` normalizes the value into `t` between 0 and 1 with the range from
  the uniform and looks up the colormap.
- The contour block is the visualization trick of the example. `level` grows by
  one at each contour value; `fract(level + 0.5) - 0.5` is the signed distance to
  the nearest integer level, in units of levels. `fwidth(level)` is how much
  `level` changes from one pixel to the next, so dividing by it converts the
  distance into *pixels*. The result is a line about one pixel wide everywhere, as
  thin where the field is steep as where it is flat, which no texture-based
  approach gives you. Derivatives such as `fwidth` are computed by neighboring
  fragments together, so they must be evaluated in uniform control flow, which is
  why the code computes the line unconditionally and selects with `select`.

### Specialization: compiling variants

The contour block is wrapped in `@if(CONTOURS)`. Materials without contours get
a pipeline in which those lines do not exist at all. The flag is set from Rust,
through the material's pipeline *key*:

```rust
/// The part of the material that decides *which pipeline* is used. Materials
/// with equal keys share a compiled pipeline.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct ColormapMaterialKey {
    contours: bool,
}

impl From<&ColormapMaterial> for ColormapMaterialKey {
    fn from(material: &ColormapMaterial) -> Self {
        Self {
            contours: material.contours,
        }
    }
}

impl Material2d for ColormapMaterial {
    fn fragment_shader() -> ShaderRef {
        SHADER_PATH.into()
    }

    fn specialize(
        _pipeline: &Material2dPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _layout: &MeshVertexBufferLayoutRef,
        key: Material2dKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        if key.bind_group_data.contours {
            // Becomes a WESL feature flag: enables `@if(CONTOURS)` code.
            let fragment = descriptor.fragment.as_mut().expect("has a fragment stage");
            fragment.shader_defs.push("CONTOURS".into());
        }
        Ok(())
    }
}
```

Here is the chain of events. `#[bind_group_data(ColormapMaterialKey)]` makes
Bevy compute a key from each material with the `From` implementation. When an
entity is drawn, Bevy looks up a pipeline for the combination of mesh layout and
material key; if there is none yet, it calls `specialize` with a copy of the
default pipeline descriptor, which adds the `CONTOURS` shader def to the fragment
stage, and the pipeline cache compiles the WESL file with that flag. A boolean
shader def becomes a WESL feature flag; an integer one would also become a
`constants::` value.

Specialization versus uniforms is a trade-off you will meet again and again.
A uniform can change every frame for free but the code must handle all cases at
run time. A shader def produces separate, leaner programs, but each distinct key
is a separate pipeline to compile and switching costs a pipeline change. Use
defs for structural choices that change rarely (with or without contours, a
different algorithm), uniforms for values (ranges, colors, counts). In the
example, pressing `K` flips `contours` on the right panel: the first time, a new
pipeline is compiled; after that, both variants are cached.

### Keeping the views in sync

Each panel entity carries a `ColormapView` component with its settings and the
handles of its panel and colorbar materials. Keyboard input changes the view; a
system copies changed views into the materials and labels:

```rust
/// Pushes a changed `ColormapView` into its two materials and its labels.
/// Mutating a material asset rebuilds its bind group (and, if the key
/// changed, selects another pipeline variant).
fn sync_views(
    views: Query<&ColormapView, Changed<ColormapView>>,
    mut materials: ResMut<Assets<ColormapMaterial>>,
    mut texts: Query<&mut Text2d>,
) {
    for view in &views {
        let contours = view.contour_levels > 0.0;
        if let Some(mut panel) = materials.get_mut(&view.panel_material) {
            panel.settings.colormap = view.colormap;
            panel.settings.range_min = view.range.0;
            panel.settings.range_max = view.range.1;
            panel.settings.contour_levels = view.contour_levels;
            panel.contours = contours;
        }
        if let Some(mut bar) = materials.get_mut(&view.colorbar_material) {
            bar.settings.colormap = view.colormap;
            bar.settings.contour_levels = view.contour_levels;
            bar.contours = contours;
        }
        let name = COLORMAP_NAMES[view.colormap as usize];
        let title = if contours {
            format!("{name}, {} contour levels", view.contour_levels)
        } else {
            name.to_string()
        };
        for (entity, text) in [
            (view.title, title),
            (view.min_label, format!("{:.1}", view.range.0)),
            (view.max_label, format!("{:.1}", view.range.1)),
        ] {
            if let Ok(mut label) = texts.get_mut(entity) {
                label.0 = text;
            }
        }
    }
}
```

This is the ECS-friendly pattern for materials: keep the "intent" in a component
and let one system push it into assets when it changes, rather than mutating
materials from many places. `Changed<ColormapView>` makes the system free in
frames without input.

### Hot reloading shaders

The course enables Bevy's `file_watcher` feature (through `dev`), so the asset
server watches the `assets` folder. Shaders are assets: save a modified
`colormap_material.wesl` while the example runs and the change appears within a
fraction of a second. To verify this, the contour color in the shader was
changed from black to white while the app was running; the log showed

```text
INFO bevy_asset::server: Reloaded ch25/colormap_material.wesl
```

and the contour lines turned white without restarting. The edit loop for shader
work is therefore: keep the app running, edit, save, look.

What happens if you save a broken shader? Removing a semicolon while the app ran
produced an error in the log, with the WESL compiler's diagnostic:

```text
ERROR bevy_render::render_resource::pipeline_cache: failed to process shader error:
error: chars 2519..2520: unexpected token `}`, expected `"&", "&&", "/", ...`
```

The app kept running, and the meshes using the material simply disappeared,
because their pipeline could not be built. Saving the fixed file brought them
back. Rust-side changes, of course, still need a rebuild.

## Compute shaders in the render world

A material plugs into machinery Bevy already has. A compute simulation needs
machinery of its own: pipelines to create, bind groups to build every frame and
a pass to record. All of this happens in the render world, through ordinary
systems in its schedules.

### Systems instead of render graph nodes

Before 0.19, custom GPU work was added as a *node* of a render graph: a struct
implementing `render_graph::Node` with `update` and `run` methods, inserted with
`add_node` and ordered with `add_node_edge`. You will still find this in older
code:

```rust
// Bevy 0.18 and earlier: no longer compiles
render_graph.add_node(MyComputeLabel, MyComputeNode::default());
render_graph.add_node_edge(MyComputeLabel, bevy::render::graph::CameraDriverLabel);
```

> [!NOTE]
> **Changed in 0.19:** the render graph of nodes and edges was replaced by
> schedules and systems. A render-world system that records GPU commands runs in
> the `RenderGraph` schedule, takes a `RenderContext` system parameter to get a
> command encoder, and is ordered with the usual `before`/`after`.

In 0.20 the render world offers these places for your systems:

- `RenderStartup` runs once per GPU device (and again if the device is lost and
  recreated). Create pipelines and other long-lived GPU resources here.
- `ExtractSchedule` runs at the end of every main frame and copies data from the
  main world (Chapter 18). For resources, `ExtractResourcePlugin` does it for you.
- `Render` is the per-frame schedule with the ordered `RenderSystems` sets.
  Bind groups belong in `RenderSystems::PrepareBindGroups`, after textures and
  buffers have been uploaded in `PrepareAssets`.
- `RenderGraph` is run by `render_system` inside `RenderSystems::Render`. It
  contains `camera_driver`, which runs each camera's `Core2d` or `Core3d`
  schedule. GPU work you want *before* the cameras draw goes `.before(camera_driver)`.

![Where the reaction-diffusion systems run: pipelines are created in RenderStartup, inputs are extracted every frame, bind groups are prepared in PrepareBindGroups, and the compute pass runs in the RenderGraph schedule before the camera driver draws the sprite.](../images/ch25-render-schedules.svg)

### Extracting the inputs

The second example, `code/examples/examples/ch25_gpu_reaction_diffusion/`, is
split into `main.rs` (main world: textures, display, input, statistics) and
`compute.rs` (render world). The main world owns three resources that the render
world needs:

```rust
/// The three GPU textures. Extracted (cloned) into the render world, where the
/// handles are used to look up the actual `GpuImage`s.
#[derive(Resource, Clone, ExtractResource)]
#[extract_app(RenderApp)]
struct SimulationImages {
    state_a: Handle<Image>,
    state_b: Handle<Image>,
    display: Handle<Image>,
}

/// Model parameters, uploaded as a uniform buffer. Field order and types must
/// match `SimulationParams` in `gray_scott.wesl`.
#[derive(Resource, Clone, ExtractResource, ShaderType)]
#[extract_app(RenderApp)]
struct SimulationParams {
    feed: f32,
    kill: f32,
    diffusion_a: f32,
    diffusion_b: f32,
    dt: f32,
    seed: u32,
    colormap: u32,
}

/// Settings that only the CPU side of the render world needs.
#[derive(Resource, Clone, ExtractResource)]
#[extract_app(RenderApp)]
struct SimulationControl {
    steps_per_frame: u32,
    preset: usize,
}

/// Total simulation steps, counted by the render world and read by the main
/// world. For a single number, a shared atomic is the simplest channel.
#[derive(Resource, Clone, Default)]
struct StepCounter(Arc<AtomicU32>);
```

`#[derive(ExtractResource)]` with `#[extract_app(RenderApp)]` (the attribute is
new in 0.20, because extraction became generic over the target sub-app) lets
`ExtractResourcePlugin::<T>` clone the resource into the render world whenever it
changed in the main world. `SimulationParams` also derives `ShaderType`, because
the render world uploads it unchanged as a uniform buffer. `StepCounter` is not
extracted at all: both worlds hold a clone of the same `Arc<AtomicU32>`, which
the render world increments and the main world reads. For a single number that
is the simplest channel between the worlds; for anything bigger, use extraction
in one direction and `Readback` or a channel in the other.

The textures are created in the main world, like any image:

```rust
fn setup(mut commands: Commands, mut images: ResMut<Assets<Image>>) {
    // Simulation state: R = chemical A, G = chemical B. GPU-only.
    let mut state =
        Image::new_target_texture(GRID.x, GRID.y, TextureFormat::Rgba32Float, None);
    state.asset_usage = RenderAssetUsages::RENDER_WORLD;
    // Used by the compute shader, copied back to the CPU, and filled with the
    // initial (zeroed) data.
    state.texture_descriptor.usage = TextureUsages::STORAGE_BINDING
        | TextureUsages::COPY_SRC
        | TextureUsages::COPY_DST;
    let state_a = images.add(state.clone());
    let state_b = images.add(state);

    // Display texture: written by the compute shader, sampled by the sprite.
    let mut display =
        Image::new_target_texture(GRID.x, GRID.y, TextureFormat::Rgba16Float, None);
    display.asset_usage = RenderAssetUsages::RENDER_WORLD;
    display.texture_descriptor.usage = TextureUsages::STORAGE_BINDING
        | TextureUsages::TEXTURE_BINDING
        | TextureUsages::COPY_DST;
    let display = images.add(display);

    commands.spawn(Camera2d);
    commands.spawn((
        Sprite {
            image: display.clone(),
            custom_size: Some(GRID.as_vec2() * DISPLAY_SCALE),
            ..default()
        },
        Transform::from_xyz(-280.0, 0.0, 0.0),
    ));
    commands.insert_resource(SimulationImages {
        state_a,
        state_b,
        display,
    });
```

The usage flags are the contract with the GPU: the two state textures are used
as storage textures by the compute shader (`STORAGE_BINDING`), copied back to the
CPU for statistics (`COPY_SRC`) and receive the initial zeroed data
(`COPY_DST`). The display texture is written by the compute shader and sampled
by the sprite (`TEXTURE_BINDING`). `rgba32float` gives the simulation full
`f32` precision; the display texture uses `rgba16float`, which is enough for
colors and can be both written as a storage texture and filtered when sampled.

### The plugin

The plugin wires the systems into both worlds:

```rust
pub struct GrayScottComputePlugin;

impl Plugin for GrayScottComputePlugin {
    fn build(&self, app: &mut App) {
        let steps = StepCounter::default();
        app.insert_resource(steps.clone()).add_plugins((
            ExtractResourcePlugin::<SimulationImages>::default(),
            ExtractResourcePlugin::<SimulationParams>::default(),
            ExtractResourcePlugin::<SimulationControl>::default(),
        ));

        let Some(render_app) = app.get_sub_app_mut(RenderApp) else {
            return; // no renderer (for example in a headless test)
        };
        render_app
            .insert_resource(steps)
            .init_resource::<SimulationState>()
            // Once per GPU device: create the pipelines.
            .add_systems(RenderStartup, init_pipelines)
            // Every frame, after textures are uploaded: (re)build bind groups.
            .add_systems(
                Render,
                prepare_bind_groups.in_set(RenderSystems::PrepareBindGroups),
            )
            // Every frame, while the GPU commands are recorded: our compute
            // pass, before the cameras draw (and sample the display texture).
            .add_systems(RenderGraph, run_simulation.before(camera_driver));
    }
}
```

`app.get_sub_app_mut(RenderApp)` returns `None` when there is no renderer, for
example in a test with `MinimalPlugins`, so the plugin degrades gracefully.

### Pipelines

```rust
fn init_pipelines(
    mut commands: Commands,
    asset_server: Res<AssetServer>,
    pipeline_cache: Res<PipelineCache>,
) {
    // The shape of bind group 0, in the order of the @binding numbers.
    let layout = BindGroupLayoutDescriptor::new(
        "gray_scott_layout",
        &BindGroupLayoutEntries::sequential(
            ShaderStages::COMPUTE,
            (
                texture_storage_2d(
                    TextureFormat::Rgba32Float,
                    StorageTextureAccess::ReadOnly,
                ),
                texture_storage_2d(
                    TextureFormat::Rgba32Float,
                    StorageTextureAccess::WriteOnly,
                ),
                uniform_buffer::<SimulationParams>(false),
                texture_storage_2d(
                    TextureFormat::Rgba16Float,
                    StorageTextureAccess::WriteOnly,
                ),
            ),
        ),
    );
    let shader = asset_server.load(SHADER_PATH);
    // One pipeline per entry point. The shader def becomes the WESL constant
    // `constants::WORKGROUP_SIZE`, so Rust and WESL cannot disagree on it.
    let queue = |entry_point: &'static str| {
        pipeline_cache.queue_compute_pipeline(ComputePipelineDescriptor {
            label: Some(format!("gray_scott_{entry_point}").into()),
            layout: vec![layout.clone()],
            shader: shader.clone(),
            shader_defs: vec![ShaderDefVal::UInt(
                "WORKGROUP_SIZE".into(),
                WORKGROUP_SIZE,
            )],
            entry_point: Some(entry_point.into()),
            ..default()
        })
    };
    let pipelines = SimulationPipelines {
        init: queue("init"),
        simulate: queue("simulate"),
        colorize: queue("colorize"),
        layout,
    };
    commands.insert_resource(pipelines);
}
```

The bind group layout lists the four bindings in `@binding` order:
`BindGroupLayoutEntries::sequential` numbers them 0, 1, 2, 3. Storage textures
must state their format and access mode exactly as the shader declares them.
`queue_compute_pipeline` returns a `CachedComputePipelineId`; the three pipelines
share the shader file and differ in their `entry_point`. The shader def
`WORKGROUP_SIZE` reaches the WESL file as `constants::WORKGROUP_SIZE`, so the
workgroup size is defined once, in Rust, and used both for the dispatch
arithmetic and in `@workgroup_size(...)`.

### Bind groups for ping-pong

The simulation reads the old state and writes the new one. Since invocations run
in no particular order, they cannot update a single texture in place: a cell
could read a neighbor that was already overwritten. So there are two state
textures, A and B, and two bind groups, one that reads A and writes B and one
that does the opposite. Alternating between them advances the simulation one
step per dispatch.

![Ping-pong between two state textures: even steps read A and write B, odd steps read B and write A; after an even number of steps the newest state is in A, which the colorize pass maps into the display texture and the readback copies to the CPU.](../images/ch25-ping-pong.svg)

```rust
fn prepare_bind_groups(
    mut commands: Commands,
    cached: CachedPipelines,
    gpu_images: Res<RenderAssets<GpuImage>>,
    images: Res<SimulationImages>,
    params: Res<SimulationParams>,
    render_device: Res<RenderDevice>,
    queue: Res<RenderQueue>,
) {
    let CachedPipelines {
        pipelines,
        pipeline_cache,
    } = cached;
    let (Some(a), Some(b), Some(display)) = (
        gpu_images.get(&images.state_a),
        gpu_images.get(&images.state_b),
        gpu_images.get(&images.display),
    ) else {
        return; // textures not uploaded yet
    };
    // Copy the extracted parameters into a GPU uniform buffer.
    let mut uniform = UniformBuffer::from(params.clone());
    uniform.write_buffer(&render_device, &queue);

    let layout = pipeline_cache.get_bind_group_layout(&pipelines.layout);
    let bind_group = |input: &GpuImage, output: &GpuImage| {
        render_device.create_bind_group(
            "gray_scott_bind_group",
            &layout,
            &BindGroupEntries::sequential((
                &input.texture_view,
                &output.texture_view,
                &uniform,
                &display.texture_view,
            )),
        )
    };
    commands
        .insert_resource(SimulationBindGroups([bind_group(a, b), bind_group(b, a)]));
}
```

The system looks up the `GpuImage`s (the render-world versions of the image
assets) for the three handles, writes the extracted parameters into a fresh
`UniformBuffer`, and creates the two bind groups with
`BindGroupEntries::sequential`. Creating two bind groups and a small buffer every
frame is cheap; a production version could keep them and rebuild only when the
parameters change. `CachedPipelines` is a custom `SystemParam` that pairs our
`SimulationPipelines` with the `PipelineCache`; the dispatching system takes it too.

### Dispatching

```rust
fn run_simulation(
    mut render_context: RenderContext,
    cached: CachedPipelines,
    bind_groups: Option<Res<SimulationBindGroups>>,
    params: Res<SimulationParams>,
    control: Res<SimulationControl>,
    steps: Res<StepCounter>,
    mut state: ResMut<SimulationState>,
) {
    let CachedPipelines {
        pipelines,
        pipeline_cache,
    } = cached;
    let Some(bind_groups) = bind_groups else {
        return;
    };
    // Pipelines compile in the background; skip frames until all are ready.
    let (Some(init), Some(simulate), Some(colorize)) = (
        pipeline_cache.get_compute_pipeline(pipelines.init),
        pipeline_cache.get_compute_pipeline(pipelines.simulate),
        pipeline_cache.get_compute_pipeline(pipelines.colorize),
    ) else {
        return;
    };
    // Enough 8x8 workgroups to cover the grid (the shader ignores the excess).
    let groups = (GRID + WORKGROUP_SIZE - 1) / WORKGROUP_SIZE;

    let mut pass =
        render_context
            .command_encoder()
            .begin_compute_pass(&ComputePassDescriptor {
                label: Some("gray_scott"),
                ..default()
            });

    if state.initialized_seed != Some(params.seed) {
        // Bind group 1 writes into texture A.
        pass.set_pipeline(init);
        pass.set_bind_group(0, &bind_groups.0[1], &[]);
        pass.dispatch_workgroups(groups.x, groups.y, 1);
        state.initialized_seed = Some(params.seed);
        steps.0.store(0, Ordering::Relaxed);
    }

    // Ping-pong: A -> B, B -> A, ... Each dispatch sees the previous one's output.
    pass.set_pipeline(simulate);
    for step in 0..control.steps_per_frame {
        pass.set_bind_group(0, &bind_groups.0[(step % 2) as usize], &[]);
        pass.dispatch_workgroups(groups.x, groups.y, 1);
    }
    steps
        .0
        .fetch_add(control.steps_per_frame, Ordering::Relaxed);

    // After an even number of steps the newest state is in A (input of group 0).
    pass.set_pipeline(colorize);
    pass.set_bind_group(0, &bind_groups.0[0], &[]);
    pass.dispatch_workgroups(groups.x, groups.y, 1);
}
```

`RenderContext::command_encoder()` hands out a command encoder. When the system
finishes, Bevy collects what it recorded and submits it to the GPU queue together
with the cameras' commands, in system order, so our pass runs before the sprite
is drawn. One compute pass holds all the work of the frame:
the initialization (only when the seed changed), sixteen simulation steps and the
colorize pass. Within a pass, each dispatch sees the results of the previous
one; wgpu inserts the necessary synchronization between dispatches, because it
knows from the bind groups which textures each dispatch reads and writes. The
number of workgroups is the grid size divided by the workgroup size, rounded up.

## Putting it together: Gray-Scott reaction-diffusion

### The model

The Gray-Scott model describes two chemicals, A and B, on a grid. B consumes A to
reproduce ($A + 2B \to 3B$), A is fed in at rate $F$, B is removed at rate
$k + F$, and both diffuse, A twice as fast as B:

$$\frac{\partial A}{\partial t} = D_A \nabla^2 A - A B^2 + F (1 - A), \qquad
\frac{\partial B}{\partial t} = D_B \nabla^2 B + A B^2 - (k + F) B$$

Depending on $F$ and $k$ the system forms spots, stripes, labyrinths or
self-replicating spots. It is a classic test bed for pattern formation and a good
GPU workload: each cell needs only its eight neighbors.

### The shader

The compute shader `assets/ch25/gray_scott.wesl` starts with the import, the
parameter struct and the bindings:

```wgsl
import super::colormaps::colormap;

// Must match `SimulationParams` in Rust.
struct SimulationParams {
    feed: f32,
    kill: f32,
    diffusion_a: f32,
    diffusion_b: f32,
    dt: f32,
    seed: u32,
    colormap: u32,
}

@group(0) @binding(0) var input: texture_storage_2d<rgba32float, read>;
@group(0) @binding(1) var output: texture_storage_2d<rgba32float, write>;
@group(0) @binding(2) var<uniform> params: SimulationParams;
@group(0) @binding(3) var display: texture_storage_2d<rgba16float, write>;

// `WORKGROUP_SIZE` comes from Rust as a shader def (see `init_pipelines`).
const WG: u32 = constants::WORKGROUP_SIZE;
```

The simulation step is a direct transcription of the equations with an explicit
Euler step, a 3 by 3 Laplacian stencil and periodic boundaries:

```wgsl
// Reads a cell with periodic (wrap-around) boundaries.
fn cell(p: vec2<i32>, size: vec2<i32>) -> vec2<f32> {
    return textureLoad(input, (p + size) % size).rg;
}

@compute @workgroup_size(WG, WG, 1)
fn simulate(@builtin(global_invocation_id) id: vec3<u32>) {
    let size = vec2<i32>(textureDimensions(input));
    let p = vec2<i32>(id.xy);
    if p.x >= size.x || p.y >= size.y {
        return;
    }
    let here = cell(p, size);
    // 3x3 Laplacian: weight 0.2 for edge neighbors, 0.05 for corners.
    let laplacian = 0.2 * (cell(p + vec2(1, 0), size) + cell(p - vec2(1, 0), size)
                         + cell(p + vec2(0, 1), size) + cell(p - vec2(0, 1), size))
                  + 0.05 * (cell(p + vec2(1, 1), size) + cell(p + vec2(-1, 1), size)
                          + cell(p + vec2(1, -1), size) + cell(p + vec2(-1, -1), size))
                  - here;
    let a = here.r;
    let b = here.g;
    let reaction = a * b * b;
    // dA/dt and dB/dt of the Gray-Scott model.
    let da = params.diffusion_a * laplacian.r - reaction + params.feed * (1.0 - a);
    let db = params.diffusion_b * laplacian.g + reaction
           - (params.kill + params.feed) * b;
    let next = clamp(here + params.dt * vec2(da, db), vec2(0.0), vec2(1.0));
    textureStore(output, p, vec4(next, 0.0, 1.0));
}
```

and the colorize pass maps $B$ through the shared colormap into the display
texture:

```wgsl
// Maps the concentration of B to a color in the display texture.
@compute @workgroup_size(WG, WG, 1)
fn colorize(@builtin(global_invocation_id) id: vec3<u32>) {
    let size = textureDimensions(input);
    if id.x >= size.x || id.y >= size.y {
        return;
    }
    let b = textureLoad(input, vec2<i32>(id.xy)).g;
    let rgb = colormap(params.colormap, b * 2.5);
    textureStore(display, vec2<i32>(id.xy), vec4(rgb, 1.0));
}
```

Note what is *not* here: no loops over cells, no indices computed from a thread
number and a stride, no locks. Each invocation computes one cell, and the
dispatch covers the grid.

### Running it

```sh
cargo run --example ch25_gpu_reaction_diffusion
```

Keys `1` to `3` switch between the presets coral, spots and maze, `R` reseeds,
`Space` pauses and `M` changes the colormap; `-- --preset 2` starts with another
preset. The screenshot was taken after 240 frames, 3,808 steps:

![Coral growth in the Gray-Scott model, computed on the GPU at 16 steps per frame on a 384 by 384 grid; the statistics on the right were computed on the CPU from a texture read back with ReadbackOnce.](../images/screens/ch25_gpu_reaction_diffusion.png)

Sixteen steps over 147,456 cells are about 2.4 million cell updates per frame,
each reading nine texels. The CPU does none of this work: apart from the
statistics, it only records a few dozen commands per frame.

### Reading results back

Visualization needs only the display texture, but analysis needs numbers. Twice
per second the main world asks for a copy of the state texture with the
`ReadbackOnce` component from Chapter 24:

```rust
/// Twice per second, ask for a copy of the current state texture.
fn request_statistics(
    mut commands: Commands,
    time: Res<Time>,
    mut timer: Local<Option<Timer>>,
    images: Res<SimulationImages>,
) {
    let timer =
        timer.get_or_insert_with(|| Timer::from_seconds(0.5, TimerMode::Repeating));
    if timer.tick(time.delta()).just_finished() {
        commands
            .spawn(ReadbackOnce::texture(images.state_a.clone()))
            .observe(compute_statistics);
    }
}

/// Runs when the bytes arrive. Each texel is four little-endian f32s (RGBA);
/// rows of 384 * 16 bytes are already a multiple of 256, so there is no padding.
fn compute_statistics(readback: On<ReadbackComplete>, mut stats: ResMut<Statistics>) {
    let texel_bytes = 16;
    debug_assert_eq!(
        readback.data.len(),
        (GRID.x * GRID.y) as usize * texel_bytes
    );
    let concentrations_b = readback
        .data
        .chunks_exact(texel_bytes)
        .map(|texel| f32::from_le_bytes(texel[4..8].try_into().unwrap()));
    let (mut sum, mut covered, mut count) = (0.0, 0, 0);
    for b in concentrations_b {
        sum += b;
        covered += usize::from(b > 0.1);
        count += 1;
    }
    stats.mean_b = sum / count as f32;
    stats.covered = covered as f32 / count as f32;
    stats.readbacks += 1;
}
```

Each texel is 16 bytes: four little-endian `f32` values, of which bytes 4 to 8
hold $B$. A row of 384 texels is 6,144 bytes, an exact multiple of 256, so no row
padding has to be removed here (the figure exporter of Chapter 24 shows the
general case). The texture read back is A: after an even number of steps per
frame, it always holds the newest state.

The same mechanism can bring back a reduced result instead of a whole texture.
For large grids you would compute the statistics on the GPU, in a compute pass
that sums values into a small storage buffer, and read back only that buffer
with `Readback::buffer`; `ReadbackComplete::to_shader_type` decodes it.

### Checking the GPU against the CPU

A compute shader is code like any other and deserves a test. A cheap one is a
straightforward CPU implementation of the same update rule on a small grid. For
the spots preset ($F = 0.030$, $k = 0.062$), a 128 by 128 CPU version settled
after 5,000 steps at a mean $B$ of 0.1105 with 37.6 % of the cells above 0.1;
the GPU version on its larger grid reported 0.1106 and 37.6 % after 9,536 steps.
The two runs are not the same experiment, but agreement of such statistics is a
good sign that the shader implements the equations you meant. The CPU check was
also how the presets were chosen: a commonly quoted "mitosis" parameter pair
($F = 0.0367$, $k = 0.0649$) died out completely with this discretization and
seeding, on the CPU and on the GPU alike, so it was replaced by the spots preset.

## Common pitfalls

- **Mismatched layouts.** The WGSL struct must list the same fields, of the
  corresponding types, in the same order as the Rust `ShaderType` struct. A
  mismatch is not always an error; it can silently produce garbage values.
- **Binding numbers out of sync.** `#[uniform(0)]` in Rust and `@binding(0)` in
  WGSL must agree, and so must the order of `BindGroupLayoutEntries::sequential`
  and the shader's bindings. Extensions must not reuse the base material's
  binding numbers.
- **Missing usage flags.** A texture used by a compute shader needs
  `STORAGE_BINDING`; a texture you sample needs `TEXTURE_BINDING`; a texture you
  read back needs `COPY_SRC`. In 0.20 the default render error handler quits the
  app on such validation errors.
- **Reading and writing the same texture.** Without ping-pong, a stencil update
  reads partially updated neighbors. With ping-pong, an odd number of steps per
  frame leaves the newest state in the "other" texture.
- **Forgetting the bounds check.** The dispatch is rounded up to whole
  workgroups; without the early `return`, invocations outside the grid write out
  of bounds or wrap around.
- **Old shader syntax.** `#import`, `#ifdef` and `#{MATERIAL_BIND_GROUP}` are
  naga_oil syntax from before 0.20. In a `.wesl` file they fail to parse; in a
  `.wgsl` file the imports are not resolved at all.
- **`fwidth` in non-uniform control flow.** Derivatives inside an `if` that
  depends on per-pixel data are invalid or undefined. Compute them first, then
  select.
- **A blank material after editing.** If meshes disappear after you save a
  shader, look at the log: the new version failed to compile.

## Summary

- A GPU program is a batch job: the CPU records commands, the GPU executes them
  later. Vertex shaders place vertices, the rasterizer produces fragments,
  fragment shaders color them, compute shaders are parallel loops over a grid of
  workgroups.
- Shaders see data through bind groups: uniform buffers for small parameters,
  storage buffers for large arrays, textures and storage textures for images.
- Bevy 0.20 shaders are WESL: WGSL plus `import`, `@if` and `constants::`. Plain
  `.wgsl` still works but is passed to wgpu unchanged.
- A custom material is an asset type implementing `Material2d` or `Material`,
  with `#[derive(AsBindGroup)]` describing its bindings and a plugin that does
  the rest. `ExtendedMaterial` and, new in 0.20, `ExtendedMaterial2d` and sprite
  materials let you modify built-in materials instead.
- Specialization with `bind_group_data` and shader defs compiles variants of a
  shader; use it for structure, uniforms for values. Shaders hot-reload; broken
  ones are logged and their meshes skipped.
- Since 0.19, custom GPU work is a render-world system: pipelines in
  `RenderStartup`, bind groups in `RenderSystems::PrepareBindGroups`, commands in
  the `RenderGraph` schedule via `RenderContext`, ordered relative to
  `camera_driver`.
- Grid simulations ping-pong between two textures; `Readback` brings results back
  to the CPU, and a small CPU reference implementation is a cheap test.

## Exercises

1. **A sampled colormap texture.** Replace the WESL colormap function in the
   colormap material with a 256 by 4 texture that holds the four colormaps as
   rows, built on the CPU.
   *Hint:* add `#[texture(2)]` and `#[sampler(3)]` fields with the same image
   handle, sample at `vec2(t, (f32(row) + 0.5) / 4.0)`, and use a linear,
   clamp-to-edge sampler.
2. **A 3D height field.** Show the reaction-diffusion state as a 3D surface whose
   height is $B$, using an `ExtendedMaterial<StandardMaterial, _>` with a custom
   vertex shader that displaces a flat grid mesh.
   *Hint:* the extension can bind the state texture with
   `#[texture(100, sample_type = "float", filterable = false, visibility(vertex))]`
   and read it with `textureLoad` in the vertex shader.
3. **Statistics on the GPU.** Compute the mean of $B$ in a compute pass and read
   back about a kilobyte instead of 2.4 MB.
   *Hint:* one workgroup per row writes a row sum into a storage buffer of 384
   floats; read that buffer back with `Readback::buffer` and finish the sum on the
   CPU.
4. **Paint with the mouse.** Let the user add chemical B by dragging over the
   simulation.
   *Hint:* send the cursor position in grid coordinates and a "painting" flag in
   the uniform, and let `simulate` set $B$ to 1 within a few cells of it.
5. **Measure the speed-up.** Port the `simulate` step to a CPU system with
   `par_iter`-style chunking (Chapter 12) and compare steps per second with the
   GPU version for grids of 128, 384 and 1024 cells per side.
   *Hint:* time the CPU version directly; for the GPU, raise `STEPS_PER_FRAME`
   until the frame rate drops below the display rate.
