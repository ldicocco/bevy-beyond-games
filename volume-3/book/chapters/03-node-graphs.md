# Chapter 3 · Node Graphs

Volume 1, Chapter 22 built a node editor from nothing but Bevy. Nodes were meshes,
ports were child entities, and every wire was an entity with two relationships, so
that deleting a node could never leave a wire dangling. Wires were Bézier curves drawn
with gizmos and made clickable by a picking backend of your own, and the graph
evaluated itself every frame through a custom system parameter that refused to loop
forever on a cycle. It took about 1,100 lines in five files, and it taught most of the
picking pipeline on the way.

It also lacked most of what users expect from a node editor. You could not zoom or pan
the canvas, add a node from a menu, select several nodes with a rectangle, or save the
graph and open it again tomorrow. Each of these is a few hundred more lines.
`egui-snarl` is a node-graph editor for egui that has them. You describe your node type
and how each node shows its pins; the crate draws the canvas, handles pan, zoom and
selection, drags the wires, and keeps the graph.

The price is the subject of this chapter. In Volume 1 the graph *was* the ECS: queries
found nodes, relationships held the wires, the Remote Protocol could list them. With
`egui-snarl` the graph lives in a `Snarl<T>`, a container the crate owns, shown by an
egui widget. Your application now has to decide how that container relates to the
world. The example is a signal-conditioning graph for a laboratory temperature probe,
the kind of graph an engineer wants to change without recompiling: raw readings enter,
pass through a calibration, a filter and limits, and end in plots and alarms.

**In this chapter you will learn:**

- what a node-graph crate adds to Volume 1's hand-built editor, and what it takes away
- how `egui-snarl` stores a graph, and what a `SnarlViewer` must provide
- how to validate connections, color pins by data type, and add nodes from a menu
- where the graph should live: in the editor, in the ECS, or in both
- how to compile an edited graph into something a fixed-step simulation can run
- how to save and load graphs, and read files written by an older version
- when Volume 1's entity-based editor is still the better design

## Two editors

The two editors solve the same problem from opposite ends. Volume 1 started from the
ECS and drew it; `egui-snarl` starts from an editor and leaves the ECS to you.

| | Volume 1, Chapter 22 | `egui-snarl` 0.12 |
|---|---|---|
| Graph storage | entities; wires as relationship entities | a `Snarl<T>` over your node type |
| Drawing | meshes, text and gizmo curves | an egui widget, `SnarlWidget` |
| Canvas | fixed | pan, zoom, background grid |
| Adding nodes | in code | a context menu you fill |
| Selection | marker components | built in, rectangle included |
| Saving | not built | `serde`, an optional feature |
| Seen by queries and BRP | yes | no |

The last row decides most designs. Everything above it is convenience; the last row is
architecture. A graph inside a `Snarl<T>` is invisible to systems, to observers, to the
Remote Protocol of Volume 1, Chapter 17 and to anything else that looks at the world.
Most of this chapter is about crossing that line on purpose, at one place, instead of
everywhere.

The crate depends on egui alone, not on Bevy. It works in any egui host, and in a Bevy
application it runs wherever `bevy_egui` gives you a `Ui`, the same as the panels of
Volume 1, Chapter 23. That has a cost you met there for `egui_plot`, and in Chapter 2
for the docking and table crates: the crate must use the same egui version as
`bevy_egui`, or the build contains two copies of egui whose types do not mix.
Version 0.12 uses egui 0.36, like `bevy_egui` 0.43; 0.13, released on 26 November
2026, needs egui 0.37 and waits until `bevy_egui` moves. The chapter's crate,
`code/crates/ch03-node-graphs/`, adds it with the one feature this chapter needs:

```toml
bevy_egui = { workspace = true }
# The `serde` feature lets a `Snarl<T>` be saved and loaded.
egui-snarl = { workspace = true, features = ["serde"] }

[dev-dependencies]
# The example's scope.
egui_plot = { workspace = true }
```

## The graph as a container

A `Snarl<T>` holds two things. The first is the nodes: values of your type `T`, each
with a position on the canvas and a flag that says whether the node is open or
collapsed to its header. The second is the wires. A wire runs from an output pin to an
input pin, and a pin is named by its node and its index: `OutPinId { node, output }`
and `InPinId { node, input }`. Nodes are addressed by `NodeId`, a newtype around
`usize`.

What the container does not hold is just as telling. It has no pins: how many inputs
and outputs a node has is something the widget asks you each frame. It has no types
for wires, no rules for which pins may connect, and no notion of evaluation. A `Snarl`
is a drawing with structure, and everything that gives the drawing meaning is yours.

### Your node type

`T` is ordinary Rust. For the signal graph it is an enum with one variant per kind of
node, and the parameters of each kind as fields:

```rust
/// One node of the graph, with its parameters.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum SignalNode {
    /// A simulated temperature probe: a slow swing around a base value, plus
    /// Gaussian noise from a seeded stream.
    Sensor {
        tag: String,
        base: f64,
        swing: f64,
        period_s: f64,
        noise: f64,
        seed: u64,
    },
    /// The mean of the last `window` samples.
    // Called `Average` in the first version of the file format.
    #[serde(alias = "Average")]
    MovingAverage { window: usize },
    /// `gain * x + offset`: a calibration or a change of units.
    Scale { gain: f64, offset: f64 },
    /// On above `high`, off again below `high - hysteresis`.
    Limit { high: f64, hysteresis: f64 },
    /// Keeps the history of its input for the plot panel.
    Plot { label: String },
    /// Reports every change of its input as an alarm event.
    Alarm { label: String },
}
```

Everything a node needs to be saved and edited is in its variant: the sensor's tag and
the parameters of its simulated signal, the length of the moving average, the gain and
offset of a calibration, the threshold and hysteresis of a limit. `PartialEq` will
matter later, when the application compares a node in the editor with the node that
runs. The `serde` attributes are for saving, and the `alias` comes back in the section
on files.

What travels along a wire is a second, smaller type. A scalar is a number, a
measurement or something computed from one; a flag is a boolean state, such as "above
the limit":

```rust
/// What travels along a wire. A scalar is a measured or computed number; a
/// flag is a boolean state such as "above the limit".
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PinType {
    Scalar,
    Flag,
}
```

Pins follow from the kind. A sensor has no inputs and one scalar output; a limit takes
a scalar and produces a flag; an alarm takes a flag and produces nothing, because its
effect is an event, not a value:

```rust
impl SignalNode {
    /// The types of the node's input pins, in order.
    pub fn inputs(&self) -> &'static [PinType] {
        match self {
            SignalNode::Sensor { .. } => &[],
            SignalNode::MovingAverage { .. }
            | SignalNode::Scale { .. }
            | SignalNode::Limit { .. }
            | SignalNode::Plot { .. } => &[PinType::Scalar],
            SignalNode::Alarm { .. } => &[PinType::Flag],
        }
    }

    /// The types of the node's output pins, in order.
    pub fn outputs(&self) -> &'static [PinType] {
        match self {
            SignalNode::Sensor { .. }
            | SignalNode::MovingAverage { .. }
            | SignalNode::Scale { .. } => &[PinType::Scalar],
            SignalNode::Limit { .. } => &[PinType::Flag],
            SignalNode::Plot { .. } | SignalNode::Alarm { .. } => &[],
        }
    }
}
```

These two functions are the graph's type system. The editor uses them to draw pins and
to refuse wires, and the compiler uses them again to check a graph that did not come
from the editor.

### Ids, wires and the API

The nodes live in a slab, a vector with a free list. `insert_node(pos, value)` puts a
node into the most recently freed slot, or at the end if none is free, and returns its
`NodeId`; `remove_node(id)` frees the slot and drops every wire that touches the node,
so no wire dangles from a removed node, the guarantee Volume 1 got from
`linked_spawn`. The next node inserted takes the freed slot and its id. Ids are
therefore stable while a node exists, and reused after it is gone; keep that in mind
whenever you key data by `NodeId` outside the snarl.

`connect(from, to)` adds a wire and `disconnect(from, to)` removes one. Both assert that
the nodes exist and panic otherwise, and neither consults any rules: `connect` will
happily wire a flag into a scalar input or put a second wire on an input that already
has one. Rules belong to the viewer, which the next section introduces, and to whatever
checks a graph before it runs. `snarl[id]` (through `Index` and `IndexMut`) gives you the
node's value; `get_node`, `node_ids` and `wires` look things up and iterate.

One detail of `wires()` is worth knowing before it surprises you. The wires are kept in
a hash set whose hasher is seeded randomly when the set is created. Iterating it yields
the same wires in a different order in every run of the program. Anything you derive
from the order, an evaluation sequence, an error list, a saved file, changes from run
to run unless you sort first. The compiler later in this chapter does.

### Where the container lives

A `Snarl<T>` is a plain value, so it lives wherever you put it. One graph for the whole
application is a resource. One graph per entity is a component: a signal chain per
station of a line, a recipe per machine. In both cases the widget borrows it mutably for
the length of one egui pass, edits it in place, and gives it back.

## The viewer

`SnarlViewer<T>` is the trait the widget calls back while it draws. The widget owns the
canvas, the layout and the mouse; the viewer owns everything that depends on what a node
*is*. Five methods are required: `title` names a node, `inputs` and `outputs` say how
many pins it has, and `show_input` and `show_output` draw what stands next to each pin
and say how to draw the pin itself.

The viewer for the signal graph is a struct that borrows two pieces of application
data, the graph that runs (for live values) and the problems of the last failed apply
(to mark the nodes concerned):

```rust
/// The viewer the widget calls back while it draws the graph. It lives for
/// one frame: the egui system builds it from data it borrowed from the world.
pub struct SignalViewer<'a> {
    /// The graph that runs, for the live values on the output pins.
    pub running: &'a RunningGraph,
    /// The problems of the last failed apply, to mark the nodes concerned.
    pub errors: &'a [CompileError],
}
```

The lifetime is the point. The viewer is not a long-lived object with its own copy of
anything; the egui system builds it at the start of the pass from its own system
parameters and drops it at the end. That is how a callback-based widget reads the
world: you never hand it the `World`, you hand it borrowed views of exactly the data it
needs, and the system's parameters tell Bevy's scheduler what is being read.

### The required methods

```rust
fn title(&mut self, node: &SignalNode) -> String {
    node.kind_name().to_owned()
}

fn inputs(&mut self, node: &SignalNode) -> usize {
    node.inputs().len()
}

fn outputs(&mut self, node: &SignalNode) -> usize {
    node.outputs().len()
}

fn show_input(
    &mut self,
    pin: &InPin,
    _ui: &mut Ui,
    snarl: &mut Snarl<SignalNode>,
) -> impl SnarlPin + 'static {
    // Nothing next to an input: its color and shape say what it takes.
    pin_info(snarl[pin.id.node].inputs()[pin.id.input])
}

fn show_output(
    &mut self,
    pin: &OutPin,
    ui: &mut Ui,
    snarl: &mut Snarl<SignalNode>,
) -> impl SnarlPin + 'static {
    let node = &snarl[pin.id.node];
    let ty = node.outputs()[pin.id.output];
    let text = match self.running.output_value(pin.id, node) {
        Some(Value::Scalar(x)) => format!("{x:6.2}"),
        Some(Value::Flag(true)) => "ON".to_owned(),
        Some(Value::Flag(false)) => "off".to_owned(),
        None => "-".to_owned(),
    };
    ui.label(egui::RichText::new(text).monospace());
    pin_info(ty)
}
```

`show_input` and `show_output` receive the pin (its id and the pins wired to it), a
`Ui` to draw into, and the whole snarl. Inputs show nothing: their color and shape tell
the type. Outputs show the latest value of the running graph, `-` for a node that is not
running. Both return how the pin should be drawn.

The return type is `impl SnarlPin + 'static`, as in the trait. `PinInfo` is the
implementation the crate provides, a set of optional overrides for shape, fill, stroke
and wire style; the functions return one. Writing `-> PinInfo` in the `impl` block also
compiles, but rustc warns that the signature is more specific than the trait's
(`refining_impl_trait`); the crate's own demo silences the lint with an `allow`.

The pins get their look from the data type:

```rust
/// Scalars are blue circles, flags orange squares, and their wires take the
/// pin's color, so that a flag never looks like a measurement.
fn pin_info(ty: PinType) -> PinInfo {
    match ty {
        PinType::Scalar => PinInfo::circle().with_fill(SCALAR_COLOR),
        PinType::Flag => PinInfo::square().with_fill(FLAG_COLOR),
    }
}
```

A wire takes the color of its pins, so a flag line is orange from end to end and never
looks like a measurement. Shape matters as much as color here: a reader who cannot tell
blue from orange can still tell a circle from a square.

### Validating connections

When the user drops a wire on a pin, the widget does not connect anything itself. It
calls the viewer's `connect`, whose default implementation simply calls
`snarl.connect`. Overriding it is where the rules go:

```rust
fn connect(&mut self, from: &OutPin, to: &InPin, snarl: &mut Snarl<SignalNode>) {
    let from_type = snarl[from.id.node].outputs()[from.id.output];
    let to_type = snarl[to.id.node].inputs()[to.id.input];
    if from_type != to_type {
        return; // refused: the wire the user dragged disappears
    }
    // An input takes one wire: a new wire replaces the old one.
    for &remote in &to.remotes {
        snarl.disconnect(remote, to.id);
    }
    snarl.connect(from.id, to.id);
}
```

Two rules, the same ones Volume 1's custom `Connect` command enforced. A wire must join
pins of the same type; if it does not, the method returns without connecting, and the
wire the user was dragging disappears. And an input takes one wire, so a new wire
replaces the old one: `to.remotes` lists the outputs already wired to this input, and
each is disconnected first. Outputs may feed any number of inputs.

The other half of editing wires needs no code. Right-clicking a pin calls the viewer's
`drop_inputs` or `drop_outputs`, and right-clicking a wire calls `disconnect`; their
default implementations do what their names say.

### Parameters inside the nodes

A node's body sits between its input and output pins. `has_body` says whether there is
one, and `show_body` draws it:

```rust
fn has_body(&mut self, _node: &SignalNode) -> bool {
    true
}

fn show_body(
    &mut self,
    node: NodeId,
    _inputs: &[InPin],
    _outputs: &[OutPin],
    ui: &mut Ui,
    snarl: &mut Snarl<SignalNode>,
) {
    ui.vertical(|ui| {
        match &mut snarl[node] {
            SignalNode::Sensor {
                tag,
                base,
                swing,
                noise,
                ..
            } => {
                ui.add_sized([80.0, 18.0], egui::TextEdit::singleline(tag));
                param(ui, "base", base, 0.1);
                param(ui, "swing", swing, 0.1);
                param(ui, "noise", noise, 0.01);
            }
            SignalNode::MovingAverage { window } => {
                param(ui, "window", window, 1.0)
            }
            SignalNode::Scale { gain, offset } => {
                param(ui, "gain", gain, 0.001);
                param(ui, "offset", offset, 0.01);
            }
            SignalNode::Limit { high, hysteresis } => {
                param(ui, "high", high, 0.1);
                param(ui, "hyst.", hysteresis, 0.01);
            }
            SignalNode::Plot { label } | SignalNode::Alarm { label } => {
                ui.add_sized([130.0, 18.0], egui::TextEdit::singleline(label));
            }
        }
        for error in self.errors.iter().filter(|e| e.node == node) {
            let text = egui::RichText::new(&error.message).color(ERROR_COLOR);
            ui.add(egui::Label::new(text).extend());
        }
    });
}
```

The body edits the node's fields in place, with ordinary egui widgets bound to `&mut`
references into the snarl. Nothing is copied and nothing is applied: the edit changes
the draft, and the draft is all the editor knows about. Below the parameters, the body
lists the problems the compiler reported for this node, in red. The same list also
draws a red outline around the node, through another optional method, `node_frame`,
which can return a different `egui::Frame` for each node.

### Menus

Right-clicking the empty canvas opens the graph menu, and right-clicking a node opens
its node menu. Each has a `has_...` method that says whether there is a menu and a
`show_...` method that fills it:

```rust
fn has_graph_menu(
    &mut self,
    _pos: egui::Pos2,
    _snarl: &mut Snarl<SignalNode>,
) -> bool {
    true
}

fn show_graph_menu(
    &mut self,
    pos: egui::Pos2,
    ui: &mut Ui,
    snarl: &mut Snarl<SignalNode>,
) {
    ui.label("Add node");
    for node in SignalNode::palette() {
        if ui.button(node.kind_name()).clicked() {
            snarl.insert_node(pos, node);
            ui.close();
        }
    }
}

fn has_node_menu(&mut self, _node: &SignalNode) -> bool {
    true
}

fn show_node_menu(
    &mut self,
    node: NodeId,
    _inputs: &[InPin],
    _outputs: &[OutPin],
    ui: &mut Ui,
    snarl: &mut Snarl<SignalNode>,
) {
    if ui.button("Remove").clicked() {
        snarl.remove_node(node);
        ui.close();
    }
}
```

The graph menu receives the position of the click in graph coordinates, so the new node
appears where the user clicked. `SignalNode::palette()` returns one node of each kind
with sensible parameters, which keeps the menu and the node type in one place.
`ui.close()` closes the menu once a node is added.

Two more optional methods, `has_dropped_wire_menu` and `show_dropped_wire_menu`, open a
menu when the user drops a wire on empty space, to create a node and connect it in one
gesture. The signal graph leaves them out; the crate's demo shows them.

### Style and the widget

The look of the canvas is a `SnarlStyle`, a struct of optional fields that each fall
back to a default. Construct it with struct update syntax:

```rust
/// The editor's look: pins on the edges of the nodes, nodes that collapse
/// to their header, and no zooming in beyond the natural size.
pub fn style() -> SnarlStyle {
    SnarlStyle {
        pin_placement: Some(PinPlacement::Edge),
        collapsible: Some(true),
        max_scale: Some(1.0),
        ..SnarlStyle::new()
    }
}
```

`max_scale` deserves a word. When the widget first shows a graph, it fits the view to
the nodes' positions (their top-left corners) with a margin of 100 units, zooming in up
to `max_scale`, which defaults to 2. A wide node at the right edge of the graph then
sticks out of the canvas. Capping the zoom at 1 keeps the first view at the nodes'
natural size, and a double-click on the background still fits the whole graph.

The widget itself is shown inside any `Ui`. In the example it fills the central panel
of the window:

```rust
egui::CentralPanel::default().show(&mut root, |ui| {
    let mut viewer = SignalViewer {
        running: &running,
        errors: &status.errors,
    };
    SnarlWidget::new()
        .id(egui::Id::new("signal-graph"))
        .style(viewer::style())
        .show(&mut draft.0, &mut viewer, ui);
});
```

`SnarlWidget::new()` returns a builder; `show` draws the graph and runs the callbacks.
The explicit `id` is optional, but worth setting. The widget keeps its own state (the
pan and zoom, the selection, a wire being dragged) in egui's memory under that id, and
`egui_snarl::ui::get_selected_nodes(id, ctx)` reads the selection back from anywhere,
for a Delete key or a "group" command, as long as the widget was given an explicit id.
Older examples call `snarl.show(&mut viewer, &style, id_salt, ui)` instead; that method
still exists and does the same.

In Chapter 2's workbench, this central panel becomes a tab, and the widget does not
notice the difference.

## Where the graph lives

There are three ways to connect an editor's graph to the ECS, and the choice matters
more than any API.

The first is to let the snarl be the truth. A system reads the `Snarl<T>` resource and
evaluates it. This is the simplest design, and for a quick tool it is enough. Its cost
is the last row of the table: nothing else in the application can see the graph, and
an evaluation that runs every tick walks an editor's data structure, half-drawn wires
included.

The second is to keep the truth in the ECS, as Volume 1 did, and treat the snarl as a
view that mirrors it. Every change then has to travel both ways, with a map between
`NodeId`s and entities kept consistent in both directions, and every bug in that map is
a graph that shows one thing and runs another. Avoid it.

The third is the one this chapter recommends for anything that runs a process: the
snarl is a *draft*. The user edits it freely, including into states that make no sense.
An explicit "Apply" validates the draft and compiles it into what the simulation runs:
entities and relationships as in Volume 1, or an evaluation plan in a resource. A PLC
programmer will recognize the pattern: a program is edited offline, checked,
downloaded, and only then runs. The running graph never sees a half-drawn wire.

![The draft lives in the editor and changes with every edit. Apply compiles it: a valid draft replaces the running graph, an invalid one only produces errors for the editor to show. The running graph is evaluated in FixedUpdate and sends its values back to the editor.](../images/ch03-draft-apply.svg)

In the example, the draft is a resource that wraps the snarl, and a second resource
remembers the outcome of the last action:

```rust
/// The graph in the editor: a draft that the user changes freely.
#[derive(Resource)]
struct Draft(Snarl<SignalNode>);

/// The outcome of the last action, and the problems of the last failed
/// apply, which the viewer marks on the nodes.
#[derive(Resource, Default)]
struct Status {
    message: String,
    errors: Vec<CompileError>,
}
```

One function is the only way from one to the other:

```rust
/// The only way from the draft to the running graph.
fn apply(draft: &Snarl<SignalNode>, running: &mut RunningGraph, status: &mut Status) {
    match running.apply(draft) {
        Ok(()) => {
            status.message = format!("Applied: {} nodes run.", running.len());
            status.errors.clear();
        }
        Err(errors) => {
            let problems = match errors.len() {
                1 => "1 problem".to_owned(),
                n => format!("{n} problems"),
            };
            status.message =
                format!("Not applied: {problems}. The running graph is unchanged.");
            status.errors = errors;
        }
    }
}
```

`RunningGraph`, the program that runs, is the subject of the next two sections. Note
what a failed apply does not do: it does not stop the running graph, and it does not
touch the draft. The user sees the problems on the nodes, fixes them, and applies again,
while the process keeps running on the last valid graph.

## Compiling a graph

Volume 2, Chapter 1 made the point that a file that parsed is not yet a valid
configuration. A drawn graph is the same: the snarl holds whatever the user drew, and a
second step has to decide whether it means anything. The compiler takes the snarl and
returns either a program or every problem it found:

```rust
/// Checks `graph` and compiles it, or returns every problem found.
pub fn compile(graph: &Snarl<SignalNode>) -> Result<Program, Vec<CompileError>> {
    let mut errors = Vec::new();
    // The snarl keeps its wires in a hash set, whose order changes from one
    // run to the next. Sorting them makes compiling deterministic.
    let mut wires: Vec<(OutPinId, InPinId)> = graph.wires().collect();
    wires.sort();

    // 1. Every wire joins two nodes that exist. The editor removes a node's
    //    wires with the node, but a file can name a node it does not have,
    //    and `graph[id]` panics on one. Such a wire is reported at an end
    //    that exists, if one does, and left out of the other checks.
    let exists = |id: NodeId| graph.get_node(id).is_some();
    wires.retain(|&(from, to)| {
        let (at, pin, missing) = if !exists(from.node) {
            (to.node, format!("input {}", to.input), from.node)
        } else if !exists(to.node) {
            (from.node, format!("output {}", from.output), to.node)
        } else {
            return true;
        };
        let message =
            format!("{pin} is wired to node {}, which does not exist", missing.0);
        errors.push(error(at, message));
        false
    });

    // 2. Every wire joins two pins of the same type, and every input has at
    //    most one wire. The editor enforces both, but a file can break them.
    let mut feeds: BTreeMap<InPinId, OutPinId> = BTreeMap::new();
    for &(from, to) in &wires {
        let from_type = graph[from.node].outputs().get(from.output);
        let to_type = graph[to.node].inputs().get(to.input);
        match (from_type, to_type) {
            (Some(a), Some(b)) if a != b => errors.push(error(
                to.node,
                format!("input {} expects a {b}, but is wired to a {a}", to.input),
            )),
            (Some(_), Some(_)) => {}
            _ => errors.push(error(to.node, "wired to a pin that does not exist")),
        }
        if feeds.insert(to, from).is_some() {
            errors.push(error(to.node, format!("input {} has two wires", to.input)));
        }
    }

    // 3. Every input is connected, every moving average has a sample to
    //    average (the mean of none would be 0 / 0), and every sensor's period
    //    is positive (a period of zero makes the phase t / 0).
    for (id, node) in graph.node_ids() {
        for input in 0..node.inputs().len() {
            if !feeds.contains_key(&InPinId { node: id, input }) {
                errors.push(error(id, format!("input {input} is not connected")));
            }
        }
        if let SignalNode::MovingAverage { window: 0 } = node {
            errors.push(error(id, "the window must hold at least one sample"));
        }
        if let SignalNode::Sensor { period_s, .. } = node
            && (period_s.is_nan() || *period_s <= 0.0)
        {
            errors.push(error(id, "the period must be greater than zero"));
        }
    }

    // 4. There is an order in which to evaluate the nodes.
    let order = topological_order(graph, &wires).unwrap_or_else(|cycle| {
        for id in cycle {
            errors.push(error(id, "is part of a cycle"));
        }
        Vec::new()
    });

    if !errors.is_empty() {
        errors.sort_by_key(|e| e.node);
        return Err(errors);
    }
    Ok(assign_slots(graph, &order, &feeds, wires))
}
```

It starts by sorting the wires, for the reason given earlier: without it, the order of
error messages and of evaluation would change from one run to the next. Then come four
checks.

The first two walk the wires. Each must join two nodes that exist, an output and an
input of the same type, and each input may have one wire. The editor already enforces
all three, so why check again? Because the editor is not the only way into a snarl. A
file can be edited by hand, written by another program or saved by an older version
with other rules. `Snarl::connect` itself enforces nothing, and `Snarl`'s deserializer
does not even check that a wire's nodes exist. Indexing the snarl with a missing node
panics, so the first check reports such a wire and drops it before anything looks its
nodes up. The third check makes sure that every input has a wire, and that every moving
average has at least one sample to average: the editor's drag value goes down to zero,
and the mean of no samples is 0/0, a NaN that every node downstream would inherit. A
sensor's period must be positive for the same reason: the editor has no field for it,
but a file can set it to zero, and the sine of `t / 0` is NaN too. The fourth looks for
an order in which to evaluate the nodes, and finds the cycles if there is none.

Errors are collected, not returned at the first one. A user who fixes one problem and
applies, only to be told about the next one, will not enjoy the tool. Each error names
the node it concerns, which is what lets the viewer draw it there, and the list is
sorted by node so that it reads the same in every run.

### An order, or a cycle

The order is computed by Kahn's algorithm, the standard way to sort a dependency graph:

```rust
/// Kahn's algorithm: repeatedly take a node whose inputs all come from nodes
/// already taken. If nodes are left over, the graph has a cycle, and the
/// function returns the nodes on it.
fn topological_order(
    graph: &Snarl<SignalNode>,
    wires: &[(OutPinId, InPinId)],
) -> Result<Vec<NodeId>, Vec<NodeId>> {
    // How many wires into each node come from nodes not yet taken.
    let mut waiting: BTreeMap<NodeId, usize> =
        graph.node_ids().map(|(id, _)| (id, 0)).collect();
    for (_, to) in wires {
        *waiting.get_mut(&to.node).unwrap() += 1;
    }
    // A sorted set, so that ties are broken the same way in every run.
    let mut ready: BTreeSet<NodeId> = waiting
        .iter()
        .filter(|(_, n)| **n == 0)
        .map(|(id, _)| *id)
        .collect();
    let mut order = Vec::new();
    while let Some(id) = ready.pop_first() {
        order.push(id);
        for (_, to) in wires.iter().filter(|(from, _)| from.node == id) {
            let n = waiting.get_mut(&to.node).unwrap();
            *n -= 1;
            if *n == 0 {
                ready.insert(to.node);
            }
        }
    }
    if order.len() == waiting.len() {
        return Ok(order);
    }

    // Left over: the nodes on a cycle, and the nodes downstream of one. Peel
    // off the downstream ones: they feed no node that is left over.
    let mut left: BTreeSet<NodeId> = waiting
        .keys()
        .filter(|id| !order.contains(id))
        .copied()
        .collect();
    loop {
        let feeds_left = |id: NodeId| {
            wires
                .iter()
                .any(|(from, to)| from.node == id && left.contains(&to.node))
        };
        let downstream: Vec<NodeId> =
            left.iter().copied().filter(|&id| !feeds_left(id)).collect();
        if downstream.is_empty() {
            return Err(left.into_iter().collect());
        }
        for id in downstream {
            left.remove(&id);
        }
    }
}
```

Each node starts with a count of its incoming wires. A node whose count is zero has
everything it needs, so it goes into a ready set. Taking a node from the ready set
appends it to the order and decrements the count of every node it feeds; any count that
reaches zero makes that node ready too. When the ready set is empty, either every node
has been taken, and the order is complete, or some nodes are left. Those are the nodes
on a cycle, plus the nodes downstream of one: neither ever gets all its inputs.

Reporting all of them would be accurate but unhelpful. In the file `feedback.ron`, a
user fed the moving average back into the scaling in front of it; the limit and the
alarm after the average are fine, and marking them red would send the user looking in
the wrong place. The second loop peels them off: a node that feeds no node left over
cannot be on a cycle, so it is removed, and that repeats until every remaining node
feeds another remaining one. What is left is the cycle.

The ready set is a `BTreeSet`, so when several nodes are ready, the one with the lowest
id goes first. Any order that respects the wires gives the same results, but a fixed
one gives the same program every time, which is what tests and log files want. The
loops are quadratic in the worst case, which is irrelevant for graphs a person draws,
a few hundred nodes at most; for machine-generated graphs with tens of thousands of
nodes, build adjacency lists first, or use `petgraph`, which Volume 1, Chapter 8
suggested for heavier graph algorithms.

Volume 1's editor had no compile step. Its evaluation recursed from every display node
through the relationships, with a `visiting` set to stop on cycles, in every frame. That
is fine for a few nodes, and the recursion, the set and the cycle check are repeated work
that a compiled order does once.

### Slots

The last step turns the order into a program:

```rust
/// One node of a compiled program.
#[derive(Clone, Debug)]
pub struct Step {
    /// The node in the editor's graph, to report values and errors back.
    pub node: NodeId,
    pub kind: SignalNode,
    /// The slots this node reads, one per input pin.
    pub inputs: Vec<Slot>,
    /// The slots this node writes, one per output pin.
    pub outputs: Vec<Slot>,
}

/// A valid graph, ready to run: steps in evaluation order.
#[derive(Clone, Debug, Default)]
pub struct Program {
    pub steps: Vec<Step>,
    pub slot_types: Vec<PinType>,
    /// The graph's wires, sorted, to tell whether a draft still matches.
    pub wires: Vec<(OutPinId, InPinId)>,
}
```

```rust
/// Gives every output pin a slot, and every input the slot of the output
/// that feeds it.
fn assign_slots(
    graph: &Snarl<SignalNode>,
    order: &[NodeId],
    feeds: &BTreeMap<InPinId, OutPinId>,
    wires: Vec<(OutPinId, InPinId)>,
) -> Program {
    let mut slot_of: BTreeMap<OutPinId, Slot> = BTreeMap::new();
    let mut slot_types = Vec::new();
    for &node in order {
        for (output, &ty) in graph[node].outputs().iter().enumerate() {
            slot_of.insert(OutPinId { node, output }, slot_types.len());
            slot_types.push(ty);
        }
    }
    let steps = order
        .iter()
        .map(|&node| {
            let kind = graph[node].clone();
            let inputs = (0..kind.inputs().len())
                .map(|input| slot_of[&feeds[&InPinId { node, input }]])
                .collect();
            let outputs = (0..kind.outputs().len())
                .map(|output| slot_of[&OutPinId { node, output }])
                .collect();
            Step {
                node,
                kind,
                inputs,
                outputs,
            }
        })
        .collect();
    Program {
        steps,
        slot_types,
        wires,
    }
}
```

Every output pin gets a slot, an index into one vector of values. Every input pin gets
the slot of the output that feeds it, looked up once, here, rather than on every tick.
A step then reads its inputs from their slots and writes its outputs to its own, and
because the steps are in topological order, every slot a step reads was written earlier
in the same tick. For the laboratory graph of the example, the program looks like this:

![The compiled laboratory graph: nine steps in evaluation order, each reading the slots of the outputs that feed it and writing its own. The five output pins of the graph become five slots in one vector.](../images/ch03-program.svg)

If you have seen a PLC's process image (Volume 2, Chapter 13) or a compiler's register
allocation, this is the same idea in miniature: values live in a flat table, and the
program is a list of instructions that read and write table positions. `Program` also
keeps the sorted wires, so that the application can tell later whether a draft still
matches what runs.

## Running the compiled graph

The program is what runs; it is not all that runs. A moving average keeps a window of
recent samples, a limit remembers whether it is on (that is what hysteresis means), a
plot keeps its history and a simulated sensor keeps its random stream. This state
belongs to the running program, not to the editor's nodes:

```rust
/// What a node remembers from one tick to the next. It belongs to the
/// running program, not to the editor's nodes.
#[derive(Debug)]
enum NodeState {
    Stateless,
    Sensor(Box<ChaCha8Rng>),
    MovingAverage { window: VecDeque<f64>, sum: f64 },
    Limit { on: bool },
    Plot { history: VecDeque<[f64; 2]> },
    Alarm { on: bool },
}

impl NodeState {
    fn new(kind: &SignalNode) -> NodeState {
        match kind {
            SignalNode::Sensor { seed, .. } => {
                NodeState::Sensor(Box::new(ChaCha8Rng::seed_from_u64(*seed)))
            }
            SignalNode::MovingAverage { .. } => NodeState::MovingAverage {
                window: VecDeque::new(),
                sum: 0.0,
            },
            SignalNode::Scale { .. } => NodeState::Stateless,
            SignalNode::Limit { .. } => NodeState::Limit { on: false },
            SignalNode::Plot { .. } => NodeState::Plot {
                history: VecDeque::new(),
            },
            SignalNode::Alarm { .. } => NodeState::Alarm { on: false },
        }
    }
}
```

Each sensor gets its own `ChaCha8Rng`, seeded from its `seed` parameter, the generator
and the one-stream-per-purpose rule of Volume 2, Chapter 2; the same graph produces the
same readings in every run. The generator is boxed because it buffers a block of
output and is much larger than every other state, and an enum is as large as its
largest variant.

`RunningGraph` holds the program, one state per step, the values of all slots, and an
index from node ids to steps for the editor's lookups:

```rust
/// The graph that runs: the last program applied, with its state and the
/// latest value of every output pin.
#[derive(Resource, Default)]
pub struct RunningGraph {
    program: Program,
    states: Vec<NodeState>,
    values: Vec<Value>,
    /// The step of each node, to look values up for the editor.
    step_of: HashMap<NodeId, usize>,
}
```

### One tick

The plugin adds one system to `FixedUpdate`:

```rust
/// One tick of the program: every step in the compiled order, so each input
/// was written earlier in the same tick.
fn evaluate(time: Res<Time>, mut graph: ResMut<RunningGraph>, mut commands: Commands) {
    let t = time.elapsed_secs_f64();
    let RunningGraph {
        program,
        states,
        values,
        ..
    } = &mut *graph;
    for (step, state) in program.steps.iter().zip(states.iter_mut()) {
        let input = |i: usize| values[step.inputs[i]];
        let output = match (&step.kind, state) {
            (
                SignalNode::Sensor {
                    base,
                    swing,
                    period_s,
                    noise,
                    ..
                },
                NodeState::Sensor(rng),
            ) => {
                let phase = std::f64::consts::TAU * t / period_s;
                let n: f64 = StandardNormal.sample(rng);
                Some(Value::Scalar(base + swing * phase.sin() + noise * n))
            }
            (
                SignalNode::MovingAverage { window: len },
                NodeState::MovingAverage { window, sum },
            ) => {
                let x = input(0).scalar();
                window.push_back(x);
                *sum += x;
                if window.len() > *len {
                    *sum -= window.pop_front().unwrap();
                }
                Some(Value::Scalar(*sum / window.len() as f64))
            }
            (SignalNode::Scale { gain, offset }, _) => {
                Some(Value::Scalar(gain * input(0).scalar() + offset))
            }
            (SignalNode::Limit { high, hysteresis }, NodeState::Limit { on }) => {
                let x = input(0).scalar();
                if x > *high {
                    *on = true;
                } else if x < high - hysteresis {
                    *on = false;
                }
                Some(Value::Flag(*on))
            }
            (SignalNode::Plot { .. }, NodeState::Plot { history }) => {
                history.push_back([t, input(0).scalar()]);
                if history.len() > PLOT_POINTS {
                    history.pop_front();
                }
                None
            }
            (SignalNode::Alarm { label }, NodeState::Alarm { on }) => {
                // Report changes, not states: an alarm that stays on for
                // a minute is one event, not 3,840.
                let now = input(0).flag();
                if now != *on {
                    *on = now;
                    commands.trigger(AlarmChanged {
                        node: step.node,
                        label: label.clone(),
                        on: now,
                        at_s: t,
                    });
                }
                None
            }
            _ => unreachable!("a node's state is created from its kind"),
        };
        if let Some(value) = output {
            values[step.outputs[0]] = value;
        }
    }
}
```

The destructuring at the top is how you borrow several fields of one resource at once:
`states` mutably, `values` mutably and `program` immutably, which the borrow checker
accepts because they are distinct fields. Then each step is a match on its kind and its
state together. The arms are short because the compiler already did the hard part: the
types were checked at compile time, so `scalar()` and `flag()` can treat a mismatch as
unreachable, and every input slot was written earlier in the loop.

The graph runs in `FixedUpdate` because its parameters are about samples. A moving
average over 32 samples is half a second at Bevy's default 64 Hz, whatever the frame
rate; the same graph in `Update` would filter differently on a fast and a slow machine,
and a headless test would not be reproducible. Volume 1, Chapter 9 made this case for
simulations in general.

The alarm arm reports changes, not states. Its node remembers whether the alarm is on,
and it triggers an event only when the input differs:

```rust
/// An alarm node's input changed: the alarm came on, or went off again.
#[derive(Event, Clone, Debug)]
pub struct AlarmChanged {
    pub node: NodeId,
    pub label: String,
    pub on: bool,
    pub at_s: f64,
}
```

It is the idea behind `set_if_neq` in Volume 1, Chapter 5, applied to events: an alarm
that stays on for a minute is one event, not 3,840. Observers take it from there; the
editor logs it, the headless example prints it, and a real tool would also notify
someone.

### Applying, and the state that survives

When the user applies a changed graph, what should happen to the state of the nodes
that did not change? Restarting everything is simple and wrong in practice: a user who
renames a plot does not expect the moving average upstream to forget its window, every
limit to drop its hysteresis, and every alarm that is on to fire again. The rule this
chapter chooses: a node keeps its state if its id, kind and parameters are unchanged.

```rust
/// Compiles `draft` and, if it is valid, runs it from the next tick on.
/// A node whose kind and parameters did not change keeps its state, so
/// applying an unchanged graph does not restart its filters and alarms.
pub fn apply(
    &mut self,
    draft: &Snarl<SignalNode>,
) -> Result<(), Vec<CompileError>> {
    let program = compile(draft)?;
    let mut old: HashMap<NodeId, (SignalNode, NodeState)> = self
        .program
        .steps
        .drain(..)
        .zip(self.states.drain(..))
        .map(|(step, state)| (step.node, (step.kind, state)))
        .collect();
    self.states = program
        .steps
        .iter()
        .map(|step| match old.remove(&step.node) {
            Some((kind, state)) if kind == step.kind => state,
            _ => NodeState::new(&step.kind),
        })
        .collect();
    self.values = program
        .slot_types
        .iter()
        .map(|&t| Value::initial(t))
        .collect();
    self.step_of = program
        .steps
        .iter()
        .enumerate()
        .map(|(i, step)| (step.node, i))
        .collect();
    self.program = program;
    Ok(())
}
```

The old steps and states are drained into a map by node id. Each new step takes its old
state if the node is the same, compared with the `PartialEq` derived on `SignalNode`;
anything else, a new node or a changed parameter, starts fresh. Positions are not part
of the comparison, since they live in the snarl's `Node` and not in the `SignalNode`
value, so moving nodes around never restarts anything. Changing the window of a moving
average does restart that average, and only that one; everything downstream keeps its
state and sees the new average from the next tick on.

Another rule would be defensible. A tool for commissioning might want "Apply" to restart
everything, so that the result does not depend on history, with a separate "Apply and
keep state" for small edits. What matters is that the rule is a decision, made in one
function, rather than whatever falls out of the data structures.

### Live values in the editor

The viewer shows the value of each output pin. It asks the running graph:

```rust
/// The latest value of an output pin, if `node` runs as this kind.
pub fn output_value(&self, pin: OutPinId, node: &SignalNode) -> Option<Value> {
    let step = &self.program.steps[*self.step_of.get(&pin.node)?];
    // Node ids are reused after a node is removed: show nothing on a new
    // node of another kind that happens to get the id of a running one.
    if std::mem::discriminant(&step.kind) != std::mem::discriminant(node) {
        return None;
    }
    step.outputs.get(pin.output).map(|&slot| self.values[slot])
}
```

The check on the kind is there because of the reused ids. Remove a moving average from
the draft and add a plot, and the plot takes the freed id; until the next apply, the
running graph still has a moving average under that id, and without the check its value
would appear on the plot. With it, the new node shows `-` until it runs. A parameter
change is different: the node still shows the value of the running version, which is
the truth about what runs.

`is_running` compares the draft with the program (nodes, parameters and the sorted
wires) and drives the toolbar's message that the draft has changes. It is the same
comparison as in `apply`, done every frame, and cheap for graphs a person draws.

## Saving graphs

`Snarl<T>` implements `Serialize` and `Deserialize` when the crate's `serde` feature is
on and `T` implements them. The example wraps it in a file type with a version number:

```rust
/// A graph as it is saved: the snarl (nodes with their positions, and the
/// wires) and the version of the format, so that a later version of the
/// application can tell an old file from a new one.
#[derive(Serialize, Deserialize)]
pub struct GraphFile {
    pub version: u32,
    pub graph: Snarl<SignalNode>,
}

pub const FORMAT_VERSION: u32 = 2;

pub fn save(graph: &Snarl<SignalNode>, path: &Path) -> Result<(), String> {
    let file = GraphFile {
        version: FORMAT_VERSION,
        graph: graph.clone(),
    };
    // One line per node and per wire.
    let pretty = ron::ser::PrettyConfig::new().depth_limit(4);
    let text = ron::ser::to_string_pretty(&file, pretty).map_err(|e| e.to_string())?;
    std::fs::write(path, text).map_err(|e| format!("{}: {e}", path.display()))
}

pub fn load(path: &Path) -> Result<Snarl<SignalNode>, String> {
    let text = std::fs::read_to_string(path)
        .map_err(|e| format!("{}: {e}", path.display()))?;
    let file: GraphFile = ron::from_str(&text).map_err(|e| e.to_string())?;
    if file.version > FORMAT_VERSION {
        return Err(format!(
            "format version {} is newer than this tool",
            file.version
        ));
    }
    Ok(file.graph)
}
```

The `depth_limit` puts each node and each wire on its own lines, which keeps the file
readable and its diffs small. The beginning of `assets/graphs/lab.ron`, the graph the
example starts with:

```ron
(
    version: 2,
    graph: (
        nodes: {
            0: (
                value: Sensor(tag: "TT-101", base: 21.0, swing: 4.0, period_s: 20.0, noise: 0.4, seed: 101),
                pos: (x: 0.0, y: 40.0),
                open: true,
            ),
            1: (
                value: Scale(gain: 1.02, offset: -0.3),
                pos: (x: 190.0, y: 40.0),
                open: true,
            ),
            ...
        },
        wires: [
            (
                out_pin: (node: 0, output: 0),
                in_pin: (node: 1, input: 0),
            ),
            ...
        ],
    ),
)
```

The nodes are saved as a map from id to node, so ids survive a round trip, gaps left by
removed nodes included. That matters more than it looks: errors, live values and kept
state are all keyed by `NodeId`, and a graph whose ids changed on loading would lose all
three.

The wires are saved in the order the hash set yields them, which changes from run to
run. Saving the same graph twice therefore gives two files that differ in the order of
their wires, which makes version control noisy. The checked-in files of this chapter had
their wires sorted after saving; Exercise 3 makes `save` do it.

### Files from an older version

A tool that saves files will meet its own old files. Two things happen to a node type
over time: kinds are renamed, and kinds are removed. A renamed kind is easy with serde.
In the first version of this format, the moving average was called `Average`, and the
attribute `#[serde(alias = "Average")]` on the variant still reads it. The file
`lab_v1.ron` is such a file, and it loads and compiles.

A removed kind is harder, because there is nothing to map it to. The file `retired.ron`
contains a `Derivative` node from a prototype of the tool, and loading it fails with
RON's error, which says where and why:

```text
retired.ron: not loaded
    13:24-13:34: Unexpected variant named `Derivative` in enum `SignalNode`, expected one of `Sensor`, `Average`, `MovingAverage`, `Scale`, `Limit`, `Plot`, or `Alarm` instead
```

For a user, refusing the whole file is the honest answer only if the tool cannot do
better. Two better answers are common. You can keep the retired kind in the enum,
readable but rejected by the compiler with a message such as "the Derivative node was
removed in version 2; use a Rate node", so that the user sees the rest of the graph and
the one node to replace. Or you can migrate: read the file into a `serde` value first,
look at `version`, rewrite what changed, and only then deserialize into the current
types. The `version` field exists so that a migration knows where to start, and so that
an old tool can refuse a newer file instead of misreading it, which `load` does.

### Documents, not assets

Volume 2, Chapter 1 loaded configuration files as assets, with loaders, a loading state
and hot reloading. A graph that ships with the application, a preset or a template, fits
that well. A graph the user edits does not: it is a document. The user opens it, changes
it, saves it under a name of their choosing, and expects the file to change only when
they save. Hot reloading would replace the draft under their hands. The example
therefore reads and writes graphs with plain file I/O, from a toolbar, and Chapter 2's
file dialogs are the natural way to choose the file. A saved scenario (Volume 2, Chapter
3) can carry a graph too, as one more serialized value next to the line's state.

## Putting it together: a signal-conditioning editor

The example's graph conditions the signal of one laboratory temperature probe, TT-101.
The probe's reading swings slowly around 21 °C with some noise. A calibration from the
probe's certificate (gain 1.02, offset -0.3) turns it into a calibrated value, a moving
average over 32 samples filters it, and a limit at 24 °C with 0.5 °C of hysteresis
raises an alarm. Plots show the calibrated and the filtered signal. A second limit and
alarm watch the unfiltered value, for comparison.

The editor is `code/crates/ch03-node-graphs/examples/ch03_signal_graph.rs`:

```sh
cargo run -p ch03-node-graphs --example ch03_signal_graph
```

At startup it loads `lab.ron`, applies it, and puts it in the editor as the draft. The
whole interface is one system in `EguiPrimaryContextPass`:

```rust
fn editor(
    mut contexts: EguiContexts,
    mut draft: ResMut<Draft>,
    mut running: ResMut<RunningGraph>,
    mut status: ResMut<Status>,
    alarms: Res<AlarmLog>,
    time: Res<Time<Virtual>>,
) -> Result {
    let ctx = contexts.ctx_mut()?;
    // egui 0.36 shows panels inside a `Ui`; this one covers the window.
    let mut root = egui::Ui::new(
        ctx.clone(),
        "root".into(),
        egui::UiBuilder::new()
            .layer_id(egui::LayerId::background())
            .max_rect(ctx.viewport_rect()),
    );

    egui::Panel::top("toolbar").show(&mut root, |ui| {
        ui.horizontal(|ui| {
            if ui.button("Apply").clicked() {
                apply(&draft.0, &mut running, &mut status);
            }
            if ui.button("Save").clicked() {
                status.message = match files::save(&draft.0, Path::new(SAVED)) {
                    Ok(()) => format!("Saved {SAVED}."),
                    Err(e) => format!("Not saved: {e}"),
                };
            }
            if ui.button("Open").clicked() {
                status.message = match files::load(Path::new(SAVED)) {
                    Ok(graph) => {
                        draft.0 = graph;
                        format!("Opened {SAVED}. Apply runs it.")
                    }
                    Err(e) => format!("Not opened: {e}"),
                };
            }
            ui.separator();
            if running.is_running(&draft.0) {
                ui.label("The draft is the running graph.");
            } else {
                ui.colored_label(FLAG_COLOR, "The draft has changes. Apply runs them.");
            }
            ui.separator();
            if status.errors.is_empty() {
                ui.label(&status.message);
            } else {
                ui.colored_label(ERROR_COLOR, &status.message);
            }
            ui.separator();
            ui.label(format!("t = {:.1} s", time.elapsed_secs()));
        });
    });

    egui::Panel::right("monitor")
        .default_size(420.0)
        .show(&mut root, |ui| monitor(ui, &running, &status, &alarms));

    egui::CentralPanel::default().show(&mut root, |ui| {
        let mut viewer = SignalViewer {
            running: &running,
            errors: &status.errors,
        };
        SnarlWidget::new()
            .id(egui::Id::new("signal-graph"))
            .style(viewer::style())
            .show(&mut draft.0, &mut viewer, ui);
    });
    Ok(())
}
```

The toolbar holds the three actions and two messages. "Apply" calls the `apply`
function from earlier; "Save" and "Open" use `signal_graph.ron` in the working directory.
The first message compares the draft with the running graph, the second reports the
last action, in red if it failed. The panel on the right, drawn by a helper function,
plots the history of every plot node with `egui_plot`, lists the problems of the last
failed apply, and shows the latest alarm events from a log resource that an observer of
`AlarmChanged` fills. The central panel is the widget from the section on the viewer.

The system needs `ResMut<RunningGraph>` because the Apply button changes it; the viewer
only reads it, through a shared borrow taken inside the central panel's closure.

To show a failed apply without a user, a small system plays one at 4 seconds: it adds a
Limit node to the draft without wiring it, and applies. The compiler refuses the draft,
and the running graph carries on:

![The signal-conditioning editor eight seconds after start. Output pins show the live values of the running graph; the new Limit node on the right has no input, so the last Apply failed, the node is outlined in red, and the graph keeps running. The plot shows the noisy calibrated signal and the filtered one; the alarm list shows the unfiltered limit switching on and off many times while the filtered alarm switched once.](../images/screens/ch03_signal_graph.png)

The screenshot shows the whole design at once. The new node is outlined in red with its
problem in its body, and the problem is listed again on the right. The status says that
nothing was applied and the draft differs from the running graph. Meanwhile the values
on the pins are current, the plot keeps growing, and the alarms keep arriving, because
the program applied at startup is still the one that runs.

### Without a window

The compile step needs no window, and neither does the running graph. The headless
example `ch03_graph_compile` loads five files and checks each:

```rust
/// Loads and compiles one file, and says what is wrong with it, if anything.
fn check(path: &Path) -> Option<Snarl<SignalNode>> {
    let name = path.file_name().unwrap().to_string_lossy();
    let graph = match files::load(path) {
        Ok(graph) => graph,
        Err(error) => {
            println!("{name}: not loaded\n    {error}");
            return None;
        }
    };
    match compile(&graph) {
        Ok(program) => {
            println!("{name}: compiles to {} steps", program.steps.len());
            Some(graph)
        }
        Err(errors) => {
            println!("{name}: {} problems", errors.len());
            for error in errors {
                println!("    {error}");
            }
            None
        }
    }
}
```

Then it runs the laboratory graph for a thousand fixed steps:

```rust
/// Runs the graph headless: every `update` is exactly one fixed step.
fn run(graph: Snarl<SignalNode>) {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, SignalGraphPlugin))
        .insert_resource(TimeUpdateStrategy::FixedTimesteps(1))
        .add_observer(print_alarm);
    app.finish();
    app.cleanup();
    app.world_mut()
        .resource_mut::<RunningGraph>()
        .apply(&graph)
        .expect("the graph compiled above");

    println!("running lab.ron for {STEPS} fixed steps");
    // The first update only starts the clock: it records the first instant.
    // Every later one advances it by exactly one fixed step.
    for _ in 0..=STEPS {
        app.update();
    }

    let elapsed = app.world().resource::<Time<Fixed>>().elapsed_secs_f64();
    println!("simulated {elapsed:.3} s");
    for (label, history) in app.world().resource::<RunningGraph>().plots() {
        let values = history.iter().map(|[_, y]| *y);
        let low = values.clone().fold(f64::INFINITY, f64::min);
        let high = values.fold(f64::NEG_INFINITY, f64::max);
        println!("plot {label:<10} {low:6.2} to {high:6.2}");
    }
}

fn print_alarm(alarm: On<AlarmChanged>) {
    let state = if alarm.on { "ON" } else { "off" };
    println!("[{:6.3} s] {:<18} {state}", alarm.at_s, alarm.label);
}
```

`TimeUpdateStrategy::FixedTimesteps(1)` makes each `update` advance time by exactly one
fixed step, so `FixedUpdate` runs once per update, independent of how fast the machine
is. The first update is an exception: it only records the clock's first instant, and
advances nothing. A thousand steps therefore take a thousand and one updates. Run it
with:

```sh
cargo run -p ch03-node-graphs --example ch03_graph_compile
```

It prints:

```text
feedback.ron: 2 problems
    node 1: is part of a cycle
    node 2: is part of a cycle
mixed_types.ron: 2 problems
    node 5: input 0 expects a scalar, but is wired to a flag
    node 6: input 0 is not connected
retired.ron: not loaded
    13:24-13:34: Unexpected variant named `Derivative` in enum `SignalNode`, ...
lab_v1.ron: compiles to 3 steps
lab.ron: compiles to 9 steps

running lab.ron for 1000 fixed steps
[ 1.797 s] TT-101 high (raw)  ON
[ 1.812 s] TT-101 high (raw)  off
[ 1.875 s] TT-101 high (raw)  ON
[ 1.891 s] TT-101 high (raw)  off
...
[ 2.469 s] TT-101 high (raw)  ON
[ 2.719 s] TT-101 high        ON
[ 7.281 s] TT-101 high (raw)  off
[ 7.297 s] TT-101 high (raw)  ON
...
[ 8.109 s] TT-101 high (raw)  off
[ 8.281 s] TT-101 high        off
[ 8.438 s] TT-101 high (raw)  ON
[ 8.453 s] TT-101 high (raw)  off
simulated 15.625 s
plot calibrated  15.78 to  26.18
plot filtered    16.89 to  25.17
```

The first three files fail in the three ways the compiler and the loader know. In
`feedback.ron` only the two nodes of the cycle are reported, not the limit and the alarm
downstream. `mixed_types.ron` has two unrelated problems, and both are reported in one
run.

The run itself makes the case for the graph. The unfiltered signal crosses 24 °C with
noise of about 0.4 °C, more than the 0.5 °C hysteresis can absorb at the crossing, so
the raw alarm switches 11 times on the way up and 17 times on the way down. The
filtered alarm switches once in each direction, about 0.25 seconds after the raw one
settled: a moving average over 32 samples lags by about half its length, the price of
a quiet signal. Changing the
window in the editor and applying shows the trade-off live; the plot's history and the
other nodes' states survive the apply.

The crate's tests, in `tests/compile.rs`, check the same things without printing: that
every input is computed before it is read, that only the nodes on a cycle are reported,
that a file can break rules the editor enforces, that an older file loads, that an
unchanged graph keeps its state on apply and a changed node does not, and that a failed
apply leaves the running graph alone. Those in `tests/runtime.rs` check what the nodes
compute, the limit's hysteresis and the alarm's one event per change among it, and
that a saved graph loads back as it was.

## The twin, version 2

This chapter adds nothing to the twin that the capstone (Chapter 16) depends on. A node
editor is an optional piece of the engineering tool, and two places in Volume 2's twin
would suit it. The simulated sensors of Volume 2, Chapter 6 each have a chain of noise,
filters and limits between the simulated value and the reading, today fixed in code and
the tag map; an editor in the workbench could let an engineer draw that chain per
sensor, with a compiled program per signal. The dispatch rules of Volume 2, Chapter 4
are the other candidate, as a visual alternative to scripts for people who prefer
boxes to code.

Either way, the design of this chapter carries over unchanged: the snarl is a draft in
the workbench, Apply compiles it, and what the twin runs is the compiled program, never
the editor's graph. Exercise 5 takes the first step.

## When not to use a node-graph crate

A node-graph crate is the right tool when the graph is a program the user writes: a
signal chain, a material recipe, a test sequence. It is the wrong one in four
situations.

**The graph belongs in the scene.** A schematic of a production line has nodes that are
machines and wires that are conveyors, placed where they are in the hall. That graph is
drawn as part of the world, with shapes (Chapter 8) or in 3D, and clicking a machine
should select the machine. Volume 1's entity-based editor is the right base: picking and
the Remote Protocol come for free, and the graph *is* the plant.

**Other parts of the application must see the graph live.** If a remote client
(Chapter 15), a recording or a second view needs the graph as it runs, keep it in the
ECS, or compile into entities instead of a resource. Replicate the compiled graph, never
the editor's draft.

**The pipeline is fixed.** If every probe always goes through calibration, filter and
limit, and only the parameters change, a form with three fields is faster to use than a
canvas, and cannot be drawn wrong.

**The logic reads better as text.** Conditions with several branches, loops and
arithmetic are painful as boxes and wires. That is what the scripting of Volume 2,
Chapter 4 is for.

## Common pitfalls

- **Relying on the order of `wires()`.** The snarl keeps its wires in a randomly seeded
  hash set. Sort them before deriving anything from their order: an evaluation order,
  error messages, a file.
- **Trusting the snarl because the editor validates.** `Snarl::connect` checks nothing,
  and files bypass the viewer. Check the whole graph before it runs.
- **Keying data by `NodeId` without thinking about reuse.** A removed node's id goes to
  the next node inserted. Data kept outside the snarl, such as live values or state,
  must check that the node is still the same.
- **Running the editor's graph directly.** It works until a user draws half a wire while
  the process runs. Compile a draft instead.
- **Counting the first update.** With `TimeUpdateStrategy::FixedTimesteps(n)`, the first
  `update` only starts the clock; every later one runs exactly `n` fixed steps.
- **Mixing egui versions.** `egui-snarl`, `egui_plot` and `bevy_egui` must agree on the
  egui version. If Cargo builds two, their types do not match, and the errors mention
  types that look identical.
- **Wondering why the first view is cut off.** The widget fits its first view to the
  nodes' top-left corners, zooming in up to `max_scale`. Cap the zoom, or double-click
  the background to fit the whole graph.

## Summary

- `egui-snarl` is a node-graph editor for egui. It draws the canvas, handles pan, zoom,
  selection and wiring, and stores the graph in a `Snarl<T>` of your node type: nodes
  with positions, and wires between `OutPinId`s and `InPinId`s.
- Everything that gives the graph meaning is yours: the node type, its pins and their
  types, and a `SnarlViewer` that names nodes, counts and draws pins, edits parameters,
  fills the menus and validates connections in `connect`.
- The viewer is built for each egui pass from data the system borrows, which is how a
  callback-based widget reads the world.
- A graph in a `Snarl` is invisible to the ECS. Treat it as a draft: an explicit Apply
  compiles it, and only a valid program replaces the one that runs.
- Compiling checks pin types, single wires and connected inputs, finds an order with
  Kahn's algorithm, reports only the nodes on a cycle, and assigns a value slot to every
  output pin. Evaluating is then a straight loop in `FixedUpdate`.
- Node state belongs to the running program. Keeping it for unchanged nodes on apply is
  a decision, made in one place.
- Graphs save with serde. Version your files, read renamed kinds with `serde(alias)`,
  decide what a removed kind means, and treat edited graphs as documents, not assets.
- Volume 1's entity-based editor remains the better design when the graph belongs in the
  scene or must be visible to the rest of the application as it runs.

## Exercises

1. **Delete the selection.** Make the Delete key remove every selected node from the
   draft.
   *Hint:* the widget has an explicit id; `egui_snarl::ui::get_selected_nodes(id, ctx)`
   returns the selection, and `ctx.input(|i| i.key_pressed(egui::Key::Delete))` reads
   the key. Do not act while a text field in a node has focus.

2. **Two probes.** Add a `Difference` node with two scalar inputs and one scalar output,
   and use it to raise an alarm when two redundant probes disagree by more than 0.5 °C.
   *Hint:* every `match` on the kind needs a new arm (`inputs()`, `outputs()`,
   `kind_name()`, the viewer's body, `NodeState::new` and the evaluation), and
   `palette()` an entry for the graph menu; the compiler already handles any number of
   inputs per node.

3. **Stable files.** Make `save` write the wires sorted, so that saving an unchanged
   graph twice gives identical files. *Hint:* `Snarl`'s own serialization writes the
   hash set's order. Save your own struct instead (the nodes with their ids, positions
   and values, and a sorted `Vec` of wires) and rebuild the snarl on loading with
   `insert_node` and `connect`. `insert_node` cannot choose an id, and a new snarl hands
   out 0, 1, 2 and so on: insert the nodes in id order, fill each gap with a placeholder
   node, and remove the placeholders at the end; then check that ids survive.

4. **A stateful node.** Add a `Rate` node that outputs the change of its input per
   second, and decide what its state is and when it survives an apply.
   *Hint:* it needs the previous sample; `Time<Fixed>`'s timestep gives the interval.
   Think about the first tick after an apply that kept the state, and the first one
   after an apply that did not.

5. **Compile into entities.** Write a second backend for `apply` that spawns one entity
   per step, with relationships for the wires as in Volume 1, Chapter 22, so that the
   running graph is visible to queries and to the Remote Protocol.
   *Hint:* keep the evaluation order in a resource and walk it with a query; despawn
   the old program's entities in the same command batch that spawns the new ones.
