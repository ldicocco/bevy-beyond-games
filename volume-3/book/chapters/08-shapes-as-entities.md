# Chapter 8 · Shapes as Entities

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
/// Tessellates a shape's fill and stroke as `ShapePlugin` does, at the
/// given tolerance, and returns the vertex and triangle counts.
fn tessellate(shape: &Shape, tolerance: f32) -> (usize, usize) {
    let mut buffers: VertexBuffers<[f32; 2], u32> = VertexBuffers::new();
    if let Some(fill) = shape.fill {
        let options = fill.options.with_tolerance(tolerance);
        tess::FillTessellator::new()
            .tessellate_path(
                &shape.path,
                &options,
                &mut BuffersBuilder::new(&mut buffers, |v: FillVertex| {
                    v.position().to_array()
                }),
            )
            .unwrap();
    }
    if let Some(stroke) = shape.stroke {
        let options = stroke.options.with_tolerance(tolerance);
        tess::StrokeTessellator::new()
            .tessellate_path(
                &shape.path,
                &options,
                &mut BuffersBuilder::new(&mut buffers, |v: StrokeVertex| {
                    v.position().to_array()
                }),
            )
            .unwrap();
    }
    (buffers.vertices.len(), buffers.indices.len() / 3)
}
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
# Tessellated shapes as entities: 0.18 is the release line for Bevy 0.20.
bevy_prototype_lyon = "0.18.0"

[dev-dependencies]
# Immediate-mode shapes, instanced on the GPU, for the gauges: 0.14 is the
# release line for Bevy 0.20.
bevy_vector_shapes = "0.14.0"
```

### What a shape is

A shape starts as geometry: a rectangle, a circle, a polygon or polyline, an ellipse,
a regular polygon, an SVG path string, or a path built segment by segment with
`ShapePath` (`move_to`, `line_to`, `quadratic_bezier_to`, `cubic_bezier_to`, `arc`,
`close`). `ShapeBuilder` turns geometry into a component:

```rust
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
/// A shape is a 2D mesh entity: `Shape` requires `Mesh2d` and a material,
/// and `ShapePlugin` fills the mesh in `PostUpdate`, with the fill's and
/// the stroke's colors in its vertices.
#[test]
fn a_shape_is_a_2d_mesh_with_its_colors_in_the_vertices() {
    let mut app = shapes_app();
    let entity = app.world_mut().spawn(station_shape()).id();
    app.update();
    let world = app.world();
    let mesh = world.get::<Mesh2d>(entity).unwrap();
    let mesh = world.resource::<Assets<Mesh>>().get(&mesh.0).unwrap();
    assert_eq!(mesh.count_vertices(), 98);
    let Some(VertexAttributeValues::Float32x4(colors)) =
        mesh.attribute(Mesh::ATTRIBUTE_COLOR)
    else {
        panic!("no vertex colors");
    };
    let white = colors
        .iter()
        .filter(|c| **c == [1.0, 1.0, 1.0, 1.0])
        .count();
    let black = colors
        .iter()
        .filter(|c| **c == [0.0, 0.0, 0.0, 1.0])
        .count();
    assert_eq!((white, black), (32, 66));
    // Every shape shares one white material, unless it is given its own.
    assert!(world.get::<MeshMaterial2d<ColorMaterial>>(entity).is_some());
}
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
/// A station of the line.
#[derive(Component, Debug)]
pub struct Station {
    pub name: &'static str,
}

/// What the model says a station is doing.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Status {
    #[default]
    Running,
    Idle,
    Blocked,
    Down,
}

/// A conveyor from one station to another, and how many parts fit on it.
#[derive(Component, Debug)]
pub struct Conveyor {
    pub from: Entity,
    pub to: Entity,
    pub capacity: usize,
}

/// The parts waiting on a conveyor.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Queue(pub usize);

/// A light barrier at the end of a conveyor, and what it reads.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sensor {
    pub conveyor: Entity,
    pub blocked: bool,
    pub good: bool,
}

/// Where a station stands on the schematic: its center.
#[derive(Component, Clone, Copy, Debug)]
pub struct Place(pub Vec2);

/// The path a conveyor takes on the schematic, from its start to its end.
#[derive(Component, Clone, Debug)]
pub struct Route(pub Vec<Vec2>);
```

A script changes one thing every second: a station's status, a queue, a sensor. The
schematic, in `src/schematic.rs`, adds its shapes to the model's own entities instead
of spawning a drawing beside them. A station's body is a `Shape` on the station's
entity; its frame and its name are children:

```rust
/// A station becomes a rounded rectangle, filled white and tinted by a
/// material of its own, with a frame and its name as children. The body
/// is on the station's entity: a click on it is a click on the station.
fn draw_stations(
    stations: Query<(Entity, &Station, &Place, &Status), Added<Station>>,
    mut materials: ResMut<Assets<ColorMaterial>>,
    mut commands: Commands,
) {
    for (entity, station, place, status) in &stations {
        let material = materials.add(status_color(*status));
        commands
            .entity(entity)
            .insert((
                ShapeBuilder::with(&body_rect()).fill(Color::WHITE).build(),
                MeshMaterial2d(material.clone()),
                OwnMaterial(material),
                Transform::from_translation(place.0.extend(1.0)),
                Hovered::default(),
            ))
            .with_children(|parts| {
                parts.spawn((
                    Frame::default(),
                    frame(false),
                    StrokePx(1.5),
                    Transform::from_xyz(0.0, 0.0, 0.1),
                ));
                parts.spawn((
                    Text2d::new(station.name),
                    TextFont::from_font_size(20.0),
                    TextColor(INK),
                    Transform::from_xyz(0.0, 0.0, 0.2),
                    Pickable::IGNORE,
                ));
            });
    }
}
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
/// A conveyor becomes a polyline with an arrowhead, a row of slots for its
/// buffer above its longest segment, and a wide, invisible hit area.
fn draw_conveyors(
    conveyors: Query<(Entity, &Conveyor, &Route, &Queue), Added<Conveyor>>,
    mut materials: ResMut<Assets<ColorMaterial>>,
    mut commands: Commands,
) {
    for (entity, conveyor, route, queue) in &conveyors {
        let points = &route.0;
        // A route without a segment draws nothing.
        let &[.., before, last] = points.as_slice() else {
            continue;
        };
        let line = shapes::Polygon {
            points: points.clone(),
            closed: false,
        };
        let material = materials.add(CONVEYOR);
        let mut stroke = Stroke::new(Color::WHITE, 3.0);
        stroke.options.line_join = LineJoin::Round;
        // The buffer's slots stand above the route's longest segment.
        let &[a, b] = points
            .array_windows()
            .max_by(|[a, b], [c, d]| a.distance(*b).total_cmp(&c.distance(*d)))
            .unwrap_or(&[before, last]);
        let slots = SlotRow {
            origin: Vec2::new(a.x.min(b.x), a.y.max(b.y)) + Vec2::new(14.0, 8.0),
            count: conveyor.capacity,
            size: 9.0,
            gap: 3.0,
        };
        commands
            .entity(entity)
            .insert((
                ShapeBuilder::with(&line).stroke(stroke).build(),
                MeshMaterial2d(material.clone()),
                OwnMaterial(material.clone()),
                StrokePx(3.0),
                Transform::default(),
                Hovered::default(),
            ))
            .with_children(|parts| {
                let tip = Arrowhead {
                    tip: last,
                    direction: last - before,
                    length: 14.0,
                    width: 11.0,
                };
                parts.spawn((
                    ShapeBuilder::with(&tip).fill(Color::WHITE).build(),
                    MeshMaterial2d(material),
                    Transform::from_xyz(0.0, 0.0, 0.1),
                ));
                // The hit area: 18 pixels wide, fully transparent. Drawn
                // (and so pickable), but never seen.
                parts.spawn((
                    HitArea,
                    ShapeBuilder::with(&line)
                        .stroke((Color::NONE, 18.0))
                        .build(),
                    StrokePx(18.0),
                    Transform::from_xyz(0.0, 0.0, 0.05),
                ));
                parts.spawn((
                    ShapeBuilder::with(&slots).stroke((INK, 1.0)).build(),
                    StrokePx(1.0),
                    Transform::from_xyz(0.0, 0.0, 0.2),
                    Pickable::IGNORE,
                ));
                parts.spawn((
                    QueueFill { slots },
                    queue_fill(slots, queue.0),
                    Transform::from_xyz(0.0, 0.0, 0.15),
                    Pickable::IGNORE,
                ));
            });
    }
}

/// The first `count` slots, filled.
pub fn queue_fill(slots: SlotRow, count: usize) -> Shape {
    let filled = SlotRow { count, ..slots };
    ShapeBuilder::with(&filled)
        .fill(Color::srgb(0.85, 0.62, 0.30))
        .build()
}
```

### Geometry of your own

A buffer is a row of slots, which no built-in shape draws. Any type that implements
`Geometry` can be built into a shape: its `add_geometry` receives lyon's path builder
and adds whatever subpaths it likes. `SlotRow` adds one closed rectangle per slot:

```rust
/// A buffer as a row of slots: `count` squares of `size`, `gap` apart,
/// starting at `origin`, the lower left corner of the first.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SlotRow {
    pub origin: Vec2,
    pub count: usize,
    pub size: f32,
    pub gap: f32,
}

impl Geometry<tess::path::path::Builder> for SlotRow {
    fn add_geometry(&self, b: &mut tess::path::path::Builder) {
        for i in 0..self.count {
            let x = self.origin.x + i as f32 * (self.size + self.gap);
            let corner = tess::math::point(x, self.origin.y);
            let rect = tess::math::Box2D::new(
                corner,
                corner + tess::math::vector(self.size, self.size),
            );
            b.add_rectangle(&rect, tess::path::Winding::Positive);
        }
    }
}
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

```rust
shape.fill = Some(Fill::color(status_color(status)));
```

Since the colors are in the vertices, that changes the `Shape`, and `ShapePlugin`
tessellates the whole path again and makes a new mesh. The second part of
`ch08_tessellation` measures it: a thousand stations, each with its own material, in
a headless app with `ShapePlugin`, recolored every frame one way or the other:

```rust
fn through_the_shape(world: &mut World, frame: usize) {
    let mut shapes = world.query::<&mut Shape>();
    for mut shape in shapes.iter_mut(world) {
        if let Some(fill) = shape.fill.as_mut() {
            fill.color = hue(frame);
        }
    }
}

fn through_the_material(world: &mut World, frame: usize) {
    let mut handles = world.query::<&MeshMaterial2d<ColorMaterial>>();
    let handles: Vec<_> = handles.iter(world).map(|m| m.0.clone()).collect();
    let mut materials = world.resource_mut::<Assets<ColorMaterial>>();
    for handle in handles {
        if let Some(mut material) = materials.get_mut(&handle) {
            material.color = hue(frame);
        }
    }
}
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
/// A changed status tints the body through its own material: no
/// tessellation, no new mesh, one changed material.
fn recolor_stations(
    stations: Query<(&Status, &OwnMaterial), Changed<Status>>,
    mut materials: ResMut<Assets<ColorMaterial>>,
) {
    for (status, own) in &stations {
        if let Some(mut material) = materials.get_mut(&own.0) {
            material.color = status_color(*status);
        }
    }
}
```

The test pins down the difference: the material leaves the mesh alone, the shape's
color makes a new one.

```rust
/// A color in the `Shape` is a vertex color: changing it tessellates the
/// shape again and makes a new mesh. A color in the shape's own material
/// tints the white vertices and leaves the mesh alone.
#[test]
fn a_recolor_through_the_shape_makes_a_new_mesh() {
    let mut app = shapes_app();
    let material = app
        .world_mut()
        .resource_mut::<Assets<ColorMaterial>>()
        .add(Color::WHITE);
    let entity = app
        .world_mut()
        .spawn((station_shape(), MeshMaterial2d(material.clone())))
        .id();
    app.update();
    let mesh = |app: &App| app.world().get::<Mesh2d>(entity).unwrap().0.id();
    let before = mesh(&app);

    let mut materials = app.world_mut().resource_mut::<Assets<ColorMaterial>>();
    materials.get_mut(&material).unwrap().color = Color::srgb(0.7, 0.4, 0.4);
    app.update();
    assert_eq!(mesh(&app), before, "the material leaves the mesh");

    let mut shape = app.world_mut().get_mut::<Shape>(entity).unwrap();
    shape.fill = Some(Fill::color(Color::srgb(0.7, 0.4, 0.4)));
    app.update();
    assert_ne!(mesh(&app), before, "the shape's color is a new mesh");
}
```

A material multiplies everything its shape draws, fill and stroke alike, so a shape
that needs two colors that change independently becomes two shapes; the station's
body and its frame are separate entities for that reason. What cannot go through a
material is geometry: a queue that grows by a slot, a frame that thickens when its
station is selected, a sensor whose circle is filled while it is blocked. Those
rebuild the `Shape`, which is what lyon is for, as long as it happens rarely:

```rust
/// A changed queue, sensor or selection changes geometry or vertex colors:
/// the shape is replaced, and lyon tessellates it again.
fn rebuild_queues(
    conveyors: Query<(&Queue, &Children), Changed<Queue>>,
    mut fills: Query<(&QueueFill, &mut Shape)>,
) {
    for (queue, children) in &conveyors {
        for child in children {
            if let Ok((fill, mut shape)) = fills.get_mut(*child) {
                *shape = queue_fill(fill.slots, queue.0);
            }
        }
    }
}

fn rebuild_sensors(mut sensors: Query<(&Sensor, &mut Shape), Changed<Sensor>>) {
    for (sensor, mut shape) in &mut sensors {
        *shape = sensor_shape(sensor);
    }
}

/// The frame follows the station's selection, removals included: the few
/// stations are checked every frame, and a frame is rebuilt only when its
/// state differs.
fn rebuild_frames(
    stations: Query<(Has<Selected>, &Children), With<Station>>,
    mut frames: Query<(&mut Frame, &mut Shape, &mut StrokePx)>,
) {
    for (selected, children) in &stations {
        for child in children {
            if let Ok((mut state, mut shape, mut px)) = frames.get_mut(*child)
                && state.selected != selected
            {
                state.selected = selected;
                *shape = frame(selected);
                px.0 = if selected { 5.0 } else { 1.5 };
            }
        }
    }
}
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
/// With `StrokeWidths::Pixels`, a stroke is as wide as its `StrokePx` times
/// the projection's scale, so every stroke is rebuilt whenever the zoom
/// changes. Reading a `Shape` does not mark it changed; only a write does.
fn keep_strokes_in_pixels(
    widths: Res<StrokeWidths>,
    projection: Single<&Projection, With<Camera2d>>,
    mut shapes: Query<(&mut Shape, &StrokePx)>,
) {
    let scale = match (*widths, *projection) {
        (StrokeWidths::Pixels, Projection::Orthographic(ortho)) => ortho.scale,
        _ => 1.0,
    };
    for (mut shape, px) in &mut shapes {
        let wanted = px.0 * scale;
        let current = shape.stroke.map(|s| s.options.line_width);
        if current.is_some_and(|width| width != wanted)
            && let Some(stroke) = shape.stroke.as_mut()
        {
            stroke.options.line_width = wanted;
        }
    }
}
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
app.add_plugins((
    DefaultPlugins.set(WindowPlugin {
        primary_window: Some(Window {
            title: "A line schematic".into(),
            resolution: (1280, 720).into(),
            ..default()
        }),
        ..default()
    }),
    // lyon's tessellation, and Bevy's mesh picking, which sees `Mesh2d`
    // as well as `Mesh3d`. Neither is part of `DefaultPlugins`.
    ShapePlugin,
    MeshPickingPlugin,
    LinePlugin,
    SchematicPlugin,
))
```

Since the station's body is on the station's entity, a click on it is a click on the
station; a click on its frame bubbles up to the station (Chapter 10). The selection is
Chapter 10's: a `Selected` marker, one station at a time, cleared by a click on the
background, where the window is the hit:

```rust
/// A click on a station's body, or on its frame, which bubbles up to it,
/// selects that station alone; a click on the background clears.
fn click_station(
    mut click: On<PointerClick>,
    stations: Query<(), With<Station>>,
    windows: Query<(), With<Window>>,
    selection: Query<Entity, With<Selected>>,
    mut commands: Commands,
) {
    let on_station = stations.contains(click.entity);
    if !(on_station || windows.contains(click.entity)) {
        return;
    }
    click.propagate(false);
    for entity in &selection {
        if entity != click.entity {
            commands.entity(entity).remove::<Selected>();
        }
    }
    if on_station {
        commands.entity(click.entity).insert(Selected);
    }
}
```

Thin lines are hard to hit: a conveyor 3 pixels wide gives the pointer 3 pixels. Each
conveyor therefore has a child with the same polyline stroked 18 pixels wide in
`Color::NONE`. It is drawn, so it is pickable, and fully transparent, so it is never
seen. A hidden shape would not do: by default the backend ray casts only against
entities that are visible in the view. Hovering the hit area hovers the conveyor,
because `Hovered`, which the schematic gives each conveyor, covers its descendants
(Chapter 10):

```rust
/// The conveyor under the pointer, its hit area included, turns blue:
/// `Hovered` covers the entity and its descendants (Chapter 10).
#[allow(clippy::type_complexity)]
fn hover_conveyors(
    conveyors: Query<(&Hovered, &OwnMaterial), (With<Conveyor>, Changed<Hovered>)>,
    mut materials: ResMut<Assets<ColorMaterial>>,
) {
    for (hovered, own) in &conveyors {
        if let Some(mut material) = materials.get_mut(&own.0) {
            material.color = if hovered.get() {
                CONVEYOR_HOVERED
            } else {
                CONVEYOR
            };
        }
    }
}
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
/// The painter keeps its settings between calls, like a pen: set the color,
/// thickness and position, then draw. Arcs are filled bands, antialiased in
/// the fragment shader; angles run clockwise from straight up.
fn draw_with_painter(time: Res<Time>, mut painter: ShapePainter) {
    let t = time.elapsed_secs();
    let sweep = 1.5 * PI;
    for station in 0..NAMES.len() {
        let (utilization, buffer, alarm) = reading(station, t);
        let at = gauge_at(-320.0, station);
        painter.reset();
        painter.set_translation(at.extend(0.0));
        painter.hollow = true;
        painter.thickness = 9.0;
        painter.cap = Cap::Round;
        painter.set_color(TRACK);
        painter.arc(RADIUS, -0.75 * PI, 0.75 * PI);
        painter.set_color(value_color(utilization));
        painter.arc(RADIUS, -0.75 * PI, -0.75 * PI + sweep * utilization);
        if alarm {
            // Twice a second: the ring grows and fades.
            let pulse = (TAU * 2.0 * t).sin() * 0.5 + 0.5;
            painter.thickness = 3.0;
            painter.set_color(ALARM.with_alpha(1.0 - 0.7 * pulse));
            painter.circle(RADIUS + 12.0 + 8.0 * pulse);
        }
        // The buffer: a frame and a bar, left aligned.
        painter.hollow = false;
        painter.corner_radii = Vec4::splat(3.0);
        painter.set_translation((at + Vec2::new(150.0, -8.0)).extend(0.0));
        painter.set_color(TRACK);
        painter.rect(Vec2::new(160.0, 14.0));
        painter.set_color(Color::srgb(0.85, 0.62, 0.30));
        let width = 160.0 * buffer;
        painter.translate(Vec3::new((width - 160.0) / 2.0, 0.0, 0.1));
        painter.rect(Vec2::new(width, 14.0));
    }
}
```

The painter's arcs run clockwise from straight up. Bevy's gizmo arcs start at $+Y$ and
run counterclockwise, so the gizmo side turns its arcs into place:

```rust
/// The same panel with gizmos: lines only, so a band is drawn as its
/// outline, and a bar as a frame with a line across it.
fn draw_with_gizmos(time: Res<Time>, mut gizmos: Gizmos) {
    let t = time.elapsed_secs();
    let sweep = 1.5 * PI;
    for station in 0..NAMES.len() {
        let (utilization, buffer, alarm) = reading(station, t);
        let at = gauge_at(320.0, station);
        // Gizmo arcs start at +Y and run counterclockwise: the empty end of
        // the gauge is at 135 degrees, the value runs clockwise from there.
        let start = 3.0 * FRAC_PI_4 - sweep;
        gizmos
            .arc_2d(
                Isometry2d::new(at, Rot2::radians(start)),
                sweep,
                RADIUS,
                TRACK,
            )
            .resolution(64);
        let value = sweep * utilization;
        let from = Rot2::radians(3.0 * FRAC_PI_4 - value);
        for r in [RADIUS - 4.0, RADIUS, RADIUS + 4.0] {
            gizmos
                .arc_2d(
                    Isometry2d::new(at, from),
                    value,
                    r,
                    value_color(utilization),
                )
                .resolution(64);
        }
        if alarm {
            let pulse = (TAU * 2.0 * t).sin() * 0.5 + 0.5;
            gizmos
                .circle_2d(
                    at,
                    RADIUS + 12.0 + 8.0 * pulse,
                    ALARM.with_alpha(1.0 - 0.7 * pulse),
                )
                .resolution(64);
        }
        let bar = at + Vec2::new(150.0, -8.0);
        gizmos.rect_2d(bar, Vec2::new(160.0, 14.0), TRACK);
        let left = bar.x - 80.0;
        let end = left + 160.0 * buffer;
        gizmos.line_2d(
            Vec2::new(left, bar.y),
            Vec2::new(end, bar.y),
            Color::srgb(0.85, 0.62, 0.30),
        );
    }
}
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
/// The mouse's own pointer, driven by `PointerInput` messages, as in
/// Chapter 10: the click goes through mesh picking and the observers.
fn play_demo(
    mut frame: Local<u32>,
    window: Single<Entity, With<PrimaryWindow>>,
    camera: Single<(&Camera, &GlobalTransform), With<Camera2d>>,
    stations: Query<(&Station, &Place)>,
    conveyors: Query<(&Conveyor, &Route)>,
    names: Query<&Station>,
    mut pointer: MessageWriter<PointerInput>,
) {
    *frame += 1;
    let (camera, camera_transform) = *camera;
    let target = RenderTarget::Window(WindowRef::Entity(*window))
        .normalize(Some(*window))
        .unwrap();
    let mut send = |at: Vec2, action: PointerAction| {
        if let Ok(position) = camera.world_to_viewport(camera_transform, at.extend(0.0))
        {
            let location = Location {
                target: target.clone(),
                position,
            };
            pointer.write(PointerInput::new(PointerId::Mouse, location, action));
        }
    };
    let wash = stations
        .iter()
        .find(|(s, _)| s.name == "Wash")
        .map(|(_, place)| place.0 + Vec2::new(-40.0, 20.0));
    // The rework loop's long bottom segment, 6 pixels beside its center line.
    let rework = conveyors
        .iter()
        .find(|(c, _)| {
            names.get(c.to).is_ok_and(|s| s.name == "Mill") && c.capacity == 8
        })
        .map(|(_, route)| (route.0[1] + route.0[2]) / 2.0 + Vec2::new(0.0, 6.0));
    let primary = PointerButton::Primary;
    match (*frame, wash, rework) {
        (60, Some(at), _) => send(at, PointerAction::Move { delta: Vec2::ZERO }),
        (62, Some(at), _) => send(at, PointerAction::Press(primary)),
        (64, Some(at), _) => send(at, PointerAction::Release(primary)),
        (80, _, Some(at)) => send(at, PointerAction::Move { delta: Vec2::ZERO }),
        _ => {}
    }
}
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
/// A belt's load changes many times a minute, and its drawing only when
/// the number of parts on it does: then lyon tessellates the filled slots
/// again, and nothing else.
fn rebuild_queues(
    conveyors: Query<(&Conveyor, &Drawings), Changed<Conveyor>>,
    belts: Query<&Children, With<ConveyorDrawing>>,
    mut fills: Query<(&mut QueueFill, &mut Shape)>,
) {
    for (conveyor, drawn) in &conveyors {
        let parts = conveyor.load.len().min(conveyor.capacity);
        for children in belts.iter_many(drawn.entities()).flatten() {
            for child in children {
                let Ok((mut fill, mut shape)) = fills.get_mut(*child) else {
                    continue;
                };
                if fill.shown != parts {
                    fill.shown = parts;
                    *shape = queue_fill(fill.slots, parts);
                }
            }
        }
    }
}

/// The frame follows the station's selection, whoever made it: the few
/// stations are checked every frame, and a frame is rebuilt only when its
/// state differs.
fn rebuild_frames(
    drawings: Query<(&DrawingOf, &Children), With<StationDrawing>>,
    stations: Query<(Has<Selected>, &Placement)>,
    mut frames: Query<(&mut Frame, &mut Shape)>,
) {
    for (of, children) in &drawings {
        let Ok((selected, placement)) = stations.get(of.0) else {
            continue;
        };
        for child in children {
            let Ok((mut state, mut shape)) = frames.get_mut(*child) else {
                continue;
            };
            if state.selected != selected {
                state.selected = selected;
                *shape = frame(footprint(placement), selected);
            }
        }
    }
}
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
