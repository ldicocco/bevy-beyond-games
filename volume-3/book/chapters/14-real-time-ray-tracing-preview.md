# Chapter 14 · Real-Time Ray Tracing: A Preview

Chapter 13 ended with a still. Solari's path tracer rendered the hall with the light
that bounces off its floor, its walls and its roof, but it needed 6,000 samples per pixel,
almost two minutes, for one image. Solari's real-time mode ran on the same Mac at a few
milliseconds per frame, and its picture was too noisy to show anyone. What was missing
was a denoiser that runs on a Mac: Bevy's only denoiser for Solari is NVIDIA's DLSS ray
reconstruction, which needs an RTX card on Windows or Linux.

That denoiser now exists, though not yet in a Bevy release. On 25 October 2026, two and
a half weeks after Bevy 0.20, a pull request proposed **MetalFX ray reconstruction** for
Bevy's main branch: Apple's counterpart of DLSS ray reconstruction, which cleans up
Solari's image and can render it smaller and scale it up at the same time. This chapter
builds Bevy at that pull request, runs it on the book's Mac, and measures it, first on
the demo room of Bevy's own Solari example, then on Chapter 13's hall, which you can now
walk in real time with the light that bounces.

It is a different kind of chapter. Everything else in this volume is on Bevy 0.20 and on
crates released for it; this chapter is a look at what is coming, on code that is not
released and may still change. It shows what can be done today with an unreleased
dependency without disturbing the rest of a project, and it keeps its claims to what
was run.

> [!IMPORTANT]
> **A preview, checked on 26 October 2026.** This chapter runs on Bevy at an unreleased
> commit: `1d8c5af`, the head of Bevy's pull request #26306, on top of Bevy's main branch
> of 24 October. On 26 October the pull request was open and waiting for review, with no
> milestone: it may change before it is merged, and it may or may not be part of Bevy
> 0.21. Its code is a workspace of its own, `code/preview/`, so nothing else in this
> volume depends on it. Every output was run on an Apple M4 Pro (20-core GPU, macOS
> 27.0.1). The denoiser needs macOS 26 or later; Solari on a Mac needs an M3 or newer.
> When Bevy 0.21 is released, the chapter moves to the release.

**In this chapter you will learn:**

- why real-time ray tracing is noisy, and what a denoiser needs from the renderer to
  clean it up
- how to build against an unreleased Bevy beside a project on a released one, pinned so
  that every build is the same
- how to turn on Solari's real-time lighting and MetalFX ray reconstruction on a camera,
  and switch them while the app runs
- what changes for Chapter 13's hall when Solari reads rect lights
- what real-time ray tracing costs on a Mac at three output sizes, and how MetalFX's
  upscaling modes pay for the denoiser
- how to measure frame times offscreen so that the numbers repeat
- what a preview can promise, and what it cannot

## What is coming, and when

Bevy has no release dates; a version is released when its milestone is done. The last
four came 3.5 to just over 5 months apart:

| Version | Released | For Solari |
|---|---|---|
| 0.17 | 30 September 2025 | Solari introduced, with DLSS ray reconstruction |
| 0.18 | 13 January 2026 | specular materials and reflections, soft sun shadows |
| 0.19 | 19 June 2026 | mirrors and non-metals fixed, steadier over time |
| 0.20 | 8 October 2026 | runs on Apple Silicon through Metal, M3 or newer; no denoiser there |

If the rhythm holds, Bevy 0.21 comes early in 2027. Some of it is already on Bevy's main
branch, merged between 28 September and 5 October, after 0.20's branch was cut: Solari
reads point, spot and rect lights as light sources (pull request #25913), alpha-masked
materials (#25996) and double-sided ones (#25930). Unless they are reverted, these are in
0.21.

The denoiser is not merged. Pull request #26306, "Solari MetalFX Denoising support", was
opened on 25 October with an issue that explains it (#26307); its author says the
approach was agreed with Solari's maintainer. It follows Bevy's DLSS integration closely:

- a cargo feature, `metal_fx`, which builds nothing on other systems;
- a camera component, `MetalFx<MetalFxTemporalDenoisedScalerFeature>`, with a quality
  mode that says how much smaller Solari renders before MetalFX scales the image up;
- a resource, `MetalFxTemporalDenoisedScalerSupported`, present only when the GPU and
  the system support Apple's temporal denoised scaler;
- the textures Solari prepares for a denoiser, shared between DLSS and MetalFX.

It reaches MetalFX through a new crate, `metalfx_wgpu`, which its author keeps on GitHub.
A crate published on crates.io cannot depend on a git repository, so before a Bevy
release can contain the pull request, `metalfx_wgpu` must be released too, as
`dlss_wgpu` was for DLSS; the issue proposes moving it to Bevy's organization. Until
then, whether 0.21 has a denoiser for the Mac is an open question.

What runs where, on the Mac and elsewhere:

| Machine | Solari, Bevy 0.20 | With the pull request |
|---|---|---|
| Mac, M3 or newer, macOS 26 or later | real-time image noisy; path-traced stills | real-time image denoised (verified on an M4 Pro) |
| Mac, M3 or newer, macOS 15 | noisy; stills | noisy: the denoiser needs macOS 26 (not tested) |
| Mac, M1 or M2 | fails (Chapter 13) | fails |
| Windows or Linux, NVIDIA RTX | denoised by DLSS ray reconstruction | unchanged |
| AMD or Intel GPU with ray tracing | noisy, not verified | unchanged |
| Web | no Solari | no Solari |

This book's Mac is an M4 Pro, and nothing here was run on other Apple chips. Apple's
newer chips should run the same code; whether faster, and by how much, was not
measured.

## Why real-time ray tracing is noisy

Chapter 13's path tracer follows one random path of light per pixel and frame, and keeps
a running average. A single path is a poor estimate of the light that reaches a pixel;
the average of $N$ paths has an error that shrinks as $1/\sqrt{N}$. Halving the noise
takes four times the samples, which is why a clean still took 6,000 of them, and why the
path tracer starts over whenever the camera moves.

A real-time renderer has one frame. At 60 frames per second, it cannot wait for
thousands of samples, and things move between frames. Solari's real-time mode therefore
reuses what it can:

- **A world cache.** Light that arrives at a surface is stored in cells in world space,
  a few thousand cells updated per frame. A ray that hits a surface after its first
  bounce reads the light from the cell there instead of following the path further.
- **ReSTIR**, when switched on: each pixel reuses the light samples its neighbors found,
  and its own from the frame before, weighted so that the reuse does not skew the
  average ("mostly unbiased", in Bevy 0.20's release notes).

Both help, and neither is enough: the image still has one new sample per pixel and
frame. What remains is a job for a **denoiser**, which averages a pixel with others that
are likely to receive the same light, in the same frame and in earlier ones. To average
without blurring the picture, it must know what not to average across, and the renderer
tells it with **guides**, images it draws anyway:

- **depth and normals**, so that light is not averaged across an edge or a corner;
- **albedo**, the surface's own color, so that the denoiser smooths the light, not the
  texture under it (the light is the image divided by the albedo, and multiplied back
  afterward);
- **roughness**, so that a sharp reflection stays sharp;
- **motion vectors**, so that each pixel finds where its surface was in the last frame,
  and the history follows the motion.

A **ray reconstruction** denoiser, NVIDIA's for DLSS and Apple's in MetalFX, does this
with a trained model ("neural ray-reconstruction denoising", in the words of Bevy's
example), and does a second job in the same pass: it scales the image up.
The camera shifts by a fraction of a pixel every frame, so a few frames rendered at a
lower resolution together carry more detail than one, and the scaler reconstructs the
output size from them. Rendering a quarter of the pixels and scaling up is how such a
denoiser pays for itself.

![One frame of Solari with MetalFX ray reconstruction. The prepasses and Solari's lighting run at the render size, which a quality mode makes smaller than the output; the scaler denoises the noisy color with the guides and its history, and scales it to the output size, where tonemapping and post-processing follow.](../images/ch14-frame.svg)

## A workspace for an unreleased Bevy

Every other crate of this volume builds on Bevy 0.20.0 from crates.io. A workspace
defines Bevy once for all its crates and shares one lock file; a crate on another Bevy
among them would bring a second copy of the engine into the lock file and into the
builds, and the two copies' types do not mix: a component of one is not a component for
the other. A preview on another Bevy therefore gets a workspace of its own,
`code/preview/`, beside the chapters' workspace, as Volume 2's firmware and Volume 3's
twin pieces have:

```toml
# Bevy at one commit, never at a branch: the pull request's branch moves as it
# is reviewed. The version inside is still called 0.20.0-dev. Cargo.lock pins
# what Bevy pulls in from git as well (`metalfx_wgpu`, at the commit the
# chapter was tested with). The features are the chapters' workspace's,
# without `dev`: its file watcher wants an `assets` folder this crate does
# not have.
[workspace.dependencies.bevy]
git = "https://github.com/bevyengine/bevy"
rev = "1d8c5af35f8c372fb7586b2d5c32dcd29f90322e"
features = [
    "bevy_remote",
    "pan_orbit_camera",
    "bevy_feathers",
    "serialize",
    "bevy_settings",
]
```

Bevy comes from its repository, at one commit. A branch would be the wrong choice for
a pull request: its branch moves with every review, and a build next week would get
other code. The commit fixes Bevy itself, and `Cargo.lock` fixes the rest. Bevy's own
manifest at that commit takes `metalfx_wgpu` from a branch, which Cargo resolved to
commit `128d0c1` when the workspace was first built; the lock file records it, so it is
committed with the workspace. The version inside, `0.20.0-dev`, is what Bevy's main
branch calls itself between releases.

The chapter's crate adds the features it needs, and one more on Apple's systems only:

```toml
# Chapter 13's features for the hall (area lights, soft shadows, the fly
# camera, Solari), and `https`, for the demo room's scene, which Bevy's own
# example downloads.
bevy = { workspace = true, features = [
    "area_light_luts",
    "experimental_pbr_pcss",
    "free_camera",
    "bevy_solari",
    "https",
] }
wgpu = { workspace = true }

# MetalFX exists only on Apple's systems. On other machines the crate builds
# without it, and Solari's real-time image stays noisy there.
[target.'cfg(target_vendor = "apple")'.dependencies]
bevy = { workspace = true, features = ["metal_fx"] }
```

A target-specific dependency on the same crate adds its features on the targets it
names, and Cargo unifies them with the others: on a Mac, Bevy is built with `metal_fx`;
anywhere else, without it, and the crate still builds, with Solari's noisy image. Bevy's
MetalFX module is compiled for Apple's systems only in any case; the target-specific
feature also keeps `metalfx_wgpu` out of other builds altogether.

The hall is Chapter 13's, and so is its code. Copying `hall.rs` and its neighbors would
make two versions that drift apart; instead, the crate compiles Chapter 13's own files:

```rust
#[path = "../../../../crates/ch13-realistic-views/src/hall.rs"]
pub mod hall;
#[path = "../../../../crates/ch13-realistic-views/src/looks.rs"]
pub mod looks;
#[path = "../../../../crates/ch13-realistic-views/src/photo.rs"]
pub mod photo;
#[path = "../../../../crates/ch13-realistic-views/src/sky.rs"]
pub mod sky;
#[path = "../../../../crates/ch13-realistic-views/src/sun.rs"]
pub mod sun;
```

A `#[path]` attribute tells the compiler where a module's file is; the path is relative
to the file that declares the module. The same five files are compiled twice, once
against each Bevy, and the second build is a test of its own: nothing that Chapter 13's
hall, sky, looks and photo mode use changed between Bevy 0.20.0 and the main branch of
24 October. All five compiled unchanged, without a warning.

![The two workspaces. Chapter 13's source files belong to the chapters' workspace, on Bevy 0.20.0; the preview's crate compiles the same files against Bevy at the pull request's commit, next to its own modules.](../images/ch14-workspaces.svg)

The first build fetches Bevy's repository and compiles it. With the repository already
fetched, a build of the crate and its programs from an empty target directory took 3
minutes 25 seconds on the book's Mac and left 9.5 GB in the target directory. Change
nothing in the workspace's features casually: each feature set is a new build of Bevy,
and a preview's target directory is not shared with the chapters' (Volume 1, Chapter 28).

## Solari in real time, on a camera

Chapter 13 added only part of Solari, the scene and the path tracer, because the
real-time lighting switches every material to deferred rendering. Here the real-time
lighting is the point:

```rust
/// Adds Solari's scene and real-time lighting, and turns every
/// `RealtimeCamera` into a camera that uses them.
pub struct RealtimePlugin;

impl Plugin for RealtimePlugin {
    fn build(&self, app: &mut App) {
        // The whole group this time: the scene for rays and the real-time
        // lighting, which switches every material to deferred rendering.
        app.add_plugins(SolariPlugins)
            .add_systems(Startup, detect_support)
            .add_systems(
                PostUpdate,
                (enter_realtime_mode, apply_denoiser)
                    .chain()
                    .after(crate::looks::apply_quality),
            );
    }
}
```

On this Bevy, `SolariPlugins` is the scene for rays and the real-time lighting; the path
tracer is a plugin of its own, `PathtracingPlugin`. MetalFX needs no plugin from the
application: with the `metal_fx` feature, Bevy's anti-aliasing plugins, part of
`DefaultPlugins`, include it.

A camera opts in with a component that holds what can change while the app runs:

```rust
/// A camera that renders with Solari's real-time lighting. Change its fields
/// while the app runs; `apply_denoiser` follows.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct RealtimeCamera {
    pub denoiser: Denoiser,
    /// MetalFX's quality mode; ignored without the denoiser.
    pub upscale: Upscale,
    /// Solari's spatiotemporal reuse of light samples (off by default).
    pub restir: bool,
}

impl Default for RealtimeCamera {
    fn default() -> Self {
        RealtimeCamera {
            denoiser: Denoiser::MetalFx,
            upscale: Upscale::Native,
            restir: false,
        }
    }
}
```

```rust
/// What cleans up Solari's real-time image.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Denoiser {
    /// Nothing: the raw image, one sample per pixel and frame.
    None,
    /// MetalFX ray reconstruction, in one of its quality modes.
    #[default]
    MetalFx,
}
```

When it appears, the camera loses what Solari replaces and gets what Solari needs:

```rust
/// A new `RealtimeCamera` loses the rasterizer's screen-space effects, which
/// Solari replaces (and TAA's jitter would fight MetalFX's own), and gets
/// what Solari needs: no multisampling and a main texture its passes can
/// write to. `SolariLighting` brings the deferred, depth and motion-vector
/// prepasses with it.
fn enter_realtime_mode(
    mut commands: Commands,
    cameras: Query<(Entity, &RealtimeCamera), Added<RealtimeCamera>>,
) {
    for (camera, settings) in &cameras {
        commands
            .entity(camera)
            .remove::<(
                Quality,
                TemporalAntiAliasing,
                ScreenSpaceAmbientOcclusion,
                ContactShadows,
                Bloom,
            )>()
            .insert((
                SolariLighting {
                    restir: settings.restir,
                    ..default()
                },
                Msaa::Off,
                CameraMainTextureUsages::default().with(TextureUsages::STORAGE_BINDING),
            ));
    }
}
```

It is Chapter 13's photo mode for the real-time lighting, with one more reason to remove
temporal anti-aliasing: TAA shifts the camera by a fraction of a pixel every frame for its
own purposes, and so does MetalFX, with its own sequence. Two sets of shifts would fight.

### The denoiser, where it exists

MetalFX's types exist only where Bevy is built with `metal_fx`, which on this crate means
Apple's systems. The code that names them sits in a module that exists only there:

```rust
/// MetalFX's ray reconstruction as a camera component, on Apple's systems
/// only: elsewhere the module does not exist, and neither does the type.
#[cfg(target_vendor = "apple")]
mod metal_fx {
    use bevy::anti_alias::metal_fx::{
        MetalFx, MetalFxQualityMode, MetalFxTemporalDenoisedScalerFeature,
    };
    use bevy::prelude::*;

    use crate::denoise::Upscale;

    pub type RayReconstruction = MetalFx<MetalFxTemporalDenoisedScalerFeature>;

    pub fn ray_reconstruction(mode: Upscale) -> RayReconstruction {
        MetalFx {
            quality_mode: match mode {
                Upscale::Native => MetalFxQualityMode::Native,
                Upscale::Quality => MetalFxQualityMode::Quality,
                Upscale::Balanced => MetalFxQualityMode::Balanced,
                Upscale::Performance => MetalFxQualityMode::Performance,
            },
            ..default()
        }
    }
}
```

Whether the machine can denoise is known once the renderer has started: Bevy's
`MetalFxPlugin` asks the GPU while the app is built, and inserts
`MetalFxTemporalDenoisedScalerSupported` if Apple's scaler is there. A startup system
turns that into a resource every platform has:

```rust
/// Whether this machine can denoise: the `metal_fx` feature is built in, and
/// the GPU and the system support Apple's temporal denoised scaler (macOS 26
/// or later). Bevy's `MetalFxPlugin` decides that while the renderer starts,
/// and leaves a resource behind if so.
#[derive(Resource, Clone, Copy, Debug, PartialEq, Eq)]
pub struct DenoiserSupport(pub bool);

#[cfg(target_vendor = "apple")]
fn detect_support(
    mut commands: Commands,
    supported: Option<
        Res<bevy::anti_alias::metal_fx::MetalFxTemporalDenoisedScalerSupported>,
    >,
) {
    commands.insert_resource(DenoiserSupport(supported.is_some()));
}

#[cfg(not(target_vendor = "apple"))]
fn detect_support(mut commands: Commands) {
    commands.insert_resource(DenoiserSupport(false));
}
```

The quality modes are the scaler's presets. They are plain arithmetic, kept apart from
the GPU so that tests can check them anywhere:

```rust
/// MetalFX's quality modes: how much smaller than the output Solari renders,
/// per axis, before MetalFX denoises the image and scales it up.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Upscale {
    /// The output's size: denoising only.
    #[default]
    Native,
    /// Two thirds per axis, 44 % of the pixels.
    Quality,
    /// Half per axis, a quarter of the pixels.
    Balanced,
    /// A third per axis, a ninth of the pixels.
    Performance,
}

impl Upscale {
    pub const ALL: [Upscale; 4] = [
        Upscale::Native,
        Upscale::Quality,
        Upscale::Balanced,
        Upscale::Performance,
    ];

    /// The render size per axis, as a share of the output: the presets of
    /// `metalfx_wgpu` at the commit this chapter was tested with.
    pub fn scale(self) -> f32 {
        match self {
            Upscale::Native => 1.0,
            Upscale::Quality => 2.0 / 3.0,
            Upscale::Balanced => 0.5,
            Upscale::Performance => 1.0 / 3.0,
        }
    }

    /// The size Solari renders at for an output size, rounded per axis as
    /// `metalfx_wgpu` rounds it.
    pub fn render_size(self, output: UVec2) -> UVec2 {
        let s = self.scale();
        UVec2::new(
            (output.x as f32 * s).round().max(1.0) as u32,
            (output.y as f32 * s).round().max(1.0) as u32,
        )
    }

    /// The next mode that renders more pixels, if there is one.
    pub fn finer(self) -> Option<Upscale> {
        match self {
            Upscale::Native => None,
            Upscale::Quality => Some(Upscale::Native),
            Upscale::Balanced => Some(Upscale::Quality),
            Upscale::Performance => Some(Upscale::Balanced),
        }
    }
```

```rust
#[test]
fn render_sizes_follow_the_presets() {
    let hd = UVec2::new(1920, 1080);
    assert_eq!(Upscale::Native.render_size(hd), UVec2::new(1920, 1080));
    assert_eq!(Upscale::Quality.render_size(hd), UVec2::new(1280, 720));
    assert_eq!(Upscale::Balanced.render_size(hd), UVec2::new(960, 540));
    assert_eq!(Upscale::Performance.render_size(hd), UVec2::new(640, 360));
}
```

`metalfx_wgpu`'s `Auto` mode is `Balanced`. The example in the pull request uses
`Native`, which only denoises.

### Following the camera's settings

`apply_denoiser` keeps the camera's components in step with its `RealtimeCamera`, and
with its size:

```rust
/// Keeps a camera's denoiser in step with its `RealtimeCamera` and its size.
/// The quality mode needs the output size, which a camera knows only once
/// its target exists, and which a window can change; a mode MetalFX would
/// refuse at that size is replaced by `usable`'s.
#[allow(clippy::type_complexity)]
fn apply_denoiser(
    mut commands: Commands,
    mut cameras: Query<(
        Entity,
        &RealtimeCamera,
        &Camera,
        Option<&AppliedDenoiser>,
        Option<&mut SolariLighting>,
    )>,
    support: Option<Res<DenoiserSupport>>,
) {
    let supported = support.is_some_and(|s| s.0);
    for (entity, settings, camera, applied, solari) in &mut cameras {
        if let Some(mut solari) = solari
            && solari.restir != settings.restir
        {
            solari.restir = settings.restir;
        }
        let Some(output) = camera.physical_target_size() else {
            continue;
        };
        let denoiser = if supported {
            settings.denoiser
        } else {
            Denoiser::None
        };
        let wanted = AppliedDenoiser {
            denoiser,
            upscale: usable(output, settings.upscale),
            output,
        };
        if applied == Some(&wanted) {
            continue;
        }
        if wanted.upscale != settings.upscale && denoiser == Denoiser::MetalFx {
            warn!(
                "MetalFX refuses {} at {}x{}; using {}",
                settings.upscale.name(),
                output.x,
                output.y,
                wanted.upscale.name()
            );
        }
        let mut camera = commands.entity(entity);
        camera.insert(wanted);
        match denoiser {
            #[cfg(target_vendor = "apple")]
            Denoiser::MetalFx => {
                camera.insert(metal_fx::ray_reconstruction(wanted.upscale));
            }
            _ => {
                // MetalFX brought the jitter and the mip bias with it; the
                // raw image needs neither.
                #[cfg(target_vendor = "apple")]
                camera.remove::<metal_fx::RayReconstruction>();
                camera.remove::<(TemporalJitter, MipBias)>();
            }
        }
    }
}
```

Three details decide its shape:

- **The size is known late.** A camera knows its output size only once its target exists,
  a frame or two after it is spawned, and a window can change it at any time. Bevy
  rebuilds MetalFX's context when the size or the mode changes; the system only has to
  insert the component again, and it keeps what it applied in `AppliedDenoiser` to do so
  only when something changed.
- **MetalFX brings components and leaves them.** `MetalFx` requires `TemporalJitter` and
  `MipBias` (and the depth and motion-vector prepasses, which Solari has anyway). Removing
  `MetalFx` leaves them on the camera, still shifting it every frame; the raw image needs
  neither.
- **A mode can be refused at a size.** That is `usable`'s job, and a section of its own,
  below.

## The demo room

Bevy's own Solari example renders a small diorama from SEED's "pica pica" project, a
room with shelves, boxes and a robot that patrols it, with lights of its own. It is the
scene Solari's author measures with, and the one the pull request was tested on, so it
is the first scene here. `RoomPlugin` spawns it from Bevy's asset repository at a fixed
commit, over HTTPS (the `https` feature), with the sun and the robot's patrol of the
example. When a glTF scene has spawned, its meshes are made ready for rays:

```rust
/// When a glTF scene has spawned, every mesh in it joins the scene for rays,
/// in the form Solari reads. Three materials change as in Bevy's example:
/// the room's walls stop glowing, the robot's lights glow brightly (they
/// light the room), and its dark glass becomes opaque, which Solari needs.
fn ready_for_rays(
    ready: On<WorldInstanceReady>,
    children: Query<&Children>,
    parts: Query<(
        &Mesh3d,
        &MeshMaterial3d<StandardMaterial>,
        Option<&GltfMaterialName>,
    )>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut commands: Commands,
) {
    for part in children.iter_descendants(ready.entity) {
        let Ok((mesh, material, name)) = parts.get(part) else {
            continue;
        };
        if let Some(mut asset) = meshes.get_mut(&mesh.0) {
            make_ready_for_rays(&mut asset);
        }
        commands
            .entity(part)
            .insert(RaytracingMesh3d(mesh.0.clone()));
        let Some(mut material) = materials.get_mut(&material.0) else {
            continue;
        };
        match name.map(|n| n.0.as_str()) {
            Some("material") => material.emissive = LinearRgba::BLACK,
            Some("Lights") => {
                material.emissive =
                    LinearRgba::from(Color::srgb(0.941, 0.714, 0.043)) * 1_000_000.0;
                material.alpha_mode = AlphaMode::Opaque;
                material.specular_transmission = 0.0;
            }
            Some("Glass_Dark_01") => {
                material.alpha_mode = AlphaMode::Opaque;
                material.specular_transmission = 0.0;
            }
            _ => {}
        }
    }
}
```

`make_ready_for_rays` is Chapter 13's, from `photo.rs`, compiled here again. The three
material changes are the example's.

The program is short, because everything is in plugins:

```rust
fn main() {
    // As in Chapter 13: decide before the app exists.
    let support = probe_ray_tracing();
    if !support.is_supported() {
        println!("No real-time ray tracing on this machine: {support:?}");
        return;
    }
    App::new()
        .add_plugins((
            DefaultPlugins.set(WindowPlugin {
                primary_window: Some(Window {
                    title: "Solari in real time: the demo room".into(),
                    ..default()
                }),
                ..default()
            }),
            FreeCameraPlugin,
        ))
        .add_plugins((RoomPlugin, RealtimePlugin, ControlsPlugin))
        .add_systems(Startup, spawn_camera)
        .run();
}

fn spawn_camera(mut commands: Commands) {
    commands.spawn((
        Camera3d::default(),
        Camera {
            clear_color: ClearColorConfig::Custom(Color::BLACK),
            ..default()
        },
        room_camera_transform(),
        FreeCamera {
            walk_speed: 3.0,
            run_speed: 10.0,
            ..default()
        },
        // MetalFX at the window's size, ReSTIR off: the defaults.
        RealtimeCamera::default(),
    ));
}
```

The keys are the controls plugin's:

```rust
/// 1: denoiser on or off; 2: the next quality mode; R: ReSTIR on or off.
/// Not D or M: Bevy's free camera flies sideways with D and grabs the
/// cursor with M.
fn keys(input: Res<ButtonInput<KeyCode>>, mut cameras: Query<&mut RealtimeCamera>) {
    for mut camera in &mut cameras {
        if input.just_pressed(KeyCode::Digit1) {
            camera.denoiser = match camera.denoiser {
                Denoiser::None => Denoiser::MetalFx,
                Denoiser::MetalFx => Denoiser::None,
            };
        }
        if input.just_pressed(KeyCode::Digit2) {
            camera.upscale = camera.upscale.next();
        }
        if input.just_pressed(KeyCode::KeyR) {
            camera.restir = !camera.restir;
        }
    }
}
```

This chapter's commands run in `code/preview/`, not in `code/`:

```sh
cd code/preview
cargo run -p ch14-ray-tracing-preview --example ch14_solari_room
```

![`ch14_solari_room` after 900 frames, with MetalFX at the window's size. The robot is walking past the shelves on the left, and its yellow lights light the doorway's arch and the floor around it: light from a moving source, bouncing, in real time. The overlay's frame time is a window's with vsync, which cannot be shorter than the display's refresh period.](../images/screens/ch14_solari_room.png)

The same view without the denoiser and with it, rendered offscreen by `ch14_measure`
(below) at 1280×720; the robot has walked on between the two runs:

![The room without a denoiser: Solari's real-time image, 8.2 ms per frame offscreen.](../images/ch14-room-noisy.png)

![The same view with MetalFX ray reconstruction at the output's size: 16.2 ms per frame offscreen. The robot, on its patrol at the right, lights the floor around it.](../images/ch14-room-denoised.png)

The denoiser turns salt and pepper into a picture: the handwriting on the poster, the
clock, the shelves' shadows and the bounced light under the console are all there, as in
a path-traced still after thousands of samples, but in every frame. It is not free, as
the section on costs shows, and it has one characteristic weakness: what moves. Each
pixel's history follows the motion vectors, and where the robot was a moment ago, the
history still holds its light for a few frames; on the floor behind it, its yellow glow
trails by a short distance. A fast camera move smears the same way, for a moment. In
the modes that render fewer pixels, the trail was more visible.

## The hall in real time

Chapter 13's luminaires are two things at once: a rect light, which lights the hall for
the rasterizer, and a glowing panel of the right luminance, which Bevy 0.20's path tracer
sees instead, since Solari 0.20 ignores rect lights. On the main branch Solari reads rect
lights too. If both stayed in the scene for rays, every luminaire would shine twice.

One of the two must go, and there is a choice to make:

- **The rect light** is a light source Solari knows exactly: its position, size and
  power. Solari can sample it directly, aiming rays at it.
- **The panel** is twelve triangles that glow. Solari samples emissive triangles too,
  but they are a less direct description of the same light.

The preview keeps the rect lights, and keeps the panels on screen but out of the scene
for rays:

```rust
/// Every mesh of the presentation layer joins the scene for rays, except the
/// luminaires' panels when the rect lights do the lighting. Chapter 13's
/// `rays_for_presentation`, with that one exception.
#[allow(clippy::type_complexity)]
fn rays_for_hall(
    mut commands: Commands,
    entities: Query<
        (Entity, &Mesh3d, Option<&RenderLayers>, Has<Luminaire>),
        With<MeshMaterial3d<StandardMaterial>>,
    >,
    mut meshes: ResMut<Assets<Mesh>>,
    light: Res<LuminaireLight>,
) {
    let presentation = RenderLayers::layer(PRESENTATION);
    for (entity, mesh, layers, is_luminaire) in &entities {
        let layers = layers.unwrap_or(&RenderLayers::default()).clone();
        if !layers.intersects(&presentation) {
            continue;
        }
        if is_luminaire && *light == LuminaireLight::RectLights {
            continue;
        }
        if let Some(mut asset) = meshes.get_mut(&mesh.0) {
            make_ready_for_rays(&mut asset);
        }
        commands
            .entity(entity)
            .insert(RaytracingMesh3d(mesh.0.clone()));
    }
}
```

`LuminaireLight::Panels` does the opposite, as Chapter 13's photo mode did: the panels
join the scene, and the rect lights' intensity goes to zero. The camera gets the photo
mode's exposure and sky:

```rust
/// As in Chapter 13's photo mode: the sky's light at full strength, since
/// rays know where the roof is, and one stop less exposure, for the light
/// that bounces off floor, walls and roof.
fn camera_for_rays(
    mut commands: Commands,
    cameras: Query<
        Entity,
        (Added<RealtimeCamera>, With<AtmosphereEnvironmentMapLight>),
    >,
) {
    for camera in &cameras {
        commands.entity(camera).insert((
            Exposure { ev100: 10.0 },
            // Inserted again, so that its intensity is read again.
            AtmosphereEnvironmentMapLight::default(),
        ));
    }
}
```

The sun's shadow maps go too: Solari traces the sun's shadows, and maps would only cost.
The program is Chapter 13's hall with the real-time lighting:

```rust
fn main() {
    let support = probe_ray_tracing();
    if !support.is_supported() {
        println!("No real-time ray tracing on this machine: {support:?}");
        return;
    }
    App::new()
        .add_plugins((
            DefaultPlugins.set(WindowPlugin {
                primary_window: Some(Window {
                    title: "Solari in real time: the hall".into(),
                    ..default()
                }),
                ..default()
            }),
            FreeCameraPlugin,
        ))
        // The rasterizer's stand-in for bounced light: rays compute it now.
        .insert_resource(GlobalAmbientLight::NONE)
        .add_plugins((HallPlugin, SkyPlugin, LooksPlugin))
        .add_plugins((HallRaysPlugin, RealtimePlugin, ControlsPlugin))
        .add_systems(Startup, spawn_camera)
        .run();
}

fn spawn_camera(mut commands: Commands) {
    commands.spawn((
        // Chapter 13's presentation camera; `RealtimeCamera` takes off what
        // Solari replaces.
        presentation_camera(Quality::High),
        hall_eye(),
        FreeCamera {
            walk_speed: 2.0,
            run_speed: 8.0,
            ..default()
        },
        RealtimeCamera::default(),
    ));
}
```

```sh
cargo run -p ch14-ray-tracing-preview --example ch14_hall_realtime
```

![`ch14_hall_realtime` after 900 frames, from Chapter 13's photo position, with MetalFX at the window's size. Light from the skylights and the windows reaches the floor, the walls and the shaded sides of the machines, in a window that holds 60 frames per second.](../images/screens/ch14_hall_realtime.png)

From Chapter 13's photo position, at 1280×720, the raw real-time image, the denoised
one, and the path tracer's, rendered on the same Bevy by Chapter 13's photo mode,
unchanged:

![The hall without a denoiser, 9.8 ms per frame offscreen at 1280×720.](../images/ch14-hall-noisy.png)

![With MetalFX at the output's size: 17.9 ms per frame.](../images/ch14-hall-denoised.png)

![The reference: Chapter 13's photo mode on this Bevy, 3,000 samples at 19.4 ms each, lit by the luminaires' panels. The grain is the path tracer's own, after a minute of accumulating.](../images/ch14-hall-path.png)

The denoised image is clean and close to the reference, and how close can be measured.
The mean brightness of a few regions of the saved images, on their 0 to 255 scale:

| Region | Path tracer | MetalFX | No denoiser |
|---|---|---|---|
| back wall | 172.2 | 172.1 | 134.8 |
| floor in the sun from the skylights | 240.0 | 221.2 | 156.1 |
| floor in the sun from the windows | 163.9 | 155.7 | 119.6 |
| side of the nearest machine | 205.6 | 190.2 | 127.7 |
| whole image | 169.8 | 164.1 | 121.7 |

The back wall, lit only by light that bounced, agrees to a tenth of a step, although the
reference is lit by the luminaires' panels and the real-time image by their rect lights:
Chapter 13 made the two the same light. Where the sun shines directly, the real-time
image is 5 to 8 percent darker and the sun patches have soft edges, and the side of the
machine, which the sunlit floor lights, follows. The raw image looks a quarter darker
still, which is not missing light: averaging noise after the sRGB curve, with the
brightest samples clipped at white, gives a lower number than averaging the light
(Common pitfalls). ReSTIR closes most of the remaining gap, as the section on costs
shows.

## What it costs

### Measuring offscreen

A frame time read from a window is easy to get and hard to trust on a Mac. While
measuring for this chapter, three things got in the way:

- **Bevy holds an unfocused window to 60 updates per second.** `WinitSettings::game()`,
  the default, updates continuously only while the window has the focus. Click into
  another application during a run, and every frame takes 16.7 ms.
- **A window in front still locked to the display's 60 Hz for stretches**, even with
  vsync off and `WinitSettings::continuous()`. The cause was not found.
- **The first seconds measure nothing.** While the scene downloads and pipelines
  compile, a frame has almost nothing to draw: offscreen at 1920×1080 without a
  denoiser, the first 700 frames of the demo room took about 2.4 ms each, and the frames
  after them 12.5 ms.

`ch14_measure` therefore renders into an image, without a window, and makes the CPU
wait for the GPU at the end of every frame:

```rust
/// Makes the CPU wait for the GPU at the end of every frame. A window paces
/// an app through its swap chain; offscreen, nothing does, and the CPU would
/// run ahead of the GPU until some queue fills. With the wait, a frame's
/// time is its CPU time plus its GPU time, without overlap: a little more
/// than in a window, but the same from run to run.
pub struct WaitForGpuPlugin;

impl Plugin for WaitForGpuPlugin {
    fn build(&self, app: &mut App) {
        app.sub_app_mut(RenderApp)
            .add_systems(Render, wait_for_gpu.in_set(RenderSystems::Cleanup));
    }
}

/// The frame's work was submitted in `RenderSystems::Render`, just before.
fn wait_for_gpu(render_device: Res<RenderDevice>) {
    let _ = render_device.poll(PollType::Wait {
        submission_index: None,
        timeout: None,
    });
}
```

and measures only after a warm-up in seconds:

```rust
/// Records frame times once the warm-up is over. The warm-up is a duration,
/// not a number of frames: while assets download and pipelines compile, a
/// frame has almost nothing to draw and takes 2 ms, so 300 frames can be
/// over before the scene is.
#[derive(Resource, Debug)]
pub struct FrameTimer {
    pub warmup: Duration,
    pub frames: usize,
    started_at: Option<u32>,
    times_ms: Vec<f64>,
}

impl FrameTimer {
    pub fn new(warmup: Duration, frames: usize) -> FrameTimer {
        FrameTimer {
            warmup,
            frames,
            started_at: None,
            times_ms: Vec::with_capacity(frames),
        }
    }

    /// The frame on which measuring began, once it has.
    pub fn started_at(&self) -> Option<u32> {
        self.started_at
    }

    pub fn is_done(&self) -> bool {
        self.times_ms.len() >= self.frames
    }

    pub fn stats(&self) -> Option<FrameStats> {
        FrameStats::from_times(&self.times_ms)
    }
}

/// Adds `record_frame_times` for a `FrameTimer` resource.
pub struct FrameTimerPlugin;

impl Plugin for FrameTimerPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Last, record_frame_times);
    }
}

fn record_frame_times(
    timer: Option<ResMut<FrameTimer>>,
    time: Res<Time<Real>>,
    frame: Res<FrameCount>,
) {
    let Some(mut timer) = timer else {
        return;
    };
    if timer.started_at.is_none() {
        if time.elapsed() >= timer.warmup {
            timer.started_at = Some(frame.0);
        }
        return;
    }
    if !timer.is_done() {
        timer.times_ms.push(time.delta_secs_f64() * 1000.0);
    }
}
```

The price is that the CPU and the GPU no longer overlap. In a window in front, Bevy
prepares the next frame on the CPU while the GPU draws the last one; here the two take
turns. The numbers below are therefore higher than in a window: Bevy's own Solari
example, the demo room with MetalFX at 1280×720, took 15.2 ms per frame offscreen and
about 11.5 ms in a focused window in front, on the same Bevy commit. In exchange, a run
repeats within a tenth of a millisecond.

```sh
cargo run -p ch14-ray-tracing-preview --example ch14_measure
```

```text
room 1280x720 MetalFX native (1280x720): mean 15.83 ms, median 15.79, p10 15.15, p90 16.57 (1000 frames)
```

### Three sizes, five modes

`--all` runs every scene, size and mode, each in a process of its own, so that no run
inherits another's pipelines, caches or GPU clocks:

```rust
/// Every scene, size and denoiser, each in a process of its own, so that no
/// run inherits another's pipelines, caches or GPU clocks. Prints a table of
/// the mean frame times.
fn run_all(restir: bool) {
    let me = std::env::current_exe().expect("the program's own path");
    let sizes = ["1280x720", "1920x1080", "2560x1440"];
    let modes = ["none", "native", "quality", "balanced", "performance"];
    println!(
        "{:<6} {:<10} {:>8} {:>8} {:>8} {:>9} {:>12}",
        "scene", "size", "none", "native", "quality", "balanced", "performance"
    );
    for scene in ["room", "hall"] {
        for size in sizes {
            let mut row = format!("{scene:<6} {size:<10}");
            for (i, mode) in modes.iter().enumerate() {
                let mut command = Command::new(&me);
                command.args(["--scene", scene, "--size", size, "--denoiser", mode]);
                if restir {
                    command.arg("--restir");
                }
                let output = command.output().expect("cannot run a measurement");
                let line = String::from_utf8_lossy(&output.stdout);
                let mean = line
                    .split("mean ")
                    .nth(1)
                    .and_then(|rest| rest.split(' ').next())
                    .unwrap_or("failed");
                // A mode MetalFX refused at this size ran as the next finer.
                let fell_back = *mode != "none"
                    && *mode != "native"
                    && !line.contains(&format!("MetalFX {mode} "));
                let cell = if fell_back {
                    format!("{mean}*")
                } else {
                    mean.to_string()
                };
                let width = [8, 8, 8, 9, 12][i];
                row.push_str(&format!(" {cell:>width$}"));
            }
            println!("{row}");
        }
    }
    println!(
        "Mean frame time in ms; * ran as the next finer mode, which MetalFX accepts."
    );
}
```

```sh
cargo run -p ch14-ray-tracing-preview --example ch14_measure -- --all
```

```text
scene  size           none   native  quality  balanced  performance
room   1280x720       8.39    16.26    10.65      8.23         6.43
room   1920x1080     13.12    29.87    17.14     12.74         8.86
room   2560x1440     21.13    49.52    26.46     18.38       18.53*
hall   1280x720       9.70    18.08    11.50      9.09         7.04
hall   1920x1080     16.71    34.48    19.35     13.96         9.61
hall   2560x1440     26.67    57.98    30.29     20.56       20.55*
Mean frame time in ms; * ran as the next finer mode, which MetalFX accepts.
```

The 30 runs took 13 minutes 40 seconds. Read across a row, the table says three things.

**At the output's size, the denoiser costs as much as the rest of the frame, or more.**
`native` minus
`none` is what MetalFX adds: 7.9, 16.8 and 28.4 ms for the room at the three sizes, 8.4,
17.8 and 31.3 ms for the hall. That is about 8 ms per million output pixels, on both
scenes and at every size: at 1280×720 nearly as much as the whole rest of the frame,
from 1920×1080 up more.

**`Balanced` pays for it.** Solari renders a quarter of the pixels, and the frame costs
what the raw, noisy image costs at the full size: 12.7 against 13.1 ms for the room at
1920×1080, 14.0 against 16.7 ms for the hall. At 2560×1440 it is clearly cheaper than
no denoiser at all. `Quality` sits between, `Performance` is the cheapest, and what the
modes cost in sharpness is the next section's question.

**A frame at 60 Hz has 16.7 ms.** Offscreen, with the CPU and the GPU taking turns, the
hall fits in `Balanced` at 1280×720 and 1920×1080 and not at 2560×1440, and in `Native`
not at all; in a window in front, where they overlap, every number is lower (Bevy's own
example of the room: 15.2 ms offscreen, 11.5 ms in a window). A 30 Hz view has 33.3
ms: enough for the room in `Native` at 1920×1080 (29.9 ms), not quite for the hall
(34.5 ms).

For scale, and no more: Solari's author measured DLSS ray reconstruction at about 6 ms
on an NVIDIA RTX 3080, for a 3200×1800 output rendered at 1600×900, on Bevy 0.18. That
is a desktop graphics card of another class, on another Bevy; the two numbers say that
the denoiser is a large part of the frame on both, not which one is faster.

### What the modes look like

The same region of the hall at 1920×1080 in each mode, with the path tracer's reference
first (3,000 samples, still grainy at this size):

![The path tracer, 3,000 samples per pixel.](../images/ch14-modes-path.png)

![`Native`: 34.7 ms per frame.](../images/ch14-modes-native.png)

![`Balanced`, rendered at 960×540: 13.7 ms.](../images/ch14-modes-balanced.png)

![`Performance`, rendered at 640×360: 9.5 ms.](../images/ch14-modes-performance.png)

Every mode keeps the edges of the machines, the columns and the window frames, which the
G-buffer draws sharply at any size. What the modes lose is direct light, whose edges must
be reconstructed from noise: `Native`'s sun patches are soft but whole, `Balanced`'s
fainter, and the sun from the windows half gone; `Performance` loses most of both, and
the window frames show specks. The bounced light, smooth anyway, looks the same in all
four.

### ReSTIR

ReSTIR has been off by default since Bevy 0.20. Without a denoiser it is expensive: the
hall at 1920×1080 goes from 16.7 to 30.4 ms per frame, the room from 13.1 to 24.0 ms. It
works at the render size, so with MetalFX its price depends on the mode:

| At 1920×1080 | Without ReSTIR | With ReSTIR |
|---|---|---|
| room, no denoiser | 13.1 ms | 24.0 ms |
| room, `Native` | 29.9 ms | 39.1 ms |
| room, `Balanced` | 12.7 ms | 14.7 ms |
| hall, no denoiser | 16.7 ms | 30.4 ms |
| hall, `Native` | 34.5 ms | 47.3 ms |
| hall, `Balanced` | 14.0 ms | 16.8 ms |

The left column is `--all`'s, the right one six runs with `--restir`, for example:

```sh
cargo run -p ch14-ray-tracing-preview --example ch14_measure -- \
    --scene hall --size 1920x1080 --denoiser balanced --restir
```

What ReSTIR buys is direct light. Each pixel reuses the samples of the sun and the
luminaires that its neighbors and its own past found, so its estimate of the light that
arrives directly is better before the denoiser starts, and the denoiser has less to
guess:

![`Balanced` with ReSTIR, the same region: 16.8 ms per frame. The sun patches are back with their edges, and so is the sun from the windows.](../images/ch14-modes-balanced-restir.png)

| Region, at 1920×1080 | Path tracer | `Native` | `Native`, ReSTIR | `Balanced` | `Balanced`, ReSTIR |
|---|---|---|---|---|---|
| floor, sun from the skylights | 240.0 | 222.6 | 239.6 | 219.8 | 239.5 |
| floor, sun from the windows | 162.9 | 155.4 | 167.4 | 157.2 | 173.8 |
| back wall | 172.2 | 171.6 | 178.3 | 172.0 | 178.3 |
| side of the nearest machine | 205.5 | 190.9 | 196.4 | 190.2 | 196.3 |
| whole image | 169.8 | 164.5 | 169.8 | 164.0 | 169.4 |

With ReSTIR the sunlit floor and the whole image agree with the path tracer to within
half a step; the walls come out a little brighter than the reference, the machines'
sides a little darker. For the hall, `Balanced` with ReSTIR is the setting to choose:
the picture closest to the reference of all the settings measured here, at 16.8 ms per
frame offscreen at 1920×1080, about one frame of a 60 Hz display (a window in front,
where CPU and GPU overlap, is faster; this setting was not measured there).

## When MetalFX refuses a size

Measuring `Performance` mode at 2560×1440 did not give a number. It gave a panic:

```text
thread 'Compute Task Pool (5)' panicked at .../crates/bevy_anti_alias/src/metal_fx/prepare.rs:75:26:
Failed to create MetalFxRenderContext: UnsupportedScale { scale: 3.0011723, min: 1.0, max: 3.0 }
```

MetalFX's temporal denoised scaler upscales by at most 3 per axis on this Mac, as macOS
reports it. `Performance` renders a third of the output, rounded to whole pixels: 2560 / 3
is 853.33, rounded to 853, and 2560 / 853 is 3.0012. `metalfx_wgpu` allows 0.001 beyond
the limit for rounding, not 0.0012, and Bevy's code calls `expect` on the error. Every
width or height that is one more than a multiple of 3, and under about 3,000 pixels,
fails the same way: 2560, 1600, 1366, 1024. 1920 and 1080 divide by 3, which is why
`Performance` works at full HD.

A preview's bugs are part of using it. The crate checks a mode before it uses it, and
falls back to the next one with more pixels:

```rust
/// The largest upscale per axis that MetalFX's temporal denoised scaler
/// accepts on the author's M4 Pro, as macOS reports it
/// (`supportedInputContentMaxScaleForDevice`); the smallest is 1.
pub const MAX_UPSCALE: f32 = 3.0;
/// How far beyond the limits `metalfx_wgpu` lets a rounded size go.
pub const SCALE_TOLERANCE: f32 = 1e-3;

/// Whether MetalFX accepts rendering at `render` for an output of `output`.
pub fn accepts(output: UVec2, render: UVec2) -> bool {
    let per_axis = [
        output.x as f32 / render.x as f32,
        output.y as f32 / render.y as f32,
    ];
    per_axis
        .iter()
        .all(|s| *s + SCALE_TOLERANCE >= 1.0 && *s - SCALE_TOLERANCE <= MAX_UPSCALE)
}

/// The mode to use for an output size: the one asked for, or the next one
/// with more pixels whose rounded size MetalFX accepts. Bevy at the pull
/// request's head does not fall back: it panics with "Failed to create
/// MetalFxRenderContext: UnsupportedScale".
pub fn usable(output: UVec2, wanted: Upscale) -> Upscale {
    let mut mode = wanted;
    while !accepts(output, mode.render_size(output)) {
        match mode.finer() {
            Some(finer) => mode = finer,
            None => break,
        }
    }
    mode
}
```

and a test documents the arithmetic, so that it fails the day the presets or the limit
change:

```rust
#[test]
fn performance_mode_breaks_on_sizes_one_above_a_multiple_of_three() {
    // 1920 and 1080 divide by 3; MetalFX upscales by exactly 3.
    let hd = UVec2::new(1920, 1080);
    assert!(accepts(hd, Upscale::Performance.render_size(hd)));

    // 2560 = 3 * 853 + 1: the render width rounds down to 853, and
    // 2560 / 853 = 3.0012 is more than MetalFX allows.
    let qhd = UVec2::new(2560, 1440);
    let render = Upscale::Performance.render_size(qhd);
    assert_eq!(render, UVec2::new(853, 480));
    assert!(qhd.x as f32 / render.x as f32 > MAX_UPSCALE);
    assert!(!accepts(qhd, render));

    // So do other common widths: 1600, 1366, 1024.
    for width in [1600, 1366, 1024] {
        let output = UVec2::new(width, 900);
        assert!(!accepts(output, Upscale::Performance.render_size(output)));
    }
    // Above about 3,000 pixels the rounding error falls within the
    // tolerance: 3025 / 1008 = 3.0010.
    let wide = UVec2::new(3025, 1890);
    assert!(accepts(wide, Upscale::Performance.render_size(wide)));
}

#[test]
fn usable_falls_back_to_the_next_finer_mode() {
    let qhd = UVec2::new(2560, 1440);
    assert_eq!(usable(qhd, Upscale::Performance), Upscale::Balanced);
    assert_eq!(usable(qhd, Upscale::Balanced), Upscale::Balanced);
    let hd = UVec2::new(1920, 1080);
    assert_eq!(usable(hd, Upscale::Performance), Upscale::Performance);
}
```

```sh
cargo test -p ch14-ray-tracing-preview --test denoise
```

```text
running 5 tests
test every_other_mode_is_accepted_at_common_sizes ... ok
test names_round_trip_and_modes_cycle ... ok
test performance_mode_breaks_on_sizes_one_above_a_multiple_of_three ... ok
test render_sizes_follow_the_presets ... ok
test usable_falls_back_to_the_next_finer_mode ... ok

test result: ok. 5 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
```

The bug is in the pull request at its head, `1d8c5af`. Rounding the render size up, or
falling back instead of panicking, would fix it; check whether it is fixed before keeping
`usable`'s workaround.

## What a preview cannot promise

- **The names.** `MetalFx<MetalFxTemporalDenoisedScalerFeature>`, the quality modes, the
  `metal_fx` feature and the resource are the pull request's at one commit. Review may
  rename them; this chapter's crate names them in one module, `realtime::metal_fx`, so a
  rename changes one place.
- **The release.** The pull request needs review, and `metalfx_wgpu` a release on
  crates.io. Bevy 0.21 may ship without it; then the denoiser waits for a later version,
  and this chapter keeps its pinned commit until then.
- **The hardware.** Everything here ran on one Mac. Solari needs an M3 or newer; the
  denoiser macOS 26 or later and a GPU whose scaler macOS supports. DLSS was not run for
  this book (there is no NVIDIA machine), and AMD and Intel GPUs have no denoiser in Bevy.
- **The twin.** Volume 3's twin stays on Bevy 0.20 in this edition: Chapter 16's tool
  has no real-time ray-traced view. With Bevy 0.21 and the denoiser, its presentation
  look could gain one, built from this chapter's `RealtimeCamera` and `hall_rays`.

When Bevy 0.21 is released, the preview moves to it: the workspace's Bevy becomes
`version = "0.21.0"`, `metalfx_wgpu` comes from crates.io through Bevy, every program and
test is run again, and this chapter's numbers are measured again.

## When not to use real-time ray tracing

**When a still will do.** Documents, reviews and image sequences need no real time:
Chapter 13's path tracer computes the light without a denoiser's guesses, and the result
is a reference rather than an approximation.

**When color is data.** As in Chapter 13: a view where color encodes a value stays
unlit.

**On machines without it.** M1 and M2 Macs, GPUs without ray tracing, the web, and
operator panels on small boards: keep the rasterized presentation view as the default
and the real-time ray-traced one as an option, decided before the app is built, as
Chapter 13's `probe_ray_tracing` does.

**For lighting calculations.** A denoiser reconstructs a plausible image from very few
samples. That is a good picture, and an even weaker basis for a measurement than the
path tracer.

## Common pitfalls

- **A luminaire that is a rect light and a glowing panel shines twice** under Solari on
  Bevy's main branch, which reads rect lights. Keep one of the two in the scene for rays.
- **A window's size is in logical pixels.** On a display with a scale factor of 2, a
  1280×720 window is 2560×1440 physical pixels, and MetalFX denoises four times as many:
  the demo room takes 16.3 ms per frame at 1280×720 and 49.5 ms at 2560×1440, offscreen.
  The overlay shows the physical sizes.
- **`MetalFx` leaves `TemporalJitter` and `MipBias` behind** when it is removed. The raw
  image then still shakes by a fraction of a pixel; remove them with it.
- **TAA and MetalFX each jitter the camera.** Remove `TemporalAntiAliasing` from a camera
  that gets `MetalFx`.
- **`Performance` mode panics at many common sizes** at the pull request's head: a width
  or height that is one more than a multiple of 3, under about 3,000 pixels. Check the
  size first, as `denoise::usable` does.
- **The denoiser remembers.** After a cut to another view, the history no longer fits:
  set `MetalFx::reset` for that frame. Objects that move leave a short trail.
- **Noise looks darker than it is.** The mean of a noisy image's sRGB values is lower than
  the sRGB value of its mean light, and the brightest samples clip at white. Compare
  images after denoising, or in linear light.
- **Offscreen, nothing paces the CPU.** Without a wait for the GPU, the CPU runs ahead
  until a queue fills, and frame times mean little. With it, they include the GPU's work
  but no overlap.
- **Warm up in seconds, not frames.** While assets download, frames take 2 ms, and a
  warm-up of a few hundred frames is over before the scene is there.
- **Keys collide with Bevy's free camera,** which flies sideways with D and grabs the
  cursor with M (and looks around while the right mouse button is held). This chapter's
  controls are 1, 2 and R.
- **An unfocused window updates at 60 Hz** with Bevy's default `WinitSettings::game()`.
  Measure offscreen, or use `WinitSettings::continuous()` and keep the window in front.
- **Pin a commit, not a branch,** for an unreleased dependency, and commit `Cargo.lock`,
  which pins what that dependency takes from git.
- **`SolariPlugins` has no path tracer on this Bevy,** and `RaytracingScenePlugin` must
  not be added twice: Chapter 13's `PhotoModePlugin` adds it with the path tracer, and
  `SolariPlugins` with the real-time lighting. An app takes one or the other.

## Summary

- Real-time ray tracing has one new sample per pixel and frame. Solari reuses light
  through a world cache and, optionally, ReSTIR; what remains is noise, and a denoiser's
  job.
- A ray reconstruction denoiser smooths the light, not the picture, guided by depth,
  normals, albedo, roughness and motion vectors, with a history of earlier frames; it
  scales the image up in the same pass, which pays for it.
- Bevy's pull request #26306 adds MetalFX ray reconstruction for the Mac: the `metal_fx`
  feature, `MetalFx<MetalFxTemporalDenoisedScalerFeature>` on the camera, and
  `MetalFxTemporalDenoisedScalerSupported` when macOS 26 or later supports it. On
  26 October it was open; Bevy 0.21 may or may not have it.
- An unreleased Bevy gets a workspace of its own, pinned to a commit, with `Cargo.lock`
  committed. `#[path]` modules compile another workspace's files without copying them.
- On an M4 Pro, MetalFX at the output's size costs about 8 ms per million output
  pixels; `Balanced` costs what the raw image costs and keeps the picture's edges; with
  ReSTIR it matches the path tracer's light, at 16.8 ms per frame for the hall at
  1920×1080, offscreen.
- Chapter 13's hall runs in real time with rect lights as Solari's light sources, close
  to the path tracer's image; its luminaires' panels leave the scene for rays.
- Measure offscreen with a wait for the GPU and a warm-up in seconds; expect a window in
  front to be faster, and an unfocused one to stop at 60 Hz.
- A preview's code can break: `Performance` mode panics at common sizes at the pull
  request's head, and a check before use avoids it.

## Exercises

1. **A camera cut.** Add a key to `ch14_hall_realtime` that jumps the camera from one end
   of the line to the other. What does the first second after the jump look like, and
   what changes when the same key also sets `MetalFx::reset`?
   *Hint:* `reset` is a field of the `MetalFx` component. Query it mutably and set it to
   `true`; Bevy sets it back to `false` once a frame has used it.
2. **Panels or rect lights.** Measure the hall with `--panels` at 1920×1080 with and
   without the denoiser, and save both images. Which costs more, and which is noisier
   without the denoiser? Why would the rect lights be easier for Solari to sample?
   *Hint:* `ch14_measure --scene hall --size 1920x1080 --panels --denoiser none --out
   ...`; compare the images at the luminaires and on the floor below them.
3. **The largest window that fits.** Find the largest 16:9 output size at which the hall
   in `Balanced` mode stays under 16.7 ms offscreen. Is that a size MetalFX accepts in
   `Performance` mode too?
   *Hint:* `--size` takes any `WxH`; `denoise::accepts` answers the second question
   without a GPU.
4. **A metric.** Write a function that compares two images in linear light, region by
   region, and use it to compare the denoised hall with the path tracer's at each quality
   mode. Does the error grow as the mode renders fewer pixels?
   *Hint:* `Image::get_color_at` returns a `Color`; `LinearRgba::from` takes it to
   linear light.
