# Chapter 6 · Developer Tooling

> [!NOTE]
> **Sketch, 15 October 2026.** Part I, last chapter. Builds on Volume 1, Chapters 6
> (sets and ambiguity detection), 14 (logging, diagnostics, `DiagnosticsOverlay`) and 17
> (the Bevy Remote Protocol), on Chapter 5, and on Volume 2, Chapter 7 (Avian and its
> physics step). Crates: `bevy_console` 0.19, `bevy_mod_debugdump`, `bevy_brp_extras`
> 0.23, `bevy_brp_mcp` 0.23, `avian3d`. Bevy 0.20 status: `bevy_console`,
> `bevy_brp_extras` and `bevy_brp_mcp` are released for 0.20; `bevy_mod_debugdump` has
> only PR #62 (on the release candidate, no maintainer review); Avian's 0.20 release is
> promised for 17–18 October. Plan: Sections 5.1, 7.2 and 10.

Volume 1 gave you three ways to look into a running application. Logs and diagnostics
(Volume 1, Chapter 14) tell you what happened and how fast. Ambiguity detection
(Volume 1, Chapter 6) lists the systems the scheduler is free to reorder. The Bevy
Remote Protocol (Volume 1, Chapter 17) lets another program read and change the world
while it runs. Each of them stops where a tool could take over. Diagnostics are numbers,
not a picture of the schedule; BRP reads and writes components, but has no method for a
screenshot, and pressing a key through it means writing raw window events by hand; and
there was no way to type a command into the application itself.

This chapter adds four tools at those points. `bevy_console` puts a command line inside
the window, with arguments parsed like a command-line program's. `bevy_mod_debugdump`
draws schedules as graphs, which is how you understand an ordering problem in a schedule
you did not write; the example is Avian's physics schedule from Volume 2, one of the
largest you will meet. `bevy_brp_extras` adds BRP methods for screenshots, keyboard and
mouse input and shutdown, so a script or a test can drive the application from outside
the way a user would. And `bevy_brp_mcp` turns BRP into a Model Context Protocol server,
so an AI coding assistant can launch your application, query its entities and change
them.

The last tool deserves care. An agent that can change the world of a simulation is a
useful partner when you hunt a bug at speed eight in the third simulated week. An agent
that can change the world of a twin connected to real equipment is a hazard. The
chapter ends with where to draw that line.

**In this chapter you will learn:**
- how to add typed console commands to an application, and share them with shortcuts
  and BRP
- how to draw a schedule as a graph, and read one you did not write
- how Avian's physics schedule is built, and where your own systems belong in it
- how to drive an application from outside with screenshots, key presses and mouse
  input over BRP
- what the Model Context Protocol is, and what an AI agent can do through `bevy_brp_mcp`
- which of these tools belong in which builds, and which never touch real equipment

## A console in the window

A tool collects operations that do not deserve a button: reseed the random streams,
fail a station for thirty seconds, print the KPIs of the last shift, dump the state of
one conveyor. A command line suits them. Its grammar is easy to remember, it takes
arguments without a dialog, and a command can be pasted into a bug report and run
again by someone else.

Plan:
- `ConsolePlugin` and `ConsoleConfiguration` (opening key, appearance; check the
  fields).
- A command is a struct that derives `ConsoleCommand`; its arguments are parsed with
  `clap`, so options, defaults and help texts come for free.
- `add_console_command::<Cmd, _>(system)` registers a system that receives the parsed
  command (check the system parameter) and answers with `reply!`.
- Bevy's logs inside the console (the crate can capture them; check the setup).
- Commands call the same command layer as Chapter 5's actions and BRP methods.
- The console draws with egui (it depends on `bevy_egui` 0.43); check whether it can
  live in a tab of Chapter 2's workbench instead of an overlay.

## Schedules as pictures

Ambiguity detection (Volume 1, Chapter 6) answers a precise question: which pairs of
systems conflict and are not ordered? It does not show the shape of a schedule: which
sets exist, which systems sit in them, and which orderings connect them. For your own
schedules you usually know the shape. For a schedule a plugin built, you do not, and a
picture is the fastest way to learn it.

Plan:
- `bevy_mod_debugdump::schedule_graph_dot` turns a schedule into Graphviz DOT
  (`print_schedule_graph` prints it); `dot -Tsvg` renders it. Settings in the
  `schedule_graph` module (check: collapsing sets, filtering systems, marking
  ambiguities).
- How to read the graph: sets as clusters, orderings as edges, systems without edges
  as candidates for ambiguities.
- The built-in alternative: BRP's `schedule.graph` describes the systems, sets and
  orderings of a schedule and, in 0.20, which components and resources each system
  reads and writes (Volume 1, Chapter 17). It needs no extra crate, works on a running
  application, and gives data, not a drawing.

## Reading Avian's physics schedule

Avian is a good schedule to learn from, because it is built the way Volume 1, Chapter 6
recommends. In Avian 0.7 (check the 0.20 release), the physics runs in a schedule of
its own, `PhysicsSchedule`, which is run from the application's fixed-step loop
(`FixedPostUpdate` by default). Around it, the `PhysicsSystems` sets name the phases you
can order against: `First`, `Prepare`, `StepSimulation`, `Writeback` and `Last`, the
first and last left empty for you. Inside the step, `PhysicsStepSystems` names the
stages of the engine: broad phase, narrow phase, solver, sleeping and finalize, and the
solver runs its substeps in yet another schedule, `SubstepSchedule`.

Plan:
- One graph per schedule: a nested schedule appears as a single system in its parent's
  graph, so the example dumps all three.
- Where your systems go, as Volume 2, Chapters 7 and 8 placed them: a conveyor drive
  before the step, a sensor reading after writeback.
- Physics diagnostics (`PhysicsDiagnosticsPlugin`, and `PhysicsDiagnosticsUiPlugin`
  behind the `diagnostic_ui` feature) next to Bevy's `DiagnosticsOverlay` (Volume 1,
  Chapter 14).

## Driving the application from outside

Plan:
- `BrpExtrasPlugin` adds methods under `brp_extras/`: `screenshot`, `send_keys`,
  `type_text`, mouse methods (`click_mouse`, `drag_mouse`, `scroll_mouse` and others),
  trackpad gestures on macOS, `get_diagnostics`, `set_window_title` and `shutdown`.
- End-to-end tests that extend Volume 1, Chapter 17's client: press the pause key,
  check the run state with `world.query`, take a screenshot, shut down cleanly.
- Key presses become real input, so they pass through Chapter 5's bindings (check
  where the crate injects them in the frame).
- Port: the plugin brings its own HTTP transport (port 15702 or `BRP_EXTRAS_PORT`);
  check how it combines with an existing `RemoteHttpPlugin`.

## Agents: bevy_brp_mcp

Plan:
- The Model Context Protocol in one paragraph: a client (an AI assistant) discovers the
  tools a server offers and calls them with JSON arguments.
- `bevy_brp_mcp` is a program, installed with `cargo install`, not a library. It lists
  and launches Bevy applications (`brp_list_bevy`, `brp_launch`), offers BRP as tools
  (`world_query`, `world_mutate_components`, `brp_type_guide` and others), reads logs
  (`read_log`), and with `bevy_brp_extras` in the application also takes screenshots
  and sends keys.
- A session from the example: "the line stalls after a simulated week at speed eight;
  find out why". The agent launches the twin core, steps it, queries station
  statistics and reports the blocked buffer.
- Volume 1, Chapter 17's advice applies twice: type paths are your API, for agents as
  much as for scripts.

## Where to draw the line

BRP has no authentication (Volume 1, Chapter 17). Whatever can connect can read every
reflected component and change any of them, and an MCP server gives an agent exactly
that power. On a simulation on your own machine, that is the point. On anything else it
needs rules.

> [!WARNING]
> Never run these tools in write mode on an application connected to real actuators.
> An agent, a script or a mistyped console command must not be one step away from a
> valve or a drive (Volume 2, Chapter 6).

Plan:
- Feature-gate the console, the extras and the MCP setup out of release builds
  (Volume 1, Chapter 28).
- Volume 1, Chapter 17's read-only server for anything that watches a live plant.
- Record what an agent changed, so a run stays reproducible (Volume 2, Chapter 17).

## The example

Plan:
- `ch06_console` (window): the production cell with commands `pause`, `resume`,
  `speed 4`, `fail press --for 30`, `kpi` and `seed 42`; captured logs in the console;
  the same commands registered as BRP methods.
- `ch06_schedule_graphs` (headless): the cell with Avian's plugins under
  `MinimalPlugins`; writes DOT files for `FixedPostUpdate`, `PhysicsSchedule` and
  `SubstepSchedule`, and the `schedule.graph` response for the same schedules, for
  comparison.
- `ch06_remote_driver` (window and client): the cell with `BrpExtrasPlugin`; a Rust
  client presses Space, waits, takes a screenshot, reads diagnostics and shuts the
  application down. The chapter then repeats the session through `bevy_brp_mcp`.

## The twin, version 2

Plan:
- Adds `bevy_brp_extras`, `bevy_brp_mcp` and console commands to the BRP server and
  custom method of Volume 2's twin, in `twin2-studio` (plan Section 9.2);
  Chapter 15 assembles them with the other tools.
- One command layer for shortcuts (Chapter 5), console, BRP methods and agents.
- A development feature that bundles the console, the extras and the inspector
  (Chapter 1); schedule graphs of the physical mode (`twin2-physics`, from Volume 2)
  in the twin's documentation.
- With a device source active (Volume 2, Chapter 6), the twin's BRP server is
  read-only.

## When not to use these tools

Plan:
- Operator builds: none of them; operators get a purpose-built interface.
- A console as the only way to do something: every routine operation also needs a
  button or a shortcut.
- Small schedules: ambiguity detection and `schedule.graph` are enough.
- An agent on an application that talks to devices, or on any network you do not
  control.

> [!IMPORTANT]
> **Open questions.** Verify `bevy_console` 0.19: the command system parameter, log
> capture, and whether it can render in a workbench tab. Verify where `bevy_brp_extras`
> injects input and how its HTTP transport coexists with `RemoteHttpPlugin`; check
> `bevy_brp_mcp`'s tool list and launch model in 0.23. Check Avian's schedule names in
> its 0.20 release (seen in 0.7 only) and whether its plugins run under
> `MinimalPlugins`. Bevy 0.20's `bevy_dev_tools` has a `schedule_data` module for
> "extracting schedule data ... for visualization tools"; check whether it covers part
> of `bevy_mod_debugdump`. Risks: `bevy_mod_debugdump` has the same maintainer as the
> inspector (Chapter 1), and no push since June; it has until Volume 3's cutoff in
> spring 2027 (decision 29). The Avian section waits for Avian's release, as Volume 2's
> physics chapters do. Fallback (plan Section 10): the chapter without schedule graphs.
> A proposal to keep the Avian section: draw the graph from BRP's `schedule.graph` with
> a small DOT converter in the example.
