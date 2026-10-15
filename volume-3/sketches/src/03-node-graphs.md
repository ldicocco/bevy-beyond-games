# Node Graphs

> [!NOTE]
> **Sketch, 15 October 2026.** Part I, third chapter. Builds on Volume 1, Chapters 22
> (picking and the hand-built node editor) and 23 (bevy_egui), on Chapter 2, and on
> Volume 2, Chapters 1 (asset loaders) and 3 (scenarios). Crates: `egui-snarl` 0.12, on
> egui 0.36 like `bevy_egui` 0.43.1. Bevy 0.20 status: ready (the crate depends on
> egui only); can be written now. Plan: Sections 5.1 and 6.2.

Volume 1, Chapter 22 built a node editor from nothing but Bevy. Nodes were meshes,
ports were child entities, and every wire was an entity with two relationships, so
that deleting a node could never leave a wire dangling. Wires were Bézier curves drawn
with gizmos and made clickable by a picking backend of your own, and the graph
evaluated itself every frame through a custom system parameter that refused to loop
forever on a cycle. It took about 1,100 lines in five modules, and it taught most of
the picking pipeline on the way.

It also lacked most of what users expect from a node editor. You could not zoom or pan
the canvas, add a node from a menu, select several nodes with a rectangle, or save the
graph and open it again tomorrow. Each of these is a few hundred more lines. `egui-snarl`
is a node-graph editor for egui that has them. You describe your node type and how each
node shows its pins; the crate draws the canvas, handles pan, zoom and selection, drags
the wires, and keeps the graph.

The price is the subject of this chapter. In Volume 1 the graph *was* the ECS: queries
found nodes, relationships held the wires, BRP could list them. With `egui-snarl` the
graph lives in a `Snarl<T>`, a container the crate owns, inside an egui panel. Your
application now has to decide how that container relates to the world. The example is
a signal-conditioning graph for laboratory sensors, the kind of graph an engineer wants
to change without recompiling: raw readings enter, pass through filters, scaling and
limits, and end in plots and alarms.

**In this chapter you will learn:**
- what a node-graph crate adds to Volume 1's hand-built editor, and what it takes away
- how `egui-snarl` stores a graph, and what a `SnarlViewer` must provide
- how to validate connections, color pins by data type, and add nodes from a menu
- where the graph should live: in the editor, in the ECS, or in both
- how to compile an edited graph into something a fixed-step simulation can run
- how to save and load graphs
- when Volume 1's entity-based editor is still the better design

## Two editors

| | Volume 1, Chapter 22 | `egui-snarl` |
|---|---|---|
| Graph storage | entities, with edges as relationship entities | a `Snarl<T>` over your node type |
| Drawing | meshes, text and gizmo curves in a 2D scene | an egui widget (`SnarlWidget`) in a panel |
| Canvas | fixed | pan, zoom, background grid |
| Adding nodes | in code | a context menu you fill (`show_graph_menu`) |
| Selection | marker components | built in; `get_selected_nodes` |
| Saving | not built | `serde`, an optional dependency |
| Visible to queries and BRP | yes | no |

The last row decides most designs. Everything above it is convenience; the last row
is architecture.

## The graph as a container

Plan:
- `Snarl<T>` holds nodes of your type `T` with their positions, and wires from an
  output pin (`OutPinId`) to an input pin (`InPinId`); nodes are addressed by `NodeId`.
- `T` is ordinary Rust: an enum of node kinds with their parameters (window length of a
  moving average, gain and offset of a scaling, a limit).
- The container lives where you put it: a resource for one graph, a component for one
  graph per entity (one per station, for example).

## The viewer

Plan:
- `SnarlViewer<T>` is the trait the widget calls back. Required: `title`, `inputs` and
  `outputs` (how many pins a node has), and `show_input` and `show_output` (what each
  pin shows, returning how to draw it, for example a `PinInfo`).
- Optional, and where the domain goes: `connect` and `disconnect` (validation),
  `show_graph_menu` (add nodes), `show_node_menu` (delete, duplicate), `show_header`
  and `show_body` (parameters inside the node).
- Validation in `connect`: the data types of the two pins must match, and an input
  accepts one wire, a new wire replaces the old one. These are the rules Volume 1's
  custom connect command enforced (Volume 1, Chapter 22).
- Pins colored and shaped by data type (`PinShape`, `SnarlStyle`), so a scalar never
  looks like a boolean alarm line.
- The viewer can borrow live values (the last output of each node) to show them on the
  pins; how to give it access to world data during the egui pass (check).
- The widget sits in a tab of Chapter 2's workbench.

## Where the graph lives

There are three ways to connect an editor's graph to the ECS, and the choice matters
more than any API.

The first is to let the snarl be the truth. A system reads the `Snarl<T>` resource and
evaluates it. This is the simplest design, and for a quick tool it is enough. Its cost
is the last row of the table: nothing else in the application can see the graph, and
an evaluation that runs every tick walks an editor's data structure.

The second is to keep the truth in the ECS, as Volume 1 did, and treat the snarl as a
view that mirrors it. Every change then has to travel both ways, with a map between
`NodeId`s and entities kept consistent in both directions. Avoid it.

The third is the one this chapter recommends for anything that runs a process: the
snarl is a *draft*. The user edits it freely, including into states that make no
sense. An explicit "Apply" validates the draft and compiles it into what the
simulation runs: entities and relationships as in Volume 1, or an evaluation plan in a
resource. A PLC programmer will recognize the pattern: a program is edited offline,
checked, downloaded, and only then runs. The running graph never sees a half-drawn
wire.

## Compiling and evaluating

Plan:
- Compile step: check pin types, unconnected required inputs and cycles; compute a
  topological order once (by hand, or with `petgraph`, which Volume 1, Chapter 8
  suggests for heavier graph algorithms). Errors point back to the `NodeId`, so the
  editor can mark the node.
- Evaluation runs in `FixedUpdate` in the compiled order. Volume 1 recursed with a
  `visiting` set every frame; a compiled order makes each tick a straight loop.
- State: a moving average keeps a window, a limit keeps its hysteresis. That state
  belongs to the compiled graph, not to the editor's nodes, so re-applying an
  unchanged graph can keep it (decide).
- Results with `set_if_neq`, as in Volume 1, so `Changed<...>` stays meaningful.

## Saving graphs

Plan:
- The `serde` support of `Snarl<T>` (check the feature name) writes a graph with node
  positions; RON fits the rest of the book.
- Graphs as assets, loaded and hot reloaded with the loaders of Volume 2, Chapter 1;
  graphs inside a saved scenario (Volume 2, Chapter 3).
- Versioning node kinds: a renamed or removed kind in an old file.

## The example

Plan:
- `ch03_signal_graph` (window): a canvas with node kinds Sensor (a simulated noisy
  temperature), Moving average, Scale, Limit (with hysteresis), Plot and Alarm. Pins
  are colored by type; the graph menu adds nodes; "Apply" compiles the draft and
  reports errors on the nodes; live values appear on the pins; the graph is saved and
  loaded as RON.
- `ch03_graph_compile` (headless): loads three saved graphs, compiles them, rejects a
  cycle and a type mismatch with readable errors, runs the valid one for a thousand
  fixed steps and prints the alarm events. The compile step is tested without a window.

## The twin, version 2

Plan:
- Optional (decision 27): an editor in the workbench (Chapter 2) for the
  signal-processing chain of Volume 2's simulated sensors (noise, filters, limits;
  Volume 2, Chapter 6), or for the dispatch rules of Volume 2, Chapter 4. The capstone
  (Chapter 15) does not depend on it.

## When not to use a node-graph crate

Plan:
- The graph belongs in the scene: a schematic of a line drawn with lyon (Chapter 8)
  or nodes placed in 3D. Volume 1's entity-based editor is the right base, with
  picking and BRP for free.
- Other parts of the application must see the graph live (a remote client, Chapter
  14): keep it in the ECS, or replicate the compiled graph, not the editor.
- A fixed pipeline with three parameters: a form is faster to use than a canvas.
- Logic that reads better as text: scripting (Volume 2, Chapter 4).

> [!IMPORTANT]
> **Open questions.** Verify against 0.12: the `SnarlViewer` signatures (in particular
> what `show_input` and `show_output` return), the name of the serde feature, how
> `SnarlWidget` is shown and how its id ties to `get_selected_nodes`, and how the
> viewer can read world data during the egui pass. Measure the widget with about two
> hundred nodes. Choose the optional twin piece: the signal-chain editor or the
> dispatch-rule editor. Risks: the crate depends only on egui,
> so it must follow egui releases in step with `bevy_egui` (plan Section 10). No
> fallback is needed today; if it lagged an egui release, the workspace would pin the
> previous egui.
