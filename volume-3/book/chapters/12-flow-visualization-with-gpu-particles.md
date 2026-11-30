# Chapter 12 · Flow Visualization with GPU Particles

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
# GPU particles: Hanabi's release for Bevy 0.20. The default features are
# `2d`, `3d` and `gpu_tests` (a flag for Hanabi's own tests); both programs
# are plane sections drawn by a 2D camera, so this crate needs `2d` only.
bevy_hanabi = { version = "0.20.0", default-features = false, features = ["2d"] }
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
let w = ExprWriter::new();
let free_stream = w.add_property(property::FREE_STREAM, flow.free_stream.into());
let speed_max = w.add_property(property::SPEED_MAX, flow.max_speed().into());
let lifetime = w.add_property(property::LIFETIME, 1.0.into());
let jitter = w.add_property(property::JITTER, 0.0.into());
let midpoint = w.add_property(property::MIDPOINT, 1.0.into());
```

A property's type is fixed by its default value; `w.prop(handle)` reads it in an
expression. The init modifiers give each new particle its start:

```rust
// Init: a random height on the inlet edge, age zero, the model's lifetime.
// The particles of one frame are spread over the distance the free stream
// covers in a frame; started on one line, they would march in columns.
let y = (w.rand(ScalarType::Float) - w.lit(0.5)) * w.lit(2.0 * h);
let x =
    w.lit(-h) + w.rand(ScalarType::Float) * w.prop(free_stream) * w.delta_time();
let start = x.vec3(y, w.lit(0.0)).expr();
let init_position = SetAttributeModifier::new(Attribute::POSITION, start);
let init_age = SetAttributeModifier::new(Attribute::AGE, w.lit(0.0).expr());
let init_lifetime =
    SetAttributeModifier::new(Attribute::LIFETIME, w.prop(lifetime).expr());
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
// Update: the velocity is the formula at the particle's position, and
// Hanabi moves the particle by velocity * dt (explicit Euler). With the
// property `midpoint` at 1, the velocity is the field half a step ahead,
// which makes the step a midpoint step.
let field = |x, y| cylinder_velocity(&w, x, y, w.prop(free_stream), flow.radius);
let p = w.attr(Attribute::POSITION);
let (u, v) = field(p.clone().x(), p.clone().y());
let (um, vm) = midpoint_velocity(&w, p.clone().x(), p.y(), w.delta_time(), field);
let k = w.prop(midpoint);
let step_u = u.clone() + (um - u.clone()) * k.clone();
let step_v = v.clone() + (vm - v.clone()) * k;
// Illustrative only: a random velocity of up to `jitter` m/s per axis,
// drawn anew every frame. Zero unless the user asks for it. Two scalar
// random numbers, not one vector: `.x()` on an arithmetic expression
// generates invalid WGSL at this commit (see the chapter).
let noise =
    || (w.rand(ScalarType::Float) - w.lit(0.5)) * w.lit(2.0) * w.prop(jitter);
let velocity = (step_u + noise()).vec3(step_v + noise(), w.lit(0.0)).expr();
let set_velocity = SetAttributeModifier::new(Attribute::VELOCITY, velocity);
// The color shows the computed speed.
let speed = (u.clone() * u + v.clone() * v).sqrt();
let color = color_from_speed(&w, speed, w.prop(speed_max));
let set_color = SetAttributeModifier::new(Attribute::COLOR, color);
```

`SetAttributeModifier` is the general tool: it assigns any expression to any attribute,
in init or update. After the update modifiers, Hanabi moves each particle by
`velocity * dt`, its default `MotionIntegration::PostUpdate`; the velocity this code
computes is chosen so that this simple step does the right thing, as the next section
explains. Then come the kill modifiers, the render modifiers and the asset:

```rust
// Kill particles that leave the panel, or that numerical error carried
// into the pipe (where the formula does not hold).
let panel = KillAabbModifier::new(
    w.lit(Vec3::ZERO).expr(),
    w.lit(Vec3::new(h + 0.01, h + 0.01, 1.0)).expr(),
);
let pipe = KillSphereModifier::new(
    w.lit(Vec3::ZERO).expr(),
    w.lit(flow.radius * flow.radius).expr(),
)
.with_kill_inside(true);
let (size, round) = dots(&w, 0.008);

let mut module = w.finish();
module.add_texture_slot("color_map", SlotDimension::D2);

let spawner = SpawnerSettings::rate(flow.spawn_rate().into());
EffectAsset::new(capacity, spawner, module)
    .with_name("cylinder_flow")
    .with_simulation_space(SimulationSpace::Local)
    .init(init_position)
    .init(init_age)
    .init(init_lifetime)
    .update(set_velocity)
    .update(set_color)
    .update(panel)
    .update(pipe)
    .render(size)
    .render(round)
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
fn spawn_dots(
    mut commands: Commands,
    flow: Res<CylinderFlow>,
    mut images: ResMut<Assets<Image>>,
    mut effects: ResMut<Assets<EffectAsset>>,
) {
    let effect = effects.add(cylinder_effect(&flow, CAPACITY));
    commands.spawn((
        Dots,
        ParticleEffect::new(effect),
        // Texture slot 0: the color map.
        EffectMaterial {
            images: vec![images.add(lut_image())],
        },
        EffectSpawner::new(&SpawnerSettings::rate(flow.spawn_rate().into())),
        EffectProperties::default(),
        // The effect simulates in local space: the pipe's axis is its origin.
        Transform::from_translation(PARTICLES_AT.extend(0.0)),
    ));
}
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
/// One effect instance per release point; the instances share one asset, so
/// Hanabi updates them in one batch.
fn spawn_streaklines(
    mut commands: Commands,
    flow: Res<CylinderFlow>,
    mut images: ResMut<Assets<Image>>,
    mut effects: ResMut<Assets<EffectAsset>>,
) {
    let effect = effects.add(streakline_effect(&flow));
    let lut = images.add(lut_image());
    for y in SEEDS.iter().flat_map(|&y| [y, -y]) {
        let seed = EffectProperties::default()
            .with_properties([(property::SEED_Y.to_string(), y.into())]);
        commands.spawn((
            Streakline,
            ParticleEffect::new(effect.clone()),
            EffectMaterial {
                images: vec![lut.clone()],
            },
            EffectSpawner::new(&SpawnerSettings::rate(60.0.into())),
            seed,
            Transform::from_translation(PARTICLES_AT.extend(0.0)),
        ));
    }
}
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
/// The arithmetic a flow formula needs.
pub trait FieldMath {
    /// A number: an `f32` on the CPU, an expression for the GPU.
    type Num: Clone
        + Add<Output = Self::Num>
        + Sub<Output = Self::Num>
        + Mul<Output = Self::Num>
        + Div<Output = Self::Num>;

    /// A constant.
    fn lit(&self, value: f32) -> Self::Num;
}

/// Evaluate formulas on the CPU.
pub struct Cpu;

impl FieldMath for Cpu {
    type Num = f32;
    fn lit(&self, value: f32) -> f32 {
        value
    }
}

/// Build formulas as Hanabi expressions, evaluated per particle on the GPU.
impl FieldMath for ExprWriter {
    type Num = WriterExpr;
    fn lit(&self, value: f32) -> WriterExpr {
        ExprWriter::lit(self, value)
    }
}
```

`WriterExpr`, the type of Hanabi's expressions, implements the four operators, so
`ExprWriter` needs only `lit`. The formula is the superposition of a uniform stream and
a doublet, valid outside the cylinder:

```rust
/// Potential flow past a cylinder of radius `radius` at the origin, in a
/// uniform stream of speed `u_inf` along +x. Returns the velocity (u, v):
///
///   u = U (1 - R^2 (x^2 - y^2) / r^4),   v = -2 U R^2 x y / r^4
///
/// The formula is the textbook superposition of a uniform stream and a
/// doublet; it holds outside the cylinder (r >= R) only.
pub fn cylinder_velocity<M: FieldMath>(
    m: &M,
    x: M::Num,
    y: M::Num,
    u_inf: M::Num,
    radius: f32,
) -> (M::Num, M::Num) {
    let x2 = x.clone() * x.clone();
    let y2 = y.clone() * y.clone();
    let r2 = x2.clone() + y2.clone();
    // R^2 / r^4
    let k = m.lit(radius * radius) / (r2.clone() * r2);
    let u = u_inf.clone() * (m.lit(1.0) - k.clone() * (x2 - y2));
    let v = m.lit(-2.0) * u_inf * k * x * y;
    (u, v)
}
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
/// A value of the expressions the cylinder formula uses.
#[derive(Clone, Copy, Debug)]
enum V {
    S(f32),
    V3(Vec3),
}

/// Evaluate an expression of Hanabi's tree on the CPU, for one particle at
/// `position` and the property `free_stream`. Only the operations the
/// formula uses are interpreted; anything else panics.
fn eval(module: &Module, handle: ExprHandle, position: Vec3, free_stream: f32) -> V {
    let scalar = |h| match eval(module, h, position, free_stream) {
        V::S(x) => x,
        other @ V::V3(_) => panic!("expected a scalar, got {other:?}"),
    };
    match module.get(handle).expect("handle of this module") {
        Expr::Literal(literal) => match literal.value {
            Value::Scalar(ScalarValue::Float(x)) => V::S(x),
            other => panic!("literal {other:?}"),
        },
        Expr::Attribute(a) if a.attr == Attribute::POSITION => V::V3(position),
        Expr::Property(p) => {
            let name = module.get_property(p.property).unwrap().name();
            assert_eq!(name, "free_stream");
            V::S(free_stream)
        }
        Expr::Unary { op, expr } => {
            match (op, eval(module, *expr, position, free_stream)) {
                (UnaryOperator::X, V::V3(v)) => V::S(v.x),
                (UnaryOperator::Y, V::V3(v)) => V::S(v.y),
                (op, v) => panic!("unary {op:?} on {v:?}"),
            }
        }
        Expr::Binary { op, left, right } => {
            let (a, b) = (scalar(*left), scalar(*right));
            V::S(match op {
                BinaryOperator::Add => a + b,
                BinaryOperator::Sub => a - b,
                BinaryOperator::Mul => a * b,
                BinaryOperator::Div => a / b,
                other => panic!("binary {other:?}"),
            })
        }
        other => panic!("not interpreted: {other:?}"),
    }
}

#[test]
fn the_gpu_expression_computes_the_cpu_formula() {
    let flow = CylinderFlow::default();
    let w = ExprWriter::new();
    let free_stream = w.add_property("free_stream", 1.0.into());
    let p = w.attr(Attribute::POSITION);
    let (u, v) =
        cylinder_velocity(&w, p.clone().x(), p.y(), w.prop(free_stream), flow.radius);
    let (u, v) = (u.expr(), v.expr());
    let module = w.finish();

    let mut checked = 0;
    for i in -12..=12 {
        for j in -12..=12 {
            let at = Vec2::new(i as f32, j as f32) * 0.1;
            if at.length() < flow.radius {
                continue;
            }
            let free_stream = 0.7;
            let cpu = cylinder_velocity_cpu(at, free_stream, flow.radius);
            let gpu = Vec2::new(
                match eval(&module, u, at.extend(0.0), free_stream) {
                    V::S(x) => x,
                    V::V3(_) => unreachable!(),
                },
                match eval(&module, v, at.extend(0.0), free_stream) {
                    V::S(x) => x,
                    V::V3(_) => unreachable!(),
                },
            );
            assert!((gpu - cpu).length() < 1e-6, "at {at}: {gpu} vs {cpu}");
            checked += 1;
        }
    }
    assert_eq!(checked, 616);
}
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
/// At the pinned commit, a component of an arithmetic expression is written
/// without parentheses, so `.x` applies to the last operand only, and the
/// result is a vector where a scalar was meant. Where WGSL needs a scalar,
/// the shader fails to compile; where it accepts a vector, the value is
/// wrong without a word. When this test fails, Hanabi has fixed it.
#[test]
fn a_component_of_a_sum_applies_to_its_last_term() {
    let w = ExprWriter::new();
    let x = (w.attr(Attribute::POSITION) + w.attr(Attribute::VELOCITY))
        .x()
        .expr();
    let module = w.finish();
    let particles = ParticleLayout::new()
        .append(Attribute::POSITION)
        .append(Attribute::VELOCITY)
        .build();
    let (properties, textures) = (PropertyLayout::default(), TextureLayout::default());
    let mut writer =
        ShaderWriter::new(ModifierContext::Update, &properties, &particles, &textures);
    let code = writer.eval(&module, x).unwrap();
    assert_eq!(code, "(particle.position) + (particle.velocity).x");
}
```

Hanabi 0.19.0 has the same code, so this is not new with the port. Until it is fixed,
take components only of attributes, properties and function results (`mix`, `normalize`,
`clamp` and the like are written as calls), and never of an arithmetic expression; the
chapter's jitter now draws two random scalars. And make an effect that fails visible:
`CompiledParticleEffect::is_ready()` stays false while the init or update pipeline is
missing, so each program's panel says whether its effects run:

```rust
/// A status line for a panel: do the effects run? An effect whose init or
/// update shader failed to compile never becomes ready and draws nothing,
/// and the only other sign of it is an error in the log.
pub fn effect_status(
    ui: &mut egui::Ui,
    effects: &Query<&CompiledParticleEffect>,
    elapsed_s: f32,
) {
    let total = effects.iter().count();
    let ready = effects.iter().filter(|e| e.is_ready()).count();
    if ready == total {
        ui.label(format!("GPU effects: {ready} of {total} ready"));
    } else if elapsed_s < 5.0 {
        ui.label("GPU effects: compiling shaders");
    } else {
        let missing = total - ready;
        let text = format!("GPU effects: {missing} of {total} NOT READY, see the log");
        ui.colored_label(egui::Color32::from_rgb(230, 90, 70), text);
    }
}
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
/// Where a particle released `y0` above the axis leaves the panel, moved in
/// steps of 1/60 s as the GPU moves it: by `velocity(p) * dt`.
fn exit_height(flow: &CylinderFlow, y0: f32, midpoint: bool) -> f32 {
    let dt = 1.0 / 60.0;
    let mut p = Vec2::new(-flow.half_width, y0);
    while p.x < flow.half_width {
        let (u, v) = if midpoint {
            let field =
                |x, y| cylinder_velocity(&Cpu, x, y, flow.free_stream, flow.radius);
            midpoint_velocity(&Cpu, p.x, p.y, dt, field)
        } else {
            cylinder_velocity(&Cpu, p.x, p.y, flow.free_stream, flow.radius)
        };
        p += dt * Vec2::new(u, v);
    }
    p.y
}

#[test]
fn euler_steps_drift_off_the_streamline_and_midpoint_steps_do_not() {
    let flow = CylinderFlow::default();
    // In potential flow past a cylinder, a streamline leaves at the height
    // it came in at (the flow is symmetric front to back).
    for (y0, euler_at_least) in [(0.01, 0.04), (0.05, 0.069), (0.2, 0.204)] {
        let euler = exit_height(&flow, y0, false);
        let midpoint = exit_height(&flow, y0, true);
        assert!(euler > euler_at_least, "Euler from {y0}: {euler}");
        assert!(
            (midpoint - y0).abs() < 0.0002,
            "midpoint from {y0}: {midpoint}"
        );
    }
}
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
/// The velocity that turns one explicit Euler step of `dt` into a midpoint
/// step (second-order Runge-Kutta): the field half a step ahead,
/// at p + v(p) dt / 2. Hanabi moves a particle by velocity * dt; given this
/// velocity, its step is the midpoint method's.
pub fn midpoint_velocity<M: FieldMath>(
    m: &M,
    x: M::Num,
    y: M::Num,
    dt: M::Num,
    field: impl Fn(M::Num, M::Num) -> (M::Num, M::Num),
) -> (M::Num, M::Num) {
    let (u, v) = field(x.clone(), y.clone());
    let half = dt * m.lit(0.5);
    field(x + u * half.clone(), y + v * half)
}
```

With it, the particle released at 1 cm leaves at 1.017 cm. The price is a second
evaluation of the formula per particle and frame. The effect computes both velocities
and mixes them with the property `midpoint`, which the panel's "Euler steps" switch sets
to 0, so you can watch the false wake appear.

## Driving particles from the model

The cylinder flow's model is a resource, `CylinderFlow`, in `src/cylinder.rs`:

```rust
/// A pipe of radius `radius` in a uniform cross flow of `free_stream` m/s,
/// shown in a square panel of half-width `half_width` around the pipe.
#[derive(Resource, Clone, Copy, Debug)]
pub struct CylinderFlow {
    /// Free-stream speed U, m/s.
    pub free_stream: f32,
    /// Pipe radius R, m.
    pub radius: f32,
    /// Half the panel's width and height, m.
    pub half_width: f32,
    /// Particles per square meter of the panel, the seeding density.
    pub particles_per_m2: f32,
}
```

When the slider changes the free-stream speed, one system passes the model's answers to
the effects:

```rust
/// Give the effects what the model says for the current free-stream speed:
/// the speed itself, the top of the color map, the lifetime, and, for the
/// dots, the spawn rate that keeps the seeding density.
fn drive_effects(
    flow: Res<CylinderFlow>,
    mut effects: Query<(&mut EffectProperties, &mut EffectSpawner, Has<Dots>)>,
) {
    for (mut properties, mut spawner, is_dots) in &mut effects {
        properties.set(property::FREE_STREAM, flow.free_stream.into());
        properties.set(property::SPEED_MAX, flow.max_speed().into());
        properties.set(property::LIFETIME, flow.lifetime(AXIS_GAP).into());
        if is_dots {
            spawner.settings = SpawnerSettings::rate(flow.spawn_rate().into());
        }
    }
}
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
/// One fan filter unit in the ceiling.
#[derive(Clone, Copy, Debug)]
pub struct Ffu {
    /// Left and right edge of its face, m from the left wall.
    pub x: (f32, f32),
    /// Face velocity when running, m/s (0.45 is typical).
    pub face_velocity: f32,
    /// Whether it runs.
    pub on: bool,
}

/// The room, as built: dimensions, the FFUs, the machine and the returns.
#[derive(Clone, Debug)]
pub struct RoomLayout {
    /// Width and height of the section, m.
    pub size: Vec2,
    /// Depth of the section, m: one row of FFUs, for flows in m^3/h.
    pub depth: f32,
    /// Grid cell size, m.
    pub cell: f32,
    pub ffus: Vec<Ffu>,
    /// The machine, standing on the floor.
    pub machine: Rect,
    /// Bottom and top edge of the return grilles in both walls, m.
    pub returns: (f32, f32),
}

impl Default for RoomLayout {
    fn default() -> Self {
        let ffu = |x0: f32| Ffu {
            x: (x0, x0 + 1.2),
            face_velocity: 0.45,
            on: true,
        };
        Self {
            size: Vec2::new(6.0, 3.0),
            depth: 0.6,
            cell: 0.05,
            ffus: vec![ffu(0.3), ffu(1.7), ffu(3.1), ffu(4.5)],
            machine: Rect::new(3.2, 0.0, 4.6, 1.1),
            returns: (0.05, 0.65),
        }
    }
}
```

The model, `RoomModel` in `src/room.rs`, computes potential flow on a grid of 5 cm cells:
the velocity is the gradient of a potential that satisfies Laplace's equation. The FFUs'
faces are inflows of known velocity, the return grilles are outlets at one common
potential, and walls, ceiling, floor and machine let nothing through. The outlets'
condition matters: it does not prescribe how the air divides between the two returns, so
the split comes out of the solution. The solver is successive over-relaxation, in `f64`,
with each fluid cell's flows through its four faces summing to zero:

```rust
/// Solve Laplace's equation for the potential by successive
/// over-relaxation, starting from the current potential (a warm start
/// after a small change), then derive velocities and flows.
///
/// For each fluid cell, the outward flows through its four faces sum to
/// zero: (phi_n - phi) / h to a fluid neighbor, nothing through a wall,
/// -v through an FFU's face, and -2 phi / h through a return grille,
/// where the potential is zero on the face.
pub fn solve(&mut self) {
    let start = Instant::now();
    let g = self.grid;
    let h = g.cell;
    // Per fluid cell: its fluid neighbors, the denominator and the source.
    let mut cells = Vec::new();
    for j in 0..g.ny {
        for i in 0..g.nx {
            let k = g.index(i, j);
            if self.solid[k] {
                continue;
            }
            let (mut neighbors, mut weight, mut source) = (Vec::new(), 0.0, 0.0f64);
            for face in self.faces(i, j) {
                match face {
                    Face::Fluid(n) => {
                        neighbors.push(n);
                        weight += 1.0;
                    }
                    Face::Wall => {}
                    Face::Inflow(v) => source -= f64::from(v * h),
                    Face::Outlet => weight += 2.0,
                }
            }
            cells.push((k, neighbors, weight, source));
        }
    }
    let omega = 1.95;
    let tolerance = 1e-7;
    let mut iterations = 0;
    let mut last_change = f64::MAX;
    while last_change > tolerance && iterations < 20_000 {
        last_change = 0.0;
        for (k, neighbors, weight, source) in &cells {
            let sum: f64 = neighbors.iter().map(|&n| self.phi[n]).sum();
            let target = (sum + source) / weight;
            let change = omega * (target - self.phi[*k]);
            self.phi[*k] += change;
            last_change = last_change.max(change.abs());
        }
        iterations += 1;
    }
    self.derive_velocities();
    self.stats = SolveStats {
        iterations,
        last_change: last_change as f32,
        millis: start.elapsed().as_secs_f32() * 1000.0,
    };
}
```

In `f32`, the solve never gets below a change of 4.2e-6 in 20,000 iterations, 1.1
seconds of solving: the potential's values are around 1, and its changes from one
iteration to the next drown in rounding. In `f64`, it converges in 2,185 iterations,
about 150 ms in the dev profile on this machine.

The velocities go to the GPU as a texture, one texel per cell:

```rust
// One texel per grid cell: (u, v) in m/s in the red and green channels.
// Rgba16Float can be filtered, which Hanabi's texture slots require of a
// float texture. The main world keeps the image (the default usages), so
// that the model can rewrite it.
let grid = model.grid();
let velocity = images.add(Image::new_fill(
    Extent3d {
        width: grid.nx as u32,
        height: grid.ny as u32,
        depth_or_array_layers: 1,
    },
    TextureDimension::D2,
    &[0; 8],
    TextureFormat::Rgba16Float,
    RenderAssetUsages::default(),
));
commands.insert_resource(VelocityTexture(velocity.clone()));
```

Hanabi binds every non-depth slot as a filterable float texture with a filtering
sampler, so the format must be filterable. `Rgba16Float` is, on every GPU; a 32-bit float
format is not filterable on all of them. Half precision keeps three significant digits,
plenty for a picture. A system writes the model's velocities whenever the model changes:

```rust
/// Write the model's cell velocities into the texture. Bevy 0.20 copies the
/// new pixels into the same GPU texture, so the bind group Hanabi made for
/// the effect stays valid.
fn upload_velocity(
    model: Res<RoomModel>,
    texture: Res<VelocityTexture>,
    mut images: ResMut<Assets<Image>>,
) -> Result {
    let grid = model.grid();
    let mut image = images.get_mut(&texture.0).ok_or("no velocity texture")?;
    for j in 0..grid.ny {
        for i in 0..grid.nx {
            let v = model.cell_velocity(i, j);
            let texel = Color::linear_rgba(v.x, v.y, 0.0, 1.0);
            image.set_color_at(i as u32, j as u32, texel)?;
        }
    }
    Ok(())
}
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
/// The clean room's velocity at the particle's position, bilinearly
/// interpolated between the four nearest cell centers of the velocity
/// texture. `textureLoad` reads one texel without filtering, so the
/// interpolation is written out.
fn room_velocity(w: &ExprWriter, room: &RoomModel) -> WriterExpr {
    let grid = room.grid();
    let p = w.attr(Attribute::POSITION);
    // Position in cell units, relative to the first cell's center.
    let g = p.clone().x().vec2(p.y()) / w.lit(grid.cell) - w.lit(0.5);
    let last = Vec2::new(grid.nx as f32 - 2.0, grid.ny as f32 - 2.0);
    let i0 = g.clone().floor().clamp(w.lit(Vec2::ZERO), w.lit(last));
    let f = (g - i0.clone()).clamp(w.lit(Vec2::ZERO), w.lit(Vec2::ONE));
    let load = |offset: Vec2| {
        let texel = (i0.clone() + w.lit(offset)).cast(VectorType::VEC2U).expr();
        w.push(Expr::TextureLoad(TextureLoadExpr {
            slot_index: VELOCITY_SLOT,
            slot_dimension: SlotDimension::D2,
            coordinates: texel,
            array_index: None,
            mip_level: None,
        }))
    };
    let bottom = load(Vec2::ZERO).mix(load(Vec2::X), f.clone().x());
    let top = load(Vec2::Y).mix(load(Vec2::ONE), f.clone().x());
    bottom.mix(top, f.y())
}
```

The CPU model has the same lookup, `RoomModel::velocity_at`, with the same clamping at
the edges, and a test checks that it reproduces the cell values; the model's pathlines
and the particles therefore move through the same field. Outside the grid the clamped
lookup returns the edge cells' velocity, so particles leaving through a return grille
keep going until the room's kill box removes them.

Each FFU is an effect instance, sitting at the center of its face, and all four share one
asset, so Hanabi updates them in one batch:

```rust
let lut = images.add(lut_image());
let layout = model.layout();
let width = layout.ffus[0].x.1 - layout.ffus[0].x.0;
let effect = effects.add(room_effect(&model, width, CAPACITY));
for (index, ffu) in layout.ffus.iter().enumerate() {
    let center = Vec2::new((ffu.x.0 + ffu.x.1) / 2.0, size.y - 0.5 * grid.cell);
    commands.spawn((
        FfuEmitter(index),
        ParticleEffect::new(effect.clone()),
        // Slot 0 is the color map, slot 1 the velocity field.
        EffectMaterial {
            images: vec![lut.clone(), velocity.clone()],
        },
        EffectSpawner::new(&SpawnerSettings::rate(0.0.into())),
        EffectProperties::default(),
        Transform::from_translation(center.extend(0.0)),
    ));
}
```

A system then gives each FFU what the model says, whenever the model changes, which the
keys 1 to 4 and the panel's switches and slider do:

```rust
/// Each FFU's spawn rate follows its flow, so that every particle stands for
/// the same volume of air; a stopped FFU spawns nothing.
fn drive_emitters(
    model: Res<RoomModel>,
    plan: Res<ViewPlan>,
    mut emitters: Query<(&FfuEmitter, &mut EffectSpawner, &mut EffectProperties)>,
) {
    for (emitter, mut spawner, mut properties) in &mut emitters {
        let rate = PARTICLES_PER_M2 * model.ffu_section_flow(emitter.0);
        spawner.settings = SpawnerSettings::rate(rate.into());
        spawner.reset();
        spawner.active = model.layout().ffus[emitter.0].on;
        properties.set(property::LIFETIME, plan.lifetime.into());
        properties.set(property::SPEED_MAX, model.color_scale_max().into());
        // Past its capacity, an effect stops spawning without a word, and
        // the picture thins out where it should not.
        if let Some(transit) = plan.transits[emitter.0] {
            let alive = rate * transit.mean_residence(plan.lifetime);
            if alive > 0.9 * CAPACITY as f32 {
                warn!("FFU {}: {alive:.0} particles near capacity", emitter.0 + 1);
            }
        }
    }
}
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
/// Ask the model how long the air from each FFU takes to leave. The slowest
/// pathline, plus 10 %, is the particles' lifetime; with it, Little's law
/// says how many particles are alive at once.
fn plan_view(model: Res<RoomModel>, mut plan: ResMut<ViewPlan>) {
    let ffus = &model.layout().ffus;
    plan.transits = ffus
        .iter()
        .enumerate()
        .map(|(i, ffu)| ffu.on.then(|| model.transit(i, 40, 60.0)))
        .collect();
    let slowest = plan
        .transits
        .iter()
        .flatten()
        .map(|t| t.max_s)
        .fold(0.0, f32::max);
    plan.lifetime = 1.1 * slowest;
    plan.alive = plan
        .transits
        .iter()
        .enumerate()
        .filter_map(|(i, &transit)| {
            let transit = transit?;
            let rate = PARTICLES_PER_M2 * model.ffu_section_flow(i);
            Some(rate * transit.mean_residence(plan.lifetime))
        })
        .sum();
}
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
#[test]
fn what_the_ffus_supply_leaves_through_the_returns() {
    let mut model = RoomModel::new(RoomLayout::default());
    for off in [None, Some(3), Some(1)] {
        if let Some(i) = off {
            model.set_ffu(i, false);
        }
        let flows = model.flows();
        let imbalance = (flows.exhaust() - flows.supply()) / flows.supply();
        assert!(imbalance.abs() < 1e-4, "FFU {off:?} off: {imbalance:e}");
    }
    // FFUs 2 and 4 off: what FFUs 1 and 3 supply.
    let supply = model.flows().supply();
    assert!(
        (supply - 2.0 * 0.45 * 1.2 * 0.6 * 3600.0).abs() < 1.0,
        "{supply}"
    );
}
```

The pipe has its own version of the lifetime question. `CylinderFlow::transit_time`
integrates a pathline from the inlet edge: a particle released 1 m from the axis crosses
the panel in 2.36 s, one at 10 cm in 2.52 s, at 1 cm in 2.95 s, at 1 mm in 3.41 s, at
0.1 mm in 3.87 s, and one on the axis never arrives. The time grows like the logarithm
of the distance from the dividing streamline, without bound, so no lifetime lets every
particle around. The program gives up on those released within 1 cm of the axis, 0.8 %
of them, and says so on the panel:

```rust
/// Lifetime that lets every particle released at least `gap` from the
/// dividing streamline (y = 0) cross the panel, plus 10 %. Closer to the
/// axis, the transit time grows without bound: those particles stall at
/// the front stagnation point and die there.
pub fn lifetime(&self, gap: f32) -> f32 {
    let slowest = self
        .transit_time(gap, 1000.0 / self.free_stream)
        .expect("a particle off the axis gets around the pipe");
    1.1 * slowest
}

/// Spawn rate on the inlet edge that keeps `particles_per_m2` in the
/// panel: the free stream carries U * 2 h square meters per second
/// through an inlet of height 2 h.
pub fn spawn_rate(&self) -> f32 {
    self.particles_per_m2 * self.free_stream * 2.0 * self.half_width
}
```

**Size the capacity from the model.** By Little's law, from Volume 1's twin, the number
of particles alive is the spawn rate times the mean time each spends in the view. The
model knows both; the GPU, which would know the count, does not tell. The clean room's
four effects hold about 18,700 particles together, each FFU's well under its 16,384
slots, and a test fails if a layout change makes one too small:

```rust
#[test]
fn the_effects_capacity_holds_the_particles_alive() {
    // The numbers of ch12_cleanroom: 1,200 particles per m^2, 16,384 each.
    let model = RoomModel::new(RoomLayout::default());
    let transits: Vec<_> = (0..4).map(|i| model.transit(i, 40, 60.0)).collect();
    let lifetime = 1.1 * transits.iter().map(|t| t.max_s).fold(0.0, f32::max);
    for (i, transit) in transits.iter().enumerate() {
        let rate = 1200.0 * model.ffu_section_flow(i);
        // Little's law: alive = arrival rate x mean time in the system.
        let alive = rate * transit.mean_residence(lifetime);
        assert!(alive < 16_384.0 * 0.9, "FFU {}: {alive}", i + 1);
    }
}
```

**Map color to a quantity, with a legend and units.** The particles look their color up
in a 256-texel texture made from the viridis polynomial of Volume 1, Chapter 20, and the
legend is drawn from the same function, with the scale's top passed to the effect as the
property `speed_max`:

```rust
/// The color map as a 256 x 1 texture, for the particles' update pass. The
/// format is sRGB, so the GPU converts every texel to linear color on load,
/// which is what Hanabi's `COLOR` attribute holds.
pub fn lut_image() -> Image {
    let data = (0..LUT_SIZE)
        .flat_map(|i| {
            let t = i as f32 / (LUT_SIZE - 1) as f32;
            viridis(t).to_srgba().to_u8_array()
        })
        .collect();
    Image::new(
        Extent3d {
            width: LUT_SIZE,
            height: 1,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    )
}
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
ui.label(
    "Computed: potential flow on a 5 cm grid. Inviscid: no \
     turbulence and no wake behind the machine.",
);
```

Potential flow conserves mass and gets the big picture right, the split around the
machine and between the returns, but real air separates at the machine's edges and
mixes. The cylinder program states the Reynolds number from its model, 26,667 for a
400 mm pipe in 1 m/s of air, at which a real pipe sheds a turbulent wake; the picture
shows none. And its "jitter" switch adds random motion to every particle, which looks
like turbulence and is not; the moment it is on, the panel's title changes:

```rust
/// Pass the motion settings to the dots, and say in the title what the
/// motion is: computed, or not.
fn apply_motion(
    motion: Res<Motion>,
    mut dots: Query<&mut EffectProperties, With<Dots>>,
    streaklines: Query<(), With<Streakline>>,
    mut title: Query<&mut Text2d, With<ParticlesTitle>>,
) -> Result {
    let text = if !streaklines.is_empty() {
        "Streaklines: ribbons from 16 points"
    } else if motion.jitter > 0.0 {
        "Particles: ILLUSTRATIVE, random jitter added"
    } else if motion.euler {
        "Particles: computed motion, Euler steps"
    } else {
        "Particles: computed motion"
    };
    title.single_mut()?.0 = text.into();
    for mut properties in &mut dots {
        properties.set(property::JITTER, motion.jitter.into());
        let midpoint = if motion.euler { 0.0 } else { 1.0 };
        properties.set(property::MIDPOINT, midpoint.into());
    }
    Ok(())
}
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
// Without a window nothing paces the frames: wait for the GPU at the end
// of every frame, so that the frame time includes its work.
app.sub_app_mut(RenderApp).add_systems(
    Render,
    (|device: Res<RenderDevice>| {
        let _ = device.poll(PollType::wait_indefinitely());
    })
    .in_set(RenderSystems::Cleanup),
);
```

```sh
cargo run -p ch12-flow-particles --example ch12_particle_budget
```

```text
particles   frame time: mean    worst    GPU memory
        0        1.35 ms     2.04 ms        0 MB
    10000        1.66 ms     2.01 ms        0 MB
   100000        1.87 ms     2.22 ms        5 MB
  1000000        7.28 ms     8.25 ms       48 MB
  2000000       12.57 ms    13.89 ms       96 MB
  4000000       24.75 ms    27.18 ms      192 MB
1260 frames in 9.2 s
```

The means are over 120 frames per level, in the dev profile (Bevy and Hanabi optimized,
as the workspace builds them), on an Apple M4 Pro with Metal, which is not a mid-range
laptop GPU: the numbers do not carry over, and a slower GPU needs its own run. Here, beyond a fixed cost, each million
particles adds about 5.8 ms: the clean room's 18,700 particles and the cylinder's 35,000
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
# Flows at the stations, in builds with `particles` (Volume 3, Chapter 12),
# by station type. `at` is where a flow leaves the model, in the model
# file's units and axes (mm, Z up); `active` (by default `busy`) and `scale`
# name the station's signals by suffix. Coolant falls from the Mill's
# spindle while it works, with its speed; vapor rises from the Wash
# station's stack while it works, with the bath's temperature above the
# hall's.
[flows.mill]
kind = "coolant"
at = [0.0, -50.0, 1040.0]
scale = { signal = "spindle_speed", full = 12000.0 }

[flows.wash]
kind = "vapor"
at = [500.0, 0.0, 1800.0]
scale = { signal = "tank_temp", zero = 25.0, full = 60.0 }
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
/// The strength of a flow, from its signals' readings: `None` (off) unless
/// `active` reads true, else the scale signal's place between `zero` and
/// `full`, in steps of 5 % so that a spindle running up does not reset the
/// spawner every frame. A signal that is missing or not good counts as
/// off: the view shows no flow it cannot vouch for.
pub fn strength(
    active: Option<&Reading>,
    scale: Option<(&FlowScale, Option<&Reading>)>,
) -> Option<f32> {
    fn good(reading: Option<&Reading>) -> Option<&Reading> {
        reading.filter(|r| r.quality.is_good())
    }
    if good(active)?.value.as_bool() != Some(true) {
        return None;
    }
    let Some((scale, reading)) = scale else {
        return Some(1.0);
    };
    let value = good(reading)?.value.as_number()?;
    let fraction = ((value - scale.zero) / (scale.full - scale.zero)).clamp(0.0, 1.0);
    Some(((fraction * 20.0).round() / 20.0) as f32)
}
```

Because they are read from signals, the effects work the same whether the simulation, a
replay or a device feeds them. One clock needs care. The twin runs ten times faster than
real time by speeding up Bevy's virtual clock, and Hanabi's simulation clock runs on the
virtual clock, so the coolant would fall ten times too fast. The piece runs Hanabi's
clock at the inverse of the line's speed:

```rust
/// Hanabi's clock runs on the virtual clock, which the line's speed sets;
/// at its inverse, the flows move in wall-clock time while the line runs
/// ten times faster, and still stop when it pauses.
fn wall_clock(
    speed: Single<&SimSpeed, (With<ProductionLine>, Changed<SimSpeed>)>,
    mut time: ResMut<Time<EffectSimulation>>,
) {
    if speed.0 > 0.0 {
        time.set_relative_speed_f64(1.0 / speed.0);
    }
}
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
