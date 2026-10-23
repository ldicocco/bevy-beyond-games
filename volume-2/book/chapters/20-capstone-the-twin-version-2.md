# Chapter 20 · Capstone: The Twin, Version 2

> [!NOTE]
> **Sketch, 15 October 2026.** Part IV, second and last chapter. Builds on Volume 1,
> Chapter 27 (the twin and its code), and on every chapter of this volume except
> Chapter 18 (robots, no piece). Crates: those of the volume, through the `twin2-*`
> crates. Bevy 0.20 status: piece by piece (table below); `twin2-core` and the other
> crates are written, with all twelve refactorings (22 October), the physical mode
> has Avian 0.8 (released on 20 October), and the vehicles are written as
> track-guided tote carriers in both modes (Chapter 12, 22 October); only free
> navigation waits for a navigation crate, and the twin needs none. The other crates
> are released for 0.20 or do not depend on Bevy. Plan: Sections 9, 2.1 (decision 7),
> 7.2, 8.5 and 10.

Volume 1 ended with a twin of a five-step machining line: a simulation core with no
rendering, a 3D view with a hand-built inspector and dashboard, and a headless runner
that serves its world over BRP. It used almost nothing but Bevy, on purpose. This
chapter assembles its second version from the crates this volume taught, and from the
pieces most of its chapters have already built.

Version 2 is not a rewrite. It starts from a tagged copy of Volume 1's code, keeps
everything Volume 1, Chapter 27 explained, and changes three kinds of thing. Where
Volume 1 built something by hand, it uses the crate. Where the structure assumed one
discrete model, a line fixed in code and machines that decide for themselves, it
refactors. And it adds what Volume 1 could not do: a physical mode, mechanisms and
vehicles, and a signal layer through which a recording, a device or a PLC takes part.

Few APIs here are new. What the chapter teaches is how a working application evolves:
in which order, behind which seams, and how you prove with statistics that the
refactored model still computes what the old one did.

**In this chapter you will learn:**
- how to replace the hand-built parts of a working application, one piece at a time
- which twelve structural changes physics, saving and external control demanded
- how one twin runs as a queueing model or an Avian simulation, each checking the other
- how separating the plant from its control opens the twin to recordings and devices
- how the `twin2-*` crates divide the work, so a missing crate removes only one piece
- how to compare two versions of a stochastic model that no longer match run for run

## Where version 1 left off

Volume 1's twin is three crates. `twin-core` is the model, about 1,350 lines with its
tests, running under `MinimalPlugins`. `twin-viz` draws it: 3D view, picking, a
hand-built inspector and a KPI dashboard in Feathers and BSN. `twin-app` holds
`twin-app`, with a window, and `twin-headless`, for batch runs and a BRP server.

The model is time-stepped: one tick is 0.5 s of simulated time, a chain of system sets
in `FixedUpdate`. Stations have log-normal cycle times and exponential failures, each
drawing from its own `ChaCha8Rng`, seeded by hand. Conveyors are FIFO queues with a
capacity and a transit time. Parts have no position in the model: `twin-viz` places
them along a belt from the time they got on. The line is built in code, by
`LineConfig`'s default (the `demo_line` region), and spawned at startup. Volume 1,
Chapter 27 includes 40 anchored regions of this code, which is why version 2 lives in
crates of its own and Volume 1's never change (decision 7).

## What version 2 replaces

The first kind of change applies Volume 1's organizing idea to a whole application,
in the places this volume covers: where Volume 1 built it by hand, version 2 uses the
crate. Each row is one chapter's piece, shown here only where it plugs in. If its
crate misses the cutoff, Volume 1's version or the fallback of plan Section 10 stays
in its place.

| Volume 1's twin | Version 2 | Chapter | Crate status |
|---|---|---|---|
| A `ChaCha8Rng` per station, seeded by hand | `bevy_rand` streams, seeded from the configuration | 2 | released |
| The line built in code | TOML assets (decision 26), hot reloaded; loading states with `bevy_asset_loader` | 1 | released |
| Batch runs that print a report | a terminal dashboard with `bevy_ratatui` | 15 | released |
| Mesh picking on station boxes | Avian collider picking | 10 | released (Avian 0.8, 20 October) |
| Conveyors as FIFO queues | kept as the discrete mode, next to a physical one | 7, 8 | released (Avian 0.8, 20 October) |

The interface is the exception. Version 2 keeps Volume 1's: the Feathers and BSN
panels with the hand-built inspector and the KPI dashboard, the built-in
`PanOrbitCamera` with its mouse mapping, and keys read directly. It adds a signal
panel (Chapter 6) and picks stations by their colliders (Chapter 10). Volume 3
replaces the hand-built interface with crates, starting from this twin.

## Twelve refactorings

The second kind of change is harder. Volume 1's structure is right for one discrete
model, a line fixed in code and machines that decide for themselves, and each
extension cuts the model somewhere new: physics must own the motion of parts, saving
needs entity references that survive leaving the world, an external controller needs
the decisions taken out of the machines. Version 2 makes twelve changes, each demanded
by a chapter, grouped here by what they serve. Several of them also prepare the
ground for Volume 3, whose tools rely on them unchanged.

Plan:
- **For physics.**
  - **2. A transport seam.** `transfer_parts` also decides when a part has crossed a
    conveyor (`Conveyor::pop_arrived`). Stations now take parts from the arrival end,
    and a transport decides when they get there: the FIFO is the discrete transport,
    Avian the physical one (Chapters 7, 8).
  - **3. Layout in the model.** `station_position` and `STATION_SPACING` move from
    `twin-viz` into the configuration, one layout for the 3D view and physics
    (Chapters 1, 8). Volume 3's station models and schematic read the same layout
    (Volume 3, Chapters 7 to 9).
  - **4. Part positions from the transport.** Avian moves the parts in the physical
    mode; in the discrete mode, positions are still computed from each conveyor's load
    and the clock, now next to the layout instead of in the view, so headless runs and
    BRP clients can read them without the 3D scene. Volume 3's replication clients
    compute them the same way (decision 20).
- **For configuration, saving and front ends.**
  - **1. Model and simulation split.** A model plugin (types, reflection,
    relationships, messages) and a simulation plugin (the tick), because scenario
    loading, the physics plugin and BRP clients need only the first (Chapters 3, 7).
    Volume 3's inspector and replication clients rely on the same split (Volume 3,
    Chapters 1 and 14).
  - **5. Entity references that survive.** `WorkSlot::part` and `Carried::part` get
    entity mapping; relationships are mapped by Bevy already (Chapter 3). Volume 3's
    replication relies on the same mapping (Volume 3, Chapter 14).
  - **6. A configuration that changes at run time.** The line is rebuilt when its asset
    changes or a scenario loads (Chapters 1, 3).
  - **7. The view split into plugins.** The 3D scene apart from the panels, and both
    apart from the model, so a loaded scenario can unload and rebuild the view
    (Chapter 3), the signal panel joins without touching the scene (Chapter 6), and
    collider picking replaces mesh picking in the scene alone (Chapter 10). Volume 3's
    workbench and schematic rely on the split (Volume 3, Chapters 2, 8 and 9). Done
    on 22 October: `TwinVizPlugins`, a plugin group of the scene, the station boxes
    (children of the stations, so that models can take their place), the camera, the
    selection, the Feathers panels and the keys, each of which an application can
    leave out.
  - **10. Line-wide state on the line entity.** KPIs, alarms, speed and run state leave
    resources and the state machine, so a saved scenario, the terminal dashboard and
    BRP clients find the line's whole state in one place (Chapters 3, 15). `SimState`
    stays and follows the run state, so Volume 1's run conditions keep working
    (decision 31). Volume 3's
    replication, which sees only entities, relies on it (Volume 3, Chapter 14;
    decision 20). Done on 22 October: `LineKpis`, `KpiHistory`, `AlarmLog`,
    `PartSerials` and `SimSpeed` are components that `ProductionLine` requires, so a
    rebuilt line starts fresh without resets; the scenario format 2 saves them on the
    line, and its migration moves a format 1 file's resources there; the speed is not
    saved, and a rebuilt or loaded line keeps the old one (`TwinCorePlugin::speed` sets
    the first).
  - **11. Saveable random state.** Generators that reflect, so scenarios restore them
    (Chapters 2, 3).
  - **12. A loading state.** The application starts by loading its configuration, not
    by running (Chapter 1): an application state with `SimState` as its sub-state,
    per process, neither saved nor replicated (decision 31).
- **For external control:** 8 and 9, in "A signal layer".
- A figure of version 2's plugins, like Volume 1's architecture figure, seams marked.

## Two modes: discrete and physical

| | Discrete (Volume 1's model) | Physical (Avian) |
|---|---|---|
| Conveyor | FIFO with a capacity and a transit time | a belt carrying parts as rigid bodies |
| A part arrives | when `transit_s` has elapsed | when it enters a sensor at the end of the belt |
| Step | 0.5 s | 64 Hz, Bevy's default (decision 18), with substeps |
| Speed | an eight-hour shift in 0.5 to 1 s, headless | real time or a few times faster |
| Good for | what-if batch runs, KPIs, optimization | mechanisms, collisions, jams, visual fidelity |

Physics does not replace the queueing model; it runs next to it, and the two are worth
more together. The discrete mode answers capacity questions in seconds; the physical
mode shows what a queue cannot, such as two parts that touch and jam or a gripper that
misses. After refactoring 2, the transport is the only difference: stations, failures,
KPIs and signals are the same code in both modes, chosen at startup.

The modes also check each other. Transit times measured in the physical mode calibrate
the discrete mode's `conveyor_transit_s`, KPIs from both must agree within known
bounds, and the Little's law test from Volume 1, Chapter 27 applies to both.

Plan:
- The clock: the twin owns `Time<Fixed>`, whose step becomes the physics step; check
  the tick's logic at small steps. Cap `SimSpeed` in the physical mode.
- Executors: Volume 1 runs `FixedUpdate` single-threaded; Avian's `parallel` feature
  uses threads in its own schedule. Measure both modes.
- Determinism: physical runs repeat on one machine with a fixed step, across platforms
  only with `enhanced-determinism` (Chapter 11).

## A signal layer

The third kind of change connects the twin to the plant. In Volume 1, a station's
systems both model the machine and decide what it does, which is wrong as soon as a
real controller should decide. Version 2 separates the *plant* (stations, belts,
sensors, actuators) from the *control logic* that reads sensors and writes actuator
commands (refactoring 8). Volume 1's rules become one controller; a script
(Chapter 4), a soft PLC or an ESP32 over a protocol (Chapters 13 and 19) are others.

Between the plant and the outside sits Chapter 6's signal layer (refactoring 9).
Both modes produce readings and consume commands, and a recording (Chapter 17) or a
device (Chapters 13, 14 and 16) can replace the model as their source. The twin
becomes four independent choices made at startup:

| Choice | Options | Chapters |
|---|---|---|
| Plant model | discrete or physical | 7, 8 |
| Signal source | simulation, replay or device, per signal | 6, 13, 14, 16, 17 |
| Control | built-in rules, a script, an external controller | 4, 13, 19 |
| Front end | window, headless batch, BRP server, edge service | 15, 16 |

Plan:
- The classic uses as combinations (plan Section 8.5): shadow mode with ESP32 nodes on
  a real station (Chapter 14); virtual commissioning with OpenPLC Runtime 4 against the
  twin's Modbus server, and hardware in the loop with an ESP32 running the robot cell's
  firmware (Chapter 19).

## New capabilities

Plan (each shown running in the assembled twin, with a pointer to its chapter):
- Mechanisms: a robot cell feeding a short packing line (Chapter 9); light curtains,
  distance sensors and jam detection (Chapter 10); vehicles carrying finished parts to
  a warehouse (Chapter 12).
- The plant: signals recorded in MCAP (Chapter 17); OPC UA, Modbus and MQTT
  (Chapter 13); ESP32 nodes (Chapter 14); a Raspberry Pi gateway with the headless
  core (Chapter 16); virtual commissioning and hardware in the loop (Chapter 19).
- Scenarios and front ends: the line from TOML assets with a loading state
  (Chapter 1); saved scenarios (Chapter 3), with physics state (Chapter 11); scripted dispatch and
  maintenance rules (Chapter 4); the signal panel (Chapter 6) and collider picking
  (Chapter 10) in Volume 1's interface; the terminal dashboard for headless runs
  (Chapter 15).

## Crates and process

| Crate | Contents | Built in chapters |
|---|---|---|
| `twin2-core` | the refactored model, the discrete transport, the plant's decisions, the twin's signals | 1–4, 6, and this one |
| `twin2-control` | the built-in rules, the scripting host, routing to external controllers | 4, 19 |
| `twin2-scenarios` | TOML and CSV configuration assets (decision 26), loading state, saving | 1, 3 |
| `twin2-signals` | the signal layer: sensors, actuators, quality, tag map, sources | 6 |
| `twin2-io` | the tokio runtime, the driver shape, link state | 5 |
| `twin2-protocols` | MQTT, OPC UA and Modbus clients and servers; the ESP32 node driver; a controller in the loop | 13, 14, 19 |
| `twin2-recording` | MCAP recording and replay | 17 |
| `twin2-physics` | Avian transport, sensors, robot cell with packing line, vehicles | 7 to 12 |
| `twin2-messages` | `no_std` message types shared with the firmware | 14 |
| `twin2-node` | the station node's ESP32 firmware, in its own workspace (`code/firmware/`) | 14 |
| `twin2-cell` | the ESP32 firmware that controls the robot cell, with `twin2-cell-logic` (`code/firmware/`) | 19 |
| `twin2-viz` | the 3D scene and panels of Volume 1's twin (Feathers, BSN), plus a signal panel and collider picking | 6, 10 |
| `twin2-app` | the binaries; a terminal dashboard for headless runs; BRP; protocol, node, recording and shadow options | 13–17, and this one |
| `twin2-edge` | the slim headless twin for a Raspberry Pi | 16 |

Volume 3 adds `twin2-workbench`, `twin2-schematic`, `twin2-net`, `twin2-viz-extras`
and `twin2-studio` beside them (decision 30); no crate of this volume depends on
them.

Plan:
- No `twin2-*` crate depends on Volume 1's. The copy starts from a tag of Volume 1's
  twin (`volume-1-twin`, plan Section 12), so the text can cite the code it diverges
  from.
- `twin2-core` comes first; most chapters build their piece on it. The code lives in
  its own Cargo workspace, `volume-2/code/` (decision 9), so Volume 1's build stays as
  it is.

## Version 2 against version 1

Refactoring a simulation model is risky in a particular way: the code compiles, the
views look right, and the model computes something slightly different. Volume 1's
tests are the first defense, and they become the first tests of `twin2-core`: the
eight integration tests of `twin-core/tests/line.rs` (determinism, conservation of
parts, Little's law, the bottleneck, pause, observers, fast-forward, hourly history)
and the unit tests of distributions and KPIs.

They are not enough. With `bevy_rand` the random streams change, so the same seed
gives a different, equally valid, sample path: version 2 cannot match Volume 1 run for
run. What must still match is the distribution of outcomes. Run both twins over many
seeds and compare throughput and lead times statistically; a difference beyond the
noise means a refactoring changed the model, not just its random numbers.

Plan:
- Volume 1's `twin-headless` already takes `--seed`, `--hours`, `--warmup-hours` and
  `--csv`; version 2 reads its files and needs no dependency on Volume 1's crates.
- Independent replications, warm-up, confidence intervals, a two-sample test, and how
  many seeds are enough; then the same comparison between the two modes.

## The example

Plan (binary names and flags to settle):
- `twin2-app` (window): Volume 1's interface with the 3D view, the KPI dashboard, the
  hand-built inspector and the signal panel; `--mode discrete` or `physical`, and a
  line asset.
- `twin2-headless`: batch runs over many seeds with the terminal dashboard
  (Chapter 15); BRP on localhost (Volume 1, Chapter 17); the protocol servers when an
  external controller drives the line (Chapters 13, 19).
- `twin2-compare` (headless): the statistical comparison with Volume 1.
- A walkthrough: a simulated month in the discrete mode, calibration, a restart in the
  physical mode to watch a jam at the mill's infeed, a saved scenario, and control
  handed to OpenPLC.

## What the capstone leaves out

Plan:
- Chapter 18 (Zenoh and Copper) adds no piece; the robot cell is built from Avian
  joints.
- Switching modes at run time; real-time control and safety, which stay in the
  controllers (Chapter 6).
- Production hardening: authentication, over-the-air updates and TLS on the ESP32
  (decision 17). Agent behaviors (open decision 10); XR belongs to Volume 3.
- The workbench, the schematic, several operators and the other engineering tools:
  Volume 3 (next section).
- Any change to Volume 1's code, and any attempt to match it run for run.

## When not to build the whole twin

Plan:
- Most questions need one piece: a capacity study needs `twin2-core` in the discrete
  mode; an operator panel needs the signal layer and a protocol, not physics.
- Physics only where geometry decides the answer (jams, reach, collisions).
- Every crate moves with each Bevy release (plan Section 10): twelve crates and the
  firmware's are a real cost.

## What Volume 3 adds

Plan:
- Volume 3 depends on a tagged release of this twin (decision 30) and
  adds the engineering tools; its capstone assembles them (Volume 3, Chapter 15).
- Where Volume 1's interface was built by hand, the crates: `twin2-workbench`, a
  docked egui workbench with the inspector, trends, tables, file dialogs,
  localization and input actions (Volume 3, Chapters 1, 2 and 5); touch input for the
  built-in camera (decision 23; Volume 3, Chapter 4).
- New views: the 2D schematic in `twin2-schematic`, from the layout of refactoring 3
  (Volume 3, Chapters 8 and 9); station models from CAD files with colliders, and
  outlines (Volume 3, Chapters 7 and 10).
- Several operators in `twin2-net`, on refactorings 1, 5 and 10 (Volume 3,
  Chapter 14); console commands and BRP tooling in `twin2-studio`
  (Volume 3, Chapter 6).
- A realistic view beside the engineering one, with the hall's sun and luminaires and
  path-traced stills (Volume 3, Chapter 13).
- Optional: a node-graph editor for the simulated sensor chain or the dispatch rules
  (Volume 3, Chapter 3); a site map, flows as particles, a scanned hall (Volume 3,
  Chapters 11 to 13).

> [!IMPORTANT]
> **Open questions.** Write this chapter last, after the cutoff (decision 8). Volume
> 1's twin is tagged `volume-1-twin`. Check the tick at small steps, the executors
> and the speed cap. Measure the discrete mode's speed on an idle machine and profile
> it: an eight-hour shift took about 0.8 s when the twin started from Volume 1's code
> and about 2 s (under load) once the signal layer and decision routing were in;
> Chapter 2 found single-threaded executors on all five fixed schedules about five
> times faster. Choose the statistical method and the "known bounds" between the
> modes. Risk: this chapter can grow into the volume's
> longest; it must assemble and refer, not teach again.
