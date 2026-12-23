# Bevy Beyond Games, Volume 1: Foundations — Outline

**Full title:** *Bevy Beyond Games — Building Simulations, Visualizations and Tools
with Rust's Data-Driven Engine*, Volume 1: *Foundations*. The course has three
volumes; this outline covers the first. Volume 2 (*Simulation, Physics and Devices*)
and Volume 3 (*Engineering Tools and Visualization*) are planned in
`planning/volumes-2-3-plan.md`. Both are being written in their `book/src/`
(`volume-2/book/src/`, `volume-3/book/src/`), where their unwritten chapters are
sketches.

**Reader:** an experienced programmer who knows Rust reasonably well but has only a
very limited understanding of Bevy and of ECS. They are *not* interested in games;
they want to use Bevy for simulation, scientific/data visualization, digital twins,
robotics-style visualization, interactive tools/editors and headless processing.
They want to really *understand* Bevy (the "why"), not just copy code.

**Bevy version:** 0.20.1 (0.20 released 2026-10-08, 0.20.1 on 2026-10-28) for the first edition of all three
volumes. Rust edition 2024, MSRV 1.100 (since 2026-12-23; 1.99.1 from 2026-11-12, 1.97.1 before).

**Running domain.** Many examples share a light-weight theme: a small *production
line* (machines/stations, conveyors, parts flowing through, sensors, alarms, KPIs),
culminating in the Chapter 27 digital twin. Other chapters use scientific examples
(epidemics, heat diffusion, particles, signal plots, vector fields, graphs).
Never use game examples (players, enemies, health, damage, levels, score...).

Chapter numbers below are final — refer to other chapters as "Chapter N", and to
the other volumes as "Volume 2, Chapter N".

---

## Front matter

- **Preface** (`00-preface.md`) — who the course is for, why Bevy outside games,
  how the course is organised, conventions, how to run the code.

## Part I — Thinking in Bevy

### Chapter 1 · Bevy beyond games (`01-bevy-beyond-games.md`)
What Bevy is (a data-driven engine *and* application framework); typical non-game
uses and when *not* to use Bevy; the mental model World + Systems + Schedules + App +
Plugins (+ optional render world); ECS from first principles (relational-database
analogy, composition vs inheritance); map of the Bevy 0.20 crates; first headless
app; first windowed app; how the course examples are run.
Examples: `ch01_hello_headless`, `ch01_hello_window`.

### Chapter 2 · The World: entities, components and archetypes (`02-world-entities-components.md`)
World as an in-memory database; `Entity` (index + generation); deriving `Component`;
marker components, newtypes, `Name`; direct `World` API with no `App` at all
(`World::new`, `spawn`, `entity`/`entity_mut`, `get`, `insert`, `remove`, `despawn`,
`world.query::<...>()` / `QueryState`); tuples as bundles; **required components**
(`#[require(...)]`); storage (table vs sparse set) and **archetypes** (with a diagram)
and why moving between archetypes costs; immutable components; `Disabled` entities
(brief); a first look at resources on the World (details in Ch. 5).
Examples: `ch02_world_inventory` (production-line inventory built with the raw World
API), `ch02_archetypes` (observe archetypes appear as components are added/removed).

### Chapter 3 · Systems and queries (`03-systems-and-queries.md`)
Systems are plain functions; system parameters and how Bevy injects them; `Query<D, F>`
(read/write access, `Option<&T>`, `Has<T>`, `Entity`, tuples); filters `With`,
`Without`, `Or` (+ preview of `Added`/`Changed`); `Single`, `query.single()` returning
`Result`; `get`/`get_mut`/`get_many`; `iter_combinations`; running systems *without* an
App (`Schedule`, `schedule.run(&mut world)`, `world.run_system_once`); the borrow rules
behind conflicting queries (`Without` filters, `ParamSet`); systems returning `Result`
(brief; deep in Ch. 14). Preview of `par_iter` (deep in Ch. 12).
Example: `ch03_fleet_telemetry` (machines/vehicles with position, speed, battery;
integration step, low-battery detection, pairwise proximity warnings), driven by a
`Schedule` in a plain `for` loop.

### Chapter 4 · The App: plugins, schedules and the main loop (`04-app-plugins-schedules.md`)
`App` as composition root; runners; `MinimalPlugins` vs `DefaultPlugins` (what's in
them); `ScheduleRunnerPlugin` (`run_loop`, `run_once`); `AppExit` and exit codes;
stepping an app manually with `app.update()` (embedding Bevy in another loop);
the main schedule sequence (`PreStartup`…`Last`, `FixedMain`) with a diagram; custom
schedules (`ScheduleLabel`, `world.run_schedule`); the `Plugin` trait, configurable
plugins, `PluginGroup`, `DefaultPlugins.set(...)`/`.disable::<...>()`, organising an
application as plugins; logging basics (`info!`, `LogPlugin`, `RUST_LOG`); sub-apps
(conceptual: the render world is one).
Examples: `ch04_plugin_architecture` (headless production line split into plugins,
exits after N ticks), `ch04_manual_stepping` (drive `app.update()` from your own
loop, run a custom "Report" schedule on demand).

### Chapter 5 · Resources, commands and change detection (`05-resources-commands-change-detection.md`)
Resources (`Resource`, `init_resource`, `insert_resource`, `FromWorld`, `Res`/`ResMut`,
`Option<Res<_>>`); resources are stored as components on singleton entities since
0.19 (what that implies); `Commands` and why they are deferred; when they apply (sync
points / `ApplyDeferred`); `EntityCommands`, `spawn_batch`, custom commands, delayed
commands (`commands.delayed()`), bulk despawn; exclusive systems (`&mut World`) and
their cost; change detection (ticks, `Changed`/`Added`, `Ref<T>`, `is_changed`,
`set_if_neq`, `bypass_change_detection`, `RemovedComponents`), and pitfalls (a
`ResMut` deref marks the resource changed — compare with a `Local<T>` instead);
`Local<T>`.
Example: `ch05_warehouse` (stock levels, orders spawned by commands, delayed
deliveries, report only when stock changes, removal detection). Headless.

### Chapter 6 · Ordering, system sets and run conditions (`06-ordering-sets-run-conditions.md`)
How the multithreaded scheduler decides what runs in parallel; ambiguities and why
they matter for simulations; `before`/`after`/`chain`, `chain_weak` (0.20);
`SystemSet` + `configure_sets`; sync points; run conditions (`run_if`, built-ins such
as `resource_exists`, `resource_changed`, `on_timer`, `any_with_component`, combinators
`not`/`and`/`or`); ambiguity detection (`ScheduleBuildSettings`), schedule
randomization with `shuffle_seed` (0.20, `debug` feature), single-threaded executor
for strict determinism; one-shot systems (`register_system`, `run_system`, `SystemId`);
system piping.
Example: `ch06_data_pipeline` (ingest → validate → aggregate → report as ordered sets,
periodic report via run condition, a one-shot "recalibrate" system). Headless.

### Chapter 7 · Messages, events and observers (`07-messages-events-observers.md`)
Two communication models: **messages** (buffered/pull: `Message`, `add_message`,
`MessageWriter`, `MessageReader`, `MessageMutator`, lifetime and ordering) and
**events + observers** (push: `Event`, `EntityEvent`, `commands.trigger`,
`add_observer`, entity `.observe(...)`, observers are entities, propagation,
observer run conditions); component lifecycle events (`Add`, `Insert`, `Discard`,
`Remove`, `Despawn` — note 0.20 syntax `On<Add<T>>`); component hooks vs observers;
how to choose between them.
Example: `ch07_alarm_system` (sensor readings as messages; threshold checker raises
`AlarmRaised` entity events on the machine; observers propagate to the line; a
lifecycle observer keeps an index of active alarms). Headless.

### Chapter 8 · Relationships, hierarchies and hooks (`08-relationships-hierarchies.md`)
`ChildOf`/`Children`, `children!`, `with_children`, related spawning, despawn cascades,
traversal (iterating children, ancestors, descendants); custom relationships
(`#[relationship]`/`#[relationship_target]`, `linked_spawn`, self-referential option);
modelling graphs (many-to-many with edge entities); component hooks for invariants.
Example: `ch08_power_grid` (substations → feeders → consumers with a custom
relationship; failure propagation by traversal; tree printout). Headless.

### Chapter 9 · Time, timers and the fixed timestep (`09-time-and-fixed-timestep.md`)
`Time<Real>`, `Time<Virtual>` (pause, speed), `Time<Fixed>`, `FixedUpdate`, the
generic `Time` in each context; `Timer`, `Stopwatch`, `on_timer`; numerical
integration with a fixed step and decoupling simulation rate from frame rate;
running faster than real time (`TimeUpdateStrategy::ManualDuration`,
`ScheduleRunnerPlugin::run_loop(Duration::ZERO)`).
Example: `ch09_oven_controller` (thermal model + PI controller in `FixedUpdate`,
simulate 24 h in seconds, hourly log). Optional small windowed example showing
pause/speed controls.

### Chapter 10 · States: modeling application modes (`10-states.md`)
`States`, `init_state`, `State<S>`, `NextState<S>` (`set`, `set_if_different` —
renamed in 0.20), `OnEnter`/`OnExit`/`OnTransition`, `in_state`, `SubStates`,
`ComputedStates`, `DespawnOnExit`/`DespawnOnEnter`, states in headless apps
(`StatesPlugin` with `MinimalPlugins`).
Example: `ch10_instrument_modes` (Idle → Calibrating → Acquiring ↔ Paused → Report;
sub-state for acquisition mode; computed "busy" state; scripted so it exits). Headless.

## Part II — Headless and data-centric applications

### Chapter 11 · Headless simulations and batch experiments (`11-headless-simulation.md`)
Designing a simulation as plugins (model, dynamics, metrics, output); deterministic
seeded randomness and its pitfalls under parallelism; running many experiments (an
`App` per run, extracting results from the `World`, parameter sweeps, threads);
exporting CSV.
Examples: `ch11_epidemic` (agent-based SIR model on a grid, CSV output),
`ch11_parameter_sweep` (sweep infection probability × seeds, summary table).

### Chapter 12 · Performance: data-oriented design and parallelism (`12-performance-parallelism.md`)
Memory layout (archetype tables = struct-of-arrays), cache effects; table vs sparse
set; avoiding archetype churn; `spawn_batch`; `par_iter_mut` and batching;
`ComputeTaskPool::scope`; `contiguous_iter` (0.19); `#[component(summary_tick)]`
(0.20); measuring (timings, custom diagnostics, tracing/`trace_chrome`); dev vs
release builds.
Examples: `ch12_particles_benchmark` (≥100k particles: serial vs parallel vs
contiguous; timing table), `ch12_spatial_hash` (neighbour search: naive vs grid).

### Chapter 13 · Async tasks and the outside world (`13-async-and-io.md`)
Task pools (`ComputeTaskPool`, `AsyncComputeTaskPool`, `IoTaskPool`), `Task<T>` as a
component, polling, command queues from tasks, cancellation by drop; bridging
external threads (network, serial ports, SDKs) with channels; turning external input
into messages; graceful shutdown.
Examples: `ch13_async_jobs` (heavy statistics jobs off the main loop),
`ch13_tcp_telemetry` (TCP server thread + simulated sensor clients → channel →
messages → aggregates; exits after N readings).

### Chapter 14 · Errors, testing and debugging (`14-errors-testing-debugging.md`)
Systems returning `Result`, `BevyError`, `.context()` (0.20), error handlers and
the fallback handler, panics converted to errors (0.20), fallible system params;
unit tests with `World` + `run_system_once`; app-level tests with `MinimalPlugins`
and `app.update()`; testing messages/observers/time (`TimeUpdateStrategy`);
property-style tests with schedule randomization; logging/tracing, the `debug`
feature, diagnostics plugins and custom diagnostics, `DiagnosticsOverlay`.
Code: crate `code/crates/sim-testing` (library + unit and integration tests, run
with `cargo test -p sim-testing`), example `ch14_error_handling`.

### Chapter 15 · Reflection, serialization and BSN scenes (`15-reflection-serialization-bsn.md`)
`bevy_reflect` (derive, `#[reflect(...)]`, type registry, auto registration, field
access by path, `PartialReflect` vs `Reflect`, (de)serializing to RON); world
serialization (`bevy_world_serialization`, previously "scenes": snapshots of the
World to RON and back); **BSN** (`bsn!`, `bsn_list!`, `Scene`/`SceneList`,
spawning, patch composition, `#Name` references, `Children [ ... -- ... ]`,
templates, `SceneComponent`, props, observers in BSN with `on(...)`, `Ready`).
Examples: `ch15_reflect_inspector`, `ch15_world_snapshot`, `ch15_bsn_plant_layout`.

### Chapter 16 · Assets: data files as first-class citizens (`16-assets-data-files.md`)
`Asset`, `Handle`, `Assets<T>`, `AssetServer`, load states, `AssetEvent`, paths and
sources, embedded assets; custom `AssetLoader`s for domain formats (CSV, RON);
hot reloading with `file_watcher`; reacting to modified assets; reflecting assets
(`#[reflect(Asset)]`, needed to serialize handles since 0.19); asset saving (brief);
assets in headless apps.
Examples: `ch16_csv_dataset` (CSV sensor log as a custom asset + statistics),
`ch16_hot_config` (RON config asset; the example edits the file itself to
demonstrate hot reload deterministically).

### Chapter 17 · The Bevy Remote Protocol (`17-remote-protocol.md`)
BRP: JSON-RPC 2.0 over HTTP (`RemotePlugin`, `RemoteHttpPlugin`), built-in methods,
registering custom methods, reflection requirements, security (localhost only);
use cases (monitoring, external dashboards, automation, integration tests, tooling).
Examples: `ch17_remote_server` (headless line exposing BRP + a custom method),
`ch17_remote_client` (Rust client using `ureq`); must be runnable unattended.

## Part III — Visualization and interactive tools

### Chapter 18 · Rendering fundamentals (`18-rendering-fundamentals.md`)
Main world → extraction → render world; coordinate system, `Transform`/
`GlobalTransform`, propagation, visibility; cameras (2D/3D, projections, viewports,
clear colour, several cameras); meshes from primitives, `Mesh3d`/`Mesh2d`,
`StandardMaterial`/`ColorMaterial`, lights; `Text2d` labels.
Examples: `ch18_bar_chart_3d` (dataset as a lit 3D bar chart with axes and labels),
`ch18_scatter_2d` (2D scatter/line chart).

### Chapter 19 · Gizmos: immediate-mode plots and instruments (`19-gizmos-plots.md`)
Gizmos API (lines, strips, arrows, circles, grids, axes, text gizmos), 2D/3D,
config groups, retained gizmos (`GizmoAsset`), performance.
Examples: `ch19_oscilloscope` (live multi-channel plot with ring buffers, auto-scaled
axes, labels), `ch19_vector_field` (3D vector field with arrows and a moving probe).

### Chapter 20 · Procedural meshes and scientific visualization (`20-procedural-meshes-sciviz.md`)
Building meshes from data (attributes, indices, topologies, normals, vertex colours,
`RenderAssetUsages`), updating meshes every frame, colormaps, wireframes, the
built-in **`PanOrbitCamera`** (0.20) and `InfiniteGrid`.
Examples: `ch20_heat_surface` (2D heat equation → animated colour-mapped surface),
`ch20_lorenz_attractor` (trajectory / point cloud).

### Chapter 21 · User interfaces with bevy_ui (`21-bevy-ui.md`)
UI nodes are entities; `Node` layout (flexbox, grid), units (`px`, `percent`, `vw`,
`em`/`rem` — 0.20), text and fonts (`FontSize`, `FontSource`), styling, scrolling,
`FixedNode`; building UI with BSN; headless widgets from `bevy_ui_widgets`
(`Button`, `Slider`, `Checkbox`, `TextInput`, `TabList`…), `Hovered`/`Pressed`
(the old `Interaction` is deprecated), `ValueChange` + observers; Feathers
(editor-style widgets); binding UI to ECS state.
Examples: `ch21_dashboard` (production-line dashboard: KPI cards, slider, checkbox,
buttons, tabs), `ch21_feathers_panel` (parameter panel driving a visualization).

### Chapter 22 · Picking and direct manipulation: a node editor (`22-picking-node-editor.md`)
`bevy_picking` (pointers, backends, hover map), flat pointer events (0.20:
`PointerClick`, `PointerDrag`, ...), entity observers and bubbling, `Pickable`,
mesh picking and `MeshRayCast`; selection model as components; drag, connect, delete.
Examples: `ch22_node_editor` (2D dataflow editor: drag nodes, connect ports with
edge entities, live evaluation), `ch22_pick_3d` (select 3D machines, show info).

### Chapter 23 · Immediate-mode UI with bevy_egui (`23-bevy-egui.md`)
egui vs bevy_ui; immediate-mode concepts; bevy_egui 0.43 for 0.20, `EguiPlugin`, `EguiContexts`, `EguiPrimaryContextPass`; panels, sliders,
tables, plots; ECS interaction and the change-detection pitfall.
Code: crate `code/crates/egui-tools`.

### Chapter 24 · Offscreen rendering, screenshots and image export (`24-offscreen-export.md`)
`Screenshot` + `save_to_disk`; render-to-texture; headless rendering without a
window and copying frames to the CPU; GPU readback; image sequences for reports
and videos.
Examples: `ch24_figure_export` (batch-render figures to PNG with no window),
`ch24_screenshot_hotkey`.

### Chapter 25 · Custom shaders and GPU compute (`25-shaders-gpu-compute.md`)
The GPU pipeline for non-graphics people; **WESL** (0.20) vs WGSL; `Material` /
`Material2d`, `AsBindGroup`, `ExtendedMaterial(2d)`; shader hot reload; compute
shaders in the render world (render graph replaced by systems in 0.19), storage
textures/buffers, readback.
Examples: `ch25_colormap_material` (scalar field → colormap material with uniforms),
`ch25_gpu_reaction_diffusion` (compute shader Gray–Scott simulation).

### Chapter 26 · Desktop applications (`26-desktop-applications.md`)
Window configuration, multiple windows, reactive low-power mode
(`WinitSettings::desktop_app()`), file drag-and-drop, clipboard, persistent settings
(`SettingsPlugin`), close confirmation, cursor icons.
Example: `ch26_csv_viewer` (drop a CSV to plot it; low-power mode; persisted
settings; second inspector window; auto-loads a sample file so it runs unattended).

## Part IV — Putting it all together

### Chapter 27 · Capstone: a production-line digital twin (`27-capstone-digital-twin.md`)
Architecture as a workspace: `twin-core` (pure simulation plugin, no rendering,
tests), `twin-viz` (3D visualization, picking, dashboard UI), `twin-app` (windowed
binary), `twin-headless` (fast-forward runs, CSV KPIs, BRP server). Ties together
plugins, states, fixed timestep, messages/observers, relationships, BSN, reflection,
UI.
Code: `code/crates/twin-core`, `code/crates/twin-viz`, `code/crates/twin-app`.

### Chapter 28 · Shipping: features, build times, WebAssembly and bevy_ecs alone (`28-shipping.md`)
Cargo features (`default-features = false`, profiles/collections); a slim headless
server build (compile time and binary size); `dynamic_linking`; release profiles;
WebAssembly builds; desktop packaging; using `bevy_ecs` on its own.
Code: `code/crates/slim-headless`, `code/crates/ecs-standalone`.

## Appendices
- **A** Setting up your environment (`A-setup.md`)
- **B** Bevy 0.20 cheat sheet (`B-cheat-sheet.md`)
- **C** Reading older Bevy code: migrating from 0.14–0.19 (`C-migration.md`)
- **D** Cargo features for application builds (`D-cargo-features.md`)
- **E** The ecosystem for non-game applications (`E-ecosystem.md`)
- **F** Glossary (`F-glossary.md`)
- **G** Further reading (`G-further-reading.md`)
