# Chapter 28 · Shipping: Features, Build Times, WebAssembly and bevy_ecs Alone

Your twin works. Now it has to leave your laptop: as a headless service on a
server, as a desktop application on an engineer's workstation, perhaps as a page
in a browser. And while you keep developing it, you want the edit-compile-run
loop to stay short. All of these are build questions, and in Bevy most of them
come down to two levers: **Cargo features**, which decide *what* gets compiled,
and **Cargo profiles**, which decide *how* it gets compiled.

This chapter measures both on real builds, shows how to build a slim headless
service, explains the development settings the course has been using all along,
walks through a WebAssembly build, collects packaging notes for the desktop
platforms, and ends with the smallest possible use of Bevy: the `bevy_ecs` crate
embedded in a program that is not a Bevy app at all.

**In this chapter you will learn:**
- How Bevy's Cargo features, profiles and collections select the engine parts
  that get compiled, and how feature unification can silently undo your choices.
- How to build a headless service with `default-features = false`, and what that
  saves in build time and binary size (measured).
- What the dev-profile settings in the course workspace do, and when
  `dynamic_linking` and alternative linkers help.
- How release-profile options (`lto`, `codegen-units`, `opt-level`, `strip`,
  `panic`) trade build time for size and speed.
- How to build a Bevy app for the web (`wasm32-unknown-unknown`, `wasm-bindgen`,
  WebGL2 or WebGPU) and how to package desktop builds.
- How to use `bevy_ecs` on its own inside an ordinary Rust program.

## How Bevy's features work

The `bevy` crate is a facade. It contains almost no code; it re-exports more
than fifty `bevy_*` crates (Chapter 1) and maps its own Cargo features onto theirs.
A feature such as `bevy_pbr` makes the `bevy_pbr` crate a dependency *and* adds
`PbrPlugin` to `DefaultPlugins`. That second part matters: `DefaultPlugins` obeys
the features. Here is an excerpt of its definition in `bevy_internal`:

```rust
plugin_group! {
    pub struct DefaultPlugins {
        bevy_app:::PanicHandlerPlugin,
        #[cfg(feature = "bevy_log")]
        bevy_log:::LogPlugin,
        bevy_app:::TaskPoolPlugin,
        // ...
        #[custom(cfg(not(feature = "bevy_window")))]
        bevy_app:::ScheduleRunnerPlugin,
        #[cfg(feature = "bevy_window")]
        bevy_window:::WindowPlugin,
        // ...
    }
}
```

With windowing compiled out, `DefaultPlugins` brings a `ScheduleRunnerPlugin`
instead of a window: the same `main` becomes a headless program.

### Profiles, collections and single features

Bevy's `Cargo.toml` (and its `docs/cargo_features.md`) organizes its features in
three layers (about 160 individual features, plus groups of them):

| Layer | Examples | Use |
|-|-|-|
| Profiles | `default`, `2d`, `3d`, `ui` | "The full experience" for one domain |
| Collections | `default_app`, `default_platform`, `3d_bevy_render`, `ui_api`, `picking`, `dev`, `scene` | Building blocks for your own profile |
| Features | `bevy_state`, `bevy_log`, `png`, `webgpu`, `multi_threaded`, ... | Individual crates and options |

`default` is `2d` + `3d` + `ui` + `audio`. Each of the domain profiles is itself a
set of collections; for example:

```toml
3d = ["default_app", "default_platform", "3d_bevy_render", "scene", "picking"]
```

![Profiles are made of collections, collections of individual features; the features decide which crates are compiled and which plugins DefaultPlugins contains.](../images/ch28-feature-layers.svg)

Two collections are especially useful for applications like the ones in this
course. `default_app` (`async_executor`, `bevy_asset`, `bevy_log`, `bevy_state`,
`reflect_auto_register`) is documented as the baseline for headless apps such as
command-line tools and servers. `default_platform` adds operating-system
integration: `std`, `multi_threaded`, windowing through `bevy_winit`, gamepads,
clipboard, the default font, `x11`/`wayland`, `webgl2` and the system information
diagnostics. A 3D tool without audio, for instance, could be:

```toml
bevy = { version = "0.20", default-features = false, features = ["3d", "ui"] }
```

The course's workspace uses the defaults plus a few extras:

```toml
bevy = { version = "0.20.1", features = [
    "dev", "bevy_remote", "pan_orbit_camera",
    "bevy_feathers", "serialize", "bevy_settings",
] }
```

`dev` is a collection for development only (`debug`, `bevy_dev_tools`,
`render_dev_tools`, `file_watcher`). Its own documentation says it should not be
enabled for published apps: hot reloading watches the file system, and the debug
names cost memory and time. A shipping build of the twin would use a release
feature set without `dev`; the easiest way is a feature of your own crate, for
example `dev = ["bevy/dev"]`, enabled while developing.

### Feature unification: the silent override

Cargo features are additive and *unified*: when several packages in one build
depend on the same crate, Cargo compiles that crate once, with the union of all
requested features. That is why a crate cannot "turn off" a feature that another
crate in the same build turned on.

Within a workspace this has a practical consequence. With the default resolver
(`resolver = "2"` and later), features are unified across the packages *selected
for the build*. `cargo build -p slim-headless` builds a lean Bevy;
`cargo build --workspace` builds the course's crates together, and the slim crate
then gets the union, a full Bevy with rendering. Worse, every change of the union
invalidates the compiled Bevy and triggers a rebuild of most of the engine.

The course workspace ran into exactly this while this book was written: commands
without `-p` selected every member, so adding a crate with an unusual feature set
changed the union and recompiled Bevy for everyone. The fix is one line in the
workspace manifest, which makes plain commands select only the examples package:

```toml
[workspace]
members = ["examples", "crates/*"]
default-members = ["examples"]
```

and the habit of passing `-p <package>` for the other crates. If a crate must
always build with its own feature set (a WebAssembly front end, a slim server),
consider putting it in a separate workspace.

## A slim headless service

The `slim-headless` crate is a small headless service built against a trimmed
Bevy. Its manifest is the point of the exercise, so it does *not* use the
workspace dependency:

```toml
[dependencies]
# Deliberately NOT `bevy = { workspace = true }`: this crate shows how small
# Bevy gets when you start from `default-features = false` and add back only
# what a headless service needs. (Build it on its own, `-p slim-headless`:
# in a workspace build Cargo would unify these features with everyone else's.)
bevy = { version = "0.20.1", default-features = false, features = [
    "std",            # the standard library (Bevy also supports no_std)
    "multi_threaded", # run systems and tasks on several threads
    "async_executor", # the task-pool backend
    "bevy_log",       # LogPlugin: `info!` & co. through `tracing`
    "bevy_state",     # States, NextState, OnEnter, in_state
] }
```

- `std`: Bevy also builds for `no_std` targets (microcontrollers, consoles); a
  server wants the standard library.
- `multi_threaded`: without it, systems and tasks run on one thread.
- `async_executor`: the backend of the task pools.
- `bevy_log`: the `LogPlugin` and the `info!` family of macros.
- `bevy_state`: states, `NextState`, `OnEnter` and `in_state`.

Some crates are always part of Bevy, whatever the features: the ECS, the app
layer, math, reflection, time, transforms, input and diagnostics. Assets are
optional (`bevy_asset`); this service does not load files, so it leaves them out.

The program samples 2,000 simulated sensors at 10 Hz for one simulated minute,
turns out-of-range readings into messages, and walks through a small state
machine. It is ordinary Bevy code; the full source is
`code/crates/slim-headless/src/server.rs`:

```rust
pub fn run() -> AppExit {
    App::new()
        .add_plugins((
            // TaskPool, FrameCount, Time and a loop that never sleeps.
            MinimalPlugins.set(ScheduleRunnerPlugin::run_loop(Duration::ZERO)),
            LogPlugin::default(),
            StatesPlugin,
            // A service should shut down cleanly on Ctrl+C.
            TerminalCtrlCHandlerPlugin,
        ))
        // Each update advances the clocks by 100 ms: simulated time runs as
        // fast as the CPU allows instead of waiting for the wall clock.
        .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
            100,
        )))
        .init_state::<Phase>()
        .add_message::<OutOfRange>()
        .init_resource::<Stats>()
        .insert_resource(Lcg(0x2545_F491_4F6C_DD1D))
        .insert_resource(StartedAt(Instant::now()))
        .add_systems(Startup, spawn_sensors)
        .add_systems(Update, start_monitoring.run_if(in_state(Phase::Starting)))
        .add_systems(
            Update,
            (sample_sensors, count_alarms, stop_after_run)
                .chain()
                .run_if(in_state(Phase::Monitoring)),
        )
        .add_systems(OnEnter(Phase::Draining), summarize_and_exit)
        .run()
}
```

Note the plugin list: `MinimalPlugins` plus the specific plugins the service needs,
including `TerminalCtrlCHandlerPlugin` so that Ctrl+C triggers a clean `AppExit`
instead of killing the process. Because the program does not rely on
`DefaultPlugins`, it behaves identically whatever features Bevy is compiled with.
That allows a fair comparison: the example `ch28_slim_full` compiles the very same
file (pulled in with `#[path]`) against the course's full feature set.

```sh
cargo run -p slim-headless --release
```

```text
$ cargo run -p slim-headless --release
     Running `target/release/slim-headless`
2026-10-09T16:59:09.733411Z  INFO slim_headless::server: spawned 2000 sensors
2026-10-09T16:59:09.736461Z  INFO slim_headless::server: warm-up done, monitoring
2026-10-09T16:59:09.824084Z  INFO slim_headless::server: draining, writing summary
readings processed : 1180000
out-of-range       : 178
worst reading      : sensor 632 at 86.9
wall time          : 0.09 s
```

### What it saves

All measurements in this chapter were taken on an Apple M4 Pro (14 cores, 48 GB)
with Rust 1.99, each build starting from an empty target directory
(`CARGO_TARGET_DIR` pointing to a fresh folder) and timed with `/usr/bin/time`.
The machine was shared with other builds while this book was written: the
one-minute load average was between about 40 and 150 during the full-feature
builds. Wall-clock times are therefore inflated and only indicative; the total
CPU time (user time summed over all cores) is much less sensitive to the load and
is the better basis for comparison.

| Release build | Crates | Wall | CPU | Binary |
|-|-|-|-|-|
| `slim-headless` (5 features) | 109 | 22 s | 115 s | 5.4 MB |
| Bevy, course features (library only) | 403 | 220 s | 1,552 s | - |
| `ch28_slim_full` (same program) | 418 | 233 s | 1,710 s | 77.2 MB |

The second row is `cargo build --release -p twin-core`: Bevy with the course's
feature set and nothing else of interest. The third compiles the very same
program as the first row against that feature set; its 15 extra crates are the
other dependencies of the examples package (an HTTP client with TLS, CSV, RON).

Three observations:

- **Build cost scales with what you enable, not with what you use.** The slim
  service compiles a quarter of the crates and needs less than a tenth of the CPU
  time, although both programs run the same code and produce the same output (the
  run time, about 0.09 s, is the same too).
- **Unused features also make the binary bigger.** Linkers remove code that
  nothing references, so you might expect identical binaries. They are 5.4 MB and
  77 MB (3.6 MB and 45 MB after `strip`). The symbol table (`nm`) shows why: the
  full-feature binary contains about 1,300 symbols that mention `wgpu`, 4,400 that
  mention `bevy_pbr` and 25,000 that mention the `bevy_ui` crates, all crates this
  program never calls; the slim binary has none. For `bevy_pbr`, two thirds of
  those symbols are reflection and type-registration code. With
  `reflect_auto_register` (part of `default_app`) every reflectable type of every
  compiled crate registers itself in the type registry at start-up; that makes its
  reflection code reachable, so the linker has to keep it.
- **Feature unification is real, also below Bevy.** Measuring this, the first
  attempt built `twin-core` and then the example in the *same* target directory,
  expecting to reuse the compiled Bevy. Instead Cargo recompiled 150 crates, all
  of Bevy among them: the examples package's other dependencies enable extra
  features of low-level crates such as `serde_core`, `hashbrown`, `bitflags` and
  `getrandom`, Bevy depends on those crates, and a dependency compiled with
  different features means a rebuild of everything above it.

## Faster development builds

### The dev profile used in this course

The workspace manifest `code/Cargo.toml` contains these two sections, which every
example in the course has been compiled with:

```toml
[profile.dev]
opt-level = 1

[profile.dev.package."*"]
opt-level = 3
```

The first gives your own code a little optimization; the second optimizes every
dependency, Bevy included, fully. The reasoning: an unoptimized Bevy is very slow
(an ECS relies heavily on inlining and iterator optimization), but you rarely
change Bevy, so its optimized artifacts are compiled once and reused. Your own
crates, which you change constantly, stay fast to rebuild. This is the setup
Bevy's quick-start guide recommends. Profile settings are only read from the
workspace root manifest; a `[profile]` section in a member crate is ignored with a
warning.

### Dynamic linking

The largest part of an incremental rebuild of a small Bevy app is often the final
link step, which has to combine your code with the whole engine. The
`dynamic_linking` feature compiles Bevy into a dynamic library (through the
`bevy_dylib` crate) that your binary loads at start-up, so the linker has much
less to do on each rebuild:

```sh
cargo run --features bevy/dynamic_linking
```

Bevy's setup guide calls this "the most impactful compilation time decrease" and
adds three caveats: do not ship with it (it prevents some optimizations and can
make the result larger, and the binary needs the Bevy library next to it); on
Windows you must also enable the dependency optimizations shown above, or the
build fails with "too many exported symbols"; and it is not available on
WebAssembly. Enable it from the command line or through a feature of your own
crate rather than in the dependency line, so release builds stay static.

> [!NOTE]
> The measurements in this chapter were taken without `dynamic_linking`: enabling
> it requires the additional `bevy_dylib` crate, which the course's lock file does
> not contain.

### Linkers

On Linux, recent Rust toolchains already link with LLD by default for the
`x86_64-unknown-linux-gnu` target; `mold` can be faster still. On Windows,
`rust-lld.exe` is usually much faster than the MSVC linker. On macOS, the default
system linker (`ld-prime`) is faster than LLD, so there is nothing to change. Bevy
ships a commented template with these settings, `.cargo/config_fast_builds.toml`;
copy it to `.cargo/config.toml` in your project and uncomment what applies, for
example:

```toml
[target.x86_64-unknown-linux-gnu]
rustflags = ["-Clink-arg=-fuse-ld=mold"]

[target.x86_64-pc-windows-msvc]
linker = "rust-lld.exe"
```

The same template documents nightly-only options (`-Zshare-generics`,
`-Zthreads=0`) and the stable `debug = 1` dev setting, which limits debug
information (no type or variable information) and can speed up builds noticeably on
macOS.

## Release profiles

`cargo build --release` uses the `release` profile: `opt-level = 3`, no debug
assertions, `codegen-units = 16`, LTO only within each crate, no debug
information (stripped by default since Rust 1.77) but symbols kept. Five
settings are worth knowing:

| Setting | Effect | Cost |
|-|-|-|
| `lto = "thin"` / `"fat"` | Optimizes across crate boundaries; removes more dead code | Longer link, much longer for `"fat"` |
| `codegen-units = 1` | One unit per crate: better optimization | Less parallelism, slower builds |
| `opt-level = "s"` / `"z"` | Optimize for size instead of speed | Usually somewhat slower code |
| `strip = true` | Removes symbols and debug info from the binary | Worse crash backtraces |
| `panic = "abort"` | No unwinding machinery | A panic ends the process; Bevy 0.20 can no longer turn panics in systems into errors |

A common pattern is to keep `release` for everyday optimized testing and add a
custom profile for distribution in the *workspace root* manifest:

```toml
[profile.dist]
inherits = "release"
lto = "thin"
codegen-units = 1
strip = true
```

and build with `cargo build --profile dist`. To try settings without editing any
manifest, Cargo also accepts them as environment variables, which is how the
measurements below were made:

```sh
CARGO_PROFILE_RELEASE_LTO=fat CARGO_PROFILE_RELEASE_CODEGEN_UNITS=1 \
CARGO_PROFILE_RELEASE_STRIP=true cargo build -p slim-headless --release
```

Here is the effect on `slim-headless` (same machine, load average between 15 and
45, each build from scratch because changing a profile setting invalidates every
compiled crate):

| Release profile settings | Wall | CPU | Binary |
|-|-|-|-|
| defaults | 21.7 s | 115 s | 5.4 MB |
| `strip = true` | 18.9 s | 115 s | 3.6 MB |
| `strip`, `lto = "thin"` | 20.9 s | 101 s | 3.6 MB |
| `strip`, `lto = "fat"`, `codegen-units = 1` | 34.5 s | 79 s | 2.8 MB |
| the above + `opt-level = "z"` | 21.9 s | 46 s | 1.6 MB |
| the above + `panic = "abort"` | 21.5 s | 45 s | 1.3 MB |

`strip` alone removes a third of the binary at no cost. Fat LTO with a single
codegen unit makes the build use *less* CPU in total but take *longer*, because the
final optimization of the whole program runs on one core instead of sixteen.
`opt-level = "z"` asks LLVM to optimize for size, which also means less work:
the build gets faster and the binary shrinks by another 45 percent. The program's
own run time was 0.08 to 0.10 s in all variants, too short to show a difference;
for a CPU-heavy simulation, measure a long run before choosing `"s"` or `"z"`.
For a server, `strip` (or `strip` with thin LTO) is a sensible default; for the
web, where every megabyte is download time, the size-optimized combination is the
standard choice.

## WebAssembly

Bevy runs in the browser by compiling to the `wasm32-unknown-unknown` target and
generating JavaScript glue with `wasm-bindgen`. The twin's visualization is a good
candidate: a control-room view that anyone can open without installing anything.

### What changes on the web

- **Rendering backend.** The default build uses WebGL2 (`webgl2` is part of
  `default_platform`), which every current browser supports but which limits some
  rendering features. The `webgpu` feature switches to WebGPU and *overrides*
  `webgl2`: such a build only runs in browsers with WebGPU support.
- **Threads.** Browsers do not give a plain wasm module threads, so Bevy runs its
  systems on a single thread there.
- **No file system and no sockets.** Assets are fetched over HTTP from the server
  that hosts the page, and file watching (hot reloading) has nothing to watch.
  The BRP HTTP transport is not available either: on wasm targets Bevy enables
  `bevy_remote` without its `http` feature. Keep the `dev` collection and
  `bevy_remote` out of the web build.
- **Randomness.** Crates that need operating-system randomness through
  `getrandom` must select its browser backend; Bevy's own examples enable the
  `wasm_js` feature of `getrandom` for wasm targets. The twin's seeded `ChaCha8Rng`
  needs no OS randomness at all.
- **No dynamic linking.**

### Building and serving

These are the steps from Bevy's examples documentation (`examples/README.md`,
section "Wasm"):

```sh
rustup target add wasm32-unknown-unknown
cargo install wasm-bindgen-cli

cargo build --release --target wasm32-unknown-unknown -p twin-app --bin twin-app
wasm-bindgen --out-name twin --out-dir web/target --target web \
    target/wasm32-unknown-unknown/release/twin-app.wasm
```

`wasm-bindgen` writes `twin.js` and `twin_bg.wasm`. A minimal page loads them:

```text
<html>
  <body>
    <script type="module">
      import init from './target/twin.js'
      init()
    </script>
  </body>
</html>
```

Serve the directory with any static file server, for example
`python3 -m http.server --directory web`, and open it in a browser. The version of
`wasm-bindgen-cli` must match the version of the `wasm-bindgen` crate in your
`Cargo.lock` exactly; otherwise the tool refuses to process the module.

> [!IMPORTANT]
> **What was verified here.** The `wasm32-unknown-unknown` target is installed on
> the build machine, so the twin's windowed binary was compiled for it:
> `cargo build --release --target wasm32-unknown-unknown -p twin-app --bin twin-app`.
> With the course's workspace feature set the build stops in `bevy_asset`, by
> design: `error: The "file_watcher" feature for hot reloading does not work on
> Wasm. Disable "file_watcher" when compiling to Wasm`. The `dev` collection
> enables `file_watcher`, which is exactly why a web build needs its own feature
> set (exercise 3). The `wasm-bindgen` and serving steps above are taken from
> Bevy's documentation and were not run for this book; note also that the
> `wasm-bindgen` CLI installed on that machine (0.2.123) does not match the
> `wasm-bindgen` crate in the course's `Cargo.lock` (0.2.129), so it would have to
> be reinstalled with `cargo install wasm-bindgen-cli --version 0.2.129` first.

For distribution, Bevy suggests a size-optimized profile and the `wasm-opt` tool
from Binaryen:

```toml
[profile.wasm-release]
inherits = "release"
opt-level = "z"
lto = "fat"
codegen-units = 1
```

```sh
cargo build --profile wasm-release --target wasm32-unknown-unknown ...
wasm-opt -Oz --output optimized.wasm web/target/twin_bg.wasm
```

Tools such as `trunk` or `wasm-server-runner` automate the bind-and-serve steps.

## Desktop packaging

A release binary of a Bevy app is mostly self-contained: Bevy and your code are
statically linked, and the GPU driver is loaded from the system at run time. What
remains are assets, platform conventions, and system libraries on Linux.

**Where assets are found.** Bevy's file asset reader resolves the `assets` folder
relative to, in this order: the `BEVY_ASSET_ROOT` environment variable, the
`CARGO_MANIFEST_DIR` environment variable (set by `cargo run`, which is why
examples find their assets during development), or the directory containing the
executable. A shipped program therefore needs `assets/` next to the binary, a
different `AssetPlugin { file_path, .. }`, or assets embedded in the binary
(`embedded_asset!`, Chapter 16), which is how Feathers ships its fonts.

**macOS.** Users expect an application bundle, a directory with a fixed layout:

```text
Twin.app/
  Contents/
    Info.plist          bundle id, executable name, icon, version
    MacOS/twin-app      the release binary
    Resources/AppIcon.icns
```

Because the executable lives in `Contents/MacOS`, either put `assets/` there or
point `AssetPlugin::file_path` at `../Resources/assets`. To distribute outside
your own machines, the bundle must be code-signed and notarized with Apple's tools;
tools such as `cargo-bundle` can generate the bundle. For a universal binary,
build for `aarch64-apple-darwin` and `x86_64-apple-darwin` and merge the two with
`lipo -create`. In 0.20 a macOS app only activates (takes focus) at start-up if its
primary window has `focused: true`, which is the default.

**Windows.** Add `#![windows_subsystem = "windows"]` to the binary crate's
`main.rs` so that no console window opens next to the application (keep the
console for headless tools). Ship the `.exe` with its `assets/` folder in a zip
or an installer; an icon is embedded through a resource file at build time (for
example with the `winres` or `embed-resource` crates).

**Linux.** Building requires the development packages listed in Bevy's
`docs/linux_dependencies.md`, for Ubuntu:

```sh
sudo apt-get install g++ pkg-config libx11-dev libasound2-dev libudev-dev libxkbcommon-x11-0
# optional if you disabled the wayland feature
sudo apt-get install libwayland-dev libxkbcommon-dev
```

At run time the user needs the corresponding shared libraries and a Vulkan driver
(`mesa-vulkan-drivers` or a vendor driver). Disabling features you do not need
removes dependencies: a build without audio does not need ALSA, and a headless
build like `slim-headless` needs none of these libraries at all. Common package
formats are a tarball, AppImage and Flatpak.

## Continuous integration

A few habits keep CI for Bevy projects fast and useful:

- **Cache the target directory and the Cargo registry**, keyed on `Cargo.lock`
  and the toolchain version. A cold Bevy build takes minutes; a warm one, seconds.
- **Build what you test with `-p`.** Keep feature sets stable across jobs, so the
  cache is not invalidated by feature unification.
- **Test the core headless.** `cargo test -p twin-core` needs no GPU and no
  display: the tests use `MinimalPlugins` and a manual clock, as in Chapter 27.
  Most of a simulation's logic should be testable this way.
- **Run windowed smoke tests on CI with care.** Rendering needs a GPU or a
  software rasterizer (on Linux, Mesa's `lavapipe` provides Vulkan on the CPU),
  plus a display server such as `Xvfb`. Bevy's `bevy_ci_testing` feature (used by
  this course's screenshot tool) runs an app for a configured number of frames,
  takes screenshots and exits.
- **Install the Linux packages** from `docs/linux_dependencies.md` in the CI image.
- **Use `--locked`** for release builds, so CI builds exactly the dependency versions
  you tested.

## Using bevy_ecs on its own

Sometimes you want the ECS but not the engine: a command-line tool, a plugin for
another host application, a server that already has its own event loop, a
library that models something as entities and systems. `bevy_ecs` is an ordinary
crate and works without `App`, plugins or schedules you did not create yourself.

The `ecs-standalone` crate (`code/crates/ecs-standalone/src/main.rs`) is such a tool.
It reads a shift log of shop-floor events and keeps machines and work orders in a
`World`:

```toml
[dependencies]
# Only the ECS crate, and only with the standard library. The default
# features would add reflection (`bevy_reflect`), an async executor and
# backtraces; this tool needs none of them.
bevy_ecs = { version = "0.20.1", default-features = false, features = ["std"] }
```

The model uses everything you know: components, an enum state, a relationship
between work orders and machines, and a message type for the parsed log lines:

```rust
#[derive(Component)]
struct Machine {
    name: &'static str,
}

#[derive(Component, Debug, Clone, Copy, PartialEq, Eq, Default)]
enum MachineState {
    #[default]
    Idle,
    Running,
    Down,
}

/// Present only while a machine is down.
#[derive(Component)]
struct FaultReason(String);

/// Minutes spent in each state, filled in by a system.
#[derive(Component, Default)]
struct StateMinutes([u32; 3]);

/// A work order is an entity related to the machine that processes it.
#[derive(Component)]
struct WorkOrder {
    id: String,
    started_at: u32,
}

#[derive(Component)]
#[relationship(relationship_target = Assigned)]
struct AssignedTo(Entity);

#[derive(Component)]
#[relationship_target(relationship = AssignedTo)]
struct Assigned(Vec<Entity>);

/// One parsed line of the log, delivered to the systems as a message.
#[derive(Message, Debug, Clone)]
struct ShopEvent {
    minute: u32,
    kind: String,
    machine: String,
    argument: Option<String>,
}

#[derive(Resource, Default)]
struct Clock {
    minute: u32,
    previous: u32,
}
```

The systems are plain Bevy systems:

```rust
/// Time accounting: every machine accumulates the minutes since the last
/// event in the state it was in. Runs before the events are applied.
fn account_time(
    clock: Res<Clock>,
    mut machines: Query<(&MachineState, &mut StateMinutes)>,
) {
    let elapsed = clock.minute - clock.previous;
    for (state, mut minutes) in &mut machines {
        minutes.0[*state as usize] += elapsed;
    }
}

fn apply_events(
    mut events: MessageReader<ShopEvent>,
    mut commands: Commands,
    mut machines: Query<(Entity, &Machine, &mut MachineState, Option<&Assigned>)>,
) {
    for event in events.read() {
        let Some((entity, _, mut state, assigned)) = machines
            .iter_mut()
            .find(|(_, machine, ..)| machine.name == event.machine)
        else {
            continue;
        };
        match event.kind.as_str() {
            "start" => {
                let id = event.argument.clone().unwrap_or_default();
                commands.spawn((
                    WorkOrder {
                        id,
                        started_at: event.minute,
                    },
                    AssignedTo(entity),
                ));
                *state = MachineState::Running;
            }
            "done" => {
                // Despawning the order also removes it from `Assigned`.
                for order in assigned.into_iter().flat_map(Assigned::iter) {
                    commands.entity(order).despawn();
                }
                *state = MachineState::Idle;
            }
            "fault" => {
                let reason = event.argument.clone().unwrap_or_default();
                commands.entity(entity).insert(FaultReason(reason));
                *state = MachineState::Down;
            }
            "fixed" => {
                commands.entity(entity).remove::<FaultReason>();
                *state = MachineState::Running;
            }
            _ => {}
        }
    }
}

/// Change detection works without an `App`: this system sees exactly the
/// machines whose state was written since the schedule last ran.
fn report_changes(
    clock: Res<Clock>,
    machines: Query<
        (&Machine, &MachineState, Option<&FaultReason>),
        Changed<MachineState>,
    >,
) {
    for (machine, state, fault) in &machines {
        let reason = fault.map_or(String::new(), |f| format!(" ({})", f.0));
        println!(
            "{:>4} min  {:<6} -> {state:?}{reason}",
            clock.minute, machine.name
        );
    }
}
```

and a lifecycle observer reports completed work orders when they are despawned:

```rust
/// Lifecycle observer: runs when a work order is despawned (completed).
fn on_order_done(
    despawned: On<Despawn<WorkOrder>>,
    orders: Query<(&WorkOrder, &AssignedTo)>,
    machines: Query<&Machine>,
    clock: Res<Clock>,
) {
    if let Ok((order, assigned)) = orders.get(despawned.entity) {
        let machine = machines.get(assigned.0).map_or("?", |m| m.name);
        println!(
            "{:>4} min  {} finished on {machine} after {} min",
            clock.minute,
            order.id,
            clock.minute - order.started_at
        );
    }
}
```

The interesting part is `main`. The host program owns the loop; the ECS is a
data structure it updates once per input line:

```rust
fn main() {
    let mut world = World::new();
    world.init_resource::<Clock>();
    // Without an App there is no `add_message`: create the buffer ourselves.
    world.init_resource::<Messages<ShopEvent>>();
    world.add_observer(on_order_done);
    for name in ["Lathe", "Mill"] {
        world.spawn((
            Machine { name },
            MachineState::Idle,
            StateMinutes::default(),
        ));
    }

    let mut schedule = Schedule::default();
    schedule.add_systems((account_time, apply_events, report_changes).chain());

    // The host program's own loop: one iteration per log line.
    for line in SHIFT_LOG.lines() {
        let mut fields = line.split_whitespace();
        let minute: u32 = fields.next().and_then(|m| m.parse().ok()).expect("minute");
        let kind = fields.next().unwrap_or_default().to_string();
        let machine = fields.next().unwrap_or_default().to_string();
        let argument = fields.next().map(str::to_string);

        world.resource_mut::<Clock>().minute = minute;
        world.write_message(ShopEvent {
            minute,
            kind,
            machine,
            argument,
        });
        schedule.run(&mut world);

        // The two chores `App::update` would do for us:
        // 1. rotate the message buffers (a message lives for two updates),
        world.resource_mut::<Messages<ShopEvent>>().update();
        // 2. advance change ticks and clear the removed-components buffers.
        world.clear_trackers();
        world.resource_mut::<Clock>().previous = minute;
    }

    println!("\nShift summary (minutes)   idle  running  down  utilization");
    let mut machines = world.query::<(&Machine, &StateMinutes)>();
    for (machine, minutes) in machines.iter(&world) {
        let [idle, running, down] = minutes.0;
        let total = (idle + running + down).max(1);
        println!(
            "  {:<22} {idle:>6} {running:>8} {down:>5} {:>10.0} %",
            machine.name,
            100.0 * f64::from(running) / f64::from(total)
        );
    }
}
```

Without an `App`, two of its per-frame chores fall to you. `App::add_message`
creates the `Messages<T>` buffer and registers it for an update each frame; here
you create it with `init_resource` and call `update()` yourself. Messages are
double-buffered: each `update()` drops the messages written before the previous
call, so a reader that runs once per iteration never misses one. And `App::update` calls
`World::clear_trackers`, which advances the world's change tick and clears the
buffers behind `RemovedComponents`. Change detection itself (`Changed<T>`) works
anyway, because each system remembers the tick at which it last ran.

```sh
cargo run -p ecs-standalone
```

```text
$ cargo run -p ecs-standalone
   0 min  Mill   -> Idle
   0 min  Lathe  -> Running
   0 min  Mill   -> Running
  35 min  WO-101 finished on Lathe after 35 min
  35 min  Lathe  -> Idle
  36 min  Lathe  -> Running
  52 min  Mill   -> Down (spindle-overheat)
  80 min  Mill   -> Running
  95 min  WO-102 finished on Mill after 95 min
  95 min  Mill   -> Idle
  96 min  Mill   -> Running
 118 min  WO-103 finished on Lathe after 82 min
 118 min  Lathe  -> Idle
 125 min  Lathe  -> Running
 140 min  Lathe  -> Down (chuck-jam)
 171 min  Lathe  -> Running
 190 min  WO-104 finished on Mill after 94 min
 190 min  Mill   -> Idle
 215 min  WO-105 finished on Lathe after 90 min
 215 min  Lathe  -> Idle

Shift summary (minutes)   idle  running  down  utilization
  Mill                       51      161    28         67 %
  Lathe                      33      176    31         73 %
```

The first line shows a detail of change detection: on its first run, a system
sees every matching component as changed, because a newly added component counts
as a change. That is why Mill is reported as `Idle` at minute 0 although nothing
happened to it.

How much smaller is this than a Bevy app? Counting the distinct packages in the
dependency tree (`cargo tree -p <package> -e normal,build --prefix none`, sorted
and deduplicated, the package itself included):

| Package | Packages in the tree |
|-|-|
| `ecs-standalone` (`bevy_ecs`, `std` only) | 57 |
| `slim-headless` (5 Bevy features) | 111 |
| `twin-core` (course features) | 405 |
| `bevy-beyond-games-examples` | 420 |

A clean release build of `ecs-standalone` compiled 55 crates in 10 s (29 s of CPU
time) and produced a 1.5 MB binary. Most of the remaining tree is the procedural
macro machinery behind `#[derive(Component)]` (`syn`, `quote`, `proc-macro2`) and
the ECS's own small dependencies.

## Beyond this volume

This chapter ends Volume 1, and with it the part of the course that uses Bevy alone.
You now know the engine well enough to read a plugin's source and to judge what it
adds. The next two volumes put that to work on the ecosystem.

Volume 2, *Simulation, Physics and Devices*, takes the twin out of the computer. Its
first part replaces what this volume built by hand with the crates that do the job in
full: data formats and loading flows, random streams, saved scenarios, scripted
rules and tokio. Its second part adds physics with Avian. Its third part connects
the application to devices: industrial protocols, ESP32 microcontrollers running Rust
firmware, and Raspberry Pi boards, where a slim headless build like this chapter's
runs the twin at the edge, with a terminal dashboard for the operator (Volume 2,
Chapters 15 and 16). The volume closes with a real controller driving the simulated
plant, and with version 2 of the twin.

Volume 3, *Engineering Tools and Visualization*, builds the tools around such an
application: inspectors and a docked workbench, node graphs, cameras and input
actions, engineering geometry, vector graphics, large worlds and several users at
once.

## Common pitfalls

- **Building the workspace with mixed feature sets.** `cargo build --workspace`
  unifies features across all members: your slim crate is no longer slim, and
  Bevy is recompiled whenever the union changes. Use `-p`, `default-members`, or a
  separate workspace.
- **`[profile]` sections in member crates.** Only the workspace root's profiles
  count; Cargo ignores the others with a warning.
- **Shipping `dev` or `dynamic_linking`.** Both are development aids: file
  watching, debug names, a dynamic library that must travel with the binary.
- **Expecting `DefaultPlugins` to be headless.** With default features it opens a
  window. For services, use `MinimalPlugins` plus specific plugins, or compile
  windowing out.
- **Measuring build times on a busy machine.** Compile times scale with free cores;
  compare builds under the same conditions and report how you measured.
- **Mismatched `wasm-bindgen` versions.** The CLI and the crate must have the same
  version.

## Summary

- The `bevy` crate is a facade; its features select the sub-crates *and* the
  contents of `DefaultPlugins`. Start from `default-features = false` and a
  profile or collection (`default_app`, `3d`, `ui`) for focused builds.
- Features are unified per build. Build trimmed crates with `-p` and keep them out
  of workspace-wide builds.
- A headless Bevy service needs only a handful of features, and compiles in a
  fraction of the time of the full engine.
- For development: optimize dependencies (`opt-level = 3`) but not your own code,
  consider `dynamic_linking` and a fast linker; never ship those settings.
- For release: `lto`, `codegen-units = 1`, `strip` and `opt-level = "s"/"z"`
  trade build time for size and speed; measure on your own program.
- WebAssembly builds use `wasm32-unknown-unknown`, `wasm-bindgen` and a static
  file server; choose `webgl2` (default) or `webgpu`, and leave out features that
  need a file system, sockets or threads.
- `bevy_ecs` alone is a capable in-memory data model with systems, observers,
  relationships and change detection, usable from any Rust program.

## Exercises

1. **A slim twin server.** Create a variant of `twin-headless` that depends on a
   trimmed Bevy instead of the workspace dependency and still offers `--serve`.
   *Hint:* `twin-core` would need its own trimmed Bevy dependency too; start from
   `default_app` and add `bevy_remote` and `serialize`. Then compare the crate count
   and the Linux libraries with `slim-headless`'s: `bevy_remote` depends on
   `bevy_dev_tools`, which pulls in audio (ALSA), UI, picking and the renderer.
2. **Profile shoot-out.** Measure `slim-headless` with `opt-level = "s"` and
   `"z"`, with and without `panic = "abort"`, and compare both size and wall time
   of a longer run.
   *Hint:* `CARGO_PROFILE_RELEASE_OPT_LEVEL=z` and
   `CARGO_PROFILE_RELEASE_PANIC=abort`; raise `RUN_FOR` for the timing.
3. **Twin in the browser.** Build `twin-app` for `wasm32-unknown-unknown` with a
   web-specific feature set and serve it locally.
   *Hint:* a dependent crate cannot switch features off, so the twin crates need
   a Bevy dependency without `dev` and `bevy_remote` (a separate workspace for the
   web build keeps it from being unified with the native one). If `getrandom`
   still appears in `cargo tree --target wasm32-unknown-unknown`, enable its
   `wasm_js` feature, and check `wasm-bindgen --version` against `Cargo.lock`.
4. **ECS over stdin.** Change `ecs-standalone` to read the log from standard input
   and print a summary when the input ends.
   *Hint:* `std::io::stdin().lines()` instead of `SHIFT_LOG.lines()`; it yields
   `io::Result<String>`, so unwrap each line (or stop at the first error), and the
   rest of the loop body does not change.
5. **Feature audit.** Use `cargo tree -p twin-app -e features -i bevy` to find out
   which crate enables which Bevy feature in the course workspace.
   *Hint:* `-i` inverts the tree, so you see who pulls a crate in and with which
   features.
