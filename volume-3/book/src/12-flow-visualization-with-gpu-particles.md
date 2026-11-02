# Flow Visualization with GPU Particles

Flows are invisible. Filtered air falls from the ceiling of a clean room and bends
around a machine; coolant runs through the channels of a spindle; compressed air leaks
from a fitting; exhaust is drawn off a wash station. Engineers reason about these flows
all the time and rarely see them. Volume 1, Chapter 19 drew one kind of field, a
magnetic dipole, as a lattice of arrows and a few field lines. Arrows show the field at
fixed points. They do not show what the field *does*: where something released at the
inlet ends up, where it lingers, where it speeds up.

Particles show exactly that. Release many small markers into a flow, move each one with
the local velocity, and the eye reads direction, speed and stagnation from the moving
cloud at once. With thousands of particles this is cheap on a CPU; with hundreds of
thousands it belongs on the GPU, where Volume 1, Chapter 25 already ran a simulation in a
compute shader. `bevy_hanabi` is a ready-made version of that idea: a particle system
whose spawning, updating and drawing all run in GPU passes, described by an effect asset
that you build from modifiers and expressions.

One property shapes the whole chapter: the particles never come back to the CPU. They are
a picture of a flow, computed by the GPU for the screen, not data your systems can query.
The flow itself comes from somewhere else, an analytical formula, a model in your
systems, or a precomputed CFD result, and Hanabi makes it visible. Every question about
the flow, and every number on the screen next to it, is answered in the model.

**In this chapter you will learn:**

- what particles show about a flow that arrows and field lines do not
- how Hanabi runs a particle system on the GPU, and why particles stay there
- how an effect is built from a spawner, modifiers and expressions, and how to test
  what the GPU will compute without a GPU
- how to drive an effect from a model: properties, spawn rates and a velocity texture
- how to keep a particle view honest: seeding, lifetime, capacity, color, legend and
  labels
- how many particles a frame affords, and when arrows, streamlines or color maps are the
  better choice

## Arrows, lines and particles

Fluid mechanics has three classical pictures of a velocity field. *Arrows* show the
velocity at chosen points. *Streamlines* are curves tangent to the velocity everywhere,
at one instant. And there are two kinds of line that particles draw: a *pathline* is
where one released particle goes over time, and a *streakline* is the curve formed by
everything released from one point, as a filament of dye or smoke shows it. In a steady
flow, which does not change with time, the three kinds of line coincide; in an unsteady
one they differ, and the dye shows streaklines.

Volume 1, Chapter 19 drew arrows and field lines with gizmos. Particles add time. A
moving particle shows its speed by how fast it moves, and a cloud of them shows where
material accumulates, where it thins out and where it stalls. And seeded the right way,
the density of the cloud means something: if every particle stands for the same volume
of fluid, an empty region is one that no fluid from the inlet reaches.

The chapter's crate is `code/crates/ch12-flow-particles/`. Its first program,
`ch12_cylinder_flow`, shows the textbook flow past a pipe in a cross flow, twice: as a
lattice of arrows on the left, and as particles on the right.

```sh
cargo run -p ch12-flow-particles --example ch12_cylinder_flow
```

![Potential flow past a pipe of 400 mm diameter in a cross flow of 1 m/s. Left, gizmo arrows of fixed length, colored by speed; right, particles released evenly along the left edge, carried by the same formula on the GPU. Both use the color map and scale of the legend below.](../images/screens/ch12_cylinder_flow.png)

Away from the pipe, all the arrows look the same, and the arrows close to it are too
few to show what happens there. The particles show it: they slow down in front of the
pipe, speed up to twice the free stream over its top and bottom, and close in behind it.
Those released very near the axis stall at the front, which is the real behavior of
this flow near a stagnation point, as the section "An honest picture" shows with
numbers.

## Particles on the GPU

Volume 1, Chapter 25 described a GPU program as a batch job: the same small function runs
on many elements in parallel, with the data already in GPU memory. A particle system fits
that shape perfectly. An effect owns a buffer of fixed *capacity*, a number of particle
slots. Every frame, new particles are written into free slots, an update pass moves and
ages every live particle and frees the slots of the dead, and a draw call renders what is
left. Hanabi runs these stages as compute passes and an indirect draw; your code
describes them once, as an asset.

![One frame of a Hanabi effect. On the CPU, your systems change properties, spawners and images; Hanabi's tick_spawners turns the spawner into a spawn count in PostUpdate, and the render world uploads counts, properties and transforms. On the GPU, the init pass writes new particles, the indirect pass turns the alive count into a workgroup count, the update pass runs the update modifiers and the Euler step, ribbons are sorted, and the draw reads the buffer. Nothing is read back.](../images/ch12-frame.svg)

What crosses from the CPU each frame is small: per effect instance, a spawn count, a
transform and, when they changed, the properties. The particles themselves, and even
their number, stay in GPU memory. Hanabi computes the number of live particles on the
GPU and turns it into the size of the update dispatch there too, with an indirect
dispatch, so the CPU never waits for it. That is what makes millions of particles
cheap, and it has consequences you meet in every section of this chapter:

- **No queries.** A system cannot ask where particle 4,711 is, or how many particles
  reached the outlet. If a question needs an answer, compute it in the model.
- **No counts.** The CPU does not know how many particles are alive. When an effect is
  full, its init pass spawns nothing more, and nobody is told.
- **No errors at the call site.** An effect is compiled into WGSL when it is first
  used; if that shader does not compile, the error goes to the log and the effect draws
  nothing.

### Hanabi 0.20

`bevy_hanabi` 0.20.0, released on 1 November 2026, is the release for Bevy 0.20. Its
port, "Migrate to Bevy 0.20 and WESL shaders" (#576), was merged on 15 October and moved
its shaders from naga_oil's preprocessor to WESL, the language of Volume 1, Chapter 25.
The release came two weeks later, with the first fixes after the port:

```toml
{{#include ../../code/crates/ch12-flow-particles/Cargo.toml:hanabi}}
```

Users reported three bugs in the port's merge commit within its first week, and all
three are fixed in the release. #577: a custom render modifier that asks for the particle in
the fragment shader (`RenderContext::set_needs_particle_fragment`) got a shader that
naga 30 rejects: an integer passed between shader stages needs `@interpolate(flat)`,
which naga 29 added by itself and naga 30 no longer does (fixed by #579). #578: a child
effect, spawned from another effect's particles through GPU events, that reads an
attribute its parent does not store got an init shader that does not compile, and drew
nothing; the shader generator now reports the effect and the missing attributes as an
error (#580). #582: an effect whose material image was not on the GPU when the effect
was first drawn, because its file was missing or still loading, made Bevy quit with a
validation error, where 0.19 skipped the draw; it is skipped again (#583). In 0.20.0,
an image that arrives two seconds after its effect is drawn from then on, and
an effect whose file is missing is never drawn, with nothing in the log but the asset
server's "Path not found". None of the three touched the chapter's programs, which give
the same output on the port's merge commit and on the release.

> [!NOTE]
> **New in 0.20, not in 0.19:** the textures of an effect's material can be
> read in every pass, not only when drawing, with a new `TextureLoadExpr`; 1D, 3D, array,
> cube and depth textures can be bound; `SetPositionBoxModifier` spawns in a box;
> `KillFrustumModifier` kills particles outside the view of the camera marked
> `HanabiMainCamera`; and instances of one effect asset are updated in one batch.
> Tutorials for 0.19 and older use none of these.

## Building an effect

`HanabiPlugin` registers the effect asset, the systems and the render passes. It needs
compute shaders, which rules out WebGL2 (see "When not to use GPU particles"), and a GPU
with at least four bind groups. The cargo features `2d` and `3d` choose the cameras
an effect can be drawn by, `Camera2d` and `Camera3d`; at least one is required, and the
crate refuses to compile without either. Both of this chapter's programs show a plane
section of a flow, so a 2D camera suits them, and their colors stay exact: a 2D camera
uses linear tonemapping (Volume 1, Chapter 20).

An effect is an `EffectAsset`, made of four parts:

- a **capacity**, the number of particle slots, fixed for the asset's lifetime;
- a **spawner**, `SpawnerSettings`: `rate(n)` for n particles per second, `once(n)` for a
  single burst, `burst(n, period)` for repeated ones, or `new(count, spawn_duration,
  period, cycles)` for anything between;
- a **module**, which holds every expression the effect uses, and its properties;
- **modifiers**, in three lists: *init* modifiers run once for each new particle in the
  init pass, *update* modifiers every frame in the update pass, *render* modifiers in
  the shaders that draw.

A particle is a set of *attributes*: `POSITION`, `VELOCITY`, `AGE`, `LIFETIME`, `COLOR`
(four 8-bit channels in a `u32`), `HDR_COLOR` (four floats), `SIZE` and others, plus
generic `F32_0` to `F32_7` and `U32_0` to `U32_7`. An effect stores only the attributes
its modifiers use, and that set is its particle layout. Most modifiers take their inputs
as expressions, built with an `ExprWriter`. The cylinder flow's effect, in
`src/effects.rs`, starts with the writer and the properties, the values your systems
change at run time:

```rust
{{#include ../../code/crates/ch12-flow-particles/src/effects.rs:cylinder_properties}}
```

A property's type is fixed by its default value; `w.prop(handle)` reads it in an
expression. The init modifiers give each new particle its start:

```rust
{{#include ../../code/crates/ch12-flow-particles/src/effects.rs:cylinder_init}}
```

`w.rand(ScalarType::Float)` is a random number between 0 and 1, drawn on the GPU for each
particle, so the particles enter at random heights along the left edge, evenly on
average. Spawning happens once per frame. Started exactly on the edge, each frame's
particles would march across the panel as one column, 1.7 cm behind the previous one, a
pattern of stripes that is in no flow; the random x offset spreads them over the
distance the stream covers in one frame. A particle dies
when its age reaches its lifetime; without both attributes it lives forever.

The update modifiers are where the flow comes in. The velocity is a formula of the
position, evaluated for every particle in every frame, and the color follows from the
speed:

```rust
{{#include ../../code/crates/ch12-flow-particles/src/effects.rs:cylinder_update}}
```

`SetAttributeModifier` is the general tool: it assigns any expression to any attribute,
in init or update. After the update modifiers, Hanabi moves each particle by
`velocity * dt`, its default `MotionIntegration::PostUpdate`; the velocity this code
computes is chosen so that this simple step does the right thing, as the next section
explains. Then come the kill modifiers, the render modifiers and the asset:

```rust
{{#include ../../code/crates/ch12-flow-particles/src/effects.rs:cylinder_rest}}
```

The texture slot holds the color map, which the section "An honest picture" explains.
The simulation space is the effect's local space, so positions are relative to the effect
entity's `Transform`, which puts the pipe's axis in the middle of the right panel. In
`SimulationSpace::Global`, the default, positions are world positions: new particles are
placed relative to the emitter and then left alone, which suits the clean room later.

### The modifier catalog, and what it lacks

Hanabi 0.20's built-in modifiers, by pass:

| Pass | Modifiers |
|---|---|
| init | `SetAttributeModifier`, `SetPosition{Circle,Sphere,Cone3d,Box}Modifier`, `SetVelocity{Circle,Sphere,Tangent}Modifier`, `InheritAttributeModifier` |
| update | `SetAttributeModifier`, `AccelModifier`, `RadialAccelModifier`, `TangentAccelModifier`, `LinearDragModifier`, `ConformToSphereModifier`, `Kill{Aabb,Sphere,Frustum}Modifier`, `EmitSpawnEventModifier` (for child effects) |
| render | `SetColorModifier`, `ColorOverLifetimeModifier`, `SetSizeModifier`, `SizeOverLifetimeModifier`, `OrientModifier`, `ScreenSpaceSizeModifier`, `RoundModifier`, `ParticleTextureModifier`, `FlipbookModifier` |

The color and size modifiers take constants or gradients over the particle's age, not
expressions, so a color that depends on the speed is computed in the update pass and
stored in `COLOR`, at 4 bytes per particle. There is **no collision**: the README's
feature list leaves shapes and the depth buffer unchecked, and the source has no such
modifier. The kill modifiers are the only interaction with geometry. For a flow, that
is no loss: walls belong in the field. A velocity that never points into the pipe
keeps particles out of it, and the kill sphere above only catches the few that the time
step carries across.

An instance of the effect is an entity with a `ParticleEffect`. The program also inserts
the components Hanabi would otherwise add on its own, so that its systems find them
from the first frame:

```rust
{{#include ../../code/crates/ch12-flow-particles/examples/ch12_cylinder_flow.rs:spawn_dots}}
```

`EffectMaterial` binds images to the module's texture slots, by index. `EffectSpawner`
is the spawner's state, ticked by Hanabi in `PostUpdate`; `EffectProperties` holds the
instance's property values. Both are per instance, so two pipes from one asset can run at
different speeds.

### Ribbons for streaklines

With the attribute `RIBBON_ID`, Hanabi draws ribbons instead of dots: a sort pass orders
an effect's particles by ribbon and age, and each particle is drawn as a quad to the one
released before it in the same ribbon, as wide as its size's y component. Ribbons need
`AGE` too; `EffectShaderSources::generate` rejects a layout without it. That is a
streakline, if the particles are released from one point and carried by the flow.
`streakline_effect`, next to the dots' effect, releases its particles at a height given
by the property `seed_y`, sets `RIBBON_ID` to 0 for all of them, and spawns 60 a second,
one per frame at 60 frames per second: two spawned in one frame start at the same point
and stay together, a quad of length zero. With `--streaklines`, the program spawns one instance per release point, each with
its own `seed_y`:

```rust
{{#include ../../code/crates/ch12-flow-particles/examples/ch12_cylinder_flow.rs:spawn_streaklines}}
```

`with_properties` gives the instance its value before Hanabi adds the asset's other
properties with their defaults.

```sh
cargo run -p ch12-flow-particles --example ch12_cylinder_flow -- --streaklines
```

![The same flow as streaklines: ribbons of particles released from 16 points on the left edge, one particle per frame, colored by speed. In a steady flow, streaklines, pathlines and streamlines coincide; the ribbons bunch together where the flow speeds up over the pipe.](../images/screens/ch12_cylinder_streaklines.png)

## One formula, two back ends

The arrows on the left are computed on the CPU, the particles on the right on the GPU.
If the two used separate copies of the formula, a typo in one would show two different
flows, and nothing would say which is right. So the formula is written once, generic
over the arithmetic, in `src/field.rs`:

```rust
{{#include ../../code/crates/ch12-flow-particles/src/field.rs:field_math}}
```

`WriterExpr`, the type of Hanabi's expressions, implements the four operators, so
`ExprWriter` needs only `lit`. The formula is the superposition of a uniform stream and
a doublet, valid outside the cylinder:

```rust
{{#include ../../code/crates/ch12-flow-particles/src/field.rs:cylinder_velocity}}
```

With `Cpu`, the function returns two `f32`; with the effect's writer, it appends sixteen
expressions to the module and returns handles to two of them. Hanabi writes the
tree out as WGSL, inlined, into the update shader. An excerpt of what it generated for
the cylinder effect, from `EffectShaderSources::generate`, which the crate's tests call
without a GPU:

```wgsl
particle.velocity = vec3((((properties[properties_array_index].free_stream) * ((1.) ...
...
particle.position += particle.velocity * sim_params.delta_time;
```

The radius squared is the literal `0.04`, and the free stream comes from the properties
buffer. The first line is 11,177 characters long: Hanabi writes every use of an
expression out in full, and the midpoint step below feeds the formula into itself, so
the text multiplies, and the shader compiler is left to find the repetition. The last
line, which Hanabi adds after the update modifiers, is the Euler step.

### Testing what the GPU computes

The particles cannot be read back, but the expression tree can be read before it leaves.
`Module::get` returns each `Expr`, and the variants are public: literals, attributes,
properties, unary and binary operators. A test in `tests/field.rs` interprets the
handful the formula uses and compares the result with the CPU's at 616 points:

```rust
{{#include ../../code/crates/ch12-flow-particles/tests/field.rs:interpreter}}
```

The test checks the tree that Hanabi will translate, not the translation, and the
difference is real. Written as one random vector and its components,
`(rand_vec2 - 0.5) * 2 * jitter`, then `.x()` and `.y()`, the jitter below (the section
"An honest picture") leaves the particles' panel empty, with one line in the log:

```text
ERROR bevy_render::render_resource::pipeline_cache: failed to create shader module: ...
Shader '' parsing error: invalid field accessor `x`
```

Hanabi writes a component access as the operand followed by `.x`, without parentheses.
A binary operator writes `(a) * (b)`, so the access binds to the last operand only: the
code read `(...) * (properties[properties_array_index].jitter).x`, a component of a
scalar. A test in `tests/shaders.rs` pins the behavior down with a sum of two vectors,
where the result is not an error but a vector where a scalar was meant:

```rust
{{#include ../../code/crates/ch12-flow-particles/tests/shaders.rs:swizzle_test}}
```

Hanabi 0.19.0 has the same code, so this is not new with the port. Until it is fixed,
take components only of attributes, properties and function results (`mix`, `normalize`,
`clamp` and the like are written as calls), and never of an arithmetic expression; the
chapter's jitter now draws two random scalars. And make an effect that fails visible:
`CompiledParticleEffect::is_ready()` stays false while the init or update pipeline is
missing, so each program's panel says whether its effects run:

```rust
{{#include ../../code/crates/ch12-flow-particles/src/effects.rs:effect_status}}
```

The check covers neither the render pipeline, where #577 failed, nor an effect whose
image is missing, which is ready and draws nothing.

### Hanabi's step, and a better one

`particle.position += particle.velocity * sim_params.delta_time` is the explicit Euler
method, first order: over one step, the particle moves along the tangent at its start.
On a curved path that tangent points outward, so Euler steps spiral away from the true
path, and around a pipe the paths curve most near the stagnation points. A test runs the
GPU's arithmetic on the CPU, in steps of 1/60 s, for particles released near the axis;
in potential flow past a cylinder, a particle leaves at the height it came in at:

```rust
{{#include ../../code/crates/ch12-flow-particles/tests/field.rs:euler_test}}
```

A particle released 1 cm above the axis leaves the panel 4.3 cm above it with Euler
steps, one released at 5 cm leaves at 7.0 cm, one at 20 cm at 20.4 cm. Those released
close to the axis are pushed outward around the pipe, and they leave an empty band
behind it that looks exactly like a wake:

```sh
cargo run -p ch12-flow-particles --example ch12_cylinder_flow -- --euler
```

![The same flow with Hanabi's Euler steps: particles released near the axis are pushed outward around the pipe, and a dark band runs from the pipe to the outlet. Potential flow has no wake; the band is integration error.](../images/screens/ch12_cylinder_euler.png)

Potential flow has no wake; the picture shows integration error as physics.

Hanabi offers no other integrator, but it does not need one: the update modifiers decide
what velocity the step uses. Given the field half a step ahead, the same Euler update
becomes the midpoint method, of second order:

```rust
{{#include ../../code/crates/ch12-flow-particles/src/field.rs:midpoint_velocity}}
```

With it, the particle released at 1 cm leaves at 1.017 cm. The price is a second
evaluation of the formula per particle and frame. The effect computes both velocities
and mixes them with the property `midpoint`, which the panel's "Euler steps" switch sets
to 0, so you can watch the false wake appear.

## Driving particles from the model

The cylinder flow's model is a resource, `CylinderFlow`, in `src/cylinder.rs`:

```rust
{{#include ../../code/crates/ch12-flow-particles/src/cylinder.rs:cylinder_flow}}
```

When the slider changes the free-stream speed, one system passes the model's answers to
the effects:

```rust
{{#include ../../code/crates/ch12-flow-particles/examples/ch12_cylinder_flow.rs:drive_effects}}
```

`EffectProperties::set` takes a property by name and a `Value`; a value of the wrong
type panics, and a name the asset does not declare is dropped without a word when Hanabi
next compares the component with the asset, so the crate keeps its property names as
constants. Changing the component triggers an upload to the GPU (use
`set_if_changed` to avoid uploads of equal values). The spawner's `settings` are public:
the system replaces them, and the next tick spawns at the new rate. `active = false`
stops a spawner, and particles already alive live on.

### A field from a texture

An analytical formula covers textbook flows. A real flow comes from a model with a
grid: a CFD result exported as a table, or a simulation that the application runs
itself. Hanabi's new texture access makes that possible: an effect declares texture
slots in its module, binds images to them with `EffectMaterial`, and reads them in the
update pass with `TextureLoadExpr`.

The second program, `ch12_cleanroom`, shows a vertical section through one bay of a clean
room: four fan filter units (FFUs) in the ceiling, each blowing filtered air down at its
face velocity; a machine on the floor, right of center; and return grilles low in both
side walls.

```sh
cargo run -p ch12-flow-particles --example ch12_cleanroom
```

```rust
{{#include ../../code/crates/ch12-flow-particles/src/room.rs:layout}}
```

The model, `RoomModel` in `src/room.rs`, computes potential flow on a grid of 5 cm cells:
the velocity is the gradient of a potential that satisfies Laplace's equation. The FFUs'
faces are inflows of known velocity, the return grilles are outlets at one common
potential, and walls, ceiling, floor and machine let nothing through. The outlets'
condition matters: it does not prescribe how the air divides between the two returns, so
the split comes out of the solution. The solver is successive over-relaxation, in `f64`,
with each fluid cell's flows through its four faces summing to zero:

```rust
{{#include ../../code/crates/ch12-flow-particles/src/room.rs:solve}}
```

In `f32`, the solve never gets below a change of 4.2e-6 in 20,000 iterations, 1.1
seconds of solving: the potential's values are around 1, and its changes from one
iteration to the next drown in rounding. In `f64`, it converges in 2,185 iterations,
about 150 ms in the dev profile on this machine.

The velocities go to the GPU as a texture, one texel per cell:

```rust
{{#include ../../code/crates/ch12-flow-particles/examples/ch12_cleanroom.rs:velocity_texture}}
```

Hanabi binds every non-depth slot as a filterable float texture with a filtering
sampler, so the format must be filterable. `Rgba16Float` is, on every GPU; a 32-bit float
format is not filterable on all of them. Half precision keeps three significant digits,
plenty for a picture. A system writes the model's velocities whenever the model changes:

```rust
{{#include ../../code/crates/ch12-flow-particles/examples/ch12_cleanroom.rs:upload_velocity}}
```

This relies on Bevy more than it seems. Hanabi creates the bind group that holds the
effect's textures once and keeps it until one of its own buffers grows; it does not
notice that an image changed. Bevy 0.20's `GpuImage::prepare_asset`, when an image
changes and its size, format and usage (with `COPY_DST`, which `Image::new` sets) stay
the same, writes the new pixels into the existing GPU texture and keeps its view, so the
cached bind group sees the new field. `ch12_cleanroom -- --switch-off 4` checks it: it
switches FFU 4 off five seconds into the run, long after the bind group was made, and the
particles turn into the new field, the air of FFU 3 now feeding the right return. An
image of another size gets a new texture, and the effect goes on reading the old one: in
a small test program, an effect whose 8 x 8 texture was replaced at frame 60 by a 32 x 32
one still drew the old texture at frame 300, while a replacement of the same size was
drawn.

The cache has a second consequence. Its key is the property buffer and the texture
layout, not the images bound: two effects with the same texture slots and different
images share one bind group, and both draw the images of one of them. In the same test
program, an effect given a white square drew the disc of the effect next to it. Every
program of this chapter gives its effects the same images, so none is affected; two
effects with color maps of their own would be.

The particles read the field with `textureLoad`, which takes integer texel coordinates
and does no filtering. WGSL allows filtered sampling, `textureSample`, only in fragment
shaders, and Hanabi's `TextureSampleExpr` reports an error in any other pass. So the
effect interpolates by hand, between the four nearest cell centers:

```rust
{{#include ../../code/crates/ch12-flow-particles/src/effects.rs:velocity_lookup}}
```

The CPU model has the same lookup, `RoomModel::velocity_at`, with the same clamping at
the edges, and a test checks that it reproduces the cell values; the model's pathlines
and the particles therefore move through the same field. Outside the grid the clamped
lookup returns the edge cells' velocity, so particles leaving through a return grille
keep going until the room's kill box removes them.

Each FFU is an effect instance, sitting at the center of its face, and all four share one
asset, so Hanabi updates them in one batch:

```rust
{{#include ../../code/crates/ch12-flow-particles/examples/ch12_cleanroom.rs:emitters}}
```

A system then gives each FFU what the model says, whenever the model changes, which the
keys 1 to 4 and the panel's switches and slider do:

```rust
{{#include ../../code/crates/ch12-flow-particles/examples/ch12_cleanroom.rs:drive_emitters}}
```

![From the model to the GPU, in ch12_cleanroom. When RoomModel changes, upload_velocity rewrites the velocity texture, plan_view traces pathlines for the lifetime and the particle count, and drive_emitters sets each FFU's spawn rate, activity and properties. The panel reads the same model. On the GPU, the init pass spawns what the spawners ask for, and the update pass reads the texture.](../images/ch12-model-to-effect.svg)

The same path serves other sources. A CFD result exported on a regular grid is a table
to read into the image; a 3D field needs `SlotDimension::D3` and a 3D image. A field
computed on the GPU, like the reaction-diffusion of Volume 1, Chapter 25, is already a
texture there, and binding it to an effect's slot directly would spare the copy through
the CPU; that was not tried for this chapter.

## An honest picture

A particle view looks convincing whether or not it is right. Swirls drawn by a noise
function look exactly like turbulence computed by a solver, and the Euler wake above
looked exactly like a wake. A view meant for engineers must therefore say what it shows,
and the place to work that out is the model. The clean room shows each of the rules,
with the numbers on its panel coming from `RoomModel`:

![The clean room after 35 s, all four FFUs running at 0.45 m/s. Air falls from the ceiling, splits around the machine and leaves through the return grilles in both walls, fastest (yellow) at the grilles and slowest (purple) above the machine and in the corner to its left. The dark curves are the boundaries between the air of neighboring FFUs. The panel shows the model's flows, the legend and what the picture is.](../images/screens/ch12_cleanroom.png)

**Seed evenly, in proportion to the flow.** Each FFU's spawn rate is a density times its
flow (`drive_emitters` above), so every particle stands for the same volume of air, half
a liter here. In an incompressible flow, particles seeded that way keep their density
wherever they go: a dark region is one that air from the FFUs reaches slowly or not at
all, not a gap in the seeding. The dark curves in the screenshot are of that kind. Below
the ceiling between two FFUs, no air enters, and the dividing streamline that starts
there separates the air of one FFU from the next all the way down; the air along it
moves slowly near the ceiling and carries no particles. Seeding where the picture looks best,
or at the same rate for a strong and a weak inlet, destroys that meaning.

**Live long enough to cross the region.** A particle that dies halfway through draws a
false end to the flow. The lifetime comes from the model, which traces pathlines from
each FFU with RK4, through the same interpolated field:

```rust
{{#include ../../code/crates/ch12-flow-particles/examples/ch12_cleanroom.rs:plan_view}}
```

The headless `ch12_cleanroom_report` prints what the model knows, for all four FFUs and
with FFU 4 off:

```sh
cargo run -p ch12-flow-particles --example ch12_cleanroom_report
```

```text
Clean room section 6.0 m x 3.0 m, 0.6 m deep, 5 cm grid
All four FFUs on:
  solved in 2185 iterations (147 ms), last change 1.0e-7 m^2/s
  supply 4666 m3/h, 472 air changes per hour
  returns: left 2528 m3/h (54 %), right 2137 m3/h (46 %), balance -0.001 %
  time from an FFU's face to a return, 40 pathlines per FFU:
  FFU  m3/h     mean   median      max   left  on machine
  1    1166    4.9 s    4.8 s    6.0 s  100 %    0 of 40
  2    1166    9.4 s    8.7 s   16.1 s  100 %    0 of 40
  3    1166   10.4 s    8.2 s   27.3 s   16 %    2 of 40
  4    1166    4.7 s    4.6 s    5.7 s    0 %    0 of 40
  view: lifetime 30.0 s, about 18725 particles alive
FFU 4 off:
  solved in 1929 iterations (130 ms), last change 1.0e-7 m^2/s
  supply 3499 m3/h, 354 air changes per hour
  returns: left 2103 m3/h (60 %), right 1397 m3/h (40 %), balance +0.002 %
  time from an FFU's face to a return, 40 pathlines per FFU:
  FFU  m3/h     mean   median      max   left  on machine
  1    1166    5.6 s    5.3 s    7.4 s  100 %    0 of 40
  2    1166   14.1 s   12.7 s   35.3 s   82 %    1 of 40
  3    1166    9.8 s    9.2 s   15.1 s    0 %    0 of 40
  4    off
  view: lifetime 38.8 s, about 18840 particles alive
```

These are the questions the picture cannot answer, and the model answers them before
the picture has filled the room. That takes the slowest transit: a first screenshot at
15 s showed the corner left of the machine still empty, air that FFU 3 had not reached
yet, and the figure above is taken at 35 s. The model is quick: tracing the 160
pathlines takes 6 ms, and the solve is the expensive part. The potential is proportional
to the inflow, so a new face velocity starts the solver from the scaled old potential,
and it converges in 20 iterations, 1.3 ms. The air above the machine (FFU 3) takes the longest, up to 27 s, because it
approaches the stagnation point on the machine's top, and two of its forty pathlines end
there; the median is 8.2 s, the slowest air sets the lifetime. With FFU 4 off, the air of
FFU 3 turns right, all of it, and the right return gets 40 % instead of 46 %. The balance
line is the model's own check: what enters through the FFUs leaves through the returns,
to the solver's tolerance, and a test asserts it for several FFUs off:

```rust
{{#include ../../code/crates/ch12-flow-particles/tests/room.rs:balance_test}}
```

The pipe has its own version of the lifetime question. `CylinderFlow::transit_time`
integrates a pathline from the inlet edge: a particle released 1 m from the axis crosses
the panel in 2.36 s, one at 10 cm in 2.52 s, at 1 cm in 2.95 s, at 1 mm in 3.41 s, at
0.1 mm in 3.87 s, and one on the axis never arrives. The time grows like the logarithm
of the distance from the dividing streamline, without bound, so no lifetime lets every
particle around. The program gives up on those released within 1 cm of the axis, 0.8 %
of them, and says so on the panel:

```rust
{{#include ../../code/crates/ch12-flow-particles/src/cylinder.rs:lifetime}}
```

**Size the capacity from the model.** By Little's law, from Volume 1's twin, the number
of particles alive is the spawn rate times the mean time each spends in the view. The
model knows both; the GPU, which would know the count, does not tell. The clean room's
four effects hold about 18,700 particles together, each FFU's well under its 16,384
slots, and a test fails if a layout change makes one too small:

```rust
{{#include ../../code/crates/ch12-flow-particles/tests/room.rs:little_test}}
```

**Map color to a quantity, with a legend and units.** The particles look their color up
in a 256-texel texture made from the viridis polynomial of Volume 1, Chapter 20, and the
legend is drawn from the same function, with the scale's top passed to the effect as the
property `speed_max`:

```rust
{{#include ../../code/crates/ch12-flow-particles/src/colormap.rs:lut_image}}
```

The texture's format is sRGB, so `textureLoad` returns linear color, which is what
`COLOR` holds; the 2D camera's linear tonemapping shows it unchanged. The arrows on the
left of the cylinder program use the same function on the CPU. Speeds above the scale
take its top color, and the legend says so: the return grilles average 2 m/s, with peaks
over 4 m/s at their edges, where potential flow turns a sharp corner, and a scale that
reached that far would leave the room itself in two shades of purple.

**Say what is computed, and what is not.** The clean room's panel opens with what the
model is and what it leaves out:

```rust
{{#include ../../code/crates/ch12-flow-particles/examples/ch12_cleanroom.rs:honest_label}}
```

Potential flow conserves mass and gets the big picture right, the split around the
machine and between the returns, but real air separates at the machine's edges and
mixes. The cylinder program states the Reynolds number from its model, 26,667 for a
400 mm pipe in 1 m/s of air, at which a real pipe sheds a turbulent wake; the picture
shows none. And its "jitter" switch adds random motion to every particle, which looks
like turbulence and is not; the moment it is on, the panel's title changes:

```rust
{{#include ../../code/crates/ch12-flow-particles/examples/ch12_cylinder_flow.rs:apply_motion}}
```

Random motion has honest uses: a random walk with a diffusivity from a turbulence model
is a standard way to show dispersion. The rule is not "no noise", but that the label
says which motion came from where.

## How many particles

`ch12_particle_budget` measures the frame time against the number of particles. Its
effect is the cylinder flow's, with midpoint steps, the color lookup and the same round
dots, for particles that never die: they fill the panel in the first second and wrap
from the outlet back to the inlet. The program has no window. It renders into an image
of 1280 x 720 pixels, and a frame without a window is paced by nothing, so the CPU could
queue frames faster than the GPU runs them; a render-world system waits for the GPU at
the end of every frame, and the frame time includes the GPU's work:

```rust
{{#include ../../code/crates/ch12-flow-particles/examples/ch12_particle_budget.rs:wait_for_gpu}}
```

```sh
cargo run -p ch12-flow-particles --example ch12_particle_budget
```

```text
particles   frame time: mean    worst    GPU memory
        0        1.25 ms     1.60 ms        0 MB
    10000        1.65 ms     1.98 ms        0 MB
   100000        1.95 ms     3.97 ms        5 MB
  1000000        7.18 ms     7.66 ms       48 MB
  2000000       12.25 ms    12.93 ms       96 MB
  4000000       23.62 ms    25.27 ms      192 MB
1260 frames in 9.1 s
```

The means are over 120 frames per level, in the dev profile (Bevy and Hanabi optimized,
as the workspace builds them), on an Apple M4 Pro with Metal, which is not a mid-range
laptop GPU: the numbers do not carry over, and a slower GPU needs its own run. Here, beyond a fixed cost, each million
particles adds about 5.5 ms: the clean room's 18,700 particles and the cylinder's 35,000
cost well under a millisecond, and a 60 Hz frame of 16.7 ms holds somewhat under 3
million of these, with nothing else to draw. The program stops at 4 million, and after
60 s of wall-clock time in any case: a GPU benchmark slows the whole desktop down while
it runs.

The size modifiers matter as much as the count. Without them, a particle is a quad of
one unit, here one meter, about 280 pixels wide: in a window with vertical sync off,
100,000 such particles took 307 ms a frame. What a particle costs depends on what it
draws as much as on what it computes.

Two limits showed up on the way. An init pass that spawns more than 65,535 workgroups of
64 particles, 4,194,240, in one frame is a validation error ("Each current dispatch group
size dimension ([125000, 1, 1]) must be less or equal to 65535", for 8 million), and Bevy
0.20's default render error handler quits the application. The program therefore spawns
over one second. The update pass is dispatched indirectly, with a workgroup count the GPU
computes, and wgpu 30 checks indirect dispatches on the GPU: by its source, one above the
limit is replaced by an empty dispatch, which runs nothing. An effect with more than
4,194,240 live particles would then stop moving, and since Hanabi updates the instances
of one asset in one dispatch, the limit may apply to their sum. The program stays below
it, and neither case was tried.

## The twin, version 2

Particles are an optional piece of Volume 3's capstone (Chapter 16): flows at the
stations of Volume 2's line, coolant at the Mill's spindle and vapor from the Wash
station's stack, each running only while its station works. The piece is `flows` in
`twin2-viz-extras`, the plugins beside `twin2-viz` that add to the 3D view, since Volume
2's crates stay as released (decision 30 of the plan). It is behind the crate's
`particles` feature, which the twin's workspace leaves off: a tool shows flows only when
it asks for them, as `twin2-studio` does when built with `--features particles`, and
the build that Chapter 16 measures stays as it was. `twin2_flows` shows them on line 1, close to the
Mill (`--at Wash` for the other):

```sh
cargo run -p twin2-viz-extras --example twin2_flows
```

Where a flow leaves its station is a view setting, so it goes into Chapter 7's view
configuration, by station type, as a point of the model file:

```toml
{{#include ../../code/twin/crates/twin2-viz-extras/assets/views/line1.view.toml:flows}}
```

Each flow is an instance of one of two effect assets, placed at that point and made a
child of the station's look, so that it goes when the station is dressed again. The view
is 3D, so `bevy_hanabi` gets the `3d` feature. Coolant is a jet down with gravity, whose
lifetime ends it at the table; vapor is a plume that slows, keeps rising, grows and
fades. The driver is the station's signals from Volume 2, Chapter 6: `mill.busy`
switches the coolant's spawner, and `mill.spindle_speed` (rpm), a process value in the
twin's tag map that follows the spindle up and down, sets its spawn rate and start
speed, the way `drive_emitters` passes the clean room's flows. The vapor follows
`wash.busy` and the bath's temperature. A signal that is missing or not good stops the
flow:

```rust
{{#include ../../code/twin/crates/twin2-viz-extras/src/flows.rs:strength}}
```

Because they are read from signals, the effects work the same whether the simulation, a
replay or a device feeds them. One clock needs care. The twin runs ten times faster than
real time by speeding up Bevy's virtual clock, and Hanabi's simulation clock runs on the
virtual clock, so the coolant would fall ten times too fast. The piece runs Hanabi's
clock at the inverse of the line's speed:

```rust
{{#include ../../code/twin/crates/twin2-viz-extras/src/flows.rs:wall_clock}}
```

The flows are illustrative: nobody computed the coolant's path, and a label in a corner
of the 3D view says so, with whether the effects run, as `effect_status` does in this
chapter's programs. The label targets the 3D view's camera (`UiTargetCamera`), whose
viewport is the workbench's scene tab in `twin2-studio`; on the default UI camera, the
workbench's own, the dock would cover it. The flows are also visual only. The headless
twin has no GPU and no effects, the discrete mode loses nothing, and no system reads
anything back; the piece's test runs it headless, without Hanabi's plugin, and checks
over a simulated hour that the coolant runs exactly while `mill.busy` reads true. With
`SimulationCondition`'s default, `WhenVisible`, an effect whose entity is hidden is not
simulated; but Hanabi 0.20 does not cull effects outside the camera's view, so an effect
off screen costs as much as one on it.

## When not to use GPU particles

**Quantitative fields.** A reader can measure an arrow, a streamline or a color map
(Volume 1, Chapters 19, 20 and 25), and compare two of them. Particles show behavior;
when the question is "how fast at this point", draw the field.

**Things with identity.** Parts on a conveyor, carriers, vehicles: entities, never
particles. They are counted, picked, traced and saved; a particle is none of those.

**Headless runs and servers.** Without a GPU there are no particles, which is fine as
long as nothing depends on them. If a test needs to know where material goes, it asks
the model, as `ch12_cleanroom_report` does.

**The web on WebGL2.** Hanabi needs compute shaders, which on wasm only WebGPU provides,
with Bevy's `webgpu` feature, as its own documentation says. A browser without WebGPU
gets no particles.

**Answers the picture cannot give.** Air changes per hour, the return split, the time
the slowest air takes: none of these is in the particles, all of them are in the model.
If the view is the only place a number exists, it is in the wrong place.

## Common pitfalls

- **An empty effect and a line in the log.** A shader that fails to compile is an error
  from `bevy_render::render_resource::pipeline_cache`, with an empty shader name, and
  nothing else. Show `CompiledParticleEffect::is_ready()` somewhere.
- **A component of an arithmetic expression.** `(a + b).x()` generates
  `(a) + (b).x` in 0.20.0. Take components of attributes, properties and
  function results only.
- **`textureSample` in update.** Filtered sampling exists in fragment shaders only; use
  `TextureLoadExpr` and interpolate by hand.
- **A 32-bit float velocity texture.** Hanabi's slots are filterable float textures;
  `Rgba16Float` is filterable everywhere, `Rgba32Float` is not.
- **Replacing the velocity image.** Hanabi keeps the bind group; rewrite the pixels of
  the same image, at the same size.
- **Two effects, two images.** In 0.20.0, effects with the same texture slots
  share one bind group, and with it the images of one of them. Until that is fixed, give
  effects that run together the same images.
- **A texture that is not there.** An effect whose material image is missing or still
  loading draws nothing until the image is on the GPU, and `is_ready()` still says it
  runs; a missing file shows only as "Path not found" from the asset server. Make the
  image in memory, or check `AssetServer::is_loaded_with_dependencies` for its handle.
- **Euler steps around obstacles.** Explicit Euler drifts outward on curved paths and
  draws a wake that is not there. Pass the midpoint velocity.
- **A capacity that is too small.** The init pass silently spawns nothing once the
  buffer is full. Size it with Little's law, from the model.
- **Lifetimes from taste.** A particle that dies halfway draws a false end to the flow.
  Take the lifetime from pathlines.
- **An empty view at startup.** The view needs one transit time to fill: the clean room
  takes seconds before it looks like the screenshot. Do not judge it before.
- **Too many particles in one frame.** More than 4,194,240 spawns in one frame is a
  validation error, and Bevy quits.
- **No size.** A particle without a size modifier is a quad of one world unit; in a
  scene in meters, that is a square meter of overdraw per particle.

## Summary

- Arrows show the field at points; particles show what it does: where material goes,
  how fast and where it stalls. Seeded in proportion to the flow, their density means
  something.
- Hanabi runs an effect in GPU passes: init, an indirect dispatch, update, an optional
  sort for ribbons, and an indirect draw. The CPU sends spawn counts, transforms and
  properties; nothing comes back, not even the particle count.
- An `EffectAsset` is a capacity, a spawner, a module of expressions and properties,
  and init, update and render modifiers. `SetAttributeModifier` assigns any expression
  to any attribute; there is no collision, only kill volumes.
- Write a flow formula once, generic over the arithmetic, and evaluate it on the CPU
  for arrows, pathlines and tests and as expressions on the GPU. Test the expression
  tree with a small interpreter, and the generated code where it can go wrong.
- Hanabi moves particles by Euler steps; a velocity taken half a step ahead makes them
  midpoint steps, and removes a false wake.
- Drive effects from the model: properties by name, spawner settings, `active`, and a
  velocity texture read with `TextureLoadExpr` and interpolated by hand.
- An honest view seeds in proportion to the flow, takes lifetimes from pathlines and
  capacities from Little's law, maps color to a quantity with a legend and units, and
  labels what is computed and what is illustrative.
- In the twin, the flows belong to the view: placed by the view configuration, driven
  by the stations' signals, in wall-clock time, and labeled illustrative.

## Exercises

1. **A second pipe.** Add a second pipe downstream of the first, in the particles'
   formula and the arrows, and compare the flows.
   *Hint:* potential flows superpose, but two doublets are no longer an exact solution
   (each pipe's wall leaks a little of the other's flow); measure the normal velocity on
   both surfaces with the CPU formula, and say on the panel how large it is.

2. **Air age.** Color the clean room's particles by their age instead of their speed,
   and add a legend in seconds.
   *Hint:* `Attribute::AGE` is in the update pass; set the color map's top from the
   model's slowest pathline, which `plan_view` already has.

3. **A table, not a texture.** Load the clean room's velocities from a CSV file of
   `x, y, u, v` rows on a regular grid instead of the solver, as a CFD export would
   provide them, and keep the panel's numbers honest.
   *Hint:* the flows and transits come from `RoomModel`; with a file, the supply, the
   returns and the balance must be computed from the file's velocities on the
   boundary, and the balance tells you whether the export is consistent.

4. **Streaklines in an unsteady flow.** Run `ch12_cylinder_flow -- --streaklines`, then
   make the free stream turn slowly, by up to 15 degrees, and watch the streaklines
   and the arrows disagree.
   *Hint:* rotate the formula's input and output by an angle property that a system
   changes over time; the arrows show the field now, the ribbons where earlier
   particles went.

5. **Coolant at the Drill.** Give the Drill a flow in the twin's view configuration, at
   the tip of its spindle, that runs only once the spindle is up to speed.
   *Hint:* the spindle is the Drill's `spindle` part in `twin2_make_models.rs`, in
   millimeters with Z up. Line 1's `line1.tags.csv` has no `drill.spindle_speed`: add a
   row for it in a copy of Volume 2's plant files, which stay as released, and the twin
   models it as it does the Mill's. A `zero` just below full speed in the flow's `scale`
   holds it back while the spindle runs up.
