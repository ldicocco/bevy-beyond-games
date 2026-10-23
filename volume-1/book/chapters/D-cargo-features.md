# Appendix D · Cargo Features for Application Builds

Bevy is a large engine, and most applications use only part of it. Cargo features
decide which parts are compiled into your program. This appendix explains how Bevy
0.20 organizes its features and gives starting points for the kinds of applications
in this course. Chapter 28 applies this to a real headless server and measures the
difference in build time and binary size.

## Three levels: profiles, collections, features

Bevy 0.20 groups its features in three levels.

**Profiles** are complete, high-level feature sets for a domain. They are meant to be
combined with `default-features = false`.

| Profile | Contents |
|---|---|
| `default` | `2d` + `3d` + `ui` + `audio`: the full experience (what you get without configuration) |
| `2d` | core framework, 2D rendering, scenes and picking |
| `3d` | core framework, 3D rendering, scenes and picking |
| `ui` | core framework, Bevy UI, headless widgets, scenes and picking |

**Collections** are mid-level groups from which the profiles are built. They are the
right tool when no profile fits, for example for a headless server or a custom
renderer.

| Collection | What it is for |
|---|---|
| `default_app` | the core pieces most apps need: async executor, assets, logging, states, automatic reflection registration. The baseline for headless tools and servers. |
| `default_platform` | OS integration: `std`, windowing (`bevy_winit`), gamepads, clipboard, default font, multithreading, X11/Wayland, WebGL2, custom cursors, system information |
| `common_api` | scene-definition types without a renderer: animation, cameras, colors, curves, gizmos, images, meshes, shaders, materials, text, windows |
| `2d_api`, `3d_api`, `ui_api` | the 2D, 3D and UI types, still without a renderer |
| `2d_bevy_render`, `3d_bevy_render`, `ui_bevy_render` | the corresponding parts of Bevy's built-in renderer |
| `scene` | `bevy_world_serialization` and `bevy_scene` (BSN) |
| `picking` | picking with all backends (mesh, sprite, UI) |
| `audio`, `audio-all-formats` | audio playback with Vorbis, or with all formats |
| `dev` | development helpers: debug names, `bevy_dev_tools`, render dev tools, asset hot reloading. **Do not ship with it.** |
| `default_no_std` | defaults for `no_std` targets |

**Individual features** turn on single crates or capabilities. The complete list,
with one-line descriptions, is in `docs/cargo_features.md` in the Bevy repository and
on docs.rs. The ones that matter most for the applications in this course:

| Feature | Purpose | Default? |
|---|---|---|
| `multi_threaded` | parallel system execution and task pools | yes |
| `bevy_remote` | the Bevy Remote Protocol (Chapter 17) | no |
| `bevy_dev_tools` | FPS overlay, infinite grid, picking debug, CI testing helpers | no |
| `debug` | readable system and component names in errors and tools | no |
| `file_watcher` | hot reloading of assets from disk (Chapter 16) | no |
| `serialize` | serde implementations for Bevy types | no |
| `bevy_settings` | persistent application settings (Chapter 26) | no |
| `bevy_feathers` | the Feathers widget set (Chapter 21) | no |
| `pan_orbit_camera`, `free_camera`, `pan_camera` | built-in camera controllers (Chapter 20) | no |
| `area_light_luts`, `experimental_pbr_pcss`, `bevy_solari` | rectangular area lights, soft shadows, ray-traced lighting and its path tracer (Volume 3) | no |
| `bevy_ui_widgets` | headless widgets (buttons, sliders, text input, tabs) | via `ui` |
| `system_font_discovery` | find installed system fonts by family name | no |
| `system_clipboard` | OS-integrated clipboard (off by default for security) | no |
| `http`, `https` | load assets from URLs (read the security notes first) | no |
| `jpeg`, `tiff`, `exr`, `webp`, ... | additional image formats (`png` and `hdr` are default) | no |
| `trace`, `trace_chrome`, `trace_tracy` | profiling spans, Chrome trace files, Tracy integration (Chapter 12) | no |
| `track_location` | record the source location of spawns and changes, for debugging | no |
| `dynamic_linking` | link Bevy as a shared library for faster rebuilds; development only | no |
| `bevy_ci_testing` | scripted screenshots and exit for automated testing | no |

## Feature unification: a workspace trap

Cargo *unifies* features: if two crates in the same build ask for different features
of `bevy`, both get the union. Every change to that union recompiles Bevy. In a
workspace with several crates, two habits avoid surprises:

- define Bevy once in `[workspace.dependencies]` and use `bevy = { workspace = true }`
  everywhere, adding extra features per crate only when needed;
- set `default-members` (or always pass `-p`), so that building one package does not
  unify features with every other member.

The course workspace does both (Appendix A). A crate that deliberately needs a
*different* feature set, like the slim server of Chapter 28, must then be built on its
own with `-p`.

## Starting points

The following configurations are starting points. Begin with the closest one, try a
build, and add individual features when the compiler or a missing plugin tells you
to.

**Headless simulation, batch job or server** (no window, no GPU). This is the
feature set of the `slim-headless` crate in Chapter 28, verified there:

```toml
bevy = { version = "0.20.0", default-features = false, features = [
    "std",
    "multi_threaded",   # parallel executor and task pools
    "async_executor",
    "bevy_log",
    "bevy_state",
] }
```

In Chapter 28 the same server program built with these features produced a 5.4 MB
release binary from 109 crates, against 77 MB and 418 crates with the course's full
feature set. Add `bevy_asset` for data files and `serialize` for snapshots as needed.
`bevy_remote` is not a cheap addition: in 0.20 it depends on `bevy_dev_tools`, which
pulls in `bevy_audio` (with ALSA on Linux), `bevy_ui`, `bevy_picking` and the
renderer. Note that `default_app` (the collection) also pulls in the asset system and
automatic reflection registration, which a pure simulation server may not need.

**2D visualization or tool** (charts, schematics, node editors):

```toml
bevy = { version = "0.20.0", default-features = false, features = ["2d", "ui"] }
```

**3D visualization or digital twin**, without audio:

```toml
bevy = { version = "0.20.0", default-features = false, features = [
    "3d", "ui", "pan_orbit_camera",
] }
```

**Everything the course uses**: the defaults plus a few extras (see
`code/Cargo.toml`):

```toml
bevy = { version = "0.20.0", features = [
    "dev", "bevy_remote", "pan_orbit_camera", "bevy_feathers", "serialize", "bevy_settings",
] }
```

For release builds, drop `dev` (it enables hot reloading and debug tooling), and
consider dropping `audio` by moving from `default` to explicit profiles. Turn on
`dynamic_linking` only in a local development configuration, never in a shipped build.

## Finding out what a feature does

- `cargo tree -e features -i bevy_render` shows which features pulled in a crate.
- `cargo tree -p <your-crate> -e normal --depth 1` lists your direct dependencies.
- If a plugin you expect is missing at runtime (for example `Assets<Mesh>` does not
  exist), the feature providing it is probably disabled. The plugin group sources in
  `bevy_internal/src/default_plugins.rs` show which feature gates each plugin.
