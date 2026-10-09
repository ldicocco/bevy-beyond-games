# Appendix E · The Ecosystem for Non-Game Applications

Bevy itself covers a lot: rendering, UI, assets, picking, camera controllers, a remote
protocol. Around it is a large ecosystem of community crates that fill the remaining
gaps: physics, egui integration, vector graphics, file formats, networking, scripting.
This appendix is a guided tour of the crates most relevant to simulation,
visualization and tooling, plus advice on choosing and living with third-party
plugins.

## Version compatibility is the first question

Every Bevy release breaks some APIs, so every Bevy plugin needs a new release for every
Bevy release. A crate that depends on `bevy = "0.19"` **cannot** be used in a Bevy 0.20
application. Cargo will happily resolve two versions of Bevy side by side, and you will
get baffling type errors such as "expected `bevy_ecs::world::World`, found
`bevy_ecs::world::World`".

Before adding a plugin, check which Bevy version its latest release depends on:

- on its crates.io page, under *Dependencies*;
- in its README, most of which have a version compatibility table;
- with `cargo info <crate>`, then by looking at the `bevy` requirement of that version.

Popular crates usually catch up within days to a few weeks of a Bevy release; many
publish release candidates during Bevy's own release-candidate phase.

The table below is a snapshot taken on **9 October 2026, one day after Bevy 0.20 was
released**. Expect most "0.19" entries to have moved on by the time you read this.

| Crate | Purpose | Latest release | Targets Bevy |
|---|---|---|---|
| `bevy_egui` | egui immediate-mode UI | 0.43.0-rc.1 | 0.20 (release candidate) |
| `bevy-inspector-egui` | runtime entity/resource inspector | 0.37.0 | 0.19 |
| `egui_plot` | plots inside egui (egui 0.36) | 0.37.0 | — (egui crate) |
| `avian2d` / `avian3d` | ECS-native physics | 0.7.0 | 0.19 |
| `bevy_rapier3d` | Rapier physics integration | 0.36.0 | 0.19 |
| `big_space` | floating origin for huge worlds | 0.14.0-rc.0 | 0.20 (release candidate) |
| `bevy_rand` | ECS-friendly random number generators | 0.16.0 | 0.20 |
| `leafwing-input-manager` | action-based input mapping | 0.21.0 | 0.19 |
| `bevy_prototype_lyon` | 2D vector shapes and paths | 0.17.0 | 0.19 |
| `bevy_vector_shapes` | immediate-mode vector shapes | 0.13.1 | 0.19 |
| `bevy_mod_outline` | mesh outlines (selection highlight) | 0.13.0 | 0.19 |
| `bevy_obj` / `bevy_stl` | OBJ / STL mesh loaders | 0.19.0 / 0.18.0 | 0.19 / 0.18 |
| `bevy_tokio_tasks` | run a Tokio runtime alongside Bevy | 0.19.0 | 0.19 |
| `bevy_replicon` | server-authoritative replication | 0.44.3 | 0.19 |
| `lightyear` | client/server networking | 0.30.1 | 0.19 |
| `bevy_ratatui` | terminal user interfaces | 0.12.0 | 0.19 |
| `bevy_mod_scripting` | Lua/Rhai scripting | 0.21.0 | 0.19 |
| `bevy_framepace` | frame pacing and limiting | 0.22.0 | 0.19 |
| `bevy_mod_debugdump` | schedule and render graphs as Graphviz | 0.16.0 | 0.19 |
| `bevy_mod_openxr` | OpenXR (VR/AR) | 0.6.0 | 0.19 |

## Things you no longer need a crate for

Several once-popular plugins have been *upstreamed* into Bevy. If you read older
material, you may be told to add crates that are now unnecessary:

- **Picking** (`bevy_mod_picking`): built in as `bevy_picking`, with mesh, sprite and
  UI backends (Chapter 22).
- **Editor and CAD camera controllers** (`bevy_editor_cam` and, for most uses,
  `bevy_panorbit_camera`): Bevy 0.20 ships `PanOrbitCamera` in `bevy_camera_controller`,
  alongside a free camera and a 2D pan camera (Chapter 20).
- **Infinite ground grid** (`bevy_infinite_grid`): `bevy_dev_tools::infinite_grid`.
- **FPS and diagnostics overlays**: `bevy_dev_tools` provides an FPS overlay and,
  since 0.19, a configurable `DiagnosticsOverlay` (Chapter 14).
- **Loading assets over HTTP** (`bevy_web_asset`): Bevy's `http`/`https` features.
- **Embedding assets in the binary**: Bevy's `embedded_asset!` macro (Chapter 16)
  covers most needs; `bevy_embedded_assets` embeds a whole directory.
- **Text input widgets**: `bevy_ui_widgets` provides `TextInput` and friends since
  0.19 (Chapter 21).
- **Persisted settings**: `bevy_settings` since 0.19 (Chapter 26).
- **A transform gizmo for moving objects**: `TransformGizmoPlugin` in
  `bevy_gizmos` since 0.19.

## A guided tour by use case

### Panels, inspectors and plots

**`bevy_egui`** integrates the egui immediate-mode GUI library. For engineering tools
it is often the fastest way to get sliders, tables, trees, text fields and plots on
screen. Chapter 23 covers it in detail. **`bevy-inspector-egui`** builds on it and on
reflection to show and edit every entity, component and resource of a running app with
almost no code, which is invaluable during development. **`egui_plot`** adds line,
scatter and bar plots to egui. It depends on egui, not on Bevy, so it works whenever
its egui version matches the one used by your `bevy_egui`.

### Physics

When a simulation needs rigid bodies, collisions, joints or ray casts against complex
shapes, use a physics engine rather than writing your own. **Avian** (`avian2d`,
`avian3d`) is written for Bevy's ECS from the ground up: bodies, colliders and joints
are components, and the solver runs as systems in Bevy's schedules. **Rapier**
(`bevy_rapier2d`, `bevy_rapier3d`) is a mature standalone physics engine with a Bevy
integration. Both are relevant for robotics, mechanisms and material-flow
simulations. Both offer options for deterministic stepping. If you need
reproducibility, check their documentation for the exact guarantees.

### Large worlds and precision

`f32` coordinates lose precision a few kilometers from the origin, which matters for
GIS data, large plants or astronomy. **`big_space`** implements a floating-origin grid
system so that transforms stay precise across very large distances.

### Randomness

**`bevy_rand`** wraps random number generators as resources and components,
including per-entity generators forked from a seeded global one. That is a convenient
way to get the reproducible, order-independent randomness that Chapter 11 discusses.

### Input mapping

Tools often need configurable keyboard shortcuts. **`leafwing-input-manager`** maps
physical inputs (keys, mouse buttons, gamepads, chords) to application-level actions,
with support for rebinding.

### 2D vector graphics and diagrams

Gizmos (Chapter 19) are great for debug drawing and simple plots, but they are redrawn
every frame and offer limited styling. **`bevy_prototype_lyon`** tessellates arbitrary
paths (curves, polygons, strokes and fills) into meshes, which suits diagrams, maps and
schematic views. **`bevy_vector_shapes`** draws antialiased shapes (lines, rectangles,
discs, arcs) in an immediate-mode style.

### Selection and highlighting

**`bevy_mod_outline`** draws outlines around meshes, a common way to show selection
in 3D editors, together with Bevy's built-in picking.

### Mesh and model formats

Bevy loads glTF natively. Engineering data often arrives as STL or OBJ files instead.
**`bevy_stl`** and **`bevy_obj`** add asset loaders for those formats. For anything
more exotic, writing your own `AssetLoader` (Chapter 16) is usually straightforward:
parse the file, build a `Mesh` (Chapter 20) and return it.

### Async I/O and existing async code

Bevy's task pools (Chapter 13) run futures, but they are not a Tokio runtime. If you
depend on libraries that require Tokio (many HTTP, database and MQTT clients do),
**`bevy_tokio_tasks`** runs a Tokio runtime next to the Bevy app and lets tasks queue
work back into the World. The alternative, shown in Chapter 13, is a dedicated thread
with its own runtime and a channel.

### Networking and multi-user tools

For several users looking at or controlling the same simulation, consider
**`bevy_replicon`** (server-authoritative replication of components) or
**`lightyear`** (a full client/server networking stack). For inspection and control by
external programs, Bevy's own Remote Protocol (Chapter 17) is often all you need.

### Terminal interfaces

Headless simulations sometimes deserve a live dashboard without a GPU, for example
over SSH. **`bevy_ratatui`** renders Ratatui terminal UIs from a Bevy app.

### Scripting

To let users write their own rules or experiments without recompiling,
**`bevy_mod_scripting`** embeds scripting languages (Lua and Rhai) with access to the
ECS through reflection.

### Debugging the schedule

**`bevy_mod_debugdump`** exports schedules and system ordering as Graphviz graphs,
handy when you need to understand why systems run in a certain order (Chapter 6).

### XR

**`bevy_mod_openxr`** adds OpenXR support for VR and AR headsets, used for immersive
visualization and training applications.

## Choosing and living with plugins

- **Prefer ECS-native designs.** Good Bevy plugins expose their functionality as
  components, resources, messages and system sets that you can order against. Be wary
  of crates that hide global state or require you to call them imperatively from your
  own systems.
- **Look at the release history.** A crate that has followed the last three Bevy
  releases within a few weeks is likely to follow the next one. A crate stuck several
  versions behind will block your upgrades.
- **Pin and upgrade deliberately.** Upgrade Bevy and all plugins together, on a
  branch, following the migration guides.
- **Vendor small crates.** For a 300-line plugin, copying the code into your project
  (respecting its license) can be less work than waiting for upstream updates.
- **Read the license.** Most Bevy crates use MIT or Apache 2.0 like Bevy itself, but
  not all.
- **Find more crates** on the community "Assets" page linked from <https://bevy.org>,
  which lists plugins by category, and by searching crates.io for the `bevy` keyword.
