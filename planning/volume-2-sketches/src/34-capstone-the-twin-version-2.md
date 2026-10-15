# Capstone: The Twin, Version 2

> [!NOTE]
> **Sketch, 15 October 2026.** Part VII, last chapter. Builds on Volume 1, Chapter 27
> (the twin and its code), and on every chapter of this volume except 3 and 31;
> Chapters 22 to 24 add only optional pieces. Crates: those of the volume, through the
> `twin2-*` crates. Bevy 0.20 status: piece by piece (table below); `twin2-core` can
> start now, the physical mode waits for Avian (promised for 17–18 October), and the
> inspector, outlines, the camera crate, mesh formats, lyon, Vello and a replication
> transport are not ready. Plan: Sections 9, 2.1 (decision 7), 7.2, 8.5 and 10.

Volume 1 ended with a twin of a five-step machining line: a simulation core with no
rendering, a 3D view with a hand-built inspector and dashboard, and a headless runner
that serves its world over BRP. It used almost nothing but Bevy, on purpose. This
chapter assembles its second version from the crates this volume taught, and from the
pieces most of its chapters have already built.

Version 2 is not a rewrite. It starts from a tagged copy of Volume 1's code, keeps
everything Volume 1, Chapter 27 explained, and changes three kinds of thing. Where
Volume 1 built something by hand, it uses the crate. Where the structure assumed one
discrete model, one window and one user, it refactors. And it adds what Volume 1
could not do: a physical mode, mechanisms and vehicles, a schematic view, and a signal
layer through which a recording, a device or a PLC takes part.

Few APIs here are new. What the chapter teaches is how a working application evolves:
in which order, behind which seams, and how you prove with statistics that the
refactored model still computes what the old one did.

**In this chapter you will learn:**
- how to replace the hand-built parts of a working application, one piece at a time
- which twelve structural changes physics, saving, replication and control demanded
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

The first kind of change is the volume's organizing idea applied to a whole
application: where Volume 1 built it by hand, version 2 uses the crate. Each row is one
chapter's piece, shown here only where it plugs in. If its crate misses the cutoff,
Volume 1's version or the fallback of plan Section 10 stays in its place.

| Volume 1's twin | Version 2 | Chapter | On 15 October |
|---|---|---|---|
| A `ChaCha8Rng` per station, seeded by hand | `bevy_rand` streams, seeded from the configuration | 11 | released |
| The line built in code | TOML assets (decision 26), hot reloaded; loading states with `bevy_asset_loader` | 7 | released |
| A hand-built inspector (Feathers) | `bevy-inspector-egui` | 1 | not ready; else Volume 1's inspector |
| KPI dashboard and alarm list (Feathers, BSN) | a docked egui workbench: `egui_plot` trends, `egui_table` lists | 2 | released |
| Mouse-only input for the built-in `PanOrbitCamera` | touch input for the built-in camera (decision 23) | 4 | built into Bevy 0.20 |
| Hard-coded keys (Space pauses) | input actions | 5 | crate open (decision 5) |
| A BRP server with a custom method | plus `bevy_brp_extras`, `bevy_brp_mcp`, `bevy_console` | 6 | released |
| Batch runs that print a report | a terminal dashboard with `bevy_ratatui` | 25 | released |
| Mesh picking on station boxes | Avian collider picking, `bevy_mod_outline` outlines | 16, 21 | Avian promised; outlines not ready |
| Boxes as stations | OBJ or STL models, with colliders | 10 | not ready; else custom loaders |
| Conveyors as FIFO queues | kept as the discrete mode, next to a physical one | 13, 14 | Avian promised for 17–18 October |

## Twelve refactorings

The second kind of change is harder. Volume 1's structure is right for one discrete
model, one window and one user, and each extension cuts the model somewhere new:
physics must own the motion of parts, saving and replication need entity references
that survive leaving the world, an external controller needs the decisions taken out
of the machines. Version 2 makes twelve changes, each demanded by a chapter, grouped
here by what they serve.

Plan:
- **For physics.**
  - **2. A transport seam.** `transfer_parts` also decides when a part has crossed a
    conveyor (`Conveyor::pop_arrived`). Stations now take parts from the arrival end,
    and a transport decides when they get there: the FIFO is the discrete transport,
    Avian the physical one (Chapters 13, 14).
  - **3. Layout in the model.** `station_position` and `STATION_SPACING` move from
    `twin-viz` into the configuration, one layout for the 3D view, the schematic and
    physics (Chapters 7, 14, 19, 20).
  - **4. Part positions from the transport.** Avian moves the parts in the physical
    mode; in the discrete mode, positions are still computed from each conveyor's load
    and the clock, now next to the layout instead of in the view, so replication
    clients compute them too (decision 20).
- **For saving, replication and tools.**
  - **1. Model and simulation split.** A model plugin (types, reflection,
    relationships, messages) and a simulation plugin (the tick), because the inspector,
    scenario loading and replication clients need only the first (Chapters 1, 8, 33).
  - **5. Entity references that survive.** `WorkSlot::part` and `Carried::part` get
    entity mapping; relationships are mapped by Bevy already (Chapters 8, 33).
  - **6. A configuration that changes at run time.** The line is rebuilt when its asset
    changes or a scenario loads (Chapters 7, 8).
  - **7. The view split into plugins.** The 3D scene apart from the UI, for the
    workbench, the schematic and remote clients (Chapters 2, 19, 20, 33).
  - **10. Line-wide state on the line entity.** KPIs, alarms, speed and run state leave
    resources and the state machine, because replication sees only entities
    (Chapter 33, decision 20).
  - **11. Saveable random state.** Generators that reflect, so scenarios restore them
    (Chapters 8, 11).
  - **12. A loading state.** The application starts by loading its configuration, not
    by running (Chapter 7).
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
  only with `enhanced-determinism` (Chapter 17).

## A signal layer

The third kind of change connects the twin to the plant. In Volume 1, a station's
systems both model the machine and decide what it does, which is wrong as soon as a
real controller should decide. Version 2 separates the *plant* (stations, belts,
sensors, actuators) from the *control logic* that reads sensors and writes actuator
commands (refactoring 8). Volume 1's rules become one controller; a script
(Chapter 12), a soft PLC or an ESP32 over a protocol (Chapters 27 and 32) are others.

Between the plant and the outside sits Chapter 26's signal layer (refactoring 9).
Both modes produce readings and consume commands, and a recording (Chapter 30) or a
device (Chapters 27 to 29) can replace the model as their source. The twin becomes
four independent choices made at startup:

| Choice | Options | Chapters |
|---|---|---|
| Plant model | discrete or physical | 13, 14 |
| Signal source | simulation, replay or device, per signal | 26 to 30 |
| Control | built-in rules, a script, an external controller | 12, 27, 32 |
| Front end | window, headless batch, server, client | 2, 25, 33 |

Plan:
- The classic uses as combinations (plan Section 8.5): shadow mode with ESP32 nodes on
  a real station (Chapter 28); virtual commissioning with OpenPLC against the twin's
  Modbus and OPC UA servers, and hardware in the loop with an ESP32 running its real
  firmware (Chapter 32).

## New capabilities

Plan (each shown running in the assembled twin, with a pointer to its chapter):
- Mechanisms: a robot cell feeding a short packing line (Chapter 15); light curtains, distance
  sensors and jam detection (Chapter 16); vehicles carrying finished parts to a
  warehouse (Chapter 18).
- The plant: signals recorded in MCAP (Chapter 30); OPC UA, Modbus and MQTT
  (Chapter 27); ESP32 nodes (Chapter 28); a Raspberry Pi gateway with the headless
  core (Chapter 29); virtual commissioning and hardware in the loop (Chapter 32).
- Tools: saved scenarios with physics state (Chapter 8); the schematic view (Chapters
  19, 20); scripted dispatch and maintenance rules (Chapter 12); several operators
  (Chapter 33). Optional, if their crates are ready: Chapters 22 to 24 (a site map,
  flows as particles, a scanned hall).

## Crates and process

| Crate | Contents | Built in chapters |
|---|---|---|
| `twin2-core` | the refactored model, the discrete transport | 11, and this one |
| `twin2-control` | the built-in controller, the scripting host | 12, 32 |
| `twin2-physics` | Avian transport, sensors, robot cell, vehicles | 13 to 18 |
| `twin2-viz` | the 3D scene | 4, 10, 16, 21 |
| `twin2-schematic` | the 2D schematic with lyon and Vello | 19, 20 |
| `twin2-workbench` | the egui UI | 1, 2, 5 |
| `twin2-scenarios` | configuration assets, saving | 7, 8 |
| `twin2-net` | replication | 33 |
| `twin2-signals` | the signal layer, sources, recording | 26, 30 |
| `twin2-io` | MQTT, OPC UA, Modbus, serial | 9, 27 |
| `twin2-messages` | `no_std` message types shared with the firmware | 28 |
| `twin2-app` | the binaries | 6, 25 |
| `twin2-node` | the ESP32 firmware, in its own workspace | 28, 32 |

Plan:
- No `twin2-*` crate depends on Volume 1's. The copy starts from a tag of Volume 1's
  twin (to create, plan Section 12), so the text can cite the code it diverges from.
- `twin2-core` comes first; most chapters build their piece on it. The code lives in
  its own Cargo workspace (decision 9), so Volume 1's build stays as published.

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
- `twin2-app` (window): the workbench with 3D view, schematic, trends, tables and
  inspector; `--mode discrete` or `physical`, a line asset, and `--connect` to join a
  server (Chapter 33).
- `twin2-headless`: batch runs over many seeds with the terminal dashboard
  (Chapter 25); `--serve` for operators (Chapter 33); BRP on localhost (Chapter 6);
  the protocol servers when an external controller drives the line (Chapters 27, 32).
- `twin2-compare` (headless): the statistical comparison with Volume 1.
- A walkthrough: a simulated month in the discrete mode, calibration, a restart in the
  physical mode to watch a jam at the mill's infeed, a saved scenario, a second client
  as viewer, and control handed to OpenPLC.

## What the capstone leaves out

Plan:
- Chapter 31 (Zenoh and Copper) adds no piece, and Chapter 3's editor is optional
  (decision 27); the robot cell is built from Avian joints.
- Switching modes at run time; real-time control and safety, which stay in the
  controllers (Chapter 26); client-side prediction (Chapter 33).
- Production hardening: authentication beyond Chapter 33, over-the-air updates and TLS
  on the ESP32 (decision 17). XR and agent behaviors (open decision 10).
- Any change to Volume 1's code, and any attempt to match it run for run.

## When not to build the whole twin

Plan:
- Most questions need one piece: a capacity study needs `twin2-core` in the discrete
  mode; an operator panel needs the signal layer and a protocol, not physics.
- Physics only where geometry decides the answer (jams, reach, collisions).
- Every crate moves with each Bevy release (plan Section 10): a dozen is a real cost.

> [!IMPORTANT]
> **Open questions.** Write this chapter last, after the cutoff (decision 8). Choose
> the repository (the open part of decision 9) and tag Volume 1's twin before
> `twin2-core` starts. Check the tick at
> small steps, the executors and the speed cap; choose the statistical method and the
> "known bounds" between the modes. Risk: this chapter can grow into the book's
> longest; it must assemble and refer, not teach again.
