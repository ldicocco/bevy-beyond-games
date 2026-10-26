# Realistic rendering, and a step toward games: analysis and proposal

An analysis of what Bevy 0.20 offers for high-quality, close to realistic images (Solari,
DLSS and the rest), what it would take to teach it, and where it fits in the series: as
chapters of Volume 3 or as the start of a Volume 4. Not part of the book build. Written
on **23 October 2026**, against Bevy 0.20.0 (released on 8 October), with a trial run of
Solari on the author's Mac the same day (Section 5). **Decided the same day** (Section 9):
D1 and D2 as proposed, so Volume 3's Chapter 13 became *Realistic Views* and was written up
to its scans (the main plan, decision 32 and Appendix C); D5, the author's hardware, stays
the Mac. D3, D4, D6 and D7, which concern Volume 4, are open. **Corrected on 26 October:**
a denoiser for Solari on the Mac is in progress after all, Bevy PR #26306 (MetalFX ray
reconstruction, opened on 25 October), and was tried on the same Mac (Section 5.2). **The
same day** the author added Volume 3, Chapter 14, *Real-Time Ray Tracing: A Preview*, on
Bevy at that pull request's head (decision 40 of the main plan), which renumbered
Volume 3's Chapters 14 and 15 to 15 and 16.

## Contents

1. [Summary](#1-summary)
2. [What realism takes](#2-what-realism-takes)
3. [What Bevy 0.20 offers](#3-what-bevy-020-offers)
4. [Hardware and platforms](#4-hardware-and-platforms)
5. [Trial: Solari on an M4 Pro](#5-trial-solari-on-an-m4-pro)
6. [Why a reader who builds no games wants it](#6-why-a-reader-who-builds-no-games-wants-it)
7. [Where it fits](#7-where-it-fits)
8. [Proposal](#8-proposal)
9. [Decisions for the author](#9-decisions-for-the-author)
10. [Next steps](#10-next-steps)
- [Appendix A. Sources checked](#appendix-a-sources-checked)

---

## 1. Summary

- **Three tiers.** Bevy 0.20 has (1) a complete physically based rasterizer with
  realistic features that run on every desktop platform, the Mac included: physical
  light units, exposure and tonemapping, a procedural atmosphere that also lights the
  scene, environment maps, light probes and irradiance volumes, baked lightmaps, area
  lights, soft and contact shadows, SSAO, SSR, volumetric fog, clustered decals, rich
  materials and a full post-processing stack; (2) **Solari**, experimental ray-traced
  direct and indirect lighting, with a reference path tracer; (3) **DLSS**, NVIDIA's
  upscaler and ray-tracing denoiser. None of the three is in the books yet beyond
  Volume 1, Chapter 18's lights, exposure and tonemapping and Chapter 20's bloom.
- **Solari runs on this Mac.** New in 0.20: Solari runs on Apple Silicon through
  Metal (wgpu 30), from the M3 on (an M2 fails with validation errors instead of
  falling back, Bevy issue #26131). Measured on 23 October on the author's M4 Pro:
  real-time lighting at 6.6 ms per frame at 1280×720 (9.8 ms with ReSTIR), but
  **without a denoiser the real-time image is too noisy to show anyone**. The
  reference path tracer, on the other hand, gives a clean still in about 20 seconds
  (3,000 samples), with the bounced light the rasterizer lacks. So on a Mac, Solari is
  a tool for still images and offline renders today, not for an interactive view.
- **A Mac denoiser is on its way, not yet in a release.** PR #26306 (25 October, open,
  no milestone) adds MetalFX ray reconstruction, Apple's counterpart of DLSS ray
  reconstruction. Tried on 26 October on the M4 Pro (Section 5.2): it works, and the
  real-time image becomes clean. At native resolution it costs more than Solari itself
  (about 7 ms at 1280×720, 16 ms at 1920×1080); its upscaling modes pay for it
  (`Balanced` at 1080p: 12.0 ms per frame, the cost of noisy Solari alone, and nearly
  as sharp). Whether it ships in 0.21 is not known.
- **DLSS does not run on this Mac, and it makes the real-time image usable.** It needs
  an NVIDIA RTX GPU on Windows or Linux with Vulkan, NVIDIA's SDK at build time
  (`DLSS_SDK`, `VULKAN_SDK`, clang) and NVIDIA's DLLs and license text shipped with
  the program. Bevy's Solari example calls DLSS ray reconstruction "highly
  recommended". Writing about it under the course's rule "every output from a real
  run" needs an NVIDIA machine.
- **Solari is narrow in 0.20.** From its source: only `StandardMaterial`, and of it
  only base color, metallic, roughness, normal map, emissive and reflectance (no
  transparency, transmission, clearcoat or anisotropy); only directional lights,
  emissive meshes and one environment map light the scene (point, spot and rect lights
  do not); meshes need exactly position, normal, UV and tangent with 32-bit indices;
  no web. It is marked experimental. Its public surface is small (three types) and kept
  its names from 0.17 to 0.20, but its behavior moves: 0.18 added specular indirect
  light, and 0.20 almost doubled the crate (4,411 to 7,504 lines), made ReSTIR
  optional and off by default, and added a dozen tuning fields. **Bevy's main branch
  already has point, spot and rect lights, alpha-masked and double-sided materials for
  Solari** (merged 28 September to 5 October, after 0.20's branch was cut), so 0.21
  removes the worst limits for a factory hall.
- **The non-game case is strong** (Section 6): presentation views of a twin, design
  reviews of light and material, path-traced stills and videos, walkthroughs and
  operator training, and virtual cameras that produce labeled images for machine
  vision. Each one ties to something Volumes 1 to 3 already built.
- **Recommendation** (Section 7): **both, split by readiness.**
  - **Volume 3** gets what runs everywhere on 0.20: its Chapter 13, *Reality
    Capture*, which waits for a crate that will most likely miss the edition, becomes
    *Realistic Views*: light, materials and sky on the rasterizer, path-traced stills
    with Solari's reference path tracer, and the scanned hall as its last section when
    the splatting crate is released. No chapter is renumbered.
  - **Volume 4**, working title *Realism and Immersion*, takes the rest: real-time
    ray tracing and DLSS, the asset pipeline, large detailed scenes, walkthroughs,
    spatial audio, XR (open decision 10 of the main plan), operator training
    simulators and synthetic camera data, with a training simulator as its capstone.
    It is the step "closer to games": game technology, used for a purpose that is not
    a game (Section 8.3).
- **Before deciding,** three short trials (Section 10): the twin's hall on the
  rasterizer, the same hall under Solari, and DLSS on borrowed or rented NVIDIA
  hardware.

## 2. What realism takes

A renderer is the smaller part of a realistic picture. Four things decide it, and the
twin is weakest in the first:

| Ingredient | What it means | The twin today |
|---|---|---|
| Assets | geometry with enough detail, PBR materials (base color, metallic, roughness, normal maps), real textures, the clutter that makes a place recognizable | boxes (Volume 2); Volume 3, Chapter 7's station models from STL and OBJ, without textures; Chapter 13's scans, waiting |
| Light | physical units, a sky and sun, luminaires, light that bounces (global illumination), shadows that soften with distance | one directional light and ambient light (Volume 1, Chapter 18) |
| Camera | exposure, tonemapping, anti-aliasing, depth of field, motion blur | Bevy's defaults |
| Performance | a frame budget, scaling to the reader's GPU, fallbacks | not an issue at the twin's scale today |

Two consequences for any chapter:

- **A realistic chapter is also an assets chapter.** CAD tessellations have no UVs, no
  tangents and no materials, and STL has no shared vertices. Solari needs UVs and
  tangents on every mesh (Section 3.2). Where the assets come from, under which
  license, and where the files live (they are large, and the repository is not the
  place for them) needs a decision (Section 8.4).
- **Realism competes with legibility.** Volume 1, Chapter 18 already warns that
  tonemapping changes colors that encode data. An engineering view and a presentation
  view of the same scene want different settings. In Bevy these are components of a
  camera, so the two views can be two cameras on one world, which is a good teaching
  point and the basis of the Volume 3 chapter (Section 8.1).

## 3. What Bevy 0.20 offers

Checked against the 0.20.0 sources and examples in the Cargo registry.

### 3.1 The rasterizer: realistic on every platform

| Area | Bevy 0.20 (component or feature) | In the books |
|---|---|---|
| Physical light | `DirectionalLight` in lux, `PointLight` and `SpotLight` in lumens, `Exposure` (EV100), `Tonemapping` (moved to `bevy_render::view` in 0.20), `AutoExposure` | Volume 1, Ch. 18: units, exposure, tonemapping as a pitfall |
| Area lights | `RectLight`; spherical lights through `PointLight::radius` | no |
| Sky | `Atmosphere` (a planet, multiple cameras since 0.20), `AtmosphereSettings` on the camera, `AtmosphereEnvironmentMapLight` (the sky lights the scene) | no |
| Environment lighting | `EnvironmentMapLight` (prefiltered HDRI), `GeneratedEnvironmentMapLight` (filtered at run time), `Skybox` | no |
| Probes and baked light | `LightProbe` with reflection probes and `IrradianceVolume`, probe blending, parallax-corrected cubemaps, `Lightmap` (baked outside Bevy), mixed baked and dynamic light | no |
| Shadows | cascaded shadow maps, `ContactShadows` (screen-space), PCSS soft shadows (`experimental_pbr_pcss` feature) | Volume 1, Ch. 18: on and off |
| Ambient occlusion, reflections | `ScreenSpaceAmbientOcclusion`, `ScreenSpaceReflections` (deferred) | no |
| Participating media | `DistanceFog`, `VolumetricFog` with `VolumetricLight` (light shafts), `FogVolume` with density textures | no |
| Materials | `StandardMaterial`: clearcoat, anisotropy, specular tint, transmission (`ScreenSpaceTransmission`, opt-in on the camera since 0.20), parallax mapping; `ClusteredDecal` with normal, metallic-roughness and emissive maps | Volume 1, Ch. 18 and 25: basics, custom materials |
| Transparency | order-independent transparency, per material since 0.20 | no |
| Anti-aliasing | `Msaa`, `Fxaa`, `Smaa`, `TemporalAntiAliasing`, `ContrastAdaptiveSharpening` | no |
| Post-processing | `Bloom`, `DepthOfField`, `MotionBlur`, `ColorGrading`, `ChromaticAberration`, `Vignette`, `LensDistortion` | Volume 1, Ch. 20: bloom |
| Scale | `VisibilityRange` (levels of detail), `OcclusionCulling`, meshlets (virtual geometry, `meshlet` feature, experimental), mesh shaders (new in 0.20, low level) | no |
| Textures | KTX2, Basis Universal, DDS, EXR and HDR loaders; `CompressedImageSaver` in the asset processor | no |

All of this is in Bevy; none needs a crate. Most of it runs on WebGPU too (volumetric
fog does not run on WebGL), and all of it runs on the Mac. A camera opts in to each
feature with a component, so the "presentation camera" of Section 2 is a bundle of
these components.

### 3.2 Solari: ray-traced lighting

**What it is.** `bevy_solari` (feature `bevy_solari`, plugin group `SolariPlugins`)
computes direct and indirect light by tracing rays against the scene's triangles,
instead of shadow maps and probes. Per its source and docs in 0.20:

- **Real-time lighting** (`SolariLighting` on the camera): direct light sampled per
  pixel, indirect light from a **world cache** (light stored in cells in world space,
  updated a few thousand cells per frame), and optional **ReSTIR** (`restir: true`),
  which reuses light samples across neighboring pixels and frames. The component has
  about a dozen tuning fields (bounces, samples, cache cell size, temporal history).
- **A reference path tracer** (`PathtracingPlugin`, `Pathtracer` on the camera),
  "non-realtime, for validation purposes": it accumulates one sample per frame until
  the camera moves. It is what a ray-traced still is made with.
- **Denoising** is left to DLSS ray reconstruction (Section 3.3). There is no other
  denoiser in Bevy 0.20; MetalFX ray reconstruction for the Mac is an open PR
  (#26306, Section 3.3).

**What it requires** (all checked in the source):

| Requirement | Detail |
|---|---|
| GPU features | `EXPERIMENTAL_RAY_QUERY`, binding arrays of buffers and textures with non-uniform indexing, partially bound arrays. Without them both plugins log a warning and do nothing: the app must detect this and fall back to the rasterizer |
| Camera | `Msaa::Off`; `CameraMainTextureUsages` with `STORAGE_BINDING`; brings `Hdr`, deferred, depth and motion-vector prepasses; the plugin switches the whole app to deferred rendering (`DefaultOpaqueRendererMethod::deferred()`) |
| Meshes | `RaytracingMesh3d` next to `Mesh3d`; attributes exactly `POSITION`, `NORMAL`, `UV_0`, `TANGENT`; triangle lists; `u32` indices; `Mesh::enable_raytracing` (lets a coarse proxy mesh stand in for a detailed one) |
| Materials | `MeshMaterial3d<StandardMaterial>` only; read: base color, metallic, roughness, normal map, emissive, reflectance (with their textures). Nothing else: no alpha or transparency, transmission, clearcoat, anisotropy or custom materials |
| Lights | directional lights and emissive meshes; one environment map for the whole scene. Point, spot and rect lights are not light sources for Solari in 0.20 (they are on main, for 0.21). Shadow maps should be turned off |
| Limits | 65,535 light sources and 65,535 triangles per emissive mesh (both panic beyond); 5,000 textures; no skinned or morphed meshes (listed as not yet supported in the tracking issue #20203) |
| Platforms | Vulkan with ray-query support (the backend DLSS needs too); DirectX 12 exposes ray queries in wgpu 30 (shader model 6.5), not verified with Solari; Metal on Apple Silicon since 0.20: macOS 15 or later and an M3 or newer (an M2 Max reports ray tracing to wgpu but fails with validation errors, #26131, open); not on the web |

**What it means for the twin.** Luminaires become emissive meshes (which is closer to
how light really leaves a fixture than a point light is), every station model needs UVs
and tangents, and transparent guards and windows render as opaque surfaces. Safety
glass and transparent machine guards, both common in a production hall, are exactly
what Solari cannot show in 0.20.

**How it got here, and what is next** (release notes and the Solari author's blog,
from the survey of 23 October; the merged PRs checked on GitHub):

| Version | Solari |
|---|---|
| 0.17 (30 September 2025) | introduced, with DLSS ray reconstruction (DLSS also new in 0.17). Measured by its author on an RTX 3080, 1600×900 upscaled to 3200×1800: 8.2 ms for the "pica pica" scene, 14.6 ms for Bistro |
| 0.18 (13 January 2026) | specular materials and reflections, faster-reacting light, soft directional shadows, large scenes faster; same GPU: 8.0 ms and 14.1 ms, of which DLSS ray reconstruction is about 6.1 ms |
| 0.19 (19 June 2026) | mirrors and non-metals fixed, "greatly increased temporal stability" |
| 0.20 (8 October 2026) | mostly unbiased ReSTIR, now off by default; lit by `Atmosphere` and `EnvironmentMapLight`; DLSS ray reconstruction 4.5; Metal without a denoiser; no new performance figures |
| main, for 0.21 | point, spot and rect lights (#25913), alpha-masked materials (#25996), double-sided materials (#25930), non-opaque BLAS, `uv_transform`. Open: a Metal dispatch fix, emissive and specular fixes, 16-bit indices, MetalFX ray reconstruction (#26306, opened 25 October). Still listed as not yet supported (#20203): transparency, thin-wall transmission, skinned and morphed meshes |

**Corrected on 26 October.** On 23 October this section said that no denoiser for other
GPUs was in progress, which was true when surveyed; on 25 October PR #26306 and issue
#26307 brought MetalFX ray reconstruction for the Mac (Section 3.3). Nothing is in
progress for Open Image Denoise, so AMD and Intel GPUs still have no denoiser.

### 3.3 DLSS

`bevy_anti_alias::dlss` (feature `dlss`), over `dlss_wgpu` 6.0.0 (DLSS SDK 310.9.1,
wgpu 30):

- **Two features**, as camera components: `Dlss<DlssSuperResolutionFeature>`
  (upscaling and anti-aliasing, with `DlssPerfQualityMode`) and
  `Dlss<DlssRayReconstructionFeature>` (Solari's denoiser, which also upscales). The
  app inserts a `DlssProjectId` before `DefaultPlugins` and checks the
  `DlssSuperResolutionSupported` and `DlssRayReconstructionSupported` resources at run
  time.
- **Requirements:** an NVIDIA RTX GPU; Windows or Linux; the Vulkan backend.
- **Build:** the NVIDIA DLSS SDK cloned at the matching tag (`DLSS_SDK`, an absolute
  path), the Vulkan SDK (`VULKAN_SDK`) and clang. On macOS the `dlss` feature does not
  build, so a chapter crate keeps it behind a feature of its own, off by default (Bevy
  also has `force_disable_dlss` for builds that must turn it off).
- **Shipping:** NVIDIA's DLL (`nvngx_dlss`, and `nvngx_dlssd` for ray reconstruction)
  next to the program, plus the license text from the SDK's programming guide. The
  book's code would not redistribute them; readers download the SDK themselves under
  NVIDIA's license.
- **Side effect:** rendering code that draws into the main pass must respect
  `MainPassResolutionOverride` under DLSS. Third-party render code (Volume 3's
  particles, outlines, vector graphics) has to be checked under it.

DLSS came with Bevy 0.17 (#19864). No other upscaler or denoiser is in Bevy: AMD FSR
has an issue open since 2022 and a work-in-progress FSR 3 PR closed unmerged in August
2026; Intel XeSS has nothing; wgpu has no MetalFX path. Outside Bevy, `bevy_metalfx`
0.5.0 (19 October, Bevy 0.20, about 240 downloads) adds MetalFX spatial and temporal
upscaling by calling Metal underneath wgpu. It upscales; it does not denoise Solari. The
release note of Solari on Metal names MetalFX ray reconstruction and Open Image Denoise
as "promising paths" for later.

**MetalFX ray reconstruction, PR #26306** (added on 26 October). Opened on 25 October by
mate-h (the commits date from August), with issue #26307; open, no milestone, waiting
for review, with a release note. It follows the DLSS integration closely:

- **Feature and components:** cargo feature `metal_fx` (and `force_disable_metal_fx`);
  `MetalFx<MetalFxTemporalDenoisedScalerFeature>` on the camera, with a `quality_mode`:
  `Native` (no upscaling), `Quality` (render at 2/3 of the output per axis), `Balanced`
  and `Auto` (1/2), `Performance` (1/3); the app checks the
  `MetalFxTemporalDenoisedScalerSupported` resource at run time. Solari's
  ray-reconstruction guides (albedo, normals, roughness, depth, motion vectors) are
  shared between DLSS and MetalFX, which moves code in `bevy_solari` and
  `bevy_anti_alias`.
- **Requirements:** macOS 26 or later and a GPU that supports Apple's temporal denoised
  scaler; Solari itself needs an M3 or newer. No SDK, no DLL, no license file: MetalFX
  is part of macOS. Its own Solari example turns it on when supported.
- **Before it can ship:** it calls MetalFX through a new crate, `metalfx_wgpu`, which is
  a git dependency on the author's account. A crate published on crates.io cannot
  depend on git, so `metalfx_wgpu` must be released first; the issue asks for it to
  move to the bevyengine organization, as `dlss_wgpu` did. The issue says the approach
  was agreed with Solari's maintainer (JMS55).
- **Tried on the M4 Pro** (Section 5.2): works; one panic in `Performance` mode at
  common sizes, not yet reported.

### 3.4 Crates around realism

Surveyed on 23 October from crates.io and GitHub, in the main plan's categories: "0.20"
released, "main" a port merged but not released, "PR" an open pull request, "not yet"
nothing found. Downloads are crates.io's last 90 days.

**Rendering and scenes**

| Crate | Status | What it gives |
|---|---|---|
| `bevy_gaussian_splatting` | PR (#240) | scanned scenes as splats (Volume 3, Ch. 13); has a `feat/solari` branch |
| `bevy_hanabi` | main | GPU particles (Volume 3, Ch. 12) |
| `bevy_3d_tiles` | not yet (0.19, 9 October) | OGC 3D Tiles streaming, including Google's photorealistic tiles: a realistic site around a twin (Volume 3, Ch. 11) |
| `bevy_volumetric_clouds` | PR (Dependabot), master on 0.19 | ray-marched clouds; the only clouds crate |
| `bevy_water`, `bevy-aqua` | not yet | ocean surfaces; not relevant to a hall |
| `bevy_feronia`, `bevy_grass` | not yet; 0.20 (first release 21 October) | grass and foliage, for the site outside |
| `bevy_basisu_loader` | main | KTX2 Basis Universal loading |
| `bevy_atmosphere`, `bevy_terrain`, `warbler_grass` | stale | superseded (Bevy's own `Atmosphere`) or abandoned |

No maintained crate bakes lightmaps or computes screen-space GI for Bevy
(`bevy-baked-gi` is stale since 2024, Skein's `lightmaps` branch since November 2025,
Bevy's issue #12233 for a baker open). Lightmaps are baked in Blender and loaded with
Bevy's `Lightmap`.

**Assets**

| Item | Status | Notes |
|---|---|---|
| Skein (`bevy_skein` and its Blender add-on) | 0.7.0-rc.1 on Bevy's rc only | Bevy components authored in Blender, exported in glTF |
| `CompressedImageSaver` (Bevy) | 0.20 | new `ctt` backend: BC7, BC6H for HDR, BC4, ASTC for mobile, mipmaps generated in the asset processor; Basis Universal moved to `compressed_image_saver_universal` |
| glTF `EXT_mesh_gpu_instancing` (Bevy) | main, for 0.21 | instanced clutter (pallets, racks) from one glTF node |

**Closer to games**

| Crate | Status | What it gives |
|---|---|---|
| `bevy-tnua` with `bevy-tnua-avian3d` | 0.20, on Avian 0.8 | a character controller for walkthroughs |
| `bevy_ahoy` | not yet | a first-person controller on Avian and `bevy_enhanced_input` (Volume 3's input crate) |
| `bevy_kira_audio` | 0.20 | audio with spatial panning |
| `bevy_seedling` | not yet | the Firewheel audio graph, with HRTF spatial audio |
| `bevy_mod_openxr` | PR (#212) | XR headsets |
| `bevy_framepace` | PR (#81) | frame pacing |
| `bevy_tweening` | main | animation of values (camera moves, UI) |

**Synthetic data for machine vision**

- **`bevy_zeroverse`** (0.56.3, 23 October, pinned to Bevy 0.20.0; about 1,300
  downloads, releases almost daily) generates procedural objects and interiors with
  calibrated multi-view cameras (fisheye and CCTV views included) and writes aligned
  RGB, depth, normals, semantic labels and human pose joints, with a PyTorch data
  loader. It is the only serious Bevy option, young and fast-moving.
- The usual comparison is NVIDIA Isaac Sim with Omniverse Replicator (semantic labels,
  2D and 3D bounding-box annotators, randomization from configuration), and
  Unreal-based simulators such as CARLA.

## 4. Hardware and platforms

| Platform | Rasterizer tier | Solari real-time | Solari path tracer | DLSS |
|---|---|---|---|---|
| Mac, M3 or newer, macOS 15+ (the author's M4 Pro) | yes | runs, noisy (no denoiser in 0.20); clean with PR #26306's MetalFX ray reconstruction, macOS 26+ (Section 5.2) | yes, clean stills | no |
| Mac, M1 or M2 | yes | no: fails with validation errors instead of falling back (#26131) | no | no |
| Windows or Linux, NVIDIA RTX | yes | yes | yes | yes (Vulkan) |
| Windows or Linux, AMD or Intel GPU with ray tracing | yes | expected through Vulkan or DX12 ray query, noisy; not verified | expected; not verified | no |
| GPU without ray tracing | yes | no (falls back) | no | no |
| Web (WebGPU) | mostly | no | no | no |
| Raspberry Pi 4 or 5 | basic only | no | no | no |

Consequences:

- **Readers.** The rasterizer tier reaches every reader, the Solari path tracer most
  desktop readers, real-time Solari with DLSS only readers with an NVIDIA RTX card.
  A chapter that requires DLSS must say so on its first page, and every Solari program
  needs a fallback path that a reader without ray tracing can still run. On M1 and M2
  Macs, Bevy's own check does not catch the problem in 0.20, so the program has to
  (or the issue gets fixed first).
- **The author.** Every output shown must come from a real run. The Mac covers the
  rasterizer, the path tracer and noisy real-time Solari, and clean real-time Solari
  once MetalFX ray reconstruction is in a release (Section 5.2). DLSS, the Vulkan path and
  AMD or Intel GPUs need other machines: a Windows or Linux desktop with an RTX card,
  or a rented cloud instance (check that its GPU supports DLSS; consumer and
  workstation RTX cards do).
- **The tools.** `tools/screenshot.py` takes its screenshot at a fixed frame with a
  fixed time step, which suits a path-traced still (accumulate N frames, then
  capture). `tools/run_examples.py` must learn to skip programs that need hardware the
  machine lacks. Each new Bevy feature set compiles Bevy again (7.2 GB of target
  directory for the trial below).

## 5. Trial: Solari on an M4 Pro

### 5.1 Bevy 0.20 (23 October)

Run on 23 October 2026 on the author's Mac: Apple M4 Pro, 20-core GPU, macOS 27.0.1,
Bevy 0.20.0, Metal backend, a 1280×720 window. The program is Bevy's own `solari`
example (the "pica pica" diorama, a small room with a robot and boxes), copied into a
scratch crate with a probe that logs frame times and takes a screenshot. It is not in
the repository.

| Mode | Frame time (vsync off) | Image |
|---|---|---|
| Real-time, defaults | 6.6 ms (about 185 fps) | heavy salt-and-pepper noise ([image](rendering-trial/solari-realtime.jpg)) |
| Real-time, ReSTIR on | 9.8 ms (about 100 fps) | less noise, still grainy ([image](rendering-trial/solari-realtime-restir.jpg)) |
| Reference path tracer, 3,000 samples | 6 to 11 ms per sample; 20 s from start, assets included | clean, with a few fireflies left ([image](rendering-trial/solari-pathtracer-3000.jpg)) |
| For comparison: the rasterizer, without Solari, with shadow maps, SSAO and TAA | 4.7 ms | clean and sharp, but flat: no bounced light, and the emissive lamps light nothing ([image](rendering-trial/raster-shadows-ssao.jpg)) |

- **It works out of the box.** No warning, no setup beyond the cargo features
  (`bevy_solari`, `https` for the example's downloaded scene, `free_camera`).
- **The real-time image is not presentable without a denoiser.** With vsync on, all
  modes hold 60 fps, so the cost is not the problem; the noise is.
- **The path tracer is.** A still that converges in seconds on a laptop-class GPU is
  enough for a "photo mode" of the twin and for offline image sequences (Volume 1,
  Chapter 24).
- **The rasterizer's gap is indirect light.** Its image is clean, but the room is lit by
  the sun and a uniform ambient term only. Closing the gap on the rasterizer takes
  light probes or baked lightmaps, which need preparation outside the frame; Solari
  needs none. The rasterizer run is the example's scene with Solari's plugins left
  out, not a tuned raster setup.
- **GPU timings are missing on Metal.** The example's per-pass GPU timings
  (`render/solari_lighting/*/elapsed_gpu`) are not reported on this backend; only CPU
  times (zero) and the frame time are. Chapters that measure Solari's passes need
  another backend or Xcode's GPU tools.
- **Build:** 2 min 51 s from scratch with the dependencies already downloaded, 7.2 GB
  of target directory.

### 5.2 MetalFX ray reconstruction, PR #26306 (26 October)

Run on 26 October 2026 on the same Mac (macOS 27.0.1) against PR #26306 at its head
`1d8c5af` (on Bevy's main of 24 October, so with Solari's point, spot and rect lights)
and `metalfx_wgpu` at `128d0c1`. The program is the PR's own `solari` example, which
turns MetalFX on at `Native` when it is supported, with Section 5.1's probe and switches
to remove MetalFX, change its mode, and render offscreen. It is not in the repository.
Build: 3 min 20 s from scratch, 16 GB of target directory.

**It works on the M4 Pro.** `MetalFxTemporalDenoisedScalerSupported` is present, there
are no validation errors, and the real-time image is clean
([image](rendering-trial/solari-metalfx-native.jpg); compare Section 5.1's
[noisy one](rendering-trial/solari-realtime.jpg)), with ReSTIR too
([image](rendering-trial/solari-metalfx-restir.jpg)). With MetalFX removed, the same
build is as noisy as 0.20, so the difference is the denoiser and not the rest of main.
The moving robot leaves a short, faint trail.

**Cost.** Offscreen: the camera renders into an image, there is no window, and the CPU
waits for the GPU at the end of every frame. Mean of 1,000 frames after 8 s of warm-up;
each run is flat from start to end, and repeated runs agree within 0.1 ms. Because the
CPU and GPU do not overlap, these times are higher than Section 5.1's windowed ones (the
default real-time mode: 7.8 ms here, 6.6 ms in a window).

| Mode (render size per axis) | 1280×720 | 1920×1080 | 2560×1440 |
|---|---|---|---|
| No denoiser (noisy) | 7.8 ms | 12.7 ms | 19.5 ms |
| MetalFX `Native` (1) | 15.2 ms | 28.8 ms | 47.4 ms |
| MetalFX `Quality` (2/3) | 9.8 ms | 16.4 ms | 25.4 ms |
| MetalFX `Balanced` (1/2) | 8.0 ms | 12.0 ms | 17.6 ms |
| MetalFX `Performance` (1/3) | 6.3 ms | 8.8 ms | panics (below) |
| ReSTIR, no denoiser | 13.1 ms | 24.3 ms | not run |
| ReSTIR, MetalFX `Native` | 20.4 ms | 43.6 ms | not run |

- **At native resolution the denoiser costs more than Solari:** about 7 ms at 720p,
  16 ms at 1080p and 28 ms at 1440p. DLSS ray reconstruction took about 6.1 ms on an RTX
  3080 for a 3200×1800 output (Section 3.2).
- **The upscaling modes pay for it.** `Balanced` costs what noisy Solari alone costs and
  looks nearly as sharp as `Native`; `Performance` is cheaper still but shows
  stair-stepped edges and blotchy surfaces. The same region at 1080p:
  [`Native`](rendering-trial/metalfx-1080-native-crop.jpg),
  [`Balanced`](rendering-trial/metalfx-1080-balanced-crop.jpg),
  [`Performance`](rendering-trial/metalfx-1080-performance-crop.jpg), and the path
  tracer's [reference](rendering-trial/pathtracer-1080-crop.jpg) (about 2,900 frames,
  45 s). The denoised image keeps the reference's light, shadows and bounced light,
  and has less grain than the reference has after 45 s.
- **A bug in the PR.** `Performance` panics when a side of the output is one more than a
  multiple of 3 and below about 3,000 pixels (2560, 1600, 1366, 1024): `metalfx_wgpu`
  rounds the render size (2560 / 3 to 853), the scale becomes 3.0012, MetalFX allows
  3.0 with a tolerance of 0.001, and Bevy's `prepare_metal_fx` calls `expect` on the
  error ("Failed to create MetalFxRenderContext: UnsupportedScale"). Rounding the render
  size up, or falling back instead of panicking, would fix it. Not yet reported
  upstream.
- **Measuring on macOS, three traps** (they apply to the books' own measurements too):
  Bevy's default `WinitSettings::game()` holds an unfocused window to 60 updates per
  second, so a run loses its numbers when the author clicks elsewhere
  (`WinitSettings::continuous()` fixes it); even then, a window on top with vsync off
  was held at 60 Hz for stretches of some runs; and offscreen, the first seconds run at
  about 2 ms per frame while the scene downloads, so the warm-up must be counted in
  seconds, not frames.

## 6. Why a reader who builds no games wants it

The course's reader builds simulations, twins and tools. Realism serves them in five
ways, each tied to something the books already built:

| Use | What realism adds | Builds on |
|---|---|---|
| **Presentation views** | a twin that customers, managers and approval boards recognize and trust; renders for tenders and documentation | Volume 3, Ch. 13's argument for scans; Volume 1, Ch. 24 (export) |
| **Design reviews** | lighting of a hall (luminaire layout, daylight through skylights, glare at a workstation), materials and colors, sight lines, visibility of signs and floor markings | Volume 3, Ch. 7 (station models), Ch. 11 (site and geo reference for the sun's position) |
| **Offline stills and videos** | path-traced images and image sequences rendered headless, for reports and presentations | Volume 1, Ch. 24; Section 5's path tracer |
| **Walkthroughs and training** | walking the line at eye height, in a headset, with sound; operators trained on the twin before commissioning, with faults injected and their reactions logged | Volume 2, Ch. 19 (virtual commissioning, faults), Ch. 17 (recording); Volume 3, Ch. 15 (several users, roles) |
| **Virtual cameras for machine vision** | images of the line as an inspection camera would see them, with labels that come free from the ECS (which entity is in which pixel, depth, boxes), and randomized light and materials to narrow the gap between synthetic and real images | Volume 2, Ch. 6 (signals: a camera is a sensor), Ch. 14 (the ESP32-S3's camera interface, decision 14), Ch. 17 (recording) |

The honest limits belong in the text too:

- **Not a lighting calculation.** Bevy uses physical units, but neither the rasterizer
  nor Solari is a validated photometric simulation; certified lighting design stays
  with tools such as DIALux or Relux. A "virtual lux meter" in a chapter would be an
  illustration, and a trial must first show whether Solari's results can even be read
  back meaningfully.
- **Not for reading data.** Realistic light changes colors. A view where color encodes
  a value stays unlit, as Volume 1 teaches.

## 7. Where it fits

### 7.1 Three options

| | A. Chapters in Volume 3 | B. A Volume 4 | C. Both, split by readiness |
|---|---|---|---|
| Fits the volume's theme | yes: Part II is "geometry and visualization" | yes: a volume of its own | yes |
| Fits "Volume 1 built it by hand; this volume uses the crate" | poorly: Solari and DLSS are Bevy's own, and nothing in Volume 1 hand-built them | the volume chooses its own organizing idea | Volume 3's chapter fits as an extension of Volume 1, Ch. 18 |
| Bevy version | 0.20, cutoff spring 2027 (decision 29): Solari as experimental and noisy on Mac as it is today | free to choose (Section 9, D3); Solari's behavior and defaults change every release, so later is better | Volume 3 on 0.20 for what is stable; Volume 4 later |
| Hardware | Volume 3 runs on any desktop today; DLSS chapters would break that | stated in the volume's preface | only Volume 4 asks for ray tracing and NVIDIA |
| Size | Volume 3: 395 pages with six chapters still sketches or partial; more chapters push it past Volumes 1 and 2 | a new volume of about 15 chapters | one chapter in Volume 3 |
| Risk to finishing Volume 3 | high: new chapters, new hardware, an experimental crate | none | low: one chapter on stable features |
| "Closer to games" | hardly: Volume 3 has no room for walkthroughs, XR or simulators | yes | yes, in Volume 4 |

**Recommendation: C.** Volume 3 gets one chapter, on what is stable and runs
everywhere; Volume 4 takes ray tracing in real time, DLSS and the game technologies.

### 7.2 Where Volume 3's chapter goes

| | C1. Chapter 13 becomes *Realistic Views* | C2. A new Chapter 13, *Reality Capture* becomes 14 |
|---|---|---|
| Renumbering | none; the preface and Part II's introduction change a sentence each | Chapters 13 to 15 move: about 35 references in Volume 3's sources, 5 in Volumes 1 and 2, the plan, and the crate `ch14-multi-user` with its examples and screenshots |
| Chapter 13's risk | removed: the splatting crate will most likely miss 0.20 (plan, Section 10.2), so the chapter would otherwise move to the next edition; under C1 only its last section waits | unchanged |
| Length | one chapter with two halves; may run long | two chapters of normal length |
| Coherence | one question, "make the twin look like the hall", answered by light and by capture | two separate techniques |

**Recommendation: C1.** It turns Volume 3's least likely chapter into one that can be
written now, without renumbering. If the chapter runs too long, the scan half can
still split out later as C2.

## 8. Proposal

### 8.1 Volume 3, Chapter 13: *Realistic Views*

A plan for the sketch that would replace Chapter 13's current one. **Written on 23
October** with small changes: the programs are `ch13_two_views`, `ch13_sun_path`,
`ch13_daylight`, `ch13_plant_materials`, `ch13_view_costs` and `ch13_photo_mode`; reflection
probes, irradiance volumes and lightmaps are described, not built; and four Bevy 0.20 bugs
shaped the code (the main plan, Appendix C).

- **Builds on:** Volume 1, Chapters 18 (lights, exposure, tonemapping), 24 (export) and
  25 (materials); Volume 3, Chapters 4 (cameras), 7 (station models) and 11 (site
  reference). Volume 2's twin layout.
- **Crates:** none new for the light half (all Bevy 0.20); `bevy_gaussian_splatting`
  for the scan half, as today.
- **Opening idea:** the same hall, two cameras: the engineering view (flat colors,
  outlines, data colors kept) and the presentation view (sky, sun, bounced light,
  materials). Realism is a property of a camera and of the assets, not of the
  application.

Sections:

1. **Two views of one world.** Rendering features as camera components; an engineering
   camera and a presentation camera on one scene; switching and side by side
   (viewports, Volume 1, Ch. 18).
2. **Light in physical units.** Lux and lumens, exposure (EV100) and why a hall and a
   sunny yard need different exposure; tonemappers compared on the hall; auto exposure
   when the camera passes through a door.
3. **Sky and sun.** `Atmosphere` and `AtmosphereEnvironmentMapLight`; the sun's
   direction from the site's latitude and longitude, the date and the time (a short,
   tested solar-position function, connecting to Chapter 11's geo reference); a day
   in the hall as an image sequence.
4. **Light indoors.** Luminaires as rect lights; reflection probes and an irradiance
   volume for the hall; contact shadows and PCSS; SSAO. Baked lightmaps as a pointer
   (they need a baker outside Bevy).
5. **Materials of a plant.** Painted steel with clearcoat, brushed steel with
   anisotropy, rubber belts, safety glass with transmission; floor markings and warning
   labels as clustered decals; UVs and tangents for Chapter 7's models.
6. **Clean edges.** Thin railings and cables against MSAA, TAA and SMAA; sharpening.
7. **What it costs.** Frame time per feature, measured on the hall; quality presets in
   the view configuration; what a laptop and an integrated GPU can afford.
8. **Ray-traced stills.** Solari's reference path tracer as a "photo mode": detect
   support (including the M1 and M2 case), give the meshes what Solari needs, turn the
   rect-light luminaires into emissive panels (0.20's Solari sees no rect lights),
   accumulate, export with Volume 1, Chapter 24's screenshot; compared with the
   rasterized view. Real-time Solari and DLSS are
   mentioned with a pointer to Volume 4.
9. **The scanned hall** (today's Chapter 13, condensed): splats behind the twin, their
   registration, what a scan must not be used for. Waits for `bevy_gaussian_splatting`,
   and is dropped at the spring 2027 cutoff if the crate is still missing.

- **Programs (plan):** `ch13_two_views`, `ch13_daylight` (headless image sequence),
  `ch13_plant_materials`, `ch13_photo_mode` (path tracer, needs ray tracing, with a
  message and exit otherwise), `ch13_scanned_hall` (waits). A test for the
  solar-position function against published values.
- **Twin piece:** in `twin2-viz-extras`, a presentation camera plugin and a lighting
  section in Volume 3's view configuration (sky, time of day, quality preset);
  `twin2-studio` gets a "render still" console command. Fits decision 30 (Volume 2's
  crates stay as released).

### 8.2 Volume 4: *Realism and Immersion* (working title)

An outline for the author to react to. Chapter numbers are provisional.

**Part I. Pictures that hold up**

1. **The frame budget.** Bevy's 3D pipeline in more depth than Volume 1 (forward and
   deferred, prepasses, where each feature runs); GPU profiling with
   `RenderDiagnosticsPlugin`, Tracy and the platform tools (Xcode, RenderDoc, Nsight).
2. **Assets for realism.** From CAD to glTF; Blender as the hub; PBR textures;
   compression and mipmaps in Bevy's asset processor (`CompressedImageSaver`);
   components authored in Blender (Skein, an rc for 0.20); instanced clutter;
   levels of detail; licenses and storage of assets.
3. **Light from probes and bakes.** The global illumination that runs everywhere:
   lightmaps baked in Blender, irradiance volumes, reflection probes and their
   blending, mixed baked and dynamic light.
4. **Ray-traced lighting with Solari.** Rays against rasterization from first
   principles; sampling and noise; ReSTIR and the world cache; requirements and
   fallbacks; validating the real-time result against the path tracer with an image
   metric, the way earlier volumes validate a model against a reference.
5. **Upscaling and denoising.** DLSS super resolution and ray reconstruction; TAA and
   sharpening as the portable route; what the Mac lacks.
6. **Large, detailed scenes.** Meshlets, occlusion culling, visibility ranges, coarse
   proxies for ray tracing; memory budgets.
7. **Offline renders.** Path-traced stills and image sequences rendered headless on a
   GPU machine, and video (Volume 1, Ch. 24).

**Part II. Being there**

8. **Walking the line.** Bevy's free camera; a character controller on Avian
   (`bevy-tnua`, released for 0.20, or `bevy_ahoy`, which uses Volume 3's input
   crate) with stairs, doors and the hall's colliders.
9. **The sound of a plant.** Spatial audio (`bevy_kira_audio`, or `bevy_seedling`
   for HRTF); machine sounds driven by Volume 2's signals; alarms you hear before you
   see them.
10. **Headsets.** XR with `bevy_mod_openxr` (a PR for 0.20; open decision 10 of the
    main plan moves here).

**Part III. Simulators for people and machines**

11. **Training simulators.** Scenarios, faults injected on purpose (Volume 2, Ch. 19's
    suite), an instructor station (Volume 3's workbench and roles), assessment from
    logged actions (Volume 2, Ch. 17).
12. **Virtual cameras and synthetic data.** Camera models (intrinsics, `LensDistortion`,
    exposure, noise); labels from the ECS (segmentation from per-entity unlit IDs on a
    second render layer, depth, boxes); randomized light and materials; datasets
    written with their labels; compared with images from an ESP32-S3 camera.
    Built by hand first, then compared with `bevy_zeroverse`, in the series' manner.
13. **Daylight and lighting studies.** Sun paths over a year for a site, skylights and
    glare, with the limits of Section 6 stated plainly.
14. **Capstone: the twin as a training simulator.** The realistic hall, walkable and in
    a headset, with sound, an instructor and the real controller of Volume 2, Ch. 19
    in the loop.

### 8.3 The "no game examples" rule

`tools/AUTHORING.md` says "No game examples, ever (no players, enemies, health,
damage, score, levels, bullets, sprites of characters...)". Volume 4 needs a decision
on it (Section 9, D4). The proposal keeps the series' identity and rewords the rule
for Volume 4: **game technology, non-game purpose.** Walkthroughs, character
controllers, spatial audio, XR and scenario scoring are in, as tools for training and
review; game content (enemies, health, levels, win and lose) stays out. A trainee's
assessment is a score in the sense of an exam, and the text can say so. The
alternative, a volume that openly teaches games, would be a different series.

### 8.4 Assets

- **Sources** with licenses that fit the books' CC BY-NC-SA and the code's MIT or
  Apache license: CC0 libraries (Poly Haven for HDRIs, textures and models; ambientCG
  for materials) first; Khronos glTF sample assets and Bevy's own asset files only
  after checking each file's license.
- **Storage:** not in the repository. Either Bevy's `https` asset source with URLs
  pinned to a commit (as Bevy's Solari example does), or a fetch script with checksums
  into an ignored folder. The second also works offline after the first fetch.
- **The twin's models:** Volume 3, Chapter 7's station models need UVs, tangents and
  materials before they look like machines. Generating UVs for CAD tessellations is a
  section of its own (Volume 4, Chapter 2), or the twin uses a small set of modeled
  stations under a CC0 license.

### 8.5 Version and timing

- **Volume 3's chapter** stays on 0.20 with the rest of Volume 3 (decision 29). It uses
  nothing experimental except PCSS (a cargo feature, easily left out) and the path
  tracer, which is a reference implementation and changes less than the real-time
  lighting.
- **Volume 4** is planned now and written after Volume 3. Solari's names have held
  since 0.17, but its algorithms, defaults and tuning have changed in every release
  (Section 1), and on the Mac the missing denoiser decides whether real-time ray
  tracing can be taught at all, so a later Bevy version is worth waiting for (Section
  9, D3). PR #26306 would supply that denoiser (Section 5.2).

## 9. Decisions for the author

| # | Question | Options | Proposal |
|---|---|---|---|
| D1 | Where does realistic rendering go? | A. Volume 3 only; B. Volume 4 only; C. both, split by readiness | **C** (Section 7.1). **Decided on 23 October: C** |
| D2 | Where does Volume 3's chapter go? | C1. Chapter 13 becomes *Realistic Views*; C2. a new Chapter 13, renumbering 13 to 15 | **C1** (Section 7.2). **Decided on 23 October: C1** |
| D3 | Which Bevy version does Volume 4 target? | 0.20, like Volumes 1 to 3; the next version, starting the series' second edition | **The next version** (0.21 already brings Solari's point, spot and rect lights and alpha masks, and may bring MetalFX ray reconstruction, #26306), decided when Volume 3 is finished, after checking Solari's state then |
| D4 | The "no game examples" rule in Volume 4 | keep as is; reword to "game technology, non-game purpose"; drop | **Reword** (Section 8.3) |
| D5 | Hardware for the author | Mac only (no DLSS, no Vulkan path); plus an NVIDIA RTX machine, owned or rented | **Settled on 23 October: the Mac only**; the author has no plans for an RTX machine. Volume 4 therefore shows no DLSS program, and real-time Solari only as the Mac renders it (Section 9.1) |
| D6 | Assets | CC0 libraries, fetched; modeled twin stations; Chapter 7's CAD models with generated UVs | **CC0, fetched, never committed**; the twin's stations decided in a trial |
| D7 | XR (open decision 10 of the main plan) | Volume 3; Volume 4; neither | **Volume 4**, Chapter 10 |

### 9.1 Volume 4 without an RTX machine

With D5 settled, every output in Volume 4 comes from the Mac (an M4 Pro, Metal). What
changes in the outline of Section 8.2:

- **Chapter 5, upscaling and denoising,** becomes a section: DLSS described from Bevy's
  sources and documentation, with a note that it was not run, and no program. The
  portable route (TAA, sharpening, `bevy_metalfx` if it is maintained by then) carries
  the chapter's examples. If PR #26306 is released by then, MetalFX ray reconstruction
  carries them instead and the chapter can stay a chapter: DLSS and MetalFX read the
  same guides from Solari, so the program runs on the Mac and DLSS is described next to
  it.
- **Chapter 4, Solari,** teaches real-time ray tracing from its algorithms and the path
  tracer, and shows real-time output only if a denoiser that runs on the Mac exists by
  then. As of 26 October one does, as PR #26306 (MetalFX ray reconstruction), and it
  runs on the author's M4 Pro (Section 5.2; Volume 3, Chapter 14 previews it); if it is in the Bevy version Volume 4
  targets, the chapter shows clean real-time Solari from real runs, with the upscaling
  modes as part of the frame budget. Otherwise its real-time section shows the noisy
  picture honestly, as Section 5.1 measured it.
- **The Vulkan and DirectX 12 paths, AMD and Intel GPUs** are described, not verified.
- **Offline renders (Chapter 7) and the path tracer** gain weight: they are what the Mac
  does well.

## 10. Next steps

Steps 1, 2 and the Volume 3 part of step 4 were done on 23 October, in the chapter
itself (Volume 3, Chapter 13, and the main plan's Appendix C). Step 3 is dropped with D5.

1. **The hall on the rasterizer** (the Mac, now): the twin's layout with Chapter 7's
   models, a presentation camera (atmosphere, environment light, shadows, SSAO, decals
   for floor markings), measured frame by frame. It shows whether Volume 3's chapter
   holds its promise with the assets the twin has.
2. **The same hall under Solari** (the Mac): what Chapter 7's models need for
   `RaytracingMesh3d`, luminaires as emissive meshes, a path-traced still, and how long
   it takes to converge in a hall instead of a small room.
3. **DLSS on NVIDIA hardware** (borrowed or rented): Bevy's Solari example with `dlss`,
   then step 2's hall; frame times with and without ray reconstruction.
4. **After D1 and D2:** the new sketch of Volume 3, Chapter 13 in place of the current
   one; the main plan's Sections 6.2, 10 and 13 updated; and, for Volume 4, a
   `volume-4/sketches/` folder per `tools/SKETCHES.md`, with a plan of its own.
5. **Follow PR #26306** (added on 26 October): run Section 5.2 again when it changes or
   merges, and check its milestone when 0.21's release candidate is cut. Volume 3,
   Chapter 14 depends on it since the same day: rerun its programs and tests in
   `volume-3/code/preview/` when the pull request changes. The
   `Performance` panic of Section 5.2 is not reported yet; reporting it on the PR is
   the author's call.

## Appendix A. Sources checked

On 23 October 2026, in the Cargo registry unless a URL is given:

- `bevy-0.20.0`: `Cargo.toml` (features `bevy_solari`, `dlss`, `force_disable_dlss`,
  `meshlet`, `experimental_pbr_pcss`, `free_camera`), `examples/3d/` (`solari.rs` and
  the other realism examples), `_release-content/release-notes/solari_metal.md` and
  `mesh_shaders.md`, and the migration guides on atmosphere, transmission,
  tonemapping and OIT. The release note `solari.md` is a stub in the released crate.
- `bevy_solari-0.20.0`: `lib.rs` (required GPU features), `realtime/mod.rs`
  (`SolariLighting` and its requirements), `scene/types.rs` (`RaytracingMesh3d`),
  `scene/bindings.wesl` (the material fields), `scene/binder/` (lights and limits),
  `pathtracer/mod.rs`.
- `bevy_anti_alias-0.20.0`, `dlss/mod.rs`; `dlss_wgpu-6.0.0`, `README.md` and
  `build.rs`.
- `bevy_mesh-0.20.0` (`Mesh::enable_raytracing`), `bevy_light-0.20.0` (`Atmosphere`,
  `AtmosphereEnvironmentMapLight`), `bevy_render-0.20.0` (`settings.rs`, backends).
- `wgpu-hal-30.0.1`: ray-query support per backend (Metal: macOS 15 and
  `supportsRaytracing`; DX12: shader model 6.5; Vulkan: the acceleration-structure
  extensions).
- `bevy_solari` 0.17.2, 0.18.1 and 0.19.1, downloaded from crates.io, to compare the
  public types, required features and shaders across releases.
- The trial of Section 5, in a scratch crate outside the repository.
- On the web: the crates.io API for every crate of Section 3.4; GitHub for Bevy's PRs
  #25913, #25996 and #25930 (merged), issue #26131 (M2 Max, with the Solari author's
  answer that ray tracing needs an M3 or newer), the tracking issue #20203, and the
  crates' repositories; Bevy's release notes for 0.17 to 0.20 and the Solari author's
  posts at jms55.github.io for the history and timings of Section 3.2;
  github.com/bevyengine/dlss_wgpu. The survey was delegated and its key claims (the
  three PRs, #26131, `bevy_zeroverse`, `bevy_metalfx`, the texture compressor) checked
  again directly.

On 26 October 2026: PR #26306 at `1d8c5af` (fetched from GitHub; its diff against main
`fd9e760`: `bevy_anti_alias/src/metal_fx/`, the shared `ray_reconstruction.rs`,
`bevy_solari`'s realtime node and guides, the `solari` example, and the release note
`metal_fx_ray_reconstruction.md`), issue #26307, and `metalfx_wgpu` at `128d0c1`
(`temporal_denoised_scaler.rs`: the quality modes and the scale check). The trial of
Section 5.2, in a scratch crate outside the repository.
