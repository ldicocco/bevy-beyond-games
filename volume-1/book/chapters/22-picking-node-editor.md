# Chapter 22 · Picking and Direct Manipulation: A Node Editor

Sooner or later every visualization grows hands. You plot a production line in 3D,
and the first question from a colleague is "can I click a machine and see its
numbers?". You build a dataflow pipeline, and the next request is a canvas on which
operators can wire blocks together with the mouse. Interaction like this is called
*direct manipulation*: the user points at the thing itself instead of looking it up in
a list.

The hard part is not reacting to a click; it is answering the question *what is under
the pointer?* The answer depends on cameras and projections, on meshes, sprites, UI
nodes and anything else you render, on which of them are in front, on viewports and
render layers, and on whether the pointer is a mouse, a finger or a pen. Bevy answers
that question once, for everything, in `bevy_picking`. On top of the answer it builds
an event model that will feel familiar if you have ever written JavaScript for a web
page: pointer-over and pointer-out, press, release, click, drag, drag-and-drop, all
delivered to the entity under the pointer and bubbling up to its ancestors.

In this chapter you build two tools with it: a small dataflow **node editor** in 2D,
in which you drag nodes around, wire output ports to input ports and watch the graph
evaluate itself, and a **3D machine selector** that highlights and inspects the
stations of a production line.

**In this chapter you will learn:**

- how the picking pipeline works, from raw input through pointers, backends and the
  hover map to pointer events;
- the flat pointer events of Bevy 0.20 (`PointerOver`, `PointerClick`, `PointerDrag`,
  `PointerDragDrop`, ...), their fields and the order in which they arrive;
- how events bubble through the entity hierarchy, how to stop them, and where
  observers fit in;
- how to control what can be picked with `Pickable`, and which backends exist
  (mesh, sprite, UI, and your own);
- how to model selection, dragging, connecting and deleting with components,
  relationships and commands;
- how to cast rays yourself with `MeshRayCast`, and how to drive picking with a
  virtual pointer for demos and tests.

## The question picking answers

Imagine writing hit testing yourself. For a 2D canvas with rectangles, you convert
the cursor position from window pixels to world coordinates and test each rectangle.
Then a node gets ports, which are circles on top of the rectangle, and you must make
sure the topmost shape wins. Then you add a UI panel over the canvas, and clicks on
the panel must not reach the canvas. Then you add a 3D view, where hit testing means
casting a ray through the camera and intersecting triangles. Then a second window.
Each new thing you render needs its own hit test, and all hit tests need to agree on
who is in front.

`bevy_picking` splits this problem in two. *Backends* answer "which entities does
this pointer touch, and how far away are they?" for one kind of content each. The
core then merges all answers, decides what is actually hovered, and turns changes of
that state into events. You attach behavior to entities with observers (Chapter 7):

```rust
commands
    .spawn((Mesh2d(mesh), MeshMaterial2d(material), Transform::default()))
    .observe(|click: On<PointerClick>| {
        println!("clicked {} at {}", click.entity, click.pointer.position);
    });
```

That is the whole programming model. There is no "is the mouse inside this
rectangle" code anywhere in your application.

`DefaultPlugins` already contains the core (`DefaultPickingPlugins`: input, picking
and interaction plugins) and two backends: the UI backend (added by `UiPlugin`) and the
sprite backend (added by `SpritePlugin`). The **mesh backend is not included**; you add
`MeshPickingPlugin` yourself, because ray casting against every mesh in a large scene
has a cost you should opt into. All three are enabled by Bevy's default `picking`
cargo feature collection (`mesh_picking`, `sprite_picking`, `ui_picking`).

> [!NOTE]
> **Changed in 0.20:** pointer events are *flat*. What used to be
> `On<Pointer<Click>>` is now `On<PointerClick>`; the fields of the old inner event
> (`button`, `hit`, `delta`, ...) live directly on the event, and the pointer data moved
> into a `pointer` field: `click.pointer.id`, `click.pointer.position` (a plain
> `Vec2`). Code that must be generic over all pointer events uses the new
> `PointerEvent` trait. Tutorials written for 0.15 to 0.19 use the old form.

## The picking pipeline

Picking runs every frame as a short pipeline of system sets in the `First` and
`PreUpdate` schedules, so that by the time your `Update` systems run, all pointer
events of the frame have been delivered.

![The picking pipeline: pointer input updates pointer entities, backends report hits, the hover map decides what is hovered, and pointer events are triggered on entities.](../images/ch22-picking-pipeline.svg)

**Pointers.** A pointer is an entity with a `PointerId` component: `PointerId::Mouse`,
`PointerId::Touch(id)` for each finger, or `PointerId::Custom(uuid)` for anything you
invent. Its `PointerLocation` component holds the render target (usually a window) and
the position in *logical pixels, origin top-left, y down*. Input plugins do not write
these components directly; they send `PointerInput` messages (move, press, release,
scroll, cancel) in `PickingSystems::Input`, and `PointerInput::receive` applies them.
Because everything downstream only sees these messages, a pointer driven by your own
code behaves exactly like the mouse. The node editor uses that for its demo.

**Rays.** For every pair of (pointer, camera) where the pointer is inside the camera's
viewport, the `RayMap` resource holds a world-space ray, computed with
`Camera::viewport_to_world`. Ray-based backends just iterate it; viewports, HiDPI
scaling and multiple windows are already handled.

**Backends** run in `PickingSystems::Backend`. Each one writes `PointerHits` messages:
"pointer P touches entities E1, E2, ... at these depths, in this order layer". The
depth is a distance along the ray; the order is normally the camera's `order`, plus a
small offset for UI so that UI drawn by the same camera sorts above the scene. Backends
do not sort, filter or decide anything; they only report.

**Hover.** `generate_hovermap` (in `PickingSystems::Hover`) collects all hits per
pointer, walks them from the highest order layer down and from nearest to farthest,
and stops at the first entity that *blocks*. The result is the `HoverMap` resource:
for each pointer, the set of entities it hovers, with their `HitData`. Normally that is
one entity, the topmost. The previous frame's map is kept as `PreviousHoverMap`, and
comparing the two is how "the pointer entered this entity" is detected.

**Events.** Finally `pointer_events` compares the hover maps and replays the frame's
`PointerInput` messages against them to produce pointer events. Each event is both
*triggered* as an entity event (so observers run) and *written* as a message (so
ordinary systems can read it with `MessageReader<PointerClick>`). Observers run at the
sync point right after this system, still in `PreUpdate`.

The hover step is where the window gets involved too: a built-in window backend reports
the window entity itself as hit, behind everything else (order negative infinity).
When the pointer is over empty space, the *window* is hovered and receives the events.
That is how you detect a click on the background.

## Pointer events

Every pointer event is an `EntityEvent` with at least three fields: `entity` (the
target), `pointer` (a `Pointer` with `id`, `target` and `position`) and, for most of
them, `hit` (a `HitData` with the `camera` that saw the hit, the `depth`, and an
optional world-space `position` and `normal`, depending on the backend). The others
add what they need:

| Event | Fires when | Extra fields |
|---|---|---|
| `PointerOver` / `PointerOut` | the pointer starts or stops hovering the entity | |
| `PointerEnter` / `PointerLeave` | like over/out, but per subtree (see below) | `is_in_bounds` / `was_in_bounds` |
| `PointerMove` | the pointer moves over the entity | `delta` |
| `PointerPress` / `PointerRelease` | a button goes down or up over it | `button`, `count` (press) |
| `PointerClick` | press and release on the same entity | `button`, `duration`, `count` |
| `PointerDragStart` / `PointerDrag` / `PointerDragEnd` | the pressed entity is dragged | `button`; `delta` and `distance` (drag), `distance` (end) |
| `PointerDragEnter` / `PointerDragOver` / `PointerDragLeave` / `PointerDragDrop` | something is dragged over or dropped on the entity | `button`, `dragged` or `dropped` |
| `PointerScroll` | the wheel or touchpad scrolls over it | `unit`, `x`, `y`, `phase` |
| `PointerCancel` | the pointer is canceled (touch) | |

A few properties are worth knowing before you write handlers:

- **Positions are in window pixels.** `pointer.position`, `delta` and `distance` are
  screen-space, y pointing down. To move something in the world you convert with the
  camera (`viewport_to_world_2d` in 2D, `viewport_to_world` and a plane intersection
  in 3D), which you will see in the node editor.
- **Drag is about the pressed entity.** `PointerDragStart` fires on the entity the
  button went down on, at the first movement while the button is held. From then on,
  `PointerDrag` keeps firing on that same entity, wherever the pointer is. The
  entities the pointer passes over receive `PointerDragEnter`, `PointerDragOver` and
  `PointerDragLeave`, with the dragged entity in `dragged`. On release, whatever is
  under the pointer gets `PointerDragDrop` with `dropped` set, and the dragged entity
  gets `PointerDragEnd`.
- **A drag can end in a click.** `PointerClick` only requires that press and release
  happen on the same entity. If the dragged node moves along with the pointer, the
  release lands on it and a click follows the drag.
- **Click and release target the previous frame's hover.** Touch pointers hover
  nothing in the frame they are lifted, so Bevy uses the previous hover map for these
  two events.
- **Within a frame the order is fixed:** first `PointerOut`, `PointerLeave`,
  `PointerDragLeave` for what the pointer left; then `PointerDragEnter`,
  `PointerEnter`, `PointerOver` for what it reached; then, per input message, the drag,
  move, press, click, release and drop events. You will meet a consequence of this
  order in the node editor.

## Observers, bubbling and propagation

Pointer events *bubble*. After the observers of the target entity have run, the event
travels to the entity's parent (following `ChildOf`), then to its parent, and so on;
when an entity has no parent, the event continues to the window the pointer is on.
This is implemented by the `PointerTraversal` query that every pointer event declares
as its propagation path (`#[entity_event(propagate = PointerTraversal,
auto_propagate)]` in the source).

Bubbling is what makes composite objects easy. A machine in the 3D example is a parent
entity without a mesh and four child meshes (base, housing, tool head, light). The
mesh backend only ever hits the children, but one observer on the parent receives
clicks on any of them. Inside an observer, `event.entity` is the entity *currently*
being visited (the parent, for an observer on the parent), and
`event.original_event_target()` is the entity that was originally hit (the part).

Bubbling is also what you sometimes have to stop. In the node editor, ports are
children of their node. A drag that starts on a port should draw a wire, not move the
node, so the port's observer calls `drag.propagate(false)`. The remaining observers of
the current entity still run; only the trip upwards ends.

`PointerEnter` and `PointerLeave` are the exception: they do not bubble. Bevy computes
which ancestors the pointer really entered or left and sends each of them its own
event. Moving between two children of the same parent produces `PointerOut` and
`PointerOver` on the parent (bubbled from the children), but no `PointerLeave` or
`PointerEnter`. This is the difference between the `mouseover` and `mouseenter` events
on the web, and it decides which pair you want: "is the pointer over this exact mesh?"
is over/out; "is the pointer somewhere over this node, including its parts?" is
enter/leave.

> [!WARNING]
> A *global* observer (`app.add_observer(...)`) of a propagating event runs once for
> **every entity the event visits**, not once per event. A global
> `On<PointerClick>` observer fires for the port, again for its node, and again for
> the window. Either check `event.entity == event.original_event_target()`, or
> prefer entity observers, which run only for their entity.

## Controlling what can be picked

The `Pickable` component overrides the default behavior of an entity with two flags:

- `is_hoverable`: whether the entity can be hovered and receive events at all;
- `should_block_lower`: whether it hides the entities behind it from the pointer.

Entities without `Pickable` behave like `Pickable::default()`: hoverable and blocking.
`Pickable::IGNORE` sets both to false; picking then behaves as if the entity did not
exist. Use it for decorations: floor planes, labels, overlays and hint texts. Every UI
node is pickable by default, so a help text placed over a canvas silently swallows the
clicks meant for the canvas until you give it `Pickable::IGNORE`. An entity that is
hoverable but does not block (`should_block_lower: false`) lets you build things like
a translucent selection rectangle that reports hovering while the content below it
still receives events.

Each backend also has opt-in rules of its own:

| Backend | Plugin | What is considered |
|---|---|---|
| mesh | `MeshPickingPlugin` (add it) | every `Mesh3d` and `Mesh2d`; with `MeshPickingSettings::require_markers`, only cameras with `MeshPickingCamera` and entities with `Pickable` |
| sprite | `SpritePickingPlugin` (default) | only sprites that have `Pickable`; by alpha threshold or bounding box (`SpritePickingSettings`) |
| UI | `UiPickingPlugin` (default) | every UI node, unless `Pickable` says otherwise |
| window | part of the core | the window, behind everything |

All backends respect `RenderLayers`: a camera only picks what it renders. The global
`PickingSettings` resource switches the whole system, input collection, hover updates
or window picking on and off.

If you prefer state over events, two components let ordinary change detection do the
work: insert `Hovered` on an entity and Bevy keeps it equal to "the mouse is over this
entity or any of its descendants" (like CSS `:hover`); `DirectlyHovered` ignores
descendants. Both only change when the state changes, so `Changed<Hovered>` is cheap,
and both track only the **mouse** pointer. `PickingInteraction` aggregates all pointers
into `None`, `Hovered` or `Pressed`. Every pointer entity also carries a
`PointerInteraction` component listing everything it currently touches, nearest first,
which is handy for cursors, tooltips and status bars.

When something does not react, add `DebugPickingPlugin` from
`bevy::dev_tools::picking_debug` and set the `DebugPickingMode` resource to `Normal` or
`Noisy`: it logs events and overlays the hover state.

## Putting it together: a node editor

The first example is a small dataflow editor. Nodes are rounded rectangles with a
title bar, input ports on the left and an output port on the right. You can drag
nodes, drag a wire from an output to an input, select nodes and wires with a click and
delete them, and scroll over a constant to change it. The graph evaluates itself every
frame: `Constant` nodes produce values, `Add` and `Multiply` combine them, `Display`
shows the result.

The program lives in `code/examples/examples/ch22_node_editor/`, split into five
modules: `main.rs` (setup), `nodes.rs` (spawning, hover, drag, selection, deletion),
`edges.rs` (wires and ports), `eval.rs` (evaluation) and `demo.rs` (a scripted virtual
pointer). Run it with `cargo run --example ch22_node_editor`.

Screenshots cannot show interaction, so the example plays a short scripted demo at
startup: a virtual pointer drags a wire from the lower `Constant` to the second input
of `Multiply`, clicks `Multiply` to select it, and hovers over `Display`. Here is the
moment just before the wire is dropped:

![The node editor during the scripted demo: a wire (yellow) is being dragged from a Constant's output port; the target input port glows green because it accepts the connection.](../images/screens/ch22_node_editor_drag.png)

And a second later, with the graph complete and evaluated:

![The finished graph: (3 + 4) x 2.5 = 17.5. Multiply is selected (pink outline), the virtual pointer hovers over Display (gray outline).](../images/screens/ch22_node_editor.png)

### Setup

The `App` adds `MeshPickingPlugin`, because nodes and ports are `Mesh2d` entities, and
four small plugins of its own:

```rust
fn main() {
    App::new()
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: "Node editor".into(),
                ..default()
            }),
            ..default()
        }))
        // The mesh backend is not part of `DefaultPlugins`. Our nodes and ports
        // are `Mesh2d` entities, so this is the backend that hit-tests them.
        .add_plugins(MeshPickingPlugin)
        .add_plugins((
            nodes::NodesPlugin,
            edges::EdgesPlugin,
            eval::EvalPlugin,
            demo::DemoPlugin,
        ))
        .insert_resource(ClearColor(Color::srgb_u8(21, 23, 28)))
        .add_systems(Startup, (setup_view, nodes::spawn_example_graph))
        .run();
}
```

### The data model

Everything about the graph is plain ECS data. A node is an entity with a `NodeKind`;
a port is a child entity with a `Port`; "selected" and "hovered" are marker
components:

```rust
/// What a node computes. A `Constant` stores its value in the variant.
#[derive(Component, Clone, Copy, Debug)]
#[require(NodeValue)]
pub enum NodeKind {
    Constant(f32),
    Add,
    Multiply,
    Display,
}

/// A connection point on a node. Ports are child entities of their node.
#[derive(Component, Clone, Copy, PartialEq, Eq, Debug)]
pub enum Port {
    Input(u8),
    Output,
}

/// Selection is just a marker component: "selected" is a query filter away.
#[derive(Component)]
pub struct Selected;

/// The pointer is over the node or one of its parts (header, ports, ...).
#[derive(Component)]
pub struct NodeHovered;

/// Where, relative to the pointer, the node was grabbed.
#[derive(Component)]
struct DragOffset(Vec2);

/// The text child that shows a node's value.
#[derive(Component)]
pub struct ValueLabel;
```

Edges are entities too, following the edge-entity pattern from Chapter 8. An edge
points at an output port with one relationship and at an input port with another, and
Bevy maintains the reverse lists on the ports:

```rust
/// Marker for edge entities. An edge has no transform of its own: it is drawn
/// between the two ports it references.
#[derive(Component)]
pub struct Edge;

/// The output port an edge starts from. This is a relationship: Bevy keeps the
/// matching `OutgoingEdges` component on the port up to date.
#[derive(Component)]
#[relationship(relationship_target = OutgoingEdges)]
pub struct EdgeFrom(pub Entity);

/// All edges leaving an output port. `linked_spawn` despawns those edges when
/// the port is despawned, so deleting a node deletes its wires.
#[derive(Component)]
#[relationship_target(relationship = EdgeFrom, linked_spawn)]
pub struct OutgoingEdges(Vec<Entity>);

/// The input port an edge ends at.
#[derive(Component)]
#[relationship(relationship_target = IncomingEdges)]
pub struct EdgeTo(pub Entity);

/// The edges ending at an input port (at most one, enforced by `Connect`).
#[derive(Component)]
#[relationship_target(relationship = EdgeTo, linked_spawn)]
pub struct IncomingEdges(Vec<Entity>);

/// The pointer is over this edge.
#[derive(Component)]
struct EdgeHovered;
```

![Entities of the node editor: parts and ports are children of their node; an edge entity points at an output port and an input port through two relationships.](../images/ch22-node-entities.svg)

Because both relationship targets are `linked_spawn`, deleting gets the cascade right
for free: despawning a node despawns its children, including its ports, and despawning
a port despawns the edges listed in its `OutgoingEdges` or `IncomingEdges`. No wire can
ever dangle from a deleted node.

Creating an edge involves validation (output to input, not on the same node) and a
rule (an input accepts one wire; a new one replaces the old one). Both the startup
code and the drop handler need it, so it is a custom command (Chapter 5):

```rust
/// Connects an output port to an input port. A custom command, so that the
/// startup code and the drop handler share the same validation.
pub struct Connect {
    pub from: Entity,
    pub to: Entity,
}

impl Command for Connect {
    type Out = ();

    fn apply(self, world: &mut World) {
        let valid = matches!(world.get::<Port>(self.from), Some(Port::Output))
            && matches!(world.get::<Port>(self.to), Some(Port::Input(_)));
        let node_of = |port| world.get::<ChildOf>(port).map(ChildOf::parent);
        if !valid || node_of(self.from) == node_of(self.to) {
            return;
        }
        // An input takes a single wire: a new connection replaces the old one.
        let old: Vec<Entity> = world
            .get::<IncomingEdges>(self.to)
            .map_or_default(|edges| edges.iter().collect());
        for edge in old {
            world.despawn(edge);
        }
        world
            .spawn((
                Edge,
                Name::new("edge"),
                EdgeFrom(self.from),
                EdgeTo(self.to),
            ))
            .observe(|over: On<PointerOver>, mut commands: Commands| {
                commands.entity(over.entity).insert(EdgeHovered);
            })
            .observe(|out: On<PointerOut>, mut commands: Commands| {
                commands.entity(out.entity).remove::<EdgeHovered>();
            })
            .observe(select_on_click);
    }
}
```

The edge gets its own observers right away. An edge has no mesh, so no built-in
backend will ever report it; the custom backend later in this section makes these
observers fire.

### Spawning a node

`spawn_node` builds the body mesh, the header, two text labels and the ports as
children, then attaches the node's observers:

```rust
pub fn spawn_node(
    commands: &mut Commands,
    assets: &NodeAssets,
    kind: NodeKind,
    name: &str,
    position: Vec2,
) -> SpawnedNode {
    let mut inputs = Vec::new();
    let mut output = None;
    let header_y = (NODE_SIZE.y - HEADER_HEIGHT) / 2.0;
    let mut node = commands.spawn((
        Name::new(name.to_string()),
        kind,
        Mesh2d(assets.body_mesh.clone()),
        MeshMaterial2d(assets.body_material.clone()),
        Transform::from_translation(position.extend(0.0)),
    ));
    node.with_children(|parts| {
        // The header is a separate mesh. It is pickable, and pointer events that
        // hit it bubble up to the node, so the node's observers handle them.
        parts.spawn((
            Mesh2d(assets.header_mesh.clone()),
            MeshMaterial2d(assets.header_materials[kind.index()].clone()),
            Transform::from_xyz(0.0, header_y, 0.1),
        ));
        parts.spawn((
            Text2d::new(kind.title()),
            text_font(&assets.title_font, 15.0),
            Transform::from_xyz(0.0, header_y, 0.2),
        ));
        parts.spawn((
            ValueLabel,
            Text2d::default(),
            text_font(&assets.value_font, 20.0),
            Transform::from_xyz(0.0, -HEADER_HEIGHT / 2.0, 0.2),
        ));
        for index in 0..kind.input_count() {
            let y = input_port_y(kind.input_count(), index);
            let label = format!("{name}/in {index}");
            let mut port =
                parts.spawn(port_bundle(assets, Port::Input(index), label, -1.0, y));
            observe_port(&mut port);
            inputs.push(port.id());
        }
        if !matches!(kind, NodeKind::Display) {
            let y = input_port_y(1, 0);
            let label = format!("{name}/out");
            let mut port =
                parts.spawn(port_bundle(assets, Port::Output, label, 1.0, y));
            observe_port(&mut port);
            output = Some(port.id());
        }
    });
    // Observers on the node itself. Events that target the header or the body
    // arrive here; events on ports are stopped by the ports' own observers.
    node.observe(hover_enter)
        .observe(hover_leave)
        .observe(select_on_click)
        .observe(start_drag)
        .observe(drag_node)
        .observe(end_drag);
    if matches!(kind, NodeKind::Constant(_)) {
        node.observe(scroll_constant);
    }
    SpawnedNode { inputs, output }
}
```

The body and the header are `Mesh2d` rounded rectangles. Bevy has no rounded
rectangle primitive, but a rounded rectangle is convex, so the example builds a
`ConvexPolygon` from four quarter-circle arcs and turns it into a mesh with `.into()`
(see `rounded_rect` in `nodes.rs`). The labels are `Text2d` (Chapter 18). Text is not
picked by the mesh backend, so clicks on a title fall through to the header behind it,
and from there bubble to the node.

Notice which observers live where. The node observes enter/leave (hover), click
(selection), drag start/drag/drag end (moving) and, for constants, scroll. The ports
get their own set through `observe_port`. Each `.observe(...)` call spawns one small
observer entity that watches one entity; with a few dozen nodes that is nothing. If
you had thousands of identical entities, one observer with several watched entities,
or a global observer that filters by component, would be leaner.

The startup graph is spawned with the same function, and the wires with the same
`Connect` command that the mouse uses. The fifth wire is left for the demo pointer:

```rust
/// The startup graph: (3 + 4) x 2.5, with the last wire left for the demo pointer.
pub fn spawn_example_graph(mut commands: Commands, assets: Res<NodeAssets>) {
    let mut node =
        |kind, name, x, y| spawn_node(&mut commands, &assets, kind, name, vec2(x, y));
    let a = node(NodeKind::Constant(3.0), "Constant A", -470.0, 170.0);
    let b = node(NodeKind::Constant(4.0), "Constant B", -470.0, 10.0);
    // Constant C -> Multiply input 1 is left unconnected: the demo pointer wires it.
    node(NodeKind::Constant(2.5), "Constant C", -200.0, -170.0);
    let add = node(NodeKind::Add, "Add", -200.0, 90.0);
    let mul = node(NodeKind::Multiply, "Multiply", 90.0, 20.0);
    let display = node(NodeKind::Display, "Display", 380.0, 20.0);

    let wires = [
        (a.output, add.inputs[0]),
        (b.output, add.inputs[1]),
        (add.output, mul.inputs[0]),
        (mul.output, display.inputs[0]),
    ];
    for (from, to) in wires {
        commands.queue(Connect {
            from: from.unwrap(),
            to,
        });
    }
}
```

### Hover and selection

Hovering a node draws a gray outline around it; the outline must stay while the
pointer moves from the body onto a port or the header. That is the subtree semantics
of enter/leave:

```rust
fn hover_enter(enter: On<PointerEnter>, mut commands: Commands) {
    commands.entity(enter.entity).insert(NodeHovered);
}

fn hover_leave(leave: On<PointerLeave>, mut commands: Commands) {
    commands.entity(leave.entity).remove::<NodeHovered>();
}
```

Selection is a marker component, which makes every other question a query:
"draw outlines around `With<Selected>`", "delete `With<Selected>`". The same click
handler serves nodes and edges:

```rust
/// Shared by nodes and edges: a primary click selects the clicked entity.
pub fn select_on_click(
    mut click: On<PointerClick>,
    keys: Res<ButtonInput<KeyCode>>,
    selected: Query<Entity, With<Selected>>,
    mut commands: Commands,
) {
    if click.button != PointerButton::Primary {
        return;
    }
    // Without this, the click would keep bubbling up to the window, whose
    // observer clears the selection.
    click.propagate(false);
    if !keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]) {
        for entity in &selected {
            commands.entity(entity).remove::<Selected>();
        }
    }
    commands.entity(click.entity).insert(Selected);
}

/// Clicks that hit nothing land on the window entity: they clear the selection.
fn observe_background_clicks(
    window: Single<Entity, With<PrimaryWindow>>,
    mut commands: Commands,
) {
    commands.entity(*window).observe(
        |click: On<PointerClick>,
         selected: Query<Entity, With<Selected>>,
         mut commands: Commands| {
            for entity in &selected {
                commands.entity(entity).remove::<Selected>();
            }
            info!("background click at {}", click.pointer.position);
        },
    );
}
```

`propagate(false)` matters here. A click on a node bubbles up and eventually reaches
the window; the window has an observer that clears the selection, because a click on
the window means "click on empty canvas". Without stopping the propagation, every
click would select the node and then immediately deselect everything again. This
"selectable items on a clickable background" pattern appears in every editor, and
bubbling plus `propagate(false)` is the way to express it.

### Dragging nodes

A drag reports pointer positions in window pixels; the node lives in world
coordinates. The conversion is `Camera::viewport_to_world_2d`, which you met in
Chapter 18. At drag start the handler remembers where in the node the pointer grabbed
it, and during the drag it keeps that offset:

```rust
fn start_drag(
    drag: On<PointerDragStart>,
    camera: Single<(&Camera, &GlobalTransform)>,
    mut nodes: Query<&mut Transform, With<NodeKind>>,
    mut top_z: ResMut<TopZ>,
    mut commands: Commands,
) {
    let Ok(mut transform) = nodes.get_mut(drag.entity) else {
        return;
    };
    let (camera, camera_transform) = *camera;
    // Pointer positions are in window pixels (origin top-left, y down); the
    // camera converts them to world coordinates (origin center, y up).
    let Ok(pointer) =
        camera.viewport_to_world_2d(camera_transform, drag.pointer.position)
    else {
        return;
    };
    top_z.0 += 1.0;
    transform.translation.z = top_z.0;
    let offset = transform.translation.truncate() - pointer;
    commands.entity(drag.entity).insert(DragOffset(offset));
}

fn drag_node(
    drag: On<PointerDrag>,
    camera: Single<(&Camera, &GlobalTransform)>,
    mut nodes: Query<(&mut Transform, &DragOffset)>,
) {
    let Ok((mut transform, offset)) = nodes.get_mut(drag.entity) else {
        return;
    };
    let (camera, camera_transform) = *camera;
    if let Ok(pointer) =
        camera.viewport_to_world_2d(camera_transform, drag.pointer.position)
    {
        let z = transform.translation.z;
        transform.translation = (pointer + offset.0).extend(z);
    }
}

fn end_drag(drag: On<PointerDragEnd>, mut commands: Commands) {
    commands.entity(drag.entity).remove::<DragOffset>();
}
```

You could instead add `drag.delta` to the translation. That works at zoom level 1,
but `delta` is in screen pixels with y pointing down: once the camera zooms, pans or
rotates, a delta-based drag drifts away from the pointer. Converting the absolute
position keeps the grabbed point exactly under the pointer under any camera. The
handler also raises the grabbed node to the front by giving it the highest z value
so far, which affects both drawing order and the depth the mesh backend reports.

Two details: the drag events here are mostly *bubbled* ones. When you grab the title
bar, the drag events target the header entity, and the node's observers receive them
on the way up; `drag.entity` is then the node. And `DragOffset` is a component that
exists only during a drag, which is a convenient way to give an interaction state to
exactly the entities involved.

### Wiring ports with drag and drop

A wire starts as a *draft* on the output port and follows the pointer until it is
dropped. The port's drag observers stop propagation, so the node underneath stays
where it is:

```rust
/// A wire being dragged out of an output port, following the pointer.
#[derive(Component)]
pub struct WireDraft {
    cursor: Vec2,
}

pub fn observe_port(port: &mut EntityCommands) {
    port.observe(port_drag_start)
        .observe(port_drag)
        .observe(port_drag_end)
        .observe(port_drag_enter)
        .observe(port_drag_leave)
        .observe(port_drop)
        .observe(port_over)
        .observe(port_out);
}

fn port_drag_start(
    mut drag: On<PointerDragStart>,
    ports: Query<&Port>,
    camera: Single<(&Camera, &GlobalTransform)>,
    mut commands: Commands,
) {
    // A drag that starts on a port must not bubble up and move the node.
    drag.propagate(false);
    if drag.button == PointerButton::Primary
        && matches!(ports.get(drag.entity), Ok(Port::Output))
    {
        let (camera, camera_transform) = *camera;
        let cursor = camera
            .viewport_to_world_2d(camera_transform, drag.pointer.position)
            .unwrap_or_default();
        commands.entity(drag.entity).insert(WireDraft { cursor });
    }
}

fn port_drag(
    mut drag: On<PointerDrag>,
    mut drafts: Query<&mut WireDraft>,
    camera: Single<(&Camera, &GlobalTransform)>,
) {
    drag.propagate(false);
    let (camera, camera_transform) = *camera;
    if let Ok(mut draft) = drafts.get_mut(drag.entity)
        && let Ok(cursor) =
            camera.viewport_to_world_2d(camera_transform, drag.pointer.position)
    {
        draft.cursor = cursor;
    }
}

fn port_drag_end(mut drag: On<PointerDragEnd>, mut commands: Commands) {
    drag.propagate(false);
    commands.entity(drag.entity).remove::<WireDraft>();
}
```

The receiving end is the drag-and-drop family. While a wire is dragged over an input
port, the port gets `PointerDragEnter` with `dragged` set to the output port, and turns
green if the connection would be valid. On release it gets `PointerDragDrop` with
`dropped` set, and queues `Connect`:

```rust
/// `true` if dropping `dragged` on `target` would make a valid connection.
fn accepts(ports: &Query<(&Port, &ChildOf)>, target: Entity, dragged: Entity) -> bool {
    match (ports.get(target), ports.get(dragged)) {
        (Ok((Port::Input(_), to_node)), Ok((Port::Output, from_node))) => {
            to_node.parent() != from_node.parent()
        }
        _ => false,
    }
}

fn port_drag_enter(
    mut enter: On<PointerDragEnter>,
    ports: Query<(&Port, &ChildOf)>,
    assets: Res<NodeAssets>,
    mut materials: Query<&mut MeshMaterial2d<ColorMaterial>>,
) {
    enter.propagate(false);
    if accepts(&ports, enter.entity, enter.dragged)
        && let Ok(mut material) = materials.get_mut(enter.entity)
    {
        material.0 = assets.port_accept.clone();
    }
}

fn port_drag_leave(
    mut leave: On<PointerDragLeave>,
    assets: Res<NodeAssets>,
    mut materials: Query<&mut MeshMaterial2d<ColorMaterial>>,
) {
    leave.propagate(false);
    if let Ok(mut material) = materials.get_mut(leave.entity) {
        material.0 = assets.port_idle.clone();
    }
}

fn port_drop(mut drop: On<PointerDragDrop>, mut commands: Commands) {
    drop.propagate(false);
    // `dropped` is the entity the drag started on. `Connect` checks that it
    // really is an output port of another node.
    commands.queue(Connect {
        from: drop.dropped,
        to: drop.entity,
    });
}
```

This is the "drop target decides" model of drag and drop: the dragged thing knows
nothing about possible targets, and each target decides what it accepts. The drop
handler does not even check: `Connect` validates, so dropping a *node* on a port
(which also produces `PointerDragDrop`, with the node as `dropped`) is harmless.

The event order from the previous section shows up here. When the wire reaches a port,
the port receives `PointerDragEnter` *and then* `PointerOver` in the same frame. The
hover handler that enlarges the port and colors it white would overwrite the green
"accept" color, so it leaves the accept color alone:

```rust
if material.0 != assets.port_accept {
    material.0 = assets.port_hover.clone();
}
```

### A picking backend for wires

Wires are drawn with gizmos as cubic Bezier curves (Chapter 19), so no built-in backend
knows about them. Selecting a wire with a click is still easy, because writing a
backend is easy: take the rays from `RayMap`, decide which entities each ray touches,
and write `PointerHits`.

```rust
/// A picking backend for wires. Wires are gizmo lines, not meshes, so no
/// built-in backend can see them. A backend has one job: report which entities
/// each pointer is over, and how deep they are. Everything else (hover map,
/// events, bubbling) is shared with the other backends.
fn edge_picking_backend(
    ray_map: Res<RayMap>,
    cameras: Query<&Camera>,
    edges: Query<(Entity, &EdgeFrom, &EdgeTo), With<Edge>>,
    ports: Query<&GlobalTransform, With<Port>>,
    mut hits: MessageWriter<PointerHits>,
) {
    // One ray per (pointer, camera) pair, already built by bevy_picking.
    for (&ray_id, &ray) in ray_map.iter() {
        let Ok(camera) = cameras.get(ray_id.camera) else {
            continue;
        };
        // Where does the ray cross the plane of the wires? The distance along
        // the ray is the hit depth, comparable with the mesh backend's depths.
        let plane = InfinitePlane3d::new(Vec3::Z);
        let Some(depth) = ray.intersect_plane(Vec3::Z * EDGE_Z, plane) else {
            continue;
        };
        let point = ray.get_point(depth);
        let picks: Vec<(Entity, HitData)> = edges
            .iter()
            .filter_map(|(edge, from, to)| {
                let from = ports.get(from.0).ok()?.translation().truncate();
                let to = ports.get(to.0).ok()?.translation().truncate();
                (distance_to_wire(point.truncate(), from, to) <= PICK_TOLERANCE).then(
                    || (edge, HitData::new(ray_id.camera, depth, Some(point), None)),
                )
            })
            .collect();
        if !picks.is_empty() {
            hits.write(PointerHits::new(ray_id.pointer, picks, camera.order as f32));
        }
    }
}
```

The wire geometry is shared with the drawing code: `wire_points` samples the Bezier
curve, and `distance_to_wire` measures the distance from a point to the resulting
polyline:

```rust
/// Points along the cubic Bezier wire from an output port to an input port.
/// The control points leave and enter horizontally, as in most node editors.
fn wire_points(from: Vec2, to: Vec2) -> impl Iterator<Item = Vec2> {
    let bend = ((to.x - from.x).abs() * 0.5).max(60.0);
    let (c1, c2) = (from + Vec2::X * bend, to - Vec2::X * bend);
    (0..=WIRE_SEGMENTS).map(move |i| {
        let t = i as f32 / WIRE_SEGMENTS as f32;
        let u = 1.0 - t;
        u * u * u * from + 3.0 * u * u * t * c1 + 3.0 * u * t * t * c2 + t * t * t * to
    })
}

fn distance_to_wire(point: Vec2, from: Vec2, to: Vec2) -> f32 {
    let points: Vec<Vec2> = wire_points(from, to).collect();
    points
        .windows(2)
        .map(|segment| {
            let (a, b) = (segment[0], segment[1]);
            let t = ((point - a).dot(b - a) / (b - a).length_squared()).clamp(0.0, 1.0);
            point.distance(a + t * (b - a))
        })
        .fold(f32::INFINITY, f32::min)
}
```

The depth is chosen to be *consistent with the mesh backend*: both measure distance
along the same ray. Wires live in the plane z = -1, behind the nodes (z >= 0), so where
a wire runs under a node the node is nearer and blocks it, exactly as you would expect.
The order is the camera's order, like the mesh backend's. With those two numbers right,
the hover map merges the wire hits with the mesh hits without either backend knowing
about the other. The backend is registered with
`.add_systems(PreUpdate, edge_picking_backend.in_set(PickingSystems::Backend))`, and
from then on edges get `PointerOver`, `PointerOut` and `PointerClick` like everything
else: they highlight on hover, and the shared `select_on_click` handler selects them.

### Deleting

Delete and Backspace remove everything selected. All the bookkeeping happens in the
relationships:

```rust
fn delete_selection(
    keys: Res<ButtonInput<KeyCode>>,
    selected: Query<Entity, With<Selected>>,
    wire_drafts: Query<(), With<WireDraft>>,
    mut commands: Commands,
) {
    if !keys.any_just_pressed([KeyCode::Delete, KeyCode::Backspace])
        || !wire_drafts.is_empty()
    {
        return;
    }
    for entity in &selected {
        // Despawning a node despawns its children (ports), and despawning a port
        // despawns the edges attached to it (`linked_spawn`). `try_despawn`
        // because a selected edge may already be gone with its node.
        commands.entity(entity).try_despawn();
    }
}
```

`try_despawn` is used because a selected wire may already be gone, removed together
with its selected node; plain `despawn` would log a warning about the missing entity. The system also refuses to delete while a wire is being dragged.

### Live evaluation

The graph is evaluated by walking the relationships. A custom `SystemParam` bundles
the four read-only queries the walk needs and gives them a domain vocabulary,
`source_of` and `evaluate`:

```rust
/// A read-only view of the graph, bundled as a custom system parameter so the
/// traversal code does not need a long list of queries.
#[derive(SystemParam)]
pub struct Graph<'w, 's> {
    nodes: Query<'w, 's, (&'static NodeKind, &'static Children)>,
    ports: Query<'w, 's, (&'static Port, Option<&'static IncomingEdges>)>,
    edges: Query<'w, 's, &'static EdgeFrom>,
    parents: Query<'w, 's, &'static ChildOf>,
}

impl Graph<'_, '_> {
    /// The node whose output is wired into input `index` of `node`.
    fn source_of(&self, node: Entity, index: u8) -> Option<Entity> {
        let (_, children) = self.nodes.get(node).ok()?;
        let edge = children
            .iter()
            .find_map(|child| match self.ports.get(child) {
                Ok((Port::Input(i), Some(incoming))) if *i == index => {
                    incoming.iter().next()
                }
                _ => None,
            })?;
        // edge -> output port -> the port's parent node
        let output_port = self.edges.get(edge).ok()?.0;
        Some(self.parents.get(output_port).ok()?.parent())
    }

    /// Evaluates `node` recursively. `visiting` holds the nodes on the current
    /// path, so a cycle evaluates to `None` instead of recursing forever.
    pub fn evaluate(&self, node: Entity, visiting: &mut Vec<Entity>) -> Option<f32> {
        let (kind, _) = self.nodes.get(node).ok()?;
        if visiting.contains(&node) {
            return None;
        }
        visiting.push(node);
        let mut input = |index| {
            let source = self.source_of(node, index)?;
            self.evaluate(source, visiting)
        };
        let value = match kind {
            NodeKind::Constant(value) => Some(*value),
            NodeKind::Add => input(0).zip(input(1)).map(|(a, b)| a + b),
            NodeKind::Multiply => input(0).zip(input(1)).map(|(a, b)| a * b),
            NodeKind::Display => input(0),
        };
        visiting.pop();
        value
    }
}
```

The recursion keeps the nodes of the current path in `visiting`, so a cycle (the
editor allows you to build one) evaluates to `None` instead of overflowing the stack.
The evaluation runs every frame, which is fine for a graph this size; for a large graph
you would cache values and recompute only downstream of a change.

The results go into a `NodeValue` component with `set_if_neq`, and the labels update
only for nodes whose value or kind changed:

```rust
fn evaluate_graph(graph: Graph, mut values: Query<(Entity, &mut NodeValue)>) {
    for (node, mut value) in &mut values {
        // `set_if_neq` only marks the component changed if the value differs,
        // so `Changed<NodeValue>` below fires only when a result changes.
        value.set_if_neq(NodeValue(graph.evaluate(node, &mut Vec::new())));
    }
}

fn update_labels(
    nodes: Query<
        (&Name, &NodeKind, &NodeValue, &Children),
        Or<(Changed<NodeValue>, Changed<NodeKind>)>,
    >,
    mut labels: Query<&mut Text2d, With<ValueLabel>>,
    time: Res<Time>,
) {
    for (name, kind, value, children) in &nodes {
        let text = match (kind, value.0) {
            (NodeKind::Constant(constant), _) => format!("{constant:.1}"),
            (_, Some(value)) => format!("= {value:.2}"),
            (_, None) => "?".to_string(),
        };
        if matches!(kind, NodeKind::Display) {
            println!("[{:>5.2} s] {name}: {text}", time.elapsed_secs());
        }
        for child in children.iter() {
            if let Ok(mut label) = labels.get_mut(child) {
                label.0 = text.clone();
            }
        }
    }
}
```

This is the false-change pitfall of Chapter 5, avoided: `value.0 = ...` would mark every
`NodeValue` as changed in every frame, and `Changed<NodeValue>` would be useless. With
`set_if_neq`, the console shows exactly one line per real change of the display. In the
unattended run, the demo pointer drops its wire at 1.75 s:

```text
[ 0.00 s] Display: ?
[ 1.75 s] Display: = 17.50
```

### Scripting the pointer

The demo is not a special mode of the editor. It is a second pointer, with
`PointerId::Custom`, fed with `PointerInput` messages in the `First` schedule, exactly
where the mouse input plugin feeds the mouse pointer:

```rust
const DEMO_POINTER: PointerId = PointerId::Custom(Uuid::from_u128(0x22));

enum Action {
    /// Glide to the entity with this `Name` (plus an offset in world units)
    /// over the given number of seconds.
    GlideTo(&'static str, Vec2, f32),
    Press,
    Release,
    /// Move off the canvas, so that hovered entities receive `PointerOut`.
    Leave,
    /// Despawn the virtual pointer.
    Finish,
}

/// (time in seconds, action): drag a wire from Constant C into Multiply,
/// then click Multiply to select it and hover over Display.
const SCRIPT: &[(f32, Action)] = &[
    (0.3, Action::GlideTo("Constant C/out", Vec2::ZERO, 0.2)),
    (0.6, Action::Press),
    (0.65, Action::GlideTo("Multiply/in 1", Vec2::ZERO, 1.0)),
    (1.75, Action::Release),
    (2.0, Action::GlideTo("Multiply", vec2(0.0, -30.0), 0.3)),
    (2.4, Action::Press),
    (2.45, Action::Release),
    (2.7, Action::GlideTo("Display", vec2(40.0, 34.0), 0.3)),
    (3.6, Action::Leave),
    (3.7, Action::Finish),
];
```

The interesting part of the player is the bottom, where it writes ordinary pointer
input. A `Move` carries the new location and the delta, a press or release only the
button. Its `ScreenView` parameter is a custom `SystemParam`, like `Graph`, with the
primary window, the camera and the named entities the pointer glides to:

```rust
fn play_script(
    mut state: ResMut<DemoState>,
    time: Res<Time>,
    screen: ScreenView,
    pointers: Query<(Entity, &PointerId)>,
    mut input: MessageWriter<PointerInput>,
    mut commands: Commands,
) {
    let ScreenView {
        window,
        camera,
        targets,
    } = screen;
    let now = time.elapsed_secs();
    let (camera, camera_transform) = *camera;
    // The virtual pointer lives on the primary window, like the mouse.
    let window = WindowRef::Primary.normalize(Some(*window)).unwrap();
    let target = NormalizedRenderTarget::Window(window);
    // Where is the named entity on screen (in window pixels)?
    let screen_position = |name: &str, offset: Vec2| {
        let (_, transform) = targets.iter().find(|(n, _)| n.as_str() == name)?;
        let world = transform.translation() + offset.extend(0.0);
        camera.world_to_viewport(camera_transform, world).ok()
    };

    // Continue an ongoing glide: one `Move` per frame.
    let mut moves = Vec::new();
    if let Some((from, name, offset, start, duration)) = state.glide
        && let Some(goal) = screen_position(name, offset)
    {
        let t = ((now - start) / duration).clamp(0.0, 1.0);
        moves.push(from.lerp(goal, t * t * (3.0 - 2.0 * t)));
        if t >= 1.0 {
            state.glide = None;
        }
    }

    // Start the actions that are due.
    let mut buttons = Vec::new();
    while let Some((at, action)) = SCRIPT.get(state.next)
        && now >= *at
    {
        state.next += 1;
        let position = state.position.unwrap_or(vec2(640.0, 680.0));
        match action {
            Action::GlideTo(name, offset, duration) => {
                moves.push(position);
                state.glide = Some((position, name, *offset, now, *duration));
            }
            Action::Press => buttons.push(PointerAction::Press(PointerButton::Primary)),
            Action::Release => {
                buttons.push(PointerAction::Release(PointerButton::Primary))
            }
            Action::Leave => moves.push(vec2(-100.0, -100.0)),
            Action::Finish => {
                for (entity, id) in &pointers {
                    if *id == DEMO_POINTER {
                        commands.entity(entity).despawn();
                    }
                }
            }
        }
    }

    // Emit the pointer input messages, exactly as the mouse input plugin does.
    for position in moves {
        let delta = position - state.position.unwrap_or(position);
        state.position = Some(position);
        let location = Location {
            target: target.clone(),
            position,
        };
        let action = PointerAction::Move { delta };
        input.write(PointerInput::new(DEMO_POINTER, location, action));
    }
    for action in buttons {
        let location = Location {
            target: target.clone(),
            position: state.position.unwrap_or_default(),
        };
        input.write(PointerInput::new(DEMO_POINTER, location, action));
    }
}
```

Everything else, from hover through drag-and-drop to the `Connect` command, is the
real code path. That makes the same technique useful for automated tests of
interactive tools: spawn a pointer, script a gesture, run `app.update()` a few times,
and assert on the world. Since `Hovered` and `DirectlyHovered` only follow the mouse
pointer, the editor uses enter/leave observers for its hover outline, which work for
any pointer.

An editor built from entities, like this one, suits a tool whose graph is part of
the world, with nodes that other systems query. When the graph lives in an egui
panel, a ready-made widget is shorter; Volume 3 compares this editor with one.

## Picking in 3D: selecting machines

The second example, `code/examples/examples/ch22_pick_3d.rs`, applies the same model to
a 3D production line. Three machines stand behind a conveyor; workpieces move along it
and pass a light barrier. Hovering a machine lights it up, clicking selects it, an info
panel shows details, and a label floats above the selected machine.

![Selecting machines in 3D: the selected oven has a ring and a floating label, the info panel shows its data, and the light barrier on the right counts the passing workpieces.](../images/screens/ch22_pick_3d.png)

### Composite objects

Each machine is a root entity with `Machine` data and no mesh, and four child meshes:

```rust
/// One machine of the line: what it is, where it stands, and its color.
struct MachineSpec {
    name: &'static str,
    kind: &'static str,
    parts_per_hour: u32,
    x: f32,
    color: Color,
}

fn spawn_machine(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    spec: MachineSpec,
) {
    let MachineSpec {
        name,
        kind,
        parts_per_hour,
        x,
        color,
    } = spec;
    let body = materials.add(StandardMaterial {
        base_color: color,
        perceptual_roughness: 0.6,
        ..default()
    });
    let steel = materials.add(Color::srgb_u8(148, 163, 184));
    let light = materials.add(StandardMaterial {
        emissive: LinearRgba::rgb(0.2, 3.0, 0.4),
        ..default()
    });
    let mut machine = commands.spawn((
        Name::new(name),
        Machine {
            kind,
            parts_per_hour,
        },
        BodyMaterial(body.clone()),
        // Opt in to `Hovered`: true while the pointer is over this entity *or any
        // of its descendants*, like the CSS `:hover` pseudo-class.
        Hovered::default(),
        Transform::from_xyz(x, 0.0, -2.4),
        Visibility::default(),
        children![
            (
                Name::new("base"),
                Mesh3d(meshes.add(Cuboid::new(2.0, 0.4, 1.8))),
                MeshMaterial3d(steel.clone()),
                Transform::from_xyz(0.0, 0.2, 0.0),
            ),
            (
                Name::new("housing"),
                Mesh3d(meshes.add(Cuboid::new(1.5, 1.8, 1.4))),
                MeshMaterial3d(body.clone()),
                Transform::from_xyz(0.0, 1.3, 0.0),
            ),
            (
                Name::new("tool head"),
                Mesh3d(meshes.add(Cylinder::new(0.25, 1.0))),
                MeshMaterial3d(steel),
                Transform::from_xyz(0.0, 1.6, 1.05)
                    .with_rotation(Quat::from_rotation_x(std::f32::consts::FRAC_PI_2)),
            ),
            (
                Name::new("status light"),
                Mesh3d(meshes.add(Sphere::new(0.16))),
                MeshMaterial3d(light),
                Transform::from_xyz(0.5, 2.4, 0.0),
            ),
        ],
    ));
    // One observer on the root handles clicks on every part: the click on a
    // child mesh bubbles up the `ChildOf` hierarchy.
    machine.observe(select_machine);
    if name == "Oven O-3" {
        machine.insert(Selected); // start with something selected
    }
}
```

Two things make this machine "one object" for the user. First, `Hovered::default()` on
the root: Bevy sets it to `true` while the mouse is over any descendant, so the
highlight system only needs `Changed<Hovered>`:

```rust
/// `Hovered` only changes when the pointer enters or leaves, so change detection
/// makes this system do work only on those frames.
fn highlight_hovered(
    machines: Query<(&Hovered, &BodyMaterial), Changed<Hovered>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    for (hovered, body) in &machines {
        if let Some(mut material) = materials.get_mut(&body.0) {
            material.emissive = if hovered.get() {
                LinearRgba::rgb(0.25, 0.25, 0.3)
            } else {
                LinearRgba::BLACK
            };
        }
    }
}
```

Second, one `PointerClick` observer on the root, which receives the clicks bubbled up
from the parts and can still tell which part was hit:

```rust
fn select_machine(
    mut click: On<PointerClick>,
    names: Query<&Name>,
    selected: Query<Entity, With<Selected>>,
    mut commands: Commands,
) {
    // `entity` is the machine (the current target); the original target is the
    // part that was actually hit.
    let part = names
        .get(click.original_event_target())
        .map_or("?", Name::as_str);
    let machine = names.get(click.entity).map_or("?", Name::as_str);
    info!("clicked the {part} of {machine}");
    for entity in &selected {
        commands.entity(entity).remove::<Selected>();
    }
    commands.entity(click.entity).insert(Selected);
    click.propagate(false); // do not reach the window, which clears the selection
}

fn observe_background_clicks(
    window: Single<Entity, With<PrimaryWindow>>,
    mut commands: Commands,
) {
    commands.entity(*window).observe(
        |_click: On<PointerClick>,
         selected: Query<Entity, With<Selected>>,
         mut commands: Commands| {
            for entity in &selected {
                commands.entity(entity).remove::<Selected>();
            }
        },
    );
}
```

The log line names both the part that was hit and the machine that handled the
click. The floor,
the conveyor and the barrier posts are spawned with `Pickable::IGNORE`, so a click on
the floor reaches the window observer, which clears the selection. The workpieces are
ignored too: they move under the pointer constantly and should not steal hovers from
the machines behind them.

```rust
// Floor, conveyor and barrier posts are scenery: `Pickable::IGNORE` makes the
// picking backends skip them, so a click there reaches the window instead.
let scenery = materials.add(Color::srgb_u8(70, 76, 88));
commands.spawn((
    Mesh3d(meshes.add(Plane3d::default().mesh().size(40.0, 24.0))),
    MeshMaterial3d(materials.add(Color::srgb_u8(46, 50, 58))),
    Pickable::IGNORE,
));
commands.spawn((
    Mesh3d(meshes.add(Cuboid::new(15.0, 0.5, 1.4))),
    MeshMaterial3d(scenery.clone()),
    Transform::from_xyz(0.0, 0.25, 0.0),
    Pickable::IGNORE,
));
```

### What the pointer touches

Every pointer entity has a `PointerInteraction` component with all current hits, sorted
nearest first. The example draws the nearest hit's position and surface normal (both
provided by the mesh backend in world space) and shows the hit entity and its depth
in the info panel:

```rust
/// Every pointer entity carries a `PointerInteraction` with its sorted hits.
fn draw_pointer_hits(pointers: Query<&PointerInteraction>, mut gizmos: Gizmos) {
    for (_, hit) in pointers
        .iter()
        .filter_map(PointerInteraction::get_nearest_hit)
    {
        if let (Some(position), Some(normal)) = (hit.position, hit.normal) {
            gizmos.sphere(position, 0.06, Color::WHITE);
            gizmos.arrow(position, position + normal.normalize() * 0.6, Color::WHITE);
        }
    }
}
```

```rust
fn update_info_panel(
    mut panel: Single<&mut Text, With<InfoPanel>>,
    selected: Query<(&Name, &Machine), With<Selected>>,
    pointers: Query<(&PointerId, &PointerInteraction)>,
    names: Query<&Name>,
    barrier: Res<LightBarrier>,
) {
    let mut text = match selected.single() {
        Ok((name, machine)) => format!(
            "Selected: {name}\nType: {}\nThroughput: {} parts/h\n",
            machine.kind, machine.parts_per_hour
        ),
        Err(_) => "Nothing selected\n".to_string(),
    };
    // What is under the mouse, according to the hover pipeline?
    let mouse_hit = pointers
        .iter()
        .find(|(id, _)| id.is_mouse())
        .and_then(|(_, interaction)| interaction.get_nearest_hit());
    match mouse_hit {
        Some((entity, hit)) => {
            let name = names.get(*entity).map_or("(unnamed)", Name::as_str);
            let depth = hit.depth;
            text += &format!("\nPointer over: {name}\nHit depth: {depth:.2} m\n");
        }
        None => text += "\nPointer over: nothing\n",
    }
    text += &format!("\nLight barrier: {} parts counted", barrier.count);
    if panel.0 != text {
        panel.0 = text;
    }
}
```

The info panel is a bevy_ui node (Chapter 21). It is pickable, and the UI backend
reports it with a higher order than the 3D scene, so the panel blocks the machines
behind it, which is what users expect from a panel. The floating label, on the other
hand, is `Pickable::IGNORE`: it is only a decoration that follows the machine.

### A label that follows a 3D object

`Camera::world_to_viewport` is the inverse of the conversions used for dragging: it
projects a world point to window pixels, which is what a UI node with absolute
positioning needs:

```rust
fn follow_selected_machine(
    selected: Query<(&Name, &GlobalTransform), With<Selected>>,
    camera: Single<(&Camera, &GlobalTransform)>,
    mut label: Single<(&mut Node, &mut Text), With<FloatingLabel>>,
) {
    let (camera, camera_transform) = *camera;
    let (node, text) = &mut *label;
    let anchor = selected.single().ok().and_then(|(name, transform)| {
        let above = transform.translation() + Vec3::Y * 3.0;
        // World -> window pixels, the inverse of `viewport_to_world`.
        let position = camera.world_to_viewport(camera_transform, above).ok()?;
        Some((name, position))
    });
    match anchor {
        Some((name, position)) => {
            node.display = Display::Flex;
            node.left = px(position.x - 40.0);
            node.top = px(position.y - 14.0);
            if text.0 != name.as_str() {
                text.0 = name.to_string();
            }
        }
        None => node.display = Display::None,
    }
}
```

### Ray casting without a pointer

The mesh backend is built on a general tool, the `MeshRayCast` system parameter. You
can use it for anything that needs "what does this ray hit?": line-of-sight checks,
placing objects on surfaces, or, here, a light barrier across the conveyor:

```rust
/// A light barrier across the conveyor. `MeshRayCast` is the ray caster behind
/// the mesh picking backend, available as a system parameter for your own rays.
fn light_barrier(
    mut ray_cast: MeshRayCast,
    parts: Query<(), With<Part>>,
    mut barrier: ResMut<LightBarrier>,
    mut gizmos: Gizmos,
) {
    let ray = Ray3d::new(BARRIER_START, Dir3::Z);
    // Only workpieces interrupt the beam. `Pickable` plays no role here: this is
    // a plain ray cast, not picking.
    let only_parts = |entity| parts.contains(entity);
    let settings = MeshRayCastSettings::default().with_filter(&only_parts);
    let hit = ray_cast
        .cast_ray(ray, &settings)
        .first()
        .filter(|(_, hit)| hit.distance <= BARRIER_LENGTH)
        .map(|(_, hit)| hit.point);
    if hit.is_some() && !barrier.blocked {
        barrier.count += 1;
    }
    barrier.blocked = hit.is_some();
    let end = hit.unwrap_or(BARRIER_START + Vec3::Z * BARRIER_LENGTH);
    let color = if barrier.blocked {
        Color::srgb(1.0, 0.2, 0.2)
    } else {
        Color::srgb(0.2, 1.0, 0.4)
    };
    gizmos.line(BARRIER_START, end, color);
}
```

`cast_ray` returns hits sorted by distance as `(Entity, RayMeshHit)` pairs, with the
point, normal, distance and triangle. `MeshRayCastSettings` controls which entities are
tested (`with_filter`), when to stop (`with_early_exit_test`; by default at the first
hit) and how visibility is treated (`RayCastVisibility::VisibleInView` by default:
only entities visible to some camera). `Pickable` is not consulted, because this is not
picking; the workpieces are `Pickable::IGNORE` and still interrupt the beam. For
complex meshes, a `SimplifiedMesh` component lets the ray cast use a cheaper proxy
mesh, and `RayCastBackfaces` turns off back-face culling for an entity. A physics
engine answers the same questions against its colliders, which are simpler than
meshes; Volume 2, Chapter 10 turns its ray and shape casts into light curtains and
distance sensors.

## Common pitfalls

- **Nothing happens when clicking meshes.** `MeshPickingPlugin` is not in
  `DefaultPlugins`. Sprites need a `Pickable` component to be considered at all.
- **A UI hint or label swallows clicks.** UI nodes are pickable and block what is
  below them. Give decorative UI `Pickable::IGNORE`.
- **Clicks select and then immediately deselect.** The click bubbled up to a
  background observer on the window. Call `propagate(false)` in the handler that
  consumed it.
- **A global observer fires several times per click.** Propagating events visit every
  ancestor, and global observers run at each step. Compare `event.entity` with
  `event.original_event_target()`, or use entity observers.
- **Dragged objects drift away from the pointer.** `delta` is in screen pixels with y
  down. Convert absolute pointer positions with the camera instead.
- **Hover state "sticks".** You toggled state on `PointerOver`/`PointerOut` of a parent
  while the pointer moved between its children, or you despawned a pointer while it
  hovered something. Use `PointerEnter`/`PointerLeave` (or `Hovered`) for subtree
  hover, and move a virtual pointer away before removing it.
- **Your custom backend's hits are always behind or always in front.** Depth and order
  must be comparable with the other backends: same ray, same distance measure, the
  camera's order.

## Summary

- `bevy_picking` answers "what is under each pointer?" once for all content and turns
  the answer into DOM-like events delivered to entities.
- The pipeline: `PointerInput` messages update pointer entities; backends turn
  `RayMap` rays into `PointerHits`; the hover step merges them by order and depth,
  honoring `Pickable`, into the `HoverMap`; `pointer_events` triggers the events, all
  in `First`/`PreUpdate`.
- Since 0.20, events are flat: `On<PointerClick>`, with `click.entity`,
  `click.pointer.position`, `click.button`, `click.hit`.
- Events bubble along `ChildOf` and finally to the window. `propagate(false)` stops
  them; `original_event_target()` tells you what was hit. Enter/leave are sent per
  ancestor instead of bubbling.
- UI and sprite backends are in `DefaultPlugins`, the mesh backend is opt-in. A
  backend is a system that writes `PointerHits`; writing your own takes a few dozen
  lines.
- Interaction state is best kept as components (`Selected`, `DragOffset`, `WireDraft`,
  `Hovered`), and editing operations as commands that validate (`Connect`).
- Relationships with `linked_spawn` make deletion cascade correctly through nodes,
  ports and edges.
- `MeshRayCast` gives you the ray caster directly; virtual pointers let you script
  interactions for demos and tests.

## Exercises

1. **Disconnect by dragging.** In real node editors, dragging from a connected input
   port detaches the wire and lets you drop it elsewhere. Implement it: on
   `PointerDragStart` of an input port with an incoming edge, despawn the edge and start
   a `WireDraft` on the edge's output port instead.
   *Hint:* the draft is drawn from the port that has the `WireDraft` component, but the
   drag events keep targeting the input port, so store the output port in the draft.
2. **Box selection.** Dragging on the empty background should draw a rectangle and
   select every node inside it when released.
   *Hint:* the window receives `PointerDragStart`, `PointerDrag` and `PointerDragEnd`
   for drags that start on the background; convert both corners with
   `viewport_to_world_2d` and test node translations.
3. **Pan and zoom the canvas.** Make the middle mouse button pan the camera and the
   wheel zoom it (when not over a constant). Check that node dragging and wire picking
   still work at any zoom.
   *Hint:* scroll over empty space bubbles to the window as `PointerScroll`; zoom by
   changing the `OrthographicProjection` scale, and remember that `PICK_TOLERANCE` is
   in world units.
4. **A tooltip.** Show a small UI tooltip with the value of a node's output while the
   pointer rests over its output port for half a second.
   *Hint:* record the time of `PointerOver` in a component, clear it on `PointerOut`,
   and position the tooltip with `world_to_viewport`.
5. **No cycles.** The editor lets you build a cycle, which then evaluates to `?`.
   Make `Connect` refuse a connection that would close a cycle.
   *Hint:* starting at the node of the target port, walk downstream (output port,
   `OutgoingEdges`, `EdgeTo` port, its `ChildOf` parent, ...) with `world.get`; if you
   reach the node of the source port, return without spawning the edge.
