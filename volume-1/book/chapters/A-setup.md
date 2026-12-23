# Appendix A · Setting Up Your Environment

This appendix gets you from a fresh machine to running every program in this volume.
It also collects tips for faster builds and for diagnosing the problems that most
often stop a first Bevy build.

## Rust

The course's code needs **Rust 1.100 or newer**: every volume's workspace declares it
as its `rust-version`. Bevy 0.20.1 alone would accept 1.97.1, but some crates of the
later volumes need a newer compiler. Bevy uses the 2024 edition; your own crates do
not have to. Install Rust with `rustup` from <https://rustup.rs>. If you already have
it, update:

```sh
rustup update stable
rustc --version     # must print 1.100.0 or newer
```

The course was written with Rust 1.99 and checked with 1.100. Nightly Rust is not
required anywhere.

## Platform dependencies

Bevy talks to the GPU, the windowing system, input devices and audio. That needs a
few native libraries and a working C toolchain for the linker.

### macOS

Install the Xcode Command Line Tools (or full Xcode):

```sh
xcode-select --install
```

Metal is the graphics backend; nothing else is needed.

> [!WARNING]
> After Xcode is installed **or updated**, linking fails until you accept the new
> license. The error message looks like *"You have not agreed to the Xcode license
> agreements"* and appears at the very end of a long linker command line. Run
> `sudo xcodebuild -license accept` once. If you cannot do that right away, pointing
> the build at the Command Line Tools works as a temporary workaround:
> `DEVELOPER_DIR=/Library/Developer/CommandLineTools cargo build`.

### Linux

On Debian and Ubuntu:

```sh
sudo apt-get install g++ pkg-config libx11-dev libasound2-dev libudev-dev libxkbcommon-x11-0
# Wayland support (enabled by default in Bevy):
sudo apt-get install libwayland-dev libxkbcommon-dev
```

On Fedora:

```sh
sudo dnf install gcc-c++ libX11-devel alsa-lib-devel systemd-devel
sudo dnf install wayland-devel libxkbcommon-devel
```

You also need a Vulkan driver for your GPU (for example `mesa-vulkan-drivers`,
`vulkan-intel` or `vulkan-radeon`). The file `docs/linux_dependencies.md` in the Bevy
repository lists more distributions and common error messages.

Headless programs that never create a window (most of Part II) still compile against
these libraries when you use the course workspace, because the workspace enables
Bevy's default features. Chapter 28 shows how to build a server binary that needs none
of them.

### Windows

Install the Visual Studio Build Tools with the "Desktop development with C++"
workload, then install Rust with `rustup`. DirectX 12 and Vulkan are both supported as
graphics backends. Under WSL 2, recent Windows versions include WSLg, which provides
the display and audio servers that Bevy needs; follow the Linux instructions inside
the WSL distribution.

## An editor

Any editor with **rust-analyzer** works well: VS Code with the rust-analyzer
extension, RustRover, Zed, Helix, Neovim or Emacs. Two tips specific to Bevy:

- Bevy uses many procedural macros (`#[derive(Component)]`, `bsn!`, ...). Make sure
  proc-macro expansion is enabled in rust-analyzer (it is by default), or completions
  inside derived types will be missing.
- Rust-analyzer builds the workspace in the background with its own target directory
  settings. On a large workspace like the course's, give it time after the first open.

## Getting and running the course code

The course repository has one directory per volume. This volume's is `volume-1/`:
it holds the book (`book/`) and the code (`code/`), a Cargo workspace of its own. The
tools that build and verify every volume are in `tools/` at the top. All Cargo
commands of this volume are run from `volume-1/code/`:

```sh
cd volume-1/code
cargo run --example ch01_hello_headless      # a headless example
cargo run --example ch01_hello_window        # a windowed example
cargo run -p twin-app --bin twin-app         # a binary from one of the crates
cargo test -p sim-testing                    # the tests of one crate
```

The first build compiles Bevy and its dependencies. Expect a few minutes on a fast
machine (about 3.5 minutes on the machine used to produce the course) and up to
15–20 minutes on an older laptop. After that, building a single example takes
seconds.

## Build settings and faster iteration

The workspace's `code/Cargo.toml` contains these profile settings:

```toml
[profile.dev]
opt-level = 1

[profile.dev.package."*"]
opt-level = 3
```

Bevy is slow when compiled without optimizations. Rendering stutters and simulations
crawl. The second section optimizes every *dependency* at the highest level even in
debug builds. Dependencies are compiled once and cached, so you pay for that only on
the first build. Your own code is compiled with light optimization (`opt-level = 1`),
which keeps rebuilds fast while still removing the worst debug-mode overhead.

A few more techniques, from most to least useful:

- **Dynamic linking.** Bevy can be linked as a shared library during development,
  which makes the link step of every rebuild much faster:
  `cargo run --example ch19_oscilloscope --features bevy/dynamic_linking`.
  Never ship a binary built this way. Note that toggling the feature recompiles Bevy
  once.
- **A faster linker.** On x86_64 Linux, recent toolchains already link with LLD;
  `mold` can be faster still, and on other Linux targets `mold` or `lld` link Bevy
  programs several times faster than the default `ld`. Configure it in
  `.cargo/config.toml` for your target. On macOS the default linker is already
  fast.
- **Fewer features.** Every Bevy feature you do not use is code you do not compile.
  See Chapter 28 and Appendix D.
- **Check instead of build.** `cargo check` type-checks without generating code. It
  is useful in a single-crate project, but it maintains a separate cache (*metadata*
  builds), so the first `cargo check` of a Bevy project takes as long as a build.

## Workspace features used by the course

The course enables a few optional Bevy features on top of the defaults, in
`[workspace.dependencies]` in `code/Cargo.toml`:

| Feature | Why the course enables it |
|---|---|
| `dev` | debug names for systems and components, developer tools, asset hot reloading |
| `bevy_remote` | the Bevy Remote Protocol (Chapter 17) |
| `pan_orbit_camera` | the built-in pan/orbit camera controller (Chapter 20 and later) |
| `bevy_feathers` | the Feathers widget set (Chapter 21) |
| `serialize` | serde support for Bevy types (Chapters 15, 16) |
| `bevy_settings` | persistent application settings (Chapter 26) |

The examples package also has a `screenshots` feature that is only used by the
course tooling (see below).

`code/Cargo.toml` also sets `default-members = ["examples"]`. Without it, a command
like `cargo run --example ...` in this multi-crate workspace would compile Bevy with
the *union* of the features requested by every crate, and recompile it whenever any
crate changed its features. With it, only the examples package is selected unless
you pass `-p`.

## The course tools

The `tools/` directory contains the scripts used to produce and verify the course.
You do not need them to follow the book, but they are handy. Each one takes
`--volume 1` to work on this volume only:

- `tools/run_examples.py` builds and runs every program. Each example carries a
  first-line directive such as `// harness: headless` or `// harness: window frame=120`.
  Headless programs must exit successfully on their own. Windowed programs are run
  with an automatic screenshot and exit.
- `tools/screenshot.py --volume 1 <example>` runs a windowed example, captures a
  screenshot at a given frame and exits. It uses Bevy's own CI-testing harness (the
  `bevy_ci_testing` feature, enabled through the examples' `screenshots` feature),
  driven by a small RON file passed in the `CI_TESTING_CONFIG` environment variable.
  This is a neat technique for your own projects too: it lets a CI job render
  reference images of a visualization without anyone at the keyboard.
- `tools/build_book.py` turns the Markdown sources into per-chapter Markdown files,
  with the code included, and a PDF of the whole volume. It needs Python 3.11+,
  `pandoc`, `typst` and Graphviz (`dot`).

## Troubleshooting

**The window opens but stays black, or the app panics while creating the GPU
device.** Bevy needs a working Vulkan (Linux/Windows), Metal (macOS) or DirectX 12
(Windows) driver. You can force a backend with the `WGPU_BACKEND` environment
variable (`vulkan`, `metal`, `dx12`, `gl`) to test whether a different driver path
works. In virtual machines without GPU passthrough, software rendering through
`gl` may be your only option.

**Assets are not found.** Bevy looks for an `assets/` directory next to the crate
manifest when you run through Cargo (it uses the `CARGO_MANIFEST_DIR` environment
variable), and next to the executable otherwise. Set `BEVY_ASSET_ROOT` to override.
For the course, assets live in `code/examples/assets/`.

**Too much or too little logging.** Bevy's `LogPlugin` (part of `DefaultPlugins`)
honors the `RUST_LOG` environment variable, for example
`RUST_LOG=info,wgpu=error cargo run --example ...`. Chapter 4 explains logging.

**Text shows empty boxes instead of characters.** Bevy's built-in font only covers
ASCII. Load a font with the characters you need; the course ships Fira Sans, Fira
Mono and Mona Sans in `code/examples/assets/fonts/`.

**Compile errors about traits you never heard of.** Read the first line of the error
and check every system parameter (Chapter 1, "Reading Bevy's compiler errors"), and
make sure the code you are adapting was written for Bevy 0.20 (Appendix C).
