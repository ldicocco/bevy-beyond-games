# Appendix E · The Ecosystem for Non-Game Applications

Bevy itself covers a lot: rendering, UI, assets, picking, camera controllers, a remote
protocol. Around it is a large ecosystem of community crates that fill the remaining
gaps: physics, egui integration, vector graphics, file formats, networking, scripting.
This appendix is a guided tour of the crates most relevant to simulation,
visualization and tooling, plus advice on choosing and living with third-party
plugins. It is the short version: Volumes 2 and 3 give most of these crates a
chapter of their own, and each section below says where.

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

The table below is a snapshot taken on **22 October 2026, fourteen days after Bevy 0.20
was released**. By then, 16 of its 23 entries had a release for Bevy 0.20, Avian's
(20 October) and lightyear's (21 October) among them. `big_space` had only a release
candidate, built against Bevy's own release candidate. Of the 5 entries still on 0.19
or older, 2 had a port under way in a pull request. `egui_plot` depends on egui, not on Bevy, and its
newest release is one egui version ahead of `bevy_egui` 0.43: use its 0.37.0, which
is on egui 0.36 like `bevy_egui` (see "Panels, inspectors and plots" below). Expect
several of these entries to have moved on by the time you read this.

| Crate | Purpose | Latest release | Targets Bevy |
|---|---|---|---|
| `bevy_egui` | egui immediate-mode UI | 0.43.1 | 0.20 |
| `bevy-inspector-egui` | runtime entity/resource inspector | 0.38.0 | 0.20 |
| `egui_plot` | plots inside egui | 0.38.0 | — (egui 0.37) |
| `avian2d` / `avian3d` | ECS-native physics | 0.8.0 | 0.20 |
| `bevy_rapier3d` | Rapier physics integration | 0.37.0 | 0.20 |
| `big_space` | floating origin for huge worlds | 0.14.0-rc.0 | 0.20.0-rc.2 |
| `bevy_rand` | ECS-friendly random number generators | 0.16.0 | 0.20 |
| `leafwing-input-manager` | action-based input mapping | 0.22.0 | 0.20 |
| `bevy_enhanced_input` | input actions in switchable contexts | 0.27.0 | 0.20 |
| `bevy_prototype_lyon` | 2D vector shapes and paths | 0.17.0 | 0.19 |
| `bevy_vector_shapes` | immediate-mode vector shapes | 0.14.0 | 0.20 |
| `bevy_mod_outline` | mesh outlines (selection highlight) | 0.13.0 | 0.19 |
| `bevy_obj` / `bevy_stl` | OBJ / STL mesh loaders | 0.19.0 / 0.18.0 | 0.19 / 0.18 |
| `bevy_common_assets` / `bevy_asset_loader` | data files as assets / loading states | 0.18.0 / 0.28.1 | 0.20 |
| `moonshine-save` | save and load selected entities | 0.8.0 | 0.20 |
| `bevy-tokio-tasks` | run a Tokio runtime alongside Bevy | 0.20.0 | 0.20 |
| `bevy_replicon` | server-authoritative replication | 0.45.2 | 0.20 |
| `lightyear` | client/server networking | 0.31.0 | 0.20 |
| `bevy_ratatui` | terminal user interfaces | 0.13.0 | 0.20 |
| `bevy_mod_scripting` | Lua/Rhai scripting | 0.23.0 | 0.20 |
| `bevy_framepace` | frame pacing and limiting | 0.22.0 | 0.19 |
| `bevy_mod_debugdump` | schedule and render graphs as Graphviz | 0.17.0 | 0.20 |
| `bevy_mod_openxr` | OpenXR (VR/AR) | 0.6.0 | 0.19 |

## Things you no longer need a crate for

Several once-popular plugins have been *upstreamed* into Bevy. If you read older
material, you may be told to add crates that are now unnecessary:

- **Picking** (`bevy_mod_picking`): built in as `bevy_picking`, with mesh, sprite and
  UI backends (Chapter 22).
- **Editor and CAD camera controllers** (`bevy_editor_cam`): Bevy 0.20 ships its
  successor, `PanOrbitCamera` in `bevy_camera_controller`, alongside a free camera and
  a 2D pan camera. The built-in camera comes without input bindings, which you write
  yourself (Chapter 20). `bevy_panorbit_camera`, a different crate
  with a similar name, is still worth a look: it orbits like a turntable, limits
  angles and distance, and handles touch input.
- **Infinite ground grid** (`bevy_infinite_grid`): `bevy_dev_tools::infinite_grid`.
- **FPS and diagnostics overlays**: `bevy_dev_tools` provides an FPS overlay and,
  since 0.19, a configurable `DiagnosticsOverlay` (Chapter 14).
- **Loading assets over HTTP** (`bevy_web_asset`): Bevy's `http`/`https` features.
- **Embedding assets in the binary**: Bevy's `embedded_asset!` macro (Chapter 16)
  covers most needs; `bevy_embedded_assets` embeds a whole directory.
- **Text input widgets**: `bevy_ui_widgets` provides `TextInput` and friends since
  0.20 (Chapter 21).
- **Persisted settings**: `bevy_settings` since 0.19 (Chapter 26).
- **A transform gizmo for moving objects**: `TransformGizmoPlugin` in
  `bevy_gizmos` since 0.19.
- **Changing systems while the app runs** (`bevy_simple_subsecond_system`): Bevy's
  `hotpatching` cargo feature. Run the app under the Dioxus CLI
  (`dx serve --hot-patch`), and edits to the body of any system take effect without
  a restart; Bevy's `hotpatching_systems` example shows the setup.

## A guided tour by use case

### Panels, inspectors and plots

**`bevy_egui`** integrates the egui immediate-mode GUI library. For engineering tools
it is often the fastest way to get sliders, tables, trees, text fields and plots on
screen. Chapter 23 covers it in detail. **`bevy-inspector-egui`** builds on it and on
reflection to show and edit every entity, component and resource of a running app with
almost no code, which is invaluable during development. **`egui_plot`** adds line,
scatter and bar plots to egui. It depends on egui, not on Bevy, so it works whenever
its egui version matches the one used by your `bevy_egui`. The same holds for
**`egui_dock`** and **`egui_tiles`** (docked panel layouts) and **`egui-snarl`**
(node graphs). Their version numbers do not tell you which egui they use: `egui_plot`
0.37 is on egui 0.36 and 0.38 on egui 0.37, and `cargo add` picks the newest. Check
the `egui` requirement of the release you add, and give its version in `Cargo.toml`. Volume 3 starts from the hand-built inspector of Chapter 23 and builds
a tool workbench with these crates.

### Physics

When a simulation needs rigid bodies, collisions, joints or ray casts against complex
shapes, use a physics engine rather than writing your own. **Avian** (`avian2d`,
`avian3d`) is written for Bevy's ECS from the ground up: bodies, colliders and joints
are components, and the solver runs as systems in Bevy's schedules. **Rapier**
(`bevy_rapier2d`, `bevy_rapier3d`) is a mature standalone physics engine with a Bevy
integration. Both are relevant for robotics, mechanisms and material-flow
simulations. Both offer options for deterministic stepping. If you need
reproducibility, check their documentation for the exact guarantees. Volume 2 gives
physics a part of its own, with Avian (Volume 2, Chapters 7–12): the physics step,
conveyors and sensors, joints and motors, spatial queries, reproducible runs and
vehicles.

### Large worlds and precision

`f32` coordinates lose precision a few kilometers from the origin, which matters for
GIS data, large plants or astronomy. **`big_space`** implements a floating-origin grid
system so that transforms stay precise across very large distances. Volume 3 covers
it together with map tiles and grids.

### Randomness

**`bevy_rand`** wraps random number generators as components, including
per-entity generators forked from a seeded global one (itself an entity, marked
`GlobalRng`, not a resource). That is a convenient
way to get the reproducible, order-independent randomness that Chapter 11 discusses,
and Volume 2, Chapter 2 replaces Chapter 11's hand-built streams with it.

### Input mapping

Tools often need configurable keyboard shortcuts. **`leafwing-input-manager`** maps
physical inputs (keys, mouse buttons, gamepads, chords) to application-level actions,
with support for rebinding. **`bevy_enhanced_input`** does the same through input
contexts, which switch a whole set of bindings at once, for example when a text
field has the focus. Volume 3 covers input actions for tools.

### 2D vector graphics and diagrams

Gizmos (Chapter 19) are great for debug drawing and simple plots, but they are redrawn
every frame and offer limited styling. **`bevy_prototype_lyon`** tessellates arbitrary
paths (curves, polygons, strokes and fills) into meshes, which suits diagrams, maps and
schematic views. **`bevy_vector_shapes`** draws antialiased shapes (lines, rectangles,
discs, arcs) in an immediate-mode style. **`bevy_vello`** renders whole vector scenes,
including SVG files and Lottie animations, with the GPU renderer Vello. Volume 3 uses
lyon for a schematic view of the twin, with standard symbols from SVG files tessellated
into meshes too, and draws the same symbols with `bevy_vello` 0.15 to compare the two.

### Selection and highlighting

**`bevy_mod_outline`** draws outlines around meshes, a common way to show selection
in 3D editors, together with Bevy's built-in picking. Volume 3 covers selection and
highlighting.

### Mesh and model formats

Bevy loads glTF natively. Engineering data often arrives as STL or OBJ files instead.
**`bevy_stl`** and **`bevy_obj`** add asset loaders for those formats. For anything
more exotic, writing your own `AssetLoader` (Chapter 16) is usually straightforward:
parse the file, build a `Mesh` (Chapter 20) and return it. Volume 3 loads engineering
geometry this way.

### Data files, loading flows and saving

**`bevy_common_assets`** turns any type that implements serde's `Deserialize` into an
asset, for formats such as RON, JSON, TOML, YAML and CSV, so a configuration type
needs no loader of its own. **`bevy_asset_loader`** declares the files an app must
wait for and the state it enters when they have arrived (Volume 2, Chapter 1).
**`moonshine-save`** saves and loads selected entities, building on reflection
(Volume 2, Chapter 3).

### Async I/O and existing async code

Bevy's task pools (Chapter 13) run futures, but they are not a Tokio runtime. If you
depend on libraries that require Tokio (many HTTP, database and MQTT clients do),
**`bevy-tokio-tasks`** runs a Tokio runtime next to the Bevy app and lets tasks queue
work back into the World. The alternative, shown in Chapter 13, is a dedicated thread
with its own runtime and a channel. Volume 2, Chapter 5 compares the two, together with
`bevy_defer` and `bevy_http_client`.

### Devices and industrial protocols

Most crates that talk to hardware do not depend on Bevy at all, and connect to an app
through the bridge of Chapter 13: `rumqttc` for MQTT, `async-opcua` for OPC UA,
`tokio-modbus` for Modbus, `serialport` for serial lines. On microcontrollers,
`esp-hal` and Embassy run Rust firmware on ESP32 boards; on a Raspberry Pi,
`gpiocdev` and `linux-embedded-hal` reach GPIO, I²C and SPI. Volume 2, Part III
covers them, and the sensors and actuators they connect.

### Networking and multi-user tools

For several users looking at or controlling the same simulation, consider
**`bevy_replicon`** (server-authoritative replication of components, with a separate
transport crate such as `bevy_replicon_renet2`) or **`lightyear`** (a full
client/server networking stack, which since its 0.30 release replicates through
Replicon). For inspection and control by external programs, Bevy's own Remote Protocol
(Chapter 17) is often all you need. Volume 3 brings several operators into the twin,
compares the two, and chooses Replicon with renet2.

### Terminal interfaces

Headless simulations sometimes deserve a live dashboard without a GPU, for example
over SSH. **`bevy_ratatui`** renders Ratatui terminal UIs from a Bevy app (Volume 2,
Chapter 15).

### Scripting

To let users write their own rules or experiments without recompiling,
**`bevy_mod_scripting`** embeds scripting languages (Lua and Rhai) with access to the
ECS through reflection. Volume 2, Chapter 4 uses it for a production line's dispatch
and maintenance rules.

### Debugging the schedule

**`bevy_mod_debugdump`** exports schedules and system ordering as Graphviz graphs,
handy when you need to understand why systems run in a certain order (Chapter 6).
Volume 3 covers it with the other developer tools.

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
- **Contain each dependency.** Keep the code that uses a third-party plugin in a
  plugin or crate of its own, so that a crate that falls behind a Bevy release blocks
  one feature, not your whole application. Volumes 2 and 3 are organized this way,
  with a crate per chapter.
- **Read the license.** Most Bevy crates use MIT or Apache 2.0 like Bevy itself, but
  not all.
- **Find more crates** on the community "Assets" page linked from <https://bevy.org>,
  which lists plugins by category, and by searching crates.io for the `bevy` keyword.
