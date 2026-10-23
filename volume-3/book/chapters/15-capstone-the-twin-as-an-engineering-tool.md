# Chapter 15 · Capstone: The Twin as an Engineering Tool

> [!NOTE]
> **Sketch, 15 October 2026.** Part III, second chapter. Builds on Volume 1, Chapter 27
> (the twin), on every chapter of this volume (3, 11 and 12 only for optional pieces,
> decision 27 for Chapter 3's editor; Chapter 13's scanned hall is optional, its realistic
> view is not), and
> on Volume 2, Chapter 20 (the twin, version 2). Crates: those of the volume. Bevy 0.20
> status: as ready as the slowest crate. The egui crates, `rfd`, `egui-snarl`,
> `bevy_enhanced_input`, `bevy_console`, the BRP tools, the inspector (17 October) and
> the replication crates (decision 4, 22 October) are released; the mesh loaders, lyon,
> Vello and outlines are not, and each has a fallback inside this volume (table
> below). Volume 3 stays on Bevy 0.20, with a
> cutoff in spring 2027 (decision 29). Plan: Sections 6.2, 9.2, 9.5, 9.6, 9.7 and 10.

Volume 2 ended with a twin that does far more than Volume 1's. Its core runs as a
queueing model or as an Avian simulation, its signal layer takes readings from the
model, a recording or an ESP32, and a soft PLC can drive the line while the twin plays
the plant. Its interface, though, is still the one Volume 1 built: Feathers and BSN
panels, a hand-built inspector, a KPI dashboard, a camera that knows only the mouse,
and keys read directly. That was deliberate. Volume 2 had to stand on Volume 1 alone,
so its twin kept the tools Volume 1 had taught.

This chapter turns that twin into an engineering tool: an application that engineers
arrange around their work, that shows the line as a schematic as well as in 3D, that
runs on a tablet next to the line, and that several people use at once. It starts
from a tagged release of Volume 2's twin, leaves the model alone, and replaces the
interface with the crates this volume taught.

That is also where the volume's organizing idea closes its circle. Volume 1 built an
inspector, a dashboard, a node editor, a camera mapping and its keys by hand, to show
how each one works; every chapter of this volume replaced one of them with a crate and
asked when the hand-built version is enough. Here they are replaced together, in one
application, and the question gets its answer for the whole: what the crates gave,
and what they cost.

**In this chapter you will learn:**
- how to give a working simulation a new interface without touching its model
- how the seams Volume 2 cut take this volume's crates
- how one command layer serves shortcuts, toolbars, the console, BRP and operators
- how one selection drives the 3D view, the schematic and the inspector
- how a server and several clients, each with a role, share one twin
- what each crate gained over Volume 1's hand-built version, and what it cost

## Where Volume 2 left off

Volume 2's twin is twelve crates and its ESP32 firmware (Volume 2, Chapter 20): a
model with a discrete and a
physical transport, a signal layer with recordings, protocols and controllers, TOML
configuration, saved scenarios, a 3D view with Volume 1's panels, and binaries with a
terminal dashboard and a BRP server. Four of its twelve refactorings were made partly
with this volume in mind, and they decide how much work this chapter is. The model
split (refactoring 1) lets the inspector and remote clients register the model's types
without running the tick. The view split (refactoring 7) separates the 3D scene from
the panels, so the panels can go without the scene noticing. Entity mapping
(refactoring 5) and line-wide state on the line entity (refactoring 10) leave
replication nothing to change in the model.

## Starting from Volume 2's release

Volume 2 started from a tagged copy of Volume 1's twin (decision 7). This volume does
not copy: its crates depend on a tagged release of Volume 2's crates (decision 30), and
a crate would be copied only if this volume had to change it.

| | A tagged copy | A dependency on the release (chosen) |
|---|---|---|
| The 3D view and the binaries | extended in place | `twin2-viz-extras` and `twin2-studio`, beside Volume 2's crates |
| Volume 2's seams | may be cut again, drifting from Volume 2's text | must carry every extension, which tests them |
| A newer Bevy | ported with the copy | waits for Volume 2's next edition; decision 29 keeps both on 0.20 |
| A fix in Volume 2 | copied by hand | a version bump |

The settings this volume adds (station models, symbols, a map reference, the site, time
and quality of the realistic view, a scanned hall) live in a view configuration of its
own (Chapter 7), next to Volume 2's line configuration, which stays as released.

## What this version replaces

Each row is one chapter's piece. If its crate misses the cutoff, the fallback stays
inside this volume: Volume 2 is published first, so nothing can fall back into it.

| Volume 2's twin (Volume 1's interface) | This version | Chapter | On 15 October |
|---|---|---|---|
| A hand-built inspector panel (Feathers) | `bevy-inspector-egui` in a tab | 1 | not ready; else the hand-built one in a tab |
| KPI dashboard, alarm list, signal panel (Feathers, BSN) | a docked egui workbench; `rfd` dialogs; English and German | 2 | released; `bevy_fluent` not ready |
| A mouse-only mapping for the built-in camera | touch input (decision 23) | 4 | built into Bevy 0.20; Chapter 4's input plugin (16 October) |
| Keys read directly (Space pauses) | input actions for every command, with `bevy_enhanced_input` | 5 | released; chosen by Chapter 5's trial (decision 5, 16 October) |
| A BRP server with a custom method | console commands, `bevy_brp_extras`, `bevy_brp_mcp` | 6 | released |
| Boxes with hand-placed colliders | CAD station models with colliders | 7 | not ready; else custom loaders |
| No 2D view | a schematic: lyon shapes, Vello symbols | 8, 9 | not ready; else one alone, or `bevy_vector_shapes` |
| Emissive hover, a gizmo box for selection | outlines for hover, selection and alarms | 10 | not ready; else Chapter 10's boxes, markers and status colors (22 October) |
| BRP for every other program | several operators with roles | 14 | no transport; else the example backend |

## The workbench

Plan:
- `twin2-workbench` (Chapters 1, 2 and 5) sits on the view split. Its tabs: the 3D
  view, the schematic, trends (throughput, work in progress, buffer levels), station
  and alarm tables, the inspector for the selection, signals with their quality
  (Volume 2, Chapter 6), and a recording timeline.
- The timeline shows a recording from Volume 2, Chapter 17, with alarms and commands
  as marks, and plays it through the replay source, so the other tabs show the
  replayed line without knowing it (check what seeking back costs).
- A File menu opens configurations, scenarios and recordings with `rfd`'s
  asynchronous dialogs; layouts are saved per user, with a default per role.

## One command layer

Volume 1's twin already got one thing right: its dashboard buttons changed the run
state and the speed, never the widgets, so the dashboard stayed correct whoever
changed the model (Volume 1, Chapter 27). This version takes the idea to its end. A
command, such as pausing, setting the speed, sending a station to maintenance or
acknowledging an alarm, is a value. A shortcut (Chapter 5), a toolbar button
(Chapter 2), a console line (Chapter 6), a BRP method (Volume 1, Chapter 17) and an
operator's message (Chapter 14) all produce it, and one system applies it.

Plan:
- Commands take the replication path even in the standalone twin (Chapter 14), so the
  permission check and the pending state are the same for every trigger.
- Every command has an action with a default binding, shown next to its menu entry;
  commands that reach real equipment get no single-key shortcut (Chapter 5; Volume 2,
  Chapter 6). The camera's keys are actions of the Scene context (Chapter 5); its
  gestures come from Chapter 4's recognizer, which no input crate replaces.
- Developer builds add the world inspector, the console, `bevy_brp_extras` and the
  `bevy_brp_mcp` setup behind a feature (Chapters 1 and 6). Operator builds have none
  of them, and with a device source active, BRP is read-only.

## Two views, one selection

Plan:
- The 3D view: station models from CAD files (Chapter 7), converted to meters and Y up
  by the loader, which also builds their triangle-mesh colliders, named per station
  type in the view configuration and placed by the
  layout Volume 2 moved into the configuration (refactoring 3); the built-in camera
  with touch input (Chapter 4), listening only while the scene tab's response lets the
  pointer through.
- The schematic (`twin2-schematic`, Chapters 8 and 9): lyon draws stations, conveyors,
  buffers and sensors as pickable shapes on the model's entities; Vello draws the
  symbols and the annotation layer.
- Selection is a marker on the model's entity. The 3D view outlines it (Chapter 10),
  or draws Chapter 10's boxes until the outlines are released; the schematic swaps its
  stroke, the inspector shows it. Status stays in the surface colors; alarms pulse.

## Several operators

Plan:
- The headless binary serves the twin through `twin2-net` (Chapter 14); windowed
  clients join with a role, and the role shapes the workbench: a viewer sees no
  command buttons, an engineer also gets configuration, scenarios and write mode.
- On a client, the inspector would edit a replica that the next update overwrites, so
  it is read-only there, and an engineer's edit becomes a command (check how).
- Selection, camera and layout stay local; only the model travels. A tablet beside
  the line is a client with touch input, native or a web build: decision 4 chose
  Replicon with renet2 (Chapter 14), whose WebTransport and WebSocket sockets keep a
  web build possible (not yet tried).

## Hand-built or crate: the balance

Every chapter of this volume asked when Volume 1's hand-built version is enough. The
capstone can answer for a whole application, because it has both: Volume 2's release
still runs Volume 1's interface, and this version replaces it piece by piece.

| Piece | Volume 1, by hand | This volume | Gained | Cost |
|---|---|---|---|---|
| Inspector | three partial ones (Vol. 1, Ch. 15, 23, 27) | `bevy-inspector-egui` | every reflected type, correct change detection | no 0.20 release on 15 October |
| Dashboard | Feathers and BSN panels (Vol. 1, Ch. 27) | egui workbench | layouts users keep, large tables, long trends | five egui crates in lockstep |
| Node editor | entities and relationships (Vol. 1, Ch. 22) | `egui-snarl` | pan, zoom, menus, saving | the graph leaves the ECS |
| Camera mapping | a mouse plugin (Vol. 1, Ch. 20) | the built-in camera, with touch | tablets | no crate; touch is hand-written too |
| Keys | `ButtonInput` (Vol. 1, Ch. 26, 27) | input actions | chords, contexts, rebinding | an API that changes between releases |

The camera row is the surprise: there the crate lost. Bevy absorbed a CAD camera, which
suits a scene of many objects; the turntable crate, which suits one object, reached
Bevy 0.20 twelve days after it (Chapter 4); and the twin's touch input is written by
hand (decision 23). Pieces move between the ecosystem and the engine in both directions.

Plan:
- Measure, do not assert: lines of code that left the twin, crates in `Cargo.lock`,
  build time, binary size, frame time; and, from 8 October, how long each crate took
  to reach Bevy 0.20 and what each fallback cost.
- The trade in one sentence: hand-built code is yours to keep current; a crate is
  someone else's, and you wait for it.

## Crates and process

| Crate | Contents | Built in chapters |
|---|---|---|
| `twin2-workbench` | the workbench, inspector, tables, plots, file dialogs, localization, input actions | 1, 2, 5 |
| `twin2-schematic` | the 2D schematic with lyon and Vello | 8, 9 |
| `twin2-net` | replication, several operators | 14 |
| `twin2-viz-extras` | touch input, CAD station models with colliders, outlines, the engineering and presentation looks on two render layers, the view configuration | 4, 7, 10, 13 |
| `twin2-studio` | the binaries, with console commands (a path-traced still where the GPU allows it), `bevy_brp_extras`, `bevy_brp_mcp` | 6, 13, this one |
| optional | node-graph editor (sensor chain or dispatch rules), site map, particles (in `twin2-viz-extras`), scanned hall | 3, 11, 12, 13 |

Plan:
- Volume 2's crates are used unchanged, at a tag (decision 30). With the model untouched, this version
  must match Volume 2's twin run for run for the same seed and configuration (no
  statistical comparison needed); a test compares the headless output of both.
- Optional pieces sit behind cargo features (decision 27 for the editor).
- Left out: any change to the model, the turntable camera (decision 23), client-side
  prediction (Chapter 14), authentication beyond roles, XR (open decision 10).

## The example

Plan (`twin2-studio`'s binaries; names and flags to settle):
- A window binary, like Volume 2's `twin2-app`: the workbench with every tab; `--mode discrete` or `physical`
  and a line asset, as in Volume 2; `--lang de`; `--connect` with `--role viewer`,
  `operator` or `engineer` to join a server.
- A headless binary, like Volume 2's `twin2-headless`: `--serve` makes it the authority for operators (Chapter 14), with
  Volume 2's terminal dashboard, BRP on localhost and, in development builds, the
  extras of Chapter 6.
- A walkthrough: an engineer opens a line configuration and arranges the workbench;
  selects the mill in the schematic and finds it outlined in 3D and open in the
  inspector; replays last night's recording to an alarm; an operator on a tablet
  orbits with two fingers and acknowledges it; a viewer's pause is rejected.

## When not to build an engineering tool

Plan:
- A twin that needs no engineering UI: capacity studies and batch runs need Volume 2's
  headless twin and its terminal dashboard (Volume 2, Chapter 15), not a workbench.
- A twin that only serves a plant's existing SCADA: its protocol servers (Volume 2,
  Chapter 13) are the interface, and operators keep the SCADA's own screens.
- One user at one desk: no `twin2-net`. Operators with one fixed task: a fixed screen
  (Volume 1, Chapter 21), not a workbench (Chapter 2).
- Every crate added here must follow Bevy's releases or hold the twin back.

> [!IMPORTANT]
> **Open questions.** Write this chapter last, after Volume 3's cutoff. Checked on 22
> October: `twin2-viz`'s plugin group, `TwinVizPlugins`, lets `twin2-viz-extras` leave
> out the mouse mapping (`TwinCameraPlugin`) and the station boxes
> (`TwinStationBoxesPlugin`), so no crate needs copying (decision 30). Decision
> 4 chose Replicon with renet2 for `twin2-net` (Chapter 14's trial); whether a tablet
> client can be a web build is still to try; decision 5 chose `bevy_enhanced_input`. Which crates
> make the cutoff decides the replacement table: on 15 October the inspector and
> `bevy_mod_debugdump` were the weakest, and lyon, Vello, `bevy_mod_outline`, the mesh
> loaders and a replicon transport had no 0.20 release. Check a read-only inspector on
> clients and seeking in recordings. Risk: like Volume 2's capstone, this chapter must
> assemble and refer, not teach again.
