# Chapter 19 · Gizmos: Immediate-Mode Plots and Instruments

Chapter 18 described scenes the retained way: you spawn an entity with a mesh, a
material and a transform, and it stays until you change it. That is the right
model for things with an identity, such as machines, bars in a chart or samples
in a scatter plot. It is the wrong model for a lot of what simulation and tool
developers draw all day: a trace of the last ten seconds of a signal, the
velocity vector of every particle, a bounding box around whatever is selected,
a measurement grid, a tangent line that follows the mouse. These shapes are
recomputed from scratch every frame. Giving each one an entity, a mesh asset and
a lifecycle would be pure ceremony.

Bevy's answer is **gizmos**: an immediate-mode line-drawing API. In any system
you say "draw this line, this circle, this arrow, this text, now", and it appears
for exactly one frame. If you have used Dear ImGui's draw lists, Processing,
matplotlib in an animation loop or an oscilloscope, the model will feel natural.
Gizmos are also fast enough for live plots with thousands of points, and they
come with a retained variant for static geometry that would be wasteful to
resubmit every frame.

This chapter builds two instruments: a three-channel oscilloscope for machine
sensors, drawn entirely with 2D gizmos, and a 3D view of a magnetic dipole field
with arrows, field lines and a moving probe that shows the local field vector and
its plane of rotation.

**In this chapter you will learn:**
- the immediate-mode model of gizmos and what happens to a gizmo between your
  system and the screen
- the drawing vocabulary in 2D and 3D: lines, strips, arrows, circles, arcs,
  rectangles, grids, axes, curves and stroke-font text
- how to configure line width, style, joints and depth bias, and how custom
  config groups turn gizmos into switchable layers
- retained gizmos (`GizmoAsset` plus the `Gizmo` component) for static geometry
- how to structure a live plot: ring buffers filled in `FixedUpdate`, auto-scaled
  axes and "nice" tick values
- how to draw oriented vectors and planes, the building blocks of geometric
  visualizations

## Immediate mode in a retained world

### A first gizmo

The `Gizmos` system parameter is all you need. This system draws a 3D grid, a
circle and an arrow every frame:

```rust
fn draw(mut gizmos: Gizmos, time: Res<Time>) {
    let tip = Vec3::new(time.elapsed_secs().cos(), 1.0, time.elapsed_secs().sin());
    gizmos.arrow(Vec3::ZERO, tip, Color::srgb(1.0, 0.8, 0.2));
    gizmos.circle(Isometry3d::IDENTITY, 1.0, Color::WHITE);
    gizmos.grid(
        Isometry3d::from_rotation(Quat::from_rotation_x(FRAC_PI_2)),
        UVec2::splat(10),
        Vec2::splat(0.5),
        Color::srgb(0.3, 0.3, 0.3),
    );
}
```

There is nothing to spawn and nothing to despawn. Stop calling `gizmos.arrow`
and the arrow is gone the next frame. Add the system to `Update`, add a camera
(2D or 3D, gizmos are drawn by both) and you are done. `GizmoPlugin` is part of
`DefaultPlugins`.

### What happens under the hood

Immediate mode in an engine built around a retained World sounds like a
contradiction, so it is worth seeing how Bevy reconciles the two.

![Immediate gizmos are buffered per system, merged per config group and turned into a GizmoAsset in Last every frame; retained gizmos build a GizmoAsset once and reference it from a component.](../images/ch19-gizmo-flow.svg)

1. `Gizmos` is a custom system parameter whose storage is a `Deferred` buffer
   local to the system (the same mechanism `Commands` uses, Chapter 5). Drawing
   only pushes positions and colors into that buffer. Because nothing shared is
   touched, any number of gizmo-drawing systems can run in parallel.
2. At the next sync point the buffers are appended to a `GizmoStorage`
   resource. There is one storage per **config group** (more on groups below).
3. In the `Last` schedule, a system moves each storage's vertices into a
   `GizmoAsset`, one asset per group, and marks it modified.
4. The render world extracts the modified assets like any other asset and draws
   every pair of points as an instanced, screen-space quad: that is why gizmo
   lines have a width in *pixels* and, unless you enable perspective lines
   (below), look equally thick at any distance.

So "immediate mode" is an API over a retained mechanism: the asset is rebuilt
every frame from what your systems submitted. Two practical rules follow. Gizmos
must be drawn *before* `Last` to show up (any system in `Update`, `PostUpdate`
or `FixedUpdate` is fine), and the cost of a gizmo is the cost of its vertices,
paid again every frame.

Gizmos drawn in `FixedUpdate` get special treatment. Since the fixed schedule
may run zero, one or several times per frame, Bevy keeps a separate storage for
it and clears that storage only when the fixed loop actually runs. A gizmo drawn
in `FixedUpdate` therefore stays visible until the next fixed step instead of
flickering. You rarely need to think about this, but it means you can draw
debug output right where your simulation computes it.

> [!TIP]
> For code that is not a system at all (a helper deep inside a numerical
> library, a callback), Bevy also offers a global buffer: `gizmo().line(...)`
> locks a process-wide `GizmoBuffer` that is flushed into the default group each
> frame. It is convenient for debugging; in normal code prefer the system
> parameter, which does not need a lock.

## The drawing vocabulary

Every method takes a color (anything `Into<Color>`) and most take the shape's
placement as an *isometry*: a translation plus a rotation (`Isometry3d`,
`Isometry2d`). A plain `Vec3` or `Quat` converts into an `Isometry3d`, so
`gizmos.sphere(position, 0.5, color)` works directly.

### Lines, strips and arrows

| Method | Draws |
|---|---|
| `line(a, b, color)` | a segment; `line_gradient` blends two colors |
| `ray(origin, vector, color)` | a segment from a point along a vector |
| `linestrip(points, color)` | a polyline through an iterator of points |
| `lineloop(points, color)` | a closed polyline |
| `linestrip_gradient(points)` | a polyline with a color per point |
| `arrow(a, b, color)` | a segment with a four-way tip at `b` |
| `axes(transform, length)` | the local X, Y, Z axes as red, green, blue arrows |
| `curve_3d(curve, times, color)` | samples a `Curve<Vec3>` at the given times |

`arrow` returns a builder: `.with_tip_length(l)` sets the tip size and
`.with_double_end()` adds a tip at the start. The four tip segments point in
different directions so that the arrow reads correctly from any viewpoint.
Builders draw when they are dropped, so the usual pattern is a single chained
expression ending in `;`.

`axes` takes anything that implements `TransformPoint`: a `Transform`, a
`GlobalTransform`, a matrix or an isometry. Passing an entity's
`GlobalTransform` is the quickest way to visualize its local frame, which is
invaluable when you are debugging rotations or a chain of parent transforms.

### Shapes

| Method | Draws (with identity isometry) |
|---|---|
| `circle(iso, r, color)`, `ellipse(iso, half_size, color)` | in the XY plane (normal +Z) |
| `rect(iso, size, color)`, `rounded_rect(...)` | in the XY plane (normal +Z) |
| `grid(iso, cells, spacing, color)` | a 2D grid in the XY plane (normal +Z) |
| `arc_3d(angle, r, iso, color)` | an arc in the **XZ** plane (normal +Y), counterclockwise from +X |
| `sphere(iso, r, color)` | three great circles |
| `cube(transform, color)`, `aabb_3d(aabb, transform, color)` | box edges |
| `grid_3d(iso, cells, spacing, color)` | a 3D lattice |
| `cross(iso, half_size, color)` | a small 3D cross marker |
| `primitive_3d(&shape, iso, color)` | outline of a 3D shape primitive |

Round shapes take a `.resolution(n)` builder method (the number of segments;
32 by default for circles). Grids take `.skew(...)` and `.outer_edges()`.

Pay attention to the planes in the second column. Most flat shapes lie in their
local XY plane, but `arc_3d` lies in its local XZ plane. To align a flat shape
with a direction `n`, build its rotation with `Quat::from_rotation_arc(Vec3::Z,
n)` for circles, rectangles and grids, but with `Quat::from_rotation_arc(Vec3::Y,
n)` for arcs. The vector field example has a comment exactly where this matters.
To lay a grid flat on the ground, rotate it a quarter turn about X.

### 2D variants

Every method has a 2D sibling with a `_2d` suffix (`line_2d`, `linestrip_2d`,
`circle_2d`, `rect_2d`, `grid_2d`, `arrow_2d`, `axes_2d`, `arc_2d`, `text_2d`,
...). They take `Vec2` points and `Isometry2d` placements and draw at z = 0. They
are not a separate system: a 2D gizmo is a 3D gizmo in the XY plane, which a
`Camera2d` happens to look at. In 2D, depth does not matter, so the depth bias
discussed below has no effect.

### Text gizmos

Since 0.19, gizmos can also write. `text` and `text_2d` draw a string with a
built-in *stroke font*: each glyph is a handful of line strips, exactly like the
lines of an engineering plotter.

```rust
gizmos.text_2d(
    Vec2::new(-400.0, 300.0), // position (an Isometry2d)
    "Motor current (A)",
    13.0,                     // glyph height, in world units
    Vec2::new(-0.5, 0.0),     // anchor: left edge, vertically centered
    Color::srgb(1.0, 0.8, 0.25),
);
```

The anchor is a normalized point of the text block: `(0, 0)` is the center,
`(-0.5, 0.5)` the top-left corner and `(0.5, -0.5)` the bottom-right corner, so
`(0.5, 0.0)` right-aligns a tick label against an axis. `text_sections` and
`text_sections_2d` take several `(text, color)` pairs drawn on one baseline.

The size is in world units. With a 2D camera at its default scaling, a world unit
is a pixel; in 3D, a size of `0.2` means 20 centimeters if you think in meters.
Text gizmos are ordinary lines, so they obey their group's line width and depth
bias, are drawn in 3D space with perspective, and cost a few dozen vertices per
character. The font is fixed and covers printable ASCII only.

How do they compare with the other text options of Chapter 18? `Text2d` and UI
text are real typography: proportional fonts, any Unicode your font covers,
crisp rendering. Text gizmos win when the text belongs to geometry and changes
every frame (tick labels on an auto-scaling axis, a measurement next to a moving
probe), when you want zero setup, or when you are already drawing everything
else with gizmos. The oscilloscope below uses them for all of its text, so you
can judge the result in the screenshot.

To make 3D text face the viewer (a *billboard*), give it the camera's rotation.
The text is drawn in its local XY plane, and the camera looks along its local
-Z, so the two planes are parallel:

```rust
gizmos.text(
    Isometry3d::new(label_position, camera_transform.rotation),
    "|B| = 0.048", 0.2, Vec2::ZERO, Color::WHITE,
);
```

## Configuring gizmos

### GizmoConfig

How lines look is not specified per call but per **config group**, through a
`GizmoConfig`:

| Field | Meaning |
|---|---|
| `enabled` | draw this group at all (default `true`) |
| `line.width` | width in pixels (default 2.0) |
| `line.perspective` | in 3D, scale the width with distance (width is then at the near plane) |
| `line.style` | `Solid`, `Dotted`, or `Dashed { gap_scale, line_scale }` |
| `line.joints` | how strip segments meet: `None`, `Miter`, `Bevel`, `Round(n)` |
| `depth_bias` | from -1 to 1: shift lines toward (negative) or away from the camera |
| `render_layers` | which cameras draw the group (render layers, Chapter 24) |

Thick polylines need joints; without them, each segment is a separate
rectangle and you see notches at every corner. `GizmoLineJoint::Round(4)` is a
good default for traces.

`depth_bias` solves a classic problem. Lines drawn exactly on a surface (a
wireframe over a mesh, a grid on a floor) z-fight with it, flickering in and
out. A small negative bias such as `-0.01` pulls the lines in front. A bias of
`-1.0` makes a group *always* visible, drawn over everything: perfect for
instrument overlays that must never be hidden by the geometry they measure.

### Config groups are layers

A config group is a type. Define one by deriving `GizmoConfigGroup` (it also
needs `Default` and `Reflect`), register it with `app.init_gizmo_group::<T>()`,
or with `app.insert_gizmo_config(T, config)` to set its configuration at the
same time, and draw into it with `Gizmos<T>`. Plain `Gizmos` is
`Gizmos<DefaultGizmoConfigGroup>`.

```rust
/// Thin dashed lines for the measurement grid.
#[derive(Default, Reflect, GizmoConfigGroup)]
struct GridGizmos;

/// Thicker, round-jointed lines for the signal traces.
#[derive(Default, Reflect, GizmoConfigGroup)]
struct TraceGizmos;

/// Stroke-font text for ticks, names and readouts.
#[derive(Default, Reflect, GizmoConfigGroup)]
struct LabelGizmos;
```

```rust
.insert_gizmo_config(
    GridGizmos,
    GizmoConfig {
        line: GizmoLineConfig {
            width: 1.0,
            style: GizmoLineStyle::Dashed {
                gap_scale: 4.0,
                line_scale: 4.0,
            },
            ..default()
        },
        ..default()
    },
)
.insert_gizmo_config(
    TraceGizmos,
    GizmoConfig {
        line: GizmoLineConfig {
            width: 2.0,
            joints: GizmoLineJoint::Round(4),
            ..default()
        },
        ..default()
    },
)
.insert_gizmo_config(
    LabelGizmos,
    GizmoConfig {
        line: GizmoLineConfig {
            width: 1.3,
            ..default()
        },
        ..default()
    },
)
```

A system may take several `Gizmos<..>` parameters at once, one per group, which
is how the oscilloscope draws its grid dashed and thin, its traces solid and
thick, and its labels in between.

At runtime, all configurations live in the `GizmoConfigStore` resource.
`config_mut::<T>()` returns a pair: the `GizmoConfig` and the group value
itself. Groups are ordinary structs, so they can carry their own settings. Bevy's
`AabbGizmoConfigGroup`, for example, has a `draw_all` flag that outlines every
mesh's bounding box, which is a quick way to see the frustum-culling boxes from
Chapter 18:

```rust
let (_, aabb) = config_store.config_mut::<AabbGizmoConfigGroup>();
aabb.draw_all = true;
```

Turning a group's `enabled` flag off is cheap: the `Gizmos` parameter caches it,
and every drawing call returns immediately. That makes groups the natural unit
for user-toggleable *layers* in a tool (grid on/off, labels on/off, debug
vectors on/off) without sprinkling `if` statements through your drawing code:

```rust
fn handle_keys(
    keys: Res<ButtonInput<KeyCode>>,
    mut virtual_time: ResMut<Time<Virtual>>,
    mut config_store: ResMut<GizmoConfigStore>,
) {
    if keys.just_pressed(KeyCode::Space) {
        // Pausing virtual time also stops FixedUpdate, i.e. the acquisition.
        if virtual_time.is_paused() {
            virtual_time.unpause();
        } else {
            virtual_time.pause();
        }
    }
    if keys.just_pressed(KeyCode::KeyG) {
        let (config, _) = config_store.config_mut::<GridGizmos>();
        config.enabled = !config.enabled;
    }
}
```

## Retained gizmos

Some line geometry never changes: a reference lattice, precomputed field lines,
a CAD outline, the axes of a fixed coordinate frame. Resubmitting it every frame
works, but wastes CPU time and bandwidth. A **retained gizmo** builds the geometry
once into a `GizmoAsset` and draws it through an entity:

```rust
let mut asset = GizmoAsset::new();
asset.sphere(Vec3::ZERO, 1.0, Color::WHITE); // the same drawing API as Gizmos
commands.spawn((
    Gizmo {
        handle: gizmo_assets.add(asset),
        line_config: GizmoLineConfig { width: 3.0, ..default() },
        depth_bias: 0.0,
    },
    Transform::from_xyz(0.0, 2.0, 0.0), // the geometry moves with the entity
));
```

`GizmoAsset` dereferences to the same `GizmoBuffer` type that `Gizmos` does, so
every method of the previous sections is available, and helper functions written
against `&mut GizmoBuffer<G, ()>` work for both (the vector field example has one).
The `Gizmo` component carries its own line configuration and depth bias, because
retained gizmos do not belong to a config group. And since it requires a
`Transform`, you can move, rotate and scale the whole drawing by changing one
component, with no re-upload at all: only a small per-entity uniform with the
transform is extracted each frame.

> [!WARNING]
> Retained gizmos ignore `Visibility`: setting it to `Hidden` does not hide them.
> To switch one off, remove the `Gizmo` component, or move the entity to a render
> layer that no camera renders (`RenderLayers::none()`), as the vector field
> example does.

## An interactive transform gizmo

Gizmos are not only for output. Since 0.19, Bevy also ships an opt-in
*transform gizmo*, the translate/rotate/scale handles known from 3D editors. Add
`TransformGizmoPlugin` to the app, put `TransformGizmoFocus` on the entity to
manipulate (and `TransformGizmoCamera` on the camera if there is more than one),
and drag the handles with the mouse. The plugin deliberately handles no keyboard
input: you choose translate, rotate or scale, world or local axes, and optional
snapping through the `TransformGizmoSettings` resource (its `mode`, `space` and
`snap_*` fields), from your own key bindings or UI. For a geometry tool, this is
a ready-made way to let users drag a vector's tip or rotate a frame; Chapter 22
shows how to build such interactions yourself with picking.

## Performance notes

Gizmos are designed for debug drawing and instruments, and they are efficient
at it, but their cost model is simple and worth keeping in mind:

- **Immediate gizmos cost per vertex, per frame.** Each segment is two
  positions and two colors. Your systems fill the buffers, Bevy copies them into
  the group's asset in `Last`, extraction copies the asset to the render world,
  and the vertices are uploaded to the GPU, every frame. As a rough calibration,
  on the author's machine (an Apple M4 Pro, the course's dev profile) a test app
  drawing 10 000 or 100 000 `line` segments per frame still ran at the display's
  60 Hz, while one million segments took about 27 ms per frame. Thousands are
  free; millions need a different approach.
- **Shapes multiply.** A circle is 32 segments by default and a sphere is three
  circles; a text gizmo is dozens of segments per character. Lower `resolution`
  for small or distant shapes, and avoid re-drawing hundreds of labels nobody can
  read.
- **Retained gizmos cost (almost) nothing per frame.** The vertex data is
  uploaded once; afterwards only the entity's transform is extracted. Use them for
  anything static with more than a few thousand segments.
- **Disabled groups are free.** Toggle layers through `enabled` rather than by
  not running systems with complex conditions.
- **Know when to switch to meshes.** Gizmos are lines only: no lighting, no
  filled surfaces, no picking. If you need lit tubes, filled surfaces or
  click-to-select, build a mesh (Chapter 20) and use `MeshPickingPlugin` with
  mesh entities (Chapter 22). For filled 2D shapes, diagrams and SVG symbols,
  Volume 3 introduces vector-graphics crates.

## Putting it together: an oscilloscope

The first example is a strip-chart recorder for three sensors of a spindle drive:
motor current, vibration and bearing temperature. Each channel gets its own panel
with an auto-scaled vertical axis, a shared ten-second time axis and a live
readout. The full program is in `code/examples/examples/ch19_oscilloscope.rs`:

```sh
cargo run --example ch19_oscilloscope
```

![The oscilloscope: three sensor channels sampled at 100 Hz, each with its own auto-scaled axis and readout, drawn entirely with 2D gizmos including the stroke-font labels.](../images/screens/ch19_oscilloscope.png)

### Ring buffers

A live plot shows the most recent *N* samples, so the natural container is a ring
buffer: a fixed array, an index where the next sample goes and a count. Pushing
overwrites the oldest sample once the buffer is full, so memory stays constant
however long the instrument runs, and there is no shifting of data:

```rust
/// A fixed-capacity ring buffer: pushing into a full buffer overwrites the
/// oldest sample, so memory use is constant however long the app runs.
struct RingBuffer {
    samples: Vec<f32>,
    head: usize, // index where the next sample goes
    len: usize,
}

impl RingBuffer {
    fn new(capacity: usize) -> Self {
        Self {
            samples: vec![0.0; capacity],
            head: 0,
            len: 0,
        }
    }

    fn push(&mut self, value: f32) {
        let capacity = self.samples.len();
        self.samples[self.head] = value;
        self.head = (self.head + 1) % capacity;
        self.len = (self.len + 1).min(capacity);
    }

    /// Samples from oldest to newest.
    fn iter(&self) -> impl Iterator<Item = f32> + '_ {
        let capacity = self.samples.len();
        let start = (self.head + capacity - self.len) % capacity;
        (0..self.len).map(move |i| self.samples[(start + i) % capacity])
    }

    fn latest(&self) -> Option<f32> {
        (self.len > 0).then(|| {
            self.samples[(self.head + self.samples.len() - 1) % self.samples.len()]
        })
    }
}
```

`std::collections::VecDeque` with a `pop_front` when full would work as well; the
hand-written version makes the "oldest to newest" iteration explicit, which is
exactly the order in which we draw. The channels and their buffers live in one
resource. Each channel also stores the y range currently displayed, which follows
the data smoothly:

```rust
struct Channel {
    name: &'static str,
    unit: &'static str,
    color: Color,
    buffer: RingBuffer,
    /// The displayed y range; follows the data smoothly (auto-scale).
    view: (f32, f32),
}

#[derive(Resource)]
struct Scope {
    channels: Vec<Channel>,
    rng: ChaCha8Rng,
}
```

### Sampling in FixedUpdate

A real data acquisition system samples at a fixed rate regardless of how fast the
display refreshes. Chapter 9's fixed timestep gives us exactly that: we set
`Time<Fixed>` to 100 Hz and push one sample per channel per fixed tick. The
display runs at whatever the monitor allows and simply draws the current buffer
contents.

```rust
/// Synthetic sensor signals for channel `index` at time `t` (seconds).
fn sensor_value(index: usize, t: f64, rng: &mut ChaCha8Rng) -> f32 {
    use std::f64::consts::TAU;
    let noise = rng.random::<f64>() - 0.5;
    let value = match index {
        // Motor current: periodic load cycle (a step every 8 s) plus ripple.
        0 => {
            let load = if t.rem_euclid(8.0) < 3.0 { 6.0 } else { 0.0 };
            14.0 + load + 1.2 * (TAU * 0.7 * t).sin() + 0.6 * noise
        }
        // Vibration: a 2.3 Hz oscillation whose amplitude slowly breathes.
        1 => {
            let envelope = 1.0 + 0.6 * (TAU * 0.12 * t).sin();
            1.5 * envelope * (TAU * 2.3 * t).sin() + 0.25 * noise
        }
        // Bearing temperature: slow drifts (periods 20 s and 2 min) of a degree or
        // two; tiny compared to its offset.
        _ => {
            let drift = 0.8 * (TAU * 0.05 * t).sin() + (TAU * t / 120.0).sin();
            61.0 + drift + 0.08 * noise
        }
    };
    value as f32
}

fn new_scope() -> Scope {
    let specs = [
        ("Motor current", "A", Color::srgb(1.0, 0.80, 0.25)),
        ("Vibration", "mm/s", Color::srgb(0.35, 0.90, 0.55)),
        ("Bearing temperature", "C", Color::srgb(0.40, 0.70, 1.0)),
    ];
    let mut scope = Scope {
        channels: specs
            .iter()
            .map(|&(name, unit, color)| Channel {
                name,
                unit,
                color,
                buffer: RingBuffer::new(CAPACITY),
                view: (0.0, 1.0),
            })
            .collect(),
        rng: ChaCha8Rng::seed_from_u64(3),
    };
    // Pre-fill one window of history (t in [-10 s, 0 s)) so the plot starts full.
    for step in 0..CAPACITY {
        let t = (step as f64 - CAPACITY as f64) / SAMPLE_RATE_HZ;
        acquire_at(&mut scope, t);
    }
    for channel in &mut scope.channels {
        channel.view = target_range(&channel.buffer);
    }
    scope
}

fn acquire_at(scope: &mut Scope, t: f64) {
    let Scope { channels, rng } = scope;
    for (index, channel) in channels.iter_mut().enumerate() {
        channel.buffer.push(sensor_value(index, t, rng));
    }
}

/// Runs in `FixedUpdate`, so `Time` here is `Time<Fixed>`: exactly 10 ms per run.
fn acquire(time: Res<Time>, mut scope: ResMut<Scope>) {
    acquire_at(&mut scope, time.elapsed_secs_f64());
}
```

The signals are synthetic: a motor current with a periodic load step, a
vibration whose amplitude slowly breathes, and a bearing temperature that drifts
by a degree or two around 61 degrees, which is tiny compared to its offset and
therefore a good test for auto-scaling. In a real tool, `acquire` would read from
a channel fed by a hardware thread, as in Chapter 13. The buffers are pre-filled
with ten seconds of history so that the plot is complete from the first frame.

Pausing uses virtual time (Chapter 9): `Time<Virtual>::pause()` stops the fixed
schedule, so acquisition stops while the display keeps drawing the frozen
buffers.

### Auto-scaled axes with nice ticks

Auto-scaling has two parts. First, the *target* range of a channel is the data
range of its buffer plus a 10% margin. Jumping to it every frame would make the
axes twitch whenever a new extreme arrives, so `autoscale` moves the displayed
range toward the target with exponential smoothing: each frame it covers a
fraction `1 - exp(-3 dt)` of the remaining distance, which is frame-rate
independent.

Second, tick values must be *nice*. Nobody wants ticks at 11.73, 14.21, 16.69.
The classic algorithm divides the span by the desired number of intervals, splits
the result into a power of ten and a mantissa, and rounds the mantissa to 1, 2 or
5:

```rust
/// Data range of the buffer plus a 10% margin (never thinner than 0.1 units).
fn target_range(buffer: &RingBuffer) -> (f32, f32) {
    let (lo, hi) = buffer
        .iter()
        .fold((f32::MAX, f32::MIN), |(lo, hi), v| (lo.min(v), hi.max(v)));
    let margin = ((hi - lo) * 0.1).max(0.05);
    (lo - margin, hi + margin)
}

/// Eases each channel's view range toward its data range, so the axes glide
/// instead of jumping every time a new extreme value arrives.
fn autoscale(time: Res<Time>, mut scope: ResMut<Scope>) {
    let blend = 1.0 - (-3.0 * time.delta_secs()).exp();
    for channel in &mut scope.channels {
        let target = target_range(&channel.buffer);
        channel.view.0 += (target.0 - channel.view.0) * blend;
        channel.view.1 += (target.1 - channel.view.1) * blend;
    }
}

/// A "nice" tick spacing (1, 2 or 5 times a power of ten) giving about
/// `target_ticks` intervals over `span`.
fn nice_step(span: f32, target_ticks: f32) -> f32 {
    let raw = span / target_ticks;
    let magnitude = 10f32.powf(raw.log10().floor());
    let normalized = raw / magnitude;
    let nice = if normalized < 1.5 {
        1.0
    } else if normalized < 3.0 {
        2.0
    } else if normalized < 7.0 {
        5.0
    } else {
        10.0
    };
    nice * magnitude
}
```

For the temperature channel in the screenshot, the target range is 59.7 to 62.0
degrees (margin included), a span of 2.3. With four target intervals, the raw step
is 0.575, the magnitude 0.1 and the normalized value 5.75, which rounds to 5: a
step of 0.5 and ticks at 60.0, 60.5, 61.0 and 61.5, exactly as shown. The
number of decimals for the labels follows from the step.

### Drawing the panels

`draw_scope` takes one `Gizmos` parameter per config group. The panel frames use
the default group; grid lines go to `GridGizmos`, traces to `TraceGizmos`, text
to `LabelGizmos`:

```rust
fn draw_scope(
    scope: Res<Scope>,
    mut frame: Gizmos, // default group
    mut grid: Gizmos<GridGizmos>,
    mut traces: Gizmos<TraceGizmos>,
    mut labels: Gizmos<LabelGizmos>,
    virtual_time: Res<Time<Virtual>>,
) {
    let width = PLOT_RIGHT - PLOT_LEFT;
    let frame_color = Color::srgb(0.45, 0.48, 0.55);
    let grid_color = Color::srgb(0.22, 0.25, 0.30);

    let state = if virtual_time.is_paused() {
        "PAUSED"
    } else {
        "LIVE"
    };
    let title = format!(
        "Spindle drive monitor - 100 Hz, 10 s window - {state}   \
         [Space] pause  [G] grid"
    );
    labels.text_2d(
        Vec2::new(PLOT_LEFT, 335.0),
        &title,
        15.0,
        Vec2::new(-0.5, 0.0), // anchor: left edge, vertically centered
        TEXT_COLOR,
    );
```

For each channel, a `rect_2d` draws the frame, `grid_2d` with ten cells across
and one cell high draws the vertical one-second divisions, and a loop over the
nice tick values draws the horizontal grid lines and their labels. The trace is a
single `linestrip_2d` fed directly from the ring buffer iterator: a thousand
points per channel, no intermediate `Vec`:

```rust
for (channel, &top) in scope.channels.iter().zip(&PANEL_TOPS) {
    let bottom = top - PANEL_HEIGHT;
    let center =
        Vec2::new((PLOT_LEFT + PLOT_RIGHT) / 2.0, top - PANEL_HEIGHT / 2.0);
    let (y_min, y_max) = channel.view;
    let to_y =
        |value: f32| bottom + (value - y_min) / (y_max - y_min) * PANEL_HEIGHT;

    // Frame, plus one vertical grid line per second (10 cells across).
    frame.rect_2d(center, Vec2::new(width, PANEL_HEIGHT), frame_color);
    grid.grid_2d(
        center,
        UVec2::new(WINDOW_SECONDS as u32, 1),
        Vec2::new(width / WINDOW_SECONDS as f32, PANEL_HEIGHT),
        grid_color,
    );

    // Horizontal grid lines and tick labels at "nice" values.
    let step = nice_step(y_max - y_min, 4.0);
    let decimals = (-step.log10().floor()).max(0.0) as usize;
    let mut tick = (y_min / step).ceil() * step;
    while tick <= y_max {
        let y = to_y(tick);
        grid.line_2d(
            Vec2::new(PLOT_LEFT, y),
            Vec2::new(PLOT_RIGHT, y),
            grid_color,
        );
        labels.text_2d(
            Vec2::new(PLOT_LEFT - 8.0, y),
            &format!("{tick:.decimals$}"),
            11.0,
            Vec2::new(0.5, 0.0), // anchor: right edge
            TEXT_COLOR,
        );
        tick += step;
    }

    // The trace: oldest sample at the left edge, newest at the right edge.
    let dx = width / (CAPACITY - 1) as f32;
    traces.linestrip_2d(
        channel
            .buffer
            .iter()
            .enumerate()
            .map(|(i, value)| Vec2::new(PLOT_LEFT + i as f32 * dx, to_y(value))),
        channel.color,
    );
```

The rest of the function writes the channel name, the latest value in a larger
font, the current data range, and the shared time axis. Everything is redrawn
from the buffers every frame; there is no state in the scene at all apart from
the camera.

The camera uses `ScalingMode::AutoMin { min_width: 1280.0, min_height: 720.0 }`
(Chapter 18), so the layout constants are in a virtual 1280 by 720 canvas and the
instrument scales with the window.

## Putting it together: a 3D vector field

The second example, `code/examples/examples/ch19_vector_field.rs`, visualizes the
magnetic field of a dipole, a bar magnet at the origin with its north pole up, the
way a physics textbook would: a lattice of arrows colored by field strength, a few
field lines, and a probe that travels through the field showing the local field
vector. Run it with:

```sh
cargo run --example ch19_vector_field
```

![The dipole field: retained arrow lattice and field lines, an immediate-mode probe overlay with the field vector, its oriented plane and a billboard label, over a gizmo grid.](../images/screens/ch19_vector_field.png)

### The field and its colors

The field of a point dipole with moment $\mathbf{m}$ is

$$
\mathbf{B}(\mathbf{r}) = \frac{3(\mathbf{m}\cdot\hat{\mathbf{r}})\,\hat{\mathbf{r}} - \mathbf{m}}{|\mathbf{r}|^3}
$$

in units where the physical constant is 1. Its magnitude falls off with the cube
of the distance, so across the lattice it spans more than two orders of
magnitude. Mapping it linearly to color would show one bright spot and a uniform
background. Instead we map $\log_{10}|\mathbf{B}|$ to a three-stop color ramp,
interpolated in the Oklab color space, where equal steps look like equal changes
in color:

```rust
/// Magnetic field of a point dipole with moment `m` along +Y, in arbitrary
/// units: B(r) = (3 (m . r^) r^ - m) / |r|^3.
fn dipole_field(position: Vec3) -> Vec3 {
    let moment = Vec3::Y;
    let r = position.length();
    let r_hat = position / r;
    (3.0 * moment.dot(r_hat) * r_hat - moment) / (r * r * r)
}

/// Maps |B| (which spans several decades) to a perceptual blue-magenta-yellow ramp.
fn magnitude_color(magnitude: f32) -> Color {
    // log10 |B| from -2.5 (weak, far away) to 0 (strong, close to the dipole).
    let t = ((magnitude.log10() + 2.5) / 2.5).clamp(0.0, 1.0);
    let stops = [
        Oklaba::from(Color::srgb(0.20, 0.25, 0.75)),
        Oklaba::from(Color::srgb(0.80, 0.25, 0.60)),
        Oklaba::from(Color::srgb(1.00, 0.85, 0.25)),
    ];
    let color = if t < 0.5 {
        stops[0].mix(&stops[1], t * 2.0)
    } else {
        stops[1].mix(&stops[2], t * 2.0 - 1.0)
    };
    color.into()
}
```

### A retained arrow lattice

The lattice never changes, so it is built once into a `GizmoAsset`. Arrows have
a fixed length: direction is shown by the arrow, magnitude by its color. (Scaling
arrow length with magnitude is the other common choice, but with a $1/r^3$ field
the outer arrows would vanish.)

```rust
/// Builds the arrow lattice once into a `GizmoAsset`. The `Gizmo` component
/// then draws it every frame without re-submitting a single vertex.
fn spawn_field_arrows(
    mut commands: Commands,
    mut gizmo_assets: ResMut<Assets<GizmoAsset>>,
) {
    let mut arrows = GizmoAsset::new();
    let coords = |n: i32, spacing: f32| (-n..=n).map(move |i| i as f32 * spacing);
    for x in coords(3, 1.25) {
        for y in coords(2, 1.25) {
            for z in coords(3, 1.25) {
                let position = Vec3::new(x, y, z);
                if position.length() < 1.0 {
                    continue; // too close to the singularity at the origin
                }
                let field = dipole_field(position);
                // Fixed-length arrows show direction; color shows magnitude.
                let half = field.normalize() * 0.3;
                arrows
                    .arrow(
                        position - half,
                        position + half,
                        magnitude_color(field.length()),
                    )
                    .with_tip_length(0.15);
            }
        }
    }
    commands.spawn((
        StaticLayer::Arrows,
        Gizmo {
            handle: gizmo_assets.add(arrows),
            line_config: GizmoLineConfig {
                width: 2.0,
                ..default()
            },
            ..default()
        },
    ));
}
```

The field lines are retained too. Each one is traced by integrating the
direction field $d\mathbf{r}/ds = \mathbf{B}/|\mathbf{B}|$ with the classic
fourth-order Runge-Kutta method, from seed points on a small sphere around the
north pole, until the line returns to the magnet or leaves the region of
interest. Normalizing the field makes the step size $h$ a step in arc length,
so the line is sampled evenly no matter how fast the field decays:

```rust
/// Traces field lines by integrating dr/ds = B/|B| (unit speed along the line)
/// with classic RK4, starting near the north pole in six meridian planes.
fn spawn_field_lines(
    mut commands: Commands,
    mut gizmo_assets: ResMut<Assets<GizmoAsset>>,
) {
    let direction = |p: Vec3| dipole_field(p).normalize();
    let mut lines = GizmoAsset::new();
    for meridian in 0..6 {
        let azimuth = meridian as f32 * TAU / 6.0;
        for polar in [0.25_f32, 0.42, 0.62] {
            let mut p = 0.6
                * Vec3::new(
                    polar.sin() * azimuth.cos(),
                    polar.cos(),
                    polar.sin() * azimuth.sin(),
                );
            let mut points = vec![p];
            let h = 0.04;
            for _ in 0..1500 {
                let k1 = direction(p);
                let k2 = direction(p + 0.5 * h * k1);
                let k3 = direction(p + 0.5 * h * k2);
                let k4 = direction(p + h * k3);
                p += h / 6.0 * (k1 + 2.0 * k2 + 2.0 * k3 + k4);
                points.push(p);
                if p.length() < 0.6 || p.length() > 5.5 {
                    break;
                }
            }
            lines.linestrip(points, Color::srgba(0.75, 0.8, 0.9, 0.35));
        }
    }
    commands.spawn((
        StaticLayer::FieldLines,
        Gizmo {
            handle: gizmo_assets.add(lines),
            line_config: GizmoLineConfig {
                width: 1.5,
                ..default()
            },
            ..default()
        },
    ));
}
```

The resulting strips have a few hundred points each and are drawn
semi-transparent, so they guide the eye without hiding the arrows.

### The probe: vectors and oriented planes

The probe is a small emissive sphere moving on a closed path through the field.
At its position we want to see two things: the field vector, and the *plane* the
field defines. A textbook would describe the magnetic field as a vector, but its
more natural mathematical type is a **bivector**: an oriented plane element. In
geometric algebra the two are related by duality, $B = I\,\mathbf{b}$, where
$I$ is the unit pseudoscalar: the bivector is the plane perpendicular to the
vector $\mathbf{b}$, oriented by the right-hand rule. A charged particle moving
in that field is pushed around within that plane, which is why the plane, not
the vector, is the more telling picture.

We draw the plane twice. A translucent disc *mesh* gives it a surface: a `Circle`
mesh lies in its local XY plane with normal +Z, so rotating it with
`Quat::from_rotation_arc(Vec3::Z, normal)` aligns it with the field:

```rust
// The field plane at the probe: a Circle mesh (it lies in the XY plane,
// normal +Z) that we rotate so its normal follows B. Translucent and
// double-sided so we can see the arrows through it from any side.
commands.spawn((
    FieldPlaneDisc,
    Mesh3d(meshes.add(Circle::new(0.7))),
    MeshMaterial3d(materials.add(StandardMaterial {
        base_color: Color::srgba(0.3, 0.9, 1.0, 0.25),
        alpha_mode: AlphaMode::Blend,
        unlit: true,
        double_sided: true,
        cull_mode: None,
        ..default()
    })),
    Transform::default(),
));
```

```rust
fn move_probe(
    time: Res<Time>,
    mut probe: Single<&mut Transform, With<Probe>>,
    mut disc: Single<&mut Transform, (With<FieldPlaneDisc>, Without<Probe>)>,
) {
    let position = probe_position(time.elapsed_secs());
    probe.translation = position;
    // Rotate the disc so that its local +Z (the Circle's normal) points along B.
    let normal = dipole_field(position).normalize();
    disc.translation = position;
    disc.rotation = Quat::from_rotation_arc(Vec3::Z, normal);
}
```

On top of it, an immediate-mode overlay draws the field vector, the plane's rim
and its orientation, and a billboard label with the field strength. The overlay
uses its own group, `ProbeGizmos`, with a wide line and a depth bias of -1, so
it is never hidden by the arrows around it:

```rust
.insert_gizmo_config(
    ProbeGizmos,
    GizmoConfig {
        line: GizmoLineConfig {
            width: 3.5,
            ..default()
        },
        // -1 = always drawn in front of other geometry (an "x-ray" overlay).
        depth_bias: -1.0,
        ..default()
    },
)
```

```rust
fn draw_probe_overlay(
    time: Res<Time>,
    camera: Single<&Transform, With<Camera3d>>,
    mut gizmos: Gizmos<ProbeGizmos>,
) {
    let t = time.elapsed_secs();
    let position = probe_position(t);
    let field = dipole_field(position);
    let normal = field.normalize();

    // The field vector itself (length on a log scale so it stays readable).
    let length = 0.6 + 0.25 * (field.length().log10() + 2.5);
    gizmos
        .arrow(
            position,
            position + normal * length,
            Color::srgb(1.0, 0.95, 0.4),
        )
        .with_tip_length(0.2);

    // The field plane, as an oriented disc rim (see `draw_oriented_plane`).
    draw_oriented_plane(
        &mut gizmos,
        position,
        normal,
        0.7,
        Color::srgb(0.3, 0.9, 1.0),
    );

    // A billboard label: text in the camera's XY plane always faces the viewer.
    gizmos.text(
        Isometry3d::new(position + Vec3::Y * 0.95, camera.rotation),
        &format!("|B| = {:.3}", field.length()),
        0.2,
        Vec2::ZERO,
        Color::WHITE,
    );
}
```

The plane itself is drawn by a helper that is worth keeping in your toolbox. It
draws a rim and a counterclockwise arc with an arrowhead, which together show an
oriented plane element unambiguously. It is generic over the config group and
takes a `&mut GizmoBuffer<G, ()>`, so you can pass it a `Gizmos<G>` (through
deref coercion, as above) or a `GizmoAsset` for a retained version:

```rust
/// Draws an oriented plane element (think: a bivector) centered at `center`:
/// a rim circle and an arc with an arrowhead showing its sense of rotation,
/// counterclockwise when seen from the tip of `normal`. Works on any gizmo
/// buffer: `Gizmos<G>` (immediate) and `GizmoAsset` (retained) both deref to it.
fn draw_oriented_plane<G: GizmoConfigGroup>(
    gizmos: &mut GizmoBuffer<G, ()>,
    center: Vec3,
    normal: Vec3,
    radius: f32,
    color: Color,
) {
    let normal = normal.normalize();
    // `circle` lies in its local XY plane (normal +Z)...
    let rim = Quat::from_rotation_arc(Vec3::Z, normal);
    gizmos
        .circle(Isometry3d::new(center, rim), radius, color)
        .resolution(48);
    // ...but `arc_3d` lies in its local XZ plane (normal +Y), so its rotation
    // must map +Y, not +Z, onto the normal. The arc turns counterclockwise.
    let arc = Quat::from_rotation_arc(Vec3::Y, normal);
    let (arc_radius, sweep) = (0.7 * radius, 0.75 * PI);
    gizmos
        .arc_3d(sweep, arc_radius, Isometry3d::new(center, arc), color)
        .resolution(24);
    // Arrowhead at the arc's end, pointing along the direction of travel.
    let end_direction = Quat::from_axis_angle(normal, sweep) * (arc * Vec3::X);
    let arc_end = center + end_direction * arc_radius;
    let travel = normal.cross(end_direction);
    gizmos
        .arrow(arc_end - travel * 0.25 * radius, arc_end, color)
        .with_tip_length(0.17 * radius);
}
```

To draw the bivector $\mathbf{a}\wedge\mathbf{b}$ of two vectors, the plane is
spanned by $\mathbf{a}$ and $\mathbf{b}$, its normal (by the right-hand rule) is
$\mathbf{a}\times\mathbf{b}$, and its magnitude is the area of the parallelogram,
$|\mathbf{a}\times\mathbf{b}|$. A disc of equal area has radius
$\sqrt{|\mathbf{a}\times\mathbf{b}|/\pi}$:

```rust
let normal = a.cross(b);
let radius = (normal.length() / std::f32::consts::PI).sqrt();
draw_oriented_plane(&mut gizmos, origin, normal, radius, color);
```

The orientation arc then turns from $\mathbf{a}$ toward $\mathbf{b}$. Together
with `arrow` for vectors, that covers the grade-1 and grade-2 parts of a
multivector in 3D.

### Layers and the floor

Three keys switch layers. The field arrows and field lines are retained gizmos,
which ignore `Visibility`, so they are hidden by moving them to an empty render
layer. The probe overlay is an immediate group, so it is switched with its
`enabled` flag:

```rust
/// Retained gizmos ignore `Visibility`, so we hide them by moving them to a
/// render layer no camera looks at.
fn toggle_layers(
    keys: Res<ButtonInput<KeyCode>>,
    mut commands: Commands,
    layers: Query<(Entity, &StaticLayer, Option<&RenderLayers>)>,
    mut config_store: ResMut<GizmoConfigStore>,
) {
    for (entity, layer, render_layers) in &layers {
        let key = match layer {
            StaticLayer::Arrows => KeyCode::KeyF,
            StaticLayer::FieldLines => KeyCode::KeyL,
        };
        if keys.just_pressed(key) {
            match render_layers {
                Some(_) => commands.entity(entity).remove::<RenderLayers>(),
                None => commands.entity(entity).insert(RenderLayers::none()),
            };
        }
    }
    if keys.just_pressed(KeyCode::KeyP) {
        let (config, _) = config_store.config_mut::<ProbeGizmos>();
        config.enabled = !config.enabled;
    }
}
```

Finally, a floor grid and a small axes triad are drawn with the default group
every frame. The camera orbits slowly around the scene; because the billboard
label reads the camera's rotation, the camera system is chained before the
overlay system so both use the same frame's rotation.

## Common pitfalls

- **Drawing in `Last` or later.** Gizmos are collected at the start of `Last`;
  anything drawn afterwards appears a frame late or not at all.
- **Expecting gizmos to persist.** Immediate gizmos last one frame (or one fixed
  step). If something should stay, draw it every frame or make it retained.
- **Wrong plane for flat shapes.** `circle`, `rect` and `grid` lie in XY;
  `arc_3d` lies in XZ. Rotate from the right axis.
- **Forgetting to register a group.** Using `Gizmos<MyGroup>` without
  `init_gizmo_group` or `insert_gizmo_config` makes the system fail parameter
  validation with an error that asks "Did you forget to add it using
  `app.init_gizmo_group<T>()`?". With the default error handler, the app panics
  (Chapter 14).
- **Hiding retained gizmos with `Visibility`.** It has no effect; use render
  layers or remove the component.
- **Enormous immediate geometry.** A million segments every frame will dominate
  your frame time. Make static geometry retained, or switch to meshes.
- **Text gizmos with non-ASCII text.** The stroke font covers printable ASCII
  only; write `deg C` rather than a degree sign.

## Summary

- Gizmos are Bevy's immediate-mode drawing API: call methods on `Gizmos` in any
  system before `Last`, and the shapes appear for one frame.
- Internally, each system buffers vertices locally; the buffers are merged per
  config group and turned into a `GizmoAsset` every frame, then extracted and
  drawn as screen-space lines.
- The vocabulary covers lines, strips, arrows, axes, circles, arcs, rectangles,
  grids, spheres, curves and stroke-font text, in 3D and (with `_2d`) in 2D.
- `GizmoConfig` sets width, style, joints, depth bias and render layers per config
  group; custom groups double as cheap, switchable layers.
- Retained gizmos (`GizmoAsset` plus a `Gizmo` component) upload static geometry
  once and move with their entity's `Transform`; they ignore `Visibility`.
- Live plots combine a ring buffer filled at a fixed rate with smoothed
  auto-scaling and nice tick values, redrawn from scratch every frame.
- Oriented planes (bivectors) are drawn as a rim plus an orientation arc; align
  circles from +Z and arcs from +Y.

## Exercises

1. **Trigger mode.** Add a trigger to the oscilloscope: freeze the vibration
   channel's display whenever the signal crosses 2.0 mm/s upwards, and show the
   two seconds around the crossing.
   *Hint:* scan the ring buffer for the crossing in `Update` and copy the window
   into a separate `Vec` that you draw instead of the live buffer.
2. **Cursor readout.** Draw a vertical cursor line under the mouse in all three
   panels and print each channel's value at that time.
   *Hint:* `Camera::viewport_to_world_2d` (Chapter 18) gives the world x; convert
   it to a sample index with the same `dx` used for drawing.
3. **Field strength as length.** Add a key that switches the vector field's
   arrows between fixed length and a length that grows with $\log|\mathbf{B}|$.
   *Hint:* $\log|\mathbf{B}|$ is negative everywhere in the scene, so use an
   affine function of it, as the probe's arrow does; rebuild the `GizmoAsset` and
   replace the handle in the `Gizmo` component, and time how long the rebuild
   takes.
4. **A bivector inspector.** Spawn two draggable-by-keyboard vectors
   $\mathbf{a}$ and $\mathbf{b}$ from the origin and draw $\mathbf{a}$,
   $\mathbf{b}$, their bivector $\mathbf{a}\wedge\mathbf{b}$ with
   `draw_oriented_plane`, and the area as a text gizmo.
   *Hint:* rotate `b` about the Y axis with the arrow keys and watch the
   orientation flip when `b` passes `a`.
5. **Retained grid.** The floor grid in the vector field is redrawn every frame.
   Make it retained and confirm that nothing changes visually.
   *Hint:* `GizmoAsset::grid` takes the same arguments; spawn it with a `Gizmo`
   component at startup.
