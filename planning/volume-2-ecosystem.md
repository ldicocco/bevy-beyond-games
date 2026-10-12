# Volume 2 (ecosystem crates): analysis and suggestions

Preliminary planning notes for a second volume dedicated to crates from the Bevy
ecosystem. Not part of the book build (`tools/build_book.py` only reads `book/src/`).

**Snapshot: 12 October 2026**, four days after the Bevy 0.20.0 release. Crate versions
and Bevy support change weekly at this point in the release cycle; Appendix B explains
how the data was collected so it can be refreshed before any decision.

## Contents

1. [Summary](#1-summary)
2. [How Volume 1 relates to the ecosystem](#2-how-volume-1-relates-to-the-ecosystem)
3. [An organizing principle for Volume 2](#3-an-organizing-principle-for-volume-2)
4. [Candidate crates](#4-candidate-crates)
5. [A possible table of contents](#5-a-possible-table-of-contents)
6. [A shared capstone: the twin, extended](#6-a-shared-capstone-the-twin-extended)
7. [Versions and publishing](#7-versions-and-publishing)
8. [The pan-orbit camera](#8-the-pan-orbit-camera)
9. [Notes for Volume 1](#9-notes-for-volume-1)
10. [Open decisions](#10-open-decisions)
- [Appendix A. Survey data](#appendix-a-survey-data)
- [Appendix B. Method](#appendix-b-method)

---

## 1. Summary

- **Volume 1 is almost entirely first-party.** The only third-party Bevy crates are
  `bevy_egui` and `egui_plot` (Chapter 23, crate `code/crates/egui-tools`).
- **Volume 1 hand-builds simple versions of several things that ecosystem crates do
  in full**, or points to a crate without using it: per-agent random streams, the
  tokio bridge, the reflection inspector, asset loaders, the node editor, the input
  mapping of the pan-orbit camera, file dialogs. Each of those places is a natural
  Volume 2 chapter.
- **Organizing principle:** a Volume 2 chapter starts from the Volume 1 chapter where
  the reader built the mechanism, then introduces the crate: what it adds, how it
  works, and when the hand-built version is enough.
- **Readiness today:** the tool, data, async, randomness and BRP crates are mostly
  ready for 0.20. Physics (Avian), vector graphics (lyon, Vello, SVG), the inspector,
  outlines and `bevy_panorbit_camera` are not yet.
- **About twelve core chapters** look solid; about eight more are optional (Section 5).
- **The pan-orbit camera:** Bevy 0.20's built-in `PanOrbitCamera` is an upstreamed
  `bevy_editor_cam`, not `bevy_panorbit_camera`. They share a type name but differ in
  model and features; the built-in one ships with no input mapping at all. For the cube
  simulator, staying with `bevy_panorbit_camera` is the better choice (Section 8).
- **Volume 1 needs a few small corrections** found along the way (Section 9),
  including an inaccurate sentence about `bevy_panorbit_camera` in Appendix E.

## 2. How Volume 1 relates to the ecosystem

Volume 1 deliberately teaches Bevy itself. Appendix E lists ecosystem crates, but the
chapters use them only in Chapter 23. In many places, though, the text builds a
teaching version of something a crate provides, or stops at the edge of the engine:

| Chapter | What Volume 1 does | Where the ecosystem continues |
|---|---|---|
| [8](../book/src/08-relationships-hierarchies.md) Relationships | Graphs as edge entities; suggests a `petgraph` cache for heavy algorithms | `petgraph` (not a Bevy crate) |
| [11](../book/src/11-headless-simulation.md) Headless simulation | Gives every agent its own `ChaCha8Rng` stream, by hand, for order-independent randomness | `bevy_rand` |
| [12](../book/src/12-performance-parallelism.md) Performance | Spatial hash for neighbor search, by hand | `bevy_spatial` would fit, but it is stuck on Bevy 0.16 |
| [13](../book/src/13-async-and-io.md) Async and I/O | Threads and channels; "Where tokio fits" is only a sketch | `bevy_tokio_tasks`, `bevy_defer`, `bevy_http_client`, MQTT |
| [14](../book/src/14-errors-testing-debugging.md) Errors, testing, debugging | Logging, diagnostics, `DiagnosticsOverlay` | `bevy_console`, `bevy_mod_debugdump`, `bevy_brp_extras` |
| [15](../book/src/15-reflection-serialization-bsn.md) Reflection | Builds a reflection-based editor function: "Every editor, inspector and scripting bridge in the Bevy ecosystem is a more polished version of this function." Also: "Bevy 0.20 does not ship a `.bsn` loader." | `bevy-inspector-egui`, `bevy_mod_scripting`, `moonshine-save` |
| [16](../book/src/16-assets-data-files.md) Assets | Custom loaders for CSV and RON | `bevy_common_assets`, `bevy_asset_loader` |
| [17](../book/src/17-remote-protocol.md) Remote protocol | BRP server, custom method, `ureq` client | `bevy_brp_extras`, `bevy_brp_mcp`; for many users, replication crates |
| [18](../book/src/18-rendering-fundamentals.md), [19](../book/src/19-gizmos-plots.md) Rendering, gizmos | Charts from meshes and gizmos, which have limited styling | `bevy_vector_shapes`, `bevy_prototype_lyon`, `bevy_vello`, `bevy_svg` |
| [20](../book/src/20-procedural-meshes-sciviz.md) Procedural meshes | Writes its own mouse-only input plugin for the built-in `PanOrbitCamera` (`ch20_support/pan_orbit_input.rs`, 140 lines) | touch input; `bevy_panorbit_camera` (Section 8) |
| [22](../book/src/22-picking-node-editor.md) Picking, node editor | Node editor by hand; wires as gizmo Bézier curves; 3D selection | `egui-snarl`, `bevy_mod_outline` |
| [23](../book/src/23-bevy-egui.md) bevy_egui | Builds the inspector by hand because `bevy-inspector-egui` had no 0.20 release | `bevy-inspector-egui`, `egui_dock`, `egui_tiles`, `egui_table` |
| [24](../book/src/24-offscreen-export.md) Offscreen export | Image sequences, video via the `ffmpeg` command line | (no crate needed) |
| [26](../book/src/26-desktop-applications.md) Desktop applications | "Bevy has none built in; the `rfd` crate provides native file dialogs." | `rfd` (not a Bevy crate) |
| [27](../book/src/27-capstone-digital-twin.md) Capstone | Discrete simulation, one user, no physics | physics, replication, saving (Section 6) |

## 3. An organizing principle for Volume 2

**"Volume 1 built it by hand; Volume 2 uses the crate."**

Each chapter would:

1. recall the Volume 1 mechanism in a paragraph (with a chapter reference);
2. introduce the crate: the problem it solves beyond the hand-built version;
3. explain how it works under the hood, at the level Volume 1 uses (which systems,
   in which schedules, which components and resources it adds);
4. build an example in the production-line or scientific theme;
5. close with when *not* to use the crate.

This keeps the Volume 1 voice ("why before how"), gives readers a way to judge
crates rather than copy them, and makes each chapter survive the crate being replaced:
the mechanism stays the same even if the crate changes.

A second, smaller benefit: Appendix E's advice on choosing plugins ("Prefer
ECS-native designs", "Look at the release history") can become a recurring section
in each chapter, applied to the crate at hand.

## 4. Candidate crates

Status as of 12 October 2026. "0.20" means a crates.io release depends on Bevy 0.20
(or on egui 0.36, for the egui crates). "PR" means an open pull request for 0.20;
"main" means the default branch already depends on 0.20 without a release; "not yet"
means no 0.20 work was found in the repository.

### 4.1 Crates that extend a Volume 1 chapter

| Topic | Crates | Builds on | Bevy 0.20 status |
|---|---|---|---|
| Reflection inspector | `bevy-inspector-egui` | Ch. 15, 23 | PR #324 (updated 11 Oct) |
| Tool layout | `egui_dock` or `egui_tiles`, `egui_table`, `egui_plot`, `egui_extras` | Ch. 23, 26 | all egui 0.36, same as `bevy_egui` 0.43.1 |
| Node graphs | `egui-snarl` | Ch. 22 | egui 0.36 |
| Reproducible randomness | `bevy_rand` (with `bevy_prng`) | Ch. 11 | 0.20 |
| Async ecosystems | `bevy_tokio_tasks`, `bevy_defer`, `bevy_http_client` | Ch. 13 | 0.20 |
| MQTT | `rumqttc` with `bevy_tokio_tasks` (or `bevy_mqtt`, see 4.4) | Ch. 13 | 0.20 |
| Data formats, loading flows | `bevy_common_assets`, `bevy_asset_loader` | Ch. 10, 16 | 0.20 |
| Saving selected state | `moonshine-save` | Ch. 15 | 0.20 |
| Remote tooling | `bevy_brp_extras` (screenshot, keyboard input, shutdown), `bevy_brp_mcp` (BRP as an MCP server, so AI agents can drive the app) | Ch. 17 | 0.20 |
| Developer console | `bevy_console` | Ch. 14 | 0.20 |
| Schedule graphs | `bevy_mod_debugdump` | Ch. 6 | not yet (a `bevy-main` branch from June) |
| Vector graphics | `bevy_vector_shapes` | Ch. 18, 19 | 0.20 |
| Paths, diagrams, SVG | `bevy_prototype_lyon`, `bevy_vello`, `bevy_svg` | Ch. 18, 19, 22 | not yet (all on 0.19) |
| Selection outlines | `bevy_mod_outline` | Ch. 22 | not yet |
| Pan-orbit camera | `bevy_panorbit_camera` | Ch. 20 | not yet (Section 8) |
| Physics | `avian3d`/`avian2d` or `bevy_rapier3d`/`bevy_rapier2d` | Ch. 9, 27 | Rapier 0.20; Avian not yet |
| Multi-user | `bevy_replicon` (needs a transport), `lightyear` | Ch. 17, 27 | replicon 0.20, but `bevy_replicon_renet` is still on 0.19; lightyear PR #1779 |
| Mesh formats | `bevy_obj`, `bevy_stl` | Ch. 16, 20 | not yet (`bevy_stl` still on 0.18) |
| Scripting | `bevy_mod_scripting` (Lua, Rhai) | Ch. 15 | 0.20 |
| Terminal dashboards | `bevy_ratatui` | Ch. 11 | 0.20 |

### 4.2 Crates for topics Volume 1 does not cover

| Topic | Crates | Status |
|---|---|---|
| Very large worlds, GIS precision | `big_space` | 0.20 release candidate (0.14.0-rc.0) |
| Map tiles | `bevy_slippy_tiles` | 0.19 |
| Reality capture (scanned plants as Gaussian splats) | `bevy_gaussian_splatting` | 0.19 |
| Flow visualization with GPU particles | `bevy_hanabi` | 0.19 |
| Routing for automated vehicles (material flow) | `vleue_navigator`, `bevy_landmass` | 0.19 |
| Keyboard shortcuts, action mapping | `leafwing-input-manager`, `bevy_enhanced_input` | leafwing: main on 0.20; enhanced_input: 0.19 |
| Grid-based visualization (cellular models, floor plans) | `bevy_ecs_tilemap` | 0.19 |
| Localization of tools | `bevy_fluent` | 0.19 |
| VR and AR | `bevy_mod_openxr` | PR #212 |
| Frame pacing | `bevy_framepace` | PR #81 |

Bevy 0.20 has no built-in action-based input mapping, so the input crates still fill
a real gap.

### 4.3 Lower priority

- **Alternative UI approaches** (`bevy_hui` HTML-like templates (0.20), `bevy_flair`
  CSS styling, `bevy_lunex`, `haalka`): small user bases, and Volume 1 already covers
  `bevy_ui`, BSN and Feathers. At most a comparison section.
- **Behavior trees and state machines** (`bevior_tree`, `seldom_state`,
  `bevy_behave`): useful for agent-based models, but small and behind on versions.
- **Tweening** (`bevy_tweening`): nice for UI transitions, not central.
- **Settings and key-value storage** (`bevy_pkv`, `bevy_persistent`): Bevy 0.20 has
  `bevy_settings` (Volume 1, Chapter 26).
- **Transform gizmos** (`transform-gizmo-bevy`, `transform-gizmo-egui`): Bevy has
  `TransformGizmoPlugin` since 0.19.

### 4.4 Crates to leave out

| Crate | Reason |
|---|---|
| `bevy_spatial` | Bevy 0.16, last release May 2025 |
| `bevy_urdf` | Bevy 0.16 (leaves a gap for robot models; `urdf-rs` plus a custom loader is an option) |
| `oxidized_navigation`, `big-brain` | Bevy 0.15 |
| `bevy_plot`, `bevy_mod_billboard`, `bevy_remote_inspector` | abandoned (Bevy 0.6, 0.14, 0.15) |
| `bevy_webview_wry`, `bevy_save` | Bevy 0.16 |
| `iyes_perf_ui` | replaced by Bevy's `DiagnosticsOverlay` |
| `bevy_simple_subsecond_system` | Bevy 0.20 has a `hotpatching` cargo feature |
| `bevy_editor_cam`, `bevy_infinite_grid` | upstreamed into Bevy |
| `bevy_file_dialog` | Bevy 0.18; using `rfd` directly is simpler |
| `bevy_mqtt` | supports 0.20, but had 87 downloads in 90 days: a risky base for a chapter |
| `bevy_ratatui_camera` | Bevy 0.17 |
| `egui_node_graph2` | egui 0.29; `egui-snarl` is the maintained option |

## 5. A possible table of contents

A sketch, marked **core** (strong fit, maintained, clear Volume 1 hook) or *optional*.
Numbers in brackets are the Volume 1 chapters each one builds on.

**Part I. Building tools**

1. **Inspectors from reflection:** `bevy-inspector-egui` [15, 23]
2. **A tool workbench:** `egui_dock` or `egui_tiles`, `egui_table`, `egui_plot`, `rfd` [23, 26]
3. *Node graphs:* `egui-snarl` compared with the Volume 1 editor [22]
4. **Cameras for inspection:** the built-in `PanOrbitCamera` with touch input, and
   `bevy_panorbit_camera` [20] (Section 8)
5. *Shortcuts and input actions:* `leafwing-input-manager` [21, 26]
6. **Developer tooling:** `bevy_brp_extras`, `bevy_brp_mcp`, `bevy_console`,
   `bevy_mod_debugdump` [6, 14, 17]

**Part II. Data and the outside world**

7. **Data formats and loading flows:** `bevy_common_assets`, `bevy_asset_loader` [10, 16]
8. **Saving scenarios:** `moonshine-save` [15]
9. **Async ecosystems:** `bevy_tokio_tasks`, `bevy_defer`, `bevy_http_client`,
   MQTT with `rumqttc` [13]
10. *Engineering geometry:* `bevy_obj`, `bevy_stl`, compared with a custom loader [16, 20]

**Part III. Simulation**

11. **Reproducible randomness:** `bevy_rand` [11]
12. **Physics for mechanisms and material flow:** Avian or Rapier [9, 27]
13. *Routing vehicles:* `vleue_navigator` or `bevy_landmass`
14. *User-defined rules:* `bevy_mod_scripting` [15]

**Part IV. Visualization**

15. **Vector graphics and schematics:** `bevy_vector_shapes`, `bevy_prototype_lyon`,
    `bevy_vello`, `bevy_svg` [18, 19]
16. *Selection and highlighting:* `bevy_mod_outline` (could fold into 4 or 15) [22]
17. *Large worlds and maps:* `big_space`, `bevy_slippy_tiles`
18. *Flow visualization with GPU particles:* `bevy_hanabi` [25]
19. *Reality capture:* `bevy_gaussian_splatting`
20. *Terminal dashboards:* `bevy_ratatui` [11]

**Part V. Many users, and a capstone**

21. **Multi-user tools:** `bevy_replicon` and `lightyear`, compared with BRP [17]
22. **Capstone: the twin, extended** [27]

That is twelve core chapters (1, 2, 4, 6, 7, 8, 9, 11, 12, 15, 21, 22) and up to
ten optional ones. XR (`bevy_mod_openxr`) fits better as a section or an appendix
entry than as a chapter.

## 6. A shared capstone: the twin, extended

Volume 1's `twin-core` is a pure simulation plugin with no rendering, which makes it
a good base for a Volume 2 capstone that extends it instead of starting over:

| Extension | Crates | Volume 2 chapter |
|---|---|---|
| Parts on conveyors as rigid bodies; a robot arm with joints | Avian or Rapier | 12 |
| Live sensor feed from a simulated PLC over MQTT | `rumqttc`, `bevy_tokio_tasks` | 9 |
| A docked workbench: 3D view, plots, tables, inspector | `egui_dock`, `egui_plot`, `bevy-inspector-egui` | 1, 2 |
| Saved what-if scenarios | `moonshine-save` | 8 |
| A schematic 2D view of the line next to the 3D view | lyon or Vello | 15 |
| Several operators watching and controlling one twin | `bevy_replicon` | 21 |
| Line configuration from YAML or TOML | `bevy_common_assets` | 7 |

The new code would live in new crates (for example `twin2-*`) that depend on
`twin-core`, so Volume 1's code stays untouched.

## 7. Versions and publishing

**The slowest crate decides.** A volume built on twenty crates can only be published
when all of them support the target Bevy version. Suggestions:

- **One workspace crate per chapter** (`code/crates/<name>`, as `tools/AUTHORING.md`
  already recommends for code with extra dependencies). A crate that falls behind
  then blocks one chapter, not the whole build, and chapters can be published (or
  dropped) independently.
- **A publishing gate.** Core chapters whose crates were not ready on 12 October:
  `bevy-inspector-egui` (PR open), Avian (if chosen over Rapier),
  `bevy_panorbit_camera`, `bevy_prototype_lyon` / `bevy_vello` / `bevy_svg`, a
  0.20 transport for `bevy_replicon`, and `bevy_mod_debugdump`.
- **Selection criterion:** Appendix E's own advice. A crate that has followed the
  last three Bevy releases within a few weeks is likely to follow the next one. The
  survey data in Appendix A shows which ones did so for 0.20 within four days.
- **Shared egui version.** `bevy_egui`, `egui_plot`, `egui_dock`, `egui_tiles`,
  `egui_table` and `egui-snarl` must all use the same egui version (0.36 today), or
  the build contains two incompatible copies of egui. Pin them together in the
  workspace.
- **Bevy release cadence.** Judging by when plugins published their updates, Bevy
  0.18 arrived in mid-January 2026, 0.19 in mid-June 2026 and 0.20 on 8 October 2026.
  If Volume 2 waits several months for the ecosystem, 0.21 may be close; decide early
  whether Volume 2 targets 0.20 or the next release (Section 10).

## 8. The pan-orbit camera

### 8.1 Two different crates behind one name

- **`bevy_panorbit_camera`** (by Plonq; 0.35.1, Bevy 0.19): a *turntable* camera.
  It orbits around a fixed `focus` and keeps `yaw`, `pitch` and `radius` as state.
- **Bevy 0.20's built-in `PanOrbitCamera`** (`bevy_camera_controller`, cargo feature
  `pan_orbit_camera`): an upstreamed fork of **`bevy_editor_cam`** (by aevyrie). It is
  a *CAD/editor* camera that orbits, pans and zooms around the point under the
  pointer. The release note says so explicitly; Volume 1's Chapter 20 does too.

Same type name, different model. That is why the built-in one does not cover
everything `bevy_panorbit_camera` does.

### 8.2 Comparison

| | Built-in (Bevy 0.20) | `bevy_panorbit_camera` 0.35 |
|---|---|---|
| Model | Anchor under the pointer, all computations in view space; the camera's state is its `Transform` | Fixed `focus`, with `yaw`, `pitch`, `radius` and animated `target_*` fields |
| Input mapping | **None.** `MinimalPanOrbitCameraPlugin` "requires an input plugin to function", and `DefaultPanOrbitCameraPlugins` does not add one. You call `start_orbit` / `start_pan` / `start_zoom`, `send_screenspace_input`, `send_zoom_input` and `end_move` yourself | Built in: configurable mouse buttons and modifier keys, trackpad behaviors, touch (`TouchControls`: one-finger orbit, pinch zoom, two-finger pan) |
| Zoom limits | `ZoomLimits { min_size_per_pixel, max_size_per_pixel, zoom_through_objects }`: world size of one pixel at the anchor | `zoom_lower_limit`, `zoom_upper_limit` on the radius |
| Angle limits | `OrbitConstraint::Fixed { up, can_pass_tdc }` (no flipping over the top) or `Free`; no yaw or pitch limits | `yaw_upper_limit`, `yaw_lower_limit`, `pitch_upper_limit`, `pitch_lower_limit`, `allow_upside_down` |
| Focus bounds | none | `focus_bounds_origin`, `focus_bounds_shape` (sphere or cuboid) |
| Moving it from code | Set the `Transform` while the user is not moving it; `LookToTrigger` animates to a view direction | Set `target_yaw`, `target_pitch`, `target_radius`, `target_focus` and it animates; `force_update` |
| egui | Your input plugin has to skip pointers over egui | `bevy_egui` cargo feature does it |
| Only in the built-in one | Panning keeps the grabbed point under the pointer; zoom toward the pointer; orbit about the point under the pointer; momentum and smoothing; smooth perspective/orthographic switch; `f64` maths that work with floating origins such as `big_space`; dolly zoom; independent skybox; uses `bevy_picking`, so touch, pen and viewports work once you map them | — |

### 8.3 What the cube simulator uses

The cube simulator (`~/dev_pos/cube-exploration`, crate `cube-sim`, Bevy 0.19.1) uses
`bevy_panorbit_camera` 0.35 for a turntable view of a small device:

- `scene.rs` spawns `PanOrbitCamera` with `focus`, `radius: Some(0.32)`,
  `yaw: Some(-0.55)`, `pitch: Some(0.3)`, `zoom_lower_limit: 0.12` and
  `zoom_upper_limit: Some(1.0)`.
- `examples/screenshot.rs` sets `camera.yaw` in `PostStartup` to render a chosen view.
- The web build (trunk) relies on one-finger orbit and pinch zoom on phones
  (`docs/simulator.md`).
- Picking on the device drives the simulator's own interaction; a drag of more than
  6 px cancels it so the camera can orbit instead (`input.rs`).
- `docs/architecture.md` and `docs/roadmap.md` wait for `bevy_panorbit_camera` and
  `bevy_egui` to support 0.20 before upgrading. **`bevy_egui` is now ready (0.43.1),
  so `bevy_panorbit_camera` is the only remaining blocker.** No 0.20 PR exists yet; its
  last push was on 5 September, and its 0.19 update was merged on 23 June.

### 8.4 What switching to the built-in camera would take

1. **An input plugin, including touch.** Volume 1's `ch20_support/pan_orbit_input.rs`
   (140 lines) covers the mouse. Touch would add gesture tracking from `Touches`:
   one finger orbits, two fingers pinch to zoom and move to pan. This is the largest
   part of the work.
2. **A fixed pivot.** Without it, orbiting pivots around the point clicked on the
   device's surface, not its center. Pass the device's center (converted to view
   space) as the anchor to `start_orbit` and `start_zoom`.
3. **Zoom limits in a different unit.** For a perspective camera, the size of one
   pixel at distance *d* is `2·d·tan(fov/2) / viewport_height_px`. The radius limits
   0.12 and 1.0 therefore turn into pixel-size limits that depend on the window
   height. On the web, where the canvas follows its parent's size, the effective
   radius limits would change with the browser window.
4. **No pitch limits.** `OrbitConstraint::Fixed` prevents flipping over the top, but
   not looking up from below the desk.
5. **Screenshot views from code.** Compute the `Transform` from yaw, pitch and radius
   around the focus yourself, and set `last_anchor_depth` to the radius so the next
   motion starts at the right depth.

### 8.5 Recommendation

- **For the cube simulator:** keep `bevy_panorbit_camera` and upgrade when it
  supports 0.20. A turntable around one object is exactly its model, and it already
  handles touch on the web. If it stays behind for long, steps 1–5 above are the
  migration path; the touch gestures are the expensive part.
- **For the books:** a Volume 2 chapter comparing the two camera models, including
  touch input for the built-in one, would close a gap Volume 1 leaves open (its input
  plugin is mouse-only). In Volume 1, Appendix E should not say the built-in camera
  replaces `bevy_panorbit_camera` "for most uses" (Section 9).

## 9. Notes for Volume 1

Found along the way. None of these needs Volume 2, but they affect the published
Volume 1:

- **Appendix E, "Things you no longer need a crate for":** "Editor and CAD camera
  controllers (`bevy_editor_cam` and, for most uses, `bevy_panorbit_camera`)". True
  for `bevy_editor_cam`; too strong for `bevy_panorbit_camera` (turntable model,
  angle and radius limits, built-in touch input; see Section 8).
- **Appendix E, version table:** dated 9 October 2026. Since then, `bevy_egui` 0.43.0
  and 0.43.1 are final, and `bevy_rapier3d` 0.37.0, `bevy_tokio_tasks` 0.20.0,
  `bevy_replicon` 0.45.0, `bevy_mod_scripting` 0.22.0, `bevy_ratatui` 0.13.0 and
  `bevy_vector_shapes` 0.14.0 support Bevy 0.20 (details in Appendix A). You decided
  to wait before updating it.
- **Chapter 23 and `code/crates/egui-tools/Cargo.toml`:** both describe `bevy_egui`
  0.43 as a release candidate (`0.43.0-rc.1`). The final 0.43.1 is out.
- **Chapter 20:** the input plugin is mouse-only; touch is mentioned in a sentence
  only. Fine for Volume 1, a natural topic for Volume 2.
- **Appendix E, "Things you no longer need a crate for":** could add
  `bevy_simple_subsecond_system`, replaced by Bevy's `hotpatching` cargo feature.
  Volume 1 does not mention hot-patching anywhere.

## 10. Open decisions

1. **Target Bevy version** for Volume 2: 0.20 (waiting for the ecosystem) or the next
   release.
2. **Avian or Rapier** for physics: Avian matches the book's ECS-native philosophy;
   Rapier supports 0.20 today.
3. **lyon or Vello** (or both) for vector graphics and schematics.
4. **`bevy_replicon` or `lightyear`** for multi-user tools, and which transport.
5. **`leafwing-input-manager` or `bevy_enhanced_input`** for input actions.
6. **Scope:** only the twelve core chapters, or some of the optional ones.
7. **The capstone:** extend the Volume 1 twin (Section 6) or start a new domain.

---

## Appendix A. Survey data

### A.1 The crates in Volume 1's Appendix E, plus the camera crates

| Crate | Newest release | Date | Targets | 0.20 work on GitHub |
|---|---|---|---|---|
| `bevy_egui` | 0.43.1 | 2026-10-10 | Bevy 0.20 | released |
| `bevy-inspector-egui` | 0.37.0 | 2026-06-20 | Bevy 0.19 | PR #324 "Bevy 0.20" (updated 2026-10-11) |
| `egui_plot` | 0.37.0 | 2026-08-05 | egui 0.36 | matches `bevy_egui` 0.43 |
| `avian2d` / `avian3d` | 0.7.0 | 2026-06-20 | Bevy 0.19 | none found (main on 0.19) |
| `bevy_rapier2d` / `bevy_rapier3d` | 0.37.0 | 2026-10-10 | Bevy 0.20 | released |
| `big_space` | 0.14.0-rc.0 | 2026-10-08 | Bevy 0.20.0-rc.2 | PR #83 and branch `bevy-0.20` |
| `bevy_rand` | 0.16.0 | 2026-10-09 | Bevy 0.20 | released |
| `leafwing-input-manager` | 0.21.0 | 2026-06-22 | Bevy 0.19 | main depends on 0.20, not released |
| `bevy_prototype_lyon` | 0.17.0 | 2026-06-22 | Bevy 0.19 | none found |
| `bevy_vector_shapes` | 0.14.0 | 2026-10-12 | Bevy 0.20 | released |
| `bevy_mod_outline` | 0.13.0 | 2026-07-09 | Bevy 0.19 | none found |
| `bevy_obj` | 0.19.0 | 2026-06-19 | Bevy 0.19 | none found |
| `bevy_stl` | 0.18.0 | 2026-01-16 | Bevy 0.18 | main tracks Bevy's git main from January |
| `bevy_tokio_tasks` | 0.20.0 | 2026-10-09 | Bevy 0.20 | released |
| `bevy_replicon` | 0.45.0 | 2026-10-11 | Bevy 0.20 | released (transport `bevy_replicon_renet` still 0.19) |
| `lightyear` | 0.30.1 | 2026-09-16 | Bevy 0.19 | PR #1779 "Bump Bevy to 0.20.0" |
| `bevy_ratatui` | 0.13.0 | 2026-10-12 | Bevy 0.20 | released |
| `bevy_mod_scripting` | 0.22.0 | 2026-10-11 | Bevy 0.20 | released |
| `bevy_framepace` | 0.22.0 | 2026-07-16 | Bevy 0.19 | PR #81 |
| `bevy_mod_debugdump` | 0.16.0 | 2026-06-19 | Bevy 0.19 | branch `bevy-main` (last commit June) |
| `bevy_mod_openxr` | 0.6.0 | 2026-06-20 | Bevy 0.19 | PR #212 |
| `bevy_panorbit_camera` | 0.35.1 | 2026-09-05 | Bevy 0.19 (+ `bevy_egui` 0.40, optional) | none found |
| `bevy_editor_cam` | 0.9.3 | 2026-10-08 | Bevy 0.18 | upstreamed into Bevy 0.20 |
| `bevy_infinite_grid` | 0.18.0 | 2026-01-16 | Bevy 0.18 | upstreamed into `bevy_dev_tools` |

### A.2 Other candidates

Grouped by the Bevy (or egui) version their newest release depends on.

| Crate | Newest release | Date | Targets |
|---|---|---|---|
| `bevy_asset_loader` | 0.28.0 | 2026-10-09 | Bevy 0.20 |
| `bevy_brp_extras` | 0.23.0 | 2026-10-09 | Bevy 0.20 |
| `bevy_brp_mcp` | 0.23.0 | 2026-10-09 | Bevy 0.20 |
| `bevy_common_assets` | 0.18.0 | 2026-10-09 | Bevy 0.20 |
| `bevy_console` | 0.19.0 | 2026-10-10 | Bevy 0.20 |
| `bevy_defer` | 0.19.0 | 2026-10-09 | Bevy 0.20 |
| `bevy_http_client` | 0.12.0 | 2026-10-09 | Bevy 0.20 |
| `bevy_hui` | 0.8.0 | 2026-10-11 | Bevy 0.20 |
| `bevy_mqtt` | 0.11.0 | 2026-10-09 | Bevy 0.20 |
| `bevy_prng` | 0.16.0 | 2026-10-09 | Bevy 0.20 |
| `moonshine-kind` | 0.6.0 | 2026-10-10 | Bevy 0.20 |
| `moonshine-save` | 0.8.0 | 2026-10-11 | Bevy 0.20 |
| `aeronet` | 0.22.0-rc.1 | 2026-09-23 | Bevy 0.20 (rc) |
| `egui-snarl` | 0.12.0 | 2026-08-26 | egui 0.36 |
| `egui_dock` | 0.21.1 | 2026-08-06 | egui 0.36 |
| `egui_extras` | 0.36.2 | 2026-09-08 | egui 0.36 |
| `egui_table` | 0.10.0 | 2026-08-05 | egui 0.36 |
| `egui_tiles` | 0.17.1 | 2026-08-18 | egui 0.36 |
| `transform-gizmo-egui` | 0.11.0 | 2026-08-17 | egui 0.36 |
| `bevior_tree` | 0.11.0 | 2026-07-07 | Bevy 0.19 |
| `bevy_ecs_tilemap` | 0.19.0 | 2026-07-04 | Bevy 0.19 |
| `bevy_embedded_assets` | 0.16.0 | 2026-06-24 | Bevy 0.19 |
| `bevy_enhanced_input` | 0.26.0 | 2026-06-19 | Bevy 0.19 |
| `bevy_flair` | 0.8.1 | 2026-08-21 | Bevy 0.19 |
| `bevy_fluent` | 0.15.0 | 2026-06-22 | Bevy 0.19 |
| `bevy_gaussian_splatting` | 8.0.2 | 2026-08-31 | Bevy 0.19 |
| `bevy_hanabi` | 0.19.0 | 2026-06-27 | Bevy 0.19 |
| `bevy_landmass` | 0.12.1 | 2026-09-30 | Bevy 0.19 |
| `bevy_lunex` | 0.7.0 | 2026-08-31 | Bevy 0.19 |
| `bevy_mod_mipmap_generator` | 0.2.0 | 2026-08-06 | Bevy 0.19 |
| `bevy_mod_reqwest` | 0.22.1 | 2026-08-21 | Bevy 0.19 |
| `bevy_persistent` | 0.11.0 | 2026-06-22 | Bevy 0.19 |
| `bevy_pkv` | 0.16.0 | 2026-06-20 | Bevy 0.19 |
| `bevy_replicon_renet` | 0.20.0 | 2026-09-01 | Bevy 0.19 |
| `bevy_seedling` | 0.8.0 | 2026-08-09 | Bevy 0.19 |
| `bevy_serial` | 0.12.0 | 2026-06-21 | Bevy 0.19 |
| `bevy_slippy_tiles` | 0.12.0 | 2026-08-17 | Bevy 0.19 |
| `bevy_svg` | 0.19.0 | 2026-06-28 | Bevy 0.19 |
| `bevy_trait_query` | 0.19.0 | 2026-06-22 | Bevy 0.19 |
| `bevy_tweening` | 0.16.0 | 2026-06-28 | Bevy 0.19 |
| `bevy_vello` | 0.14.0 | 2026-08-21 | Bevy 0.19 |
| `transform-gizmo-bevy` | 0.11.0 | 2026-08-17 | Bevy 0.19 |
| `vleue_navigator` | 0.16.0 | 2026-08-25 | Bevy 0.19 |
| `bevy-async-ecs` | 0.10.0 | 2026-01-14 | Bevy 0.18 |
| `bevy_behave` | 0.5.0 | 2026-02-06 | Bevy 0.18 |
| `bevy_file_dialog` | 0.9.1 | 2026-02-04 | Bevy 0.18 |
| `bevy_matchbox` | 0.14.0 | 2026-02-13 | Bevy 0.18 |
| `bevy_points` | 0.10.0 | 2026-03-09 | Bevy 0.18 |
| `bevy_polyline` | 0.14.1 | 2026-10-02 | Bevy 0.18 |
| `bevy_scriptum` | 0.11.0 | 2026-03-07 | Bevy 0.18 |
| `haalka` | 0.7.1 | 2026-02-11 | Bevy 0.18 |
| `seldom_state` | 0.16.0 | 2026-04-02 | Bevy 0.18 |
| `bevy_cobweb_ui` | 0.22.2 | 2026-01-14 | Bevy 0.17 |
| `bevy_ratatui_camera` | 0.16.0 | 2025-11-17 | Bevy 0.17 |
| `bevy_save` | 2.0.1+4 | 2025-08-16 | Bevy 0.16 |
| `bevy_simple_subsecond_system` | 0.2.0 | 2025-06-02 | Bevy 0.16 |
| `bevy_spatial` | 0.11.0 | 2025-05-03 | Bevy 0.16 |
| `bevy_urdf` | 0.4.3 | 2025-09-02 | Bevy 0.16 |
| `bevy_webview_wry` | 0.5.0 | 2025-08-01 | Bevy 0.16 |
| `iyes_perf_ui` | 0.5.0 | 2025-05-20 | Bevy 0.16 |
| `big-brain` | 0.22.0 | 2024-11-30 | Bevy 0.15 |
| `bevy_remote_inspector` | 0.1.0 | 2024-12-02 | Bevy 0.15 |
| `oxidized_navigation` | 0.12.0 | 2024-12-25 | Bevy 0.15 |
| `bevy_mod_billboard` | 0.7.0 | 2024-07-10 | Bevy 0.14 |
| `egui_node_graph2` | 0.7.0 | 2024-11-03 | egui 0.29 |
| `bevy_plot` | 0.1.5 | 2022-02-19 | Bevy 0.6 |
| `rfd` | 0.17.2 | 2026-01-12 | no Bevy dependency |

## Appendix B. Method

- **Releases:** for each crate, the crates.io API (`/api/v1/crates/<name>`) gives the
  newest non-yanked version and its date; `/api/v1/crates/<name>/<version>/dependencies`
  gives its normal dependencies. "Targets" is the requirement on `bevy` (or `bevy_app`,
  `bevy_ecs`, `bevy_render`), or on `egui` for egui crates.
- **Unreleased work:** for crates without a 0.20 release, the repository URL from
  crates.io, then with the GitHub CLI: the Bevy requirement in the default branch's
  `Cargo.toml` (and member crates where the workspace keeps it), open pull requests
  matching "0.20", and branch names containing `0.20` or `bevy-main`.
- **Bevy itself:** the 0.20.0 sources in the Cargo registry
  (`bevy_camera_controller-0.20.0`, `bevy-0.20.0/_release-content/`), used for the
  camera comparison and to check which features are now built in.
- **Not checked:** API quality, documentation, licenses, or whether the crates' own
  examples run on 0.20. Do that per crate before committing to a chapter.
