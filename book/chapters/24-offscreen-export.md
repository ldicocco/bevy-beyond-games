# Chapter 24 · Offscreen Rendering, Screenshots and Image Export

A visualization rarely ends at the window. The figures of a simulation study go
into a report or a paper. A nightly job renders the state of a digital twin and
attaches the image to an e-mail. A regression test compares today's rendering of
a reference dataset with yesterday's. A tool shows small thumbnails of a dozen
datasets, or a minimap of a factory floor in the corner of the main view. A
two-minute simulation becomes a video for a presentation. All of these need
pixels that go somewhere other than the screen, sometimes on a machine that has
no screen at all.

Bevy is well suited for this, because for the renderer the window is not
special. A camera draws into a *render target*; a window's surface is one kind of
target and a texture in GPU memory is another. Once you see it that way, the
rest of the chapter follows: save what a target contains (screenshots), show a
texture target inside your UI (render to texture), drop the window entirely
(headless rendering) and copy the texture into CPU memory to do with it whatever
you like (GPU readback).

**In this chapter you will learn:**
- what a render target is, and how to make a camera draw into an `Image`
- how screenshots work in Bevy 0.20: a `Screenshot` entity, an observer and
  `save_to_disk`
- how to render a second view into a texture and show it in the UI, as a minimap
- how to run a rendering `App` with no window and no display server
- how `Readback` copies textures and buffers from the GPU to the CPU, what it
  does under the hood, and why rows come back padded
- how to batch-export a series of figures to PNG files and turn a frame sequence
  into a video with `ffmpeg`

## Render targets

In Chapter 18 you met cameras and learned that each camera renders into a render
target, by default the primary window. The target is a separate component on the
camera entity, `RenderTarget`, with four variants:

| Variant | Where the camera draws |
|---|---|
| `Window(WindowRef)` | a window's surface (the default: `WindowRef::Primary`) |
| `Image(ImageRenderTarget)` | a texture that is also an `Image` asset |
| `TextureView(ManualTextureViewHandle)` | a texture view created outside Bevy (e.g. OpenXR) |
| `None { size }` | no color output at all, for depth-only prepasses |

Older tutorials set the target through a field, `Camera { target: ... }`; today
`RenderTarget` is its own component, required by `Camera`, so a camera without
one targets the primary window.

To render into a texture, create an `Image` that the GPU is allowed to draw into
and point a camera at it. `Image::new_target_texture` does the first part:

```rust
let image = Image::new_target_texture(1200, 800, TextureFormat::Rgba8UnormSrgb, None);
let handle = images.add(image);
commands.spawn((Camera3d::default(), RenderTarget::Image(handle.into())));
```

Two details of that constructor matter. The *format* decides what a pixel is:
`Rgba8UnormSrgb` stores four bytes per pixel, sRGB-encoded, which is what PNG
files and displays expect; `Rgba16Float` stores half floats, which you want for
HDR rendering or when the values themselves are data. And the *usage flags*
decide what the GPU may do with the texture. `new_target_texture` sets
`RENDER_ATTACHMENT` (a camera may draw into it), `TEXTURE_BINDING` (a shader may
sample it, so the UI or a material can display it) and `COPY_DST`. If you want to
copy the pixels out again, you add `COPY_SRC` yourself. GPUs are strict about
these flags because they influence where and how the driver allocates the
memory; a missing flag is a validation error, not a slow path.

`ImageRenderTarget` also carries a `scale_factor` (the `From<Handle<Image>>`
conversion sets 1.0). It plays the role of a window's DPI scale for the UI drawn
on that camera: with 2.0, a 1200-pixel-wide image lays out UI as if it were 600
logical pixels wide, and text and borders come out twice as large.

Where are the pixels after rendering? In GPU memory, in the render world
(Chapter 18). Your systems in the main world cannot read them directly; they can
only ask the renderer to copy them somewhere. Everything else in this chapter is
about the different ways of asking.

## Screenshots

### A screenshot is an entity

In Bevy 0.20 you take a screenshot by spawning an entity with a `Screenshot`
component and attaching an observer that receives the result:

```rust
commands
    .spawn(Screenshot::primary_window())
    .observe(save_to_disk("screenshot.png"));
```

`Screenshot` is a thin wrapper around a `RenderTarget`, with constructors for the
common cases: `Screenshot::primary_window()`, `Screenshot::window(entity)`,
`Screenshot::image(handle)` and `Screenshot::texture_view(handle)`.

Why an entity rather than a function call such as `take_screenshot()`? Because
the result does not exist yet. The request has to travel to the render world, the
frame has to be drawn, the texture has to be copied into a buffer, the GPU has to
finish, and the buffer has to be mapped and converted into an `Image`. That takes
a frame or two, and in the meantime your app keeps running. Modeling the request
as an entity gives it a place to live while it is in flight, and an observer
(Chapter 7) is the natural way to be called back when it completes. The life of
the entity is:

1. You spawn it. At the end of the frame, extraction finds it, records the target
   in the render world and inserts a `Capturing` marker on it.
2. The renderer prepares a copy of the target, draws the frame and copies it to a
   buffer, which is then mapped asynchronously.
3. A system in the main world's `Update` receives the pixels, inserts a
   `Captured` marker and triggers `ScreenshotCaptured` on the entity. The event
   carries the pixels as an `Image`.
4. In `First` of the next frame, entities with `Captured` are despawned.

The `Capturing` marker is handy for UI feedback: the official `screenshot`
example changes the mouse cursor while any entity has it.

### Saving to disk and reacting to the result

`save_to_disk(path)` is a function that *returns an observer*: a closure of type
`impl FnMut(On<ScreenshotCaptured>)` that converts the image and writes it. The
file format follows the extension. Two behaviors of the 0.20 implementation are
worth knowing. For ordinary 8-bit targets the alpha channel is dropped and the
file is written as RGB, so a transparent background does not survive. For float
targets (`Rgba16Float`, `Rgba32Float`, for example an `Hdr` camera rendering into
an image), `.exr` and `.hdr` keep values above 1.0, while any other format clips
them to 8-bit sRGB with a warning. EXR output needs Bevy's `exr` cargo feature.

Since an entity can have several observers, you can add your own next to
`save_to_disk`. The windowed example of this chapter,
`code/examples/examples/ch24_screenshot_hotkey.rs`, saves a screenshot when you
press `S` and reports the result in a status line:

```rust
/// `S`: capture the whole window, exactly as it was presented.
fn window_screenshot(mut commands: Commands, mut counter: ResMut<ScreenshotCounter>) {
    let path = format!("{SCREENSHOT_DIR}/window-{:03}.png", counter.0);
    counter.0 += 1;
    commands
        .spawn(Screenshot::primary_window())
        .observe(save_to_disk(path.clone()))
        .observe(report_saved(path));
}
```

`report_saved` builds the second observer. It returns a closure that captures the
path and asks for a system parameter, exactly like `save_to_disk` does:

```rust
/// Builds an observer that shows the saved file in the status line.
/// Several observers can watch the same screenshot entity.
fn report_saved(
    path: String,
) -> impl FnMut(On<ScreenshotCaptured>, Single<&mut Text, With<StatusText>>) {
    move |captured, mut status| {
        let size = captured.image.size();
        status.0 = format!("Saved {path} ({} x {} px)", size.x, size.y);
    }
}
```

Observers are systems, so the closure may take any system parameters after the
`On<...>` event, here a `Single` to reach the status text. The `ScreenshotCaptured`
event dereferences to its `Image`, so you could also analyze the pixels in memory
instead of (or in addition to) saving them.

### An automatic screenshot at startup

Taking a screenshot in a `Startup` system is tempting and wrong: nothing has been
drawn yet. Shaders load asynchronously, pipelines compile, the window may not
have its final size, so the first frames can be empty or incomplete. Wait a few
frames. A run condition on the `FrameCount` resource (from
`bevy::diagnostic`) expresses this without any bookkeeping:

```rust
startup_screenshot.run_if(|frames: Res<FrameCount>| {
    frames.0 == STARTUP_SCREENSHOT_FRAME
}),
```

The system itself is the same as the hotkey version with a fixed file name:

```rust
/// Runs once, at frame `STARTUP_SCREENSHOT_FRAME` (see the run condition).
fn startup_screenshot(mut commands: Commands) {
    let path = format!("{SCREENSHOT_DIR}/startup.png");
    commands
        .spawn(Screenshot::primary_window())
        .observe(save_to_disk(path.clone()))
        .observe(report_saved(path));
}
```

When you run the example, the console shows the line logged by `save_to_disk`:

```text
INFO bevy_render::view::window::screenshot: Screenshot saved to screenshots/startup.png
```

and the status line in the window confirms it (see the figure in the next
section). The saved file has the window's size in *physical* pixels: 1280 by 720
on a display with scale factor 1, twice that on a typical HiDPI laptop screen.

### One screenshot per target per frame

The renderer copies each target at most once per frame. If two `Screenshot`
entities name the same target in the same frame, the second one is skipped.
Spawning an extra window screenshot in the same system as the startup one
produces:

```text
WARN bevy_render::view::window::screenshot: Duplicate render target for screenshot,
     skipping entity 475v0: Window(...)
```

The skipped entity is despawned, so its observers never run. If you need several
files from the same frame, take one screenshot and save it several times from
one observer.

## Render to texture inside the app: a minimap

A texture that a camera draws into can be used like any other texture: on a
material, on a sprite, or in the UI. That is how you build a minimap, a
picture-in-picture view of a different part of the scene, or live thumbnails of
several simulation runs. The example adds a top-down view of the production line
in the lower-right corner.

The minimap is a second camera with three differences from the main one:

```rust
fn setup_minimap(mut commands: Commands, mut images: ResMut<Assets<Image>>) {
    // A texture that a camera can render into and the UI can sample from.
    let mut image = Image::new_target_texture(
        MINIMAP_PIXELS,
        MINIMAP_PIXELS,
        TextureFormat::Rgba8UnormSrgb,
        None,
    );
    image.asset_usage = RenderAssetUsages::RENDER_WORLD; // GPU-only pixels
    let handle = images.add(image);

    commands.spawn((
        Camera3d::default(),
        Camera {
            // Render before the main camera (order 0), so the texture is
            // up to date when the UI samples it in the same frame.
            order: -1,
            clear_color: ClearColorConfig::Custom(Color::srgb(0.20, 0.22, 0.26)),
            ..default()
        },
        RenderTarget::Image(handle.clone().into()),
        // Straight down, with -Z pointing "up" in the image.
        Projection::from(OrthographicProjection {
            scaling_mode: ScalingMode::FixedVertical {
                viewport_height: 14.0,
            },
            ..OrthographicProjection::default_3d()
        }),
        Transform::from_xyz(0.0, 20.0, 0.0).looking_at(Vec3::ZERO, Vec3::NEG_Z),
        // Sees the normal scene (layer 0) and the minimap-only markers (layer 1).
        RenderLayers::from_layers(&[0, 1]),
    ));
    commands.insert_resource(MinimapImage(handle));
}
```

- `RenderTarget::Image` makes it draw into the 512 by 512 texture instead of the
  window. `RenderAssetUsages::RENDER_WORLD` tells Bevy that the CPU never needs
  the (initially empty) pixel data, so it is dropped from the main world after
  the upload.
- `order: -1` makes it render before the main camera (order 0). Both cameras run
  in the same frame; rendering the minimap first means the UI, drawn by the main
  camera, samples a texture that is already up to date. With the opposite order
  the minimap would show the previous frame, which is usually invisible but is
  worth knowing about.
- `RenderLayers::from_layers(&[0, 1])` lets it see two layers. Every entity
  without a `RenderLayers` component is on layer 0, which both cameras see. The
  colored status markers above the machines are on layer 1 only, so they appear
  in the minimap but not in the main view. Render layers are the standard way to
  have different cameras show different subsets of one world.

The orthographic projection with `ScalingMode::FixedVertical` shows a fixed
14 m by 14 m area, and `looking_at(Vec3::ZERO, Vec3::NEG_Z)` points the camera
straight down with world -Z as "up" in the image.

To display the texture, give an `ImageNode` the same handle:

```rust
// The minimap panel: an ImageNode that samples the camera's target texture.
let shown = (MINIMAP_PIXELS / 2) as f32;
commands.spawn((
    Node {
        position_type: PositionType::Absolute,
        right: px(16),
        bottom: px(16),
        flex_direction: FlexDirection::Column,
        align_items: AlignItems::Center,
        padding: UiRect::all(px(6)),
        row_gap: px(4),
        border: UiRect::all(px(1)),
        ..default()
    },
    BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.6)),
    BorderColor::all(Color::srgb(0.5, 0.5, 0.55)),
    children![
        (Text::new("Top view (render to texture)"), small),
        (
            ImageNode::new(minimap.0.clone()),
            Node {
                width: px(shown),
                height: px(shown),
                ..default()
            },
        ),
    ],
));
```

The texture has 512 pixels per side but is shown at 256 logical pixels, so it
stays sharp on a HiDPI display, where 256 logical pixels are 512 physical ones.

![The production line seen by the main camera, with a live top view rendered into a texture and shown in a UI panel; the status markers above the machines exist only on render layer 1 and are therefore visible only in the minimap.](../images/screens/ch24_screenshot_hotkey.png)

The minimap texture can be saved on its own, too. `M` spawns a screenshot of the
image target instead of the window:

```rust
/// `M`: capture the minimap's render target image, not the window.
fn minimap_screenshot(
    mut commands: Commands,
    minimap: Res<MinimapImage>,
    mut counter: ResMut<ScreenshotCounter>,
) {
    let path = format!("{SCREENSHOT_DIR}/minimap-{:03}.png", counter.0);
    counter.0 += 1;
    commands
        .spawn(Screenshot::image(minimap.0.clone()))
        .observe(save_to_disk(path.clone()))
        .observe(report_saved(path));
}
```

The result is a 512 by 512 PNG of exactly what the minimap camera drew, without
the window around it.

> [!TIP]
> For a 3D view embedded in a UI layout, look at `ViewportNode` in `bevy_ui`. You
> give it a camera entity whose target is an image; it resizes that image to the
> node's size and, with picking enabled, forwards pointer input into the
> viewport. The explicit `ImageNode` approach shown here is what you need when
> the texture size should not follow the layout, or when the same texture is also
> used elsewhere.

Remember the warning from Chapter 18: UI is drawn by one camera. Bevy picks the
camera with the highest order *among those that render to the primary window*,
so the minimap camera, which targets an image, is never chosen by accident.

## Rendering without a window

### Why bother

A batch job that renders figures should not open a window. On a build server
there may not even be a display to open it on. What you still need is a GPU (or a
software rasterizer, see below) and the renderer. In Bevy terms that means:
keep `RenderPlugin`, drop the part that talks to the operating system's
windowing, and replace the loop that the windowing library used to drive.

The first example of this chapter,
`code/examples/examples/ch24_figure_export/main.rs`, builds such an app:

```rust
App::new()
    .add_plugins(
        DefaultPlugins
            // No primary window, and do not quit just because no window is open.
            .set(WindowPlugin {
                primary_window: None,
                exit_condition: ExitCondition::DontExit,
                ..default()
            })
            // Compile pipelines before the frame that needs them (no pop-in).
            .set(RenderPlugin {
                synchronous_pipeline_compilation: true,
                ..default()
            })
            // Keep the console quiet: only our own println! output.
            .set(LogPlugin {
                level: Level::WARN,
                ..default()
            })
            // No winit: no event loop, no display server needed.
            .disable::<WinitPlugin>(),
    )
    // Without winit, something else must drive the main loop.
    .add_plugins(ScheduleRunnerPlugin::run_loop(Duration::ZERO))
```

(the rest of the builder inserts resources and adds systems). Each change has a
reason:

- **`primary_window: None`.** By default `WindowPlugin` spawns a `Window`
  entity. Without one, nothing asks for a surface.
- **`ExitCondition::DontExit`.** The default, `OnAllClosed`, adds a system to
  `Last` that sends `AppExit` as soon as no `Window` entity exists, which would
  end our app after the first frame. With `DontExit`, quitting is our job: the
  app writes `AppExit::Success` when the last file is saved.
- **`.disable::<WinitPlugin>()`.** `winit` owns the event loop of a windowed
  Bevy app. It is not needed here, and in an environment without a display
  server it can fail at startup.
- **`ScheduleRunnerPlugin::run_loop(Duration::ZERO)`.** Something has to call
  `app.update()` repeatedly. Chapter 4 introduced this runner for headless
  simulations; with a zero wait it renders frames as fast as the GPU allows.
- **`synchronous_pipeline_compilation: true`.** On most platforms Bevy compiles
  render pipelines in background tasks, so an object whose pipeline is not ready
  is simply not drawn yet. For an export you would rather wait than get an image
  with missing parts. (The documentation notes that this setting has no effect
  on macOS, where compilation is synchronous anyway.)
- **`LogPlugin` at `WARN`.** Only so that the program's own output stays readable.

Pipelined rendering (Chapter 18) stays on; the render world still runs on its
own thread, one frame behind the main world. We will have to keep that in mind
when we decide *which* frame to save.

One more adjustment is needed when the scene has UI (our figures have a title and
a colorbar drawn with `bevy_ui`). The default UI camera is chosen among the
cameras that render to the primary window, and there is none. Marking the figure
camera with `IsDefaultUiCamera` fixes that:

```rust
// The texture the camera renders into. COPY_SRC lets us copy it to a buffer.
let mut target =
    Image::new_target_texture(WIDTH, HEIGHT, TextureFormat::Rgba8UnormSrgb, None);
target.texture_descriptor.usage |= TextureUsages::COPY_SRC;
// The CPU never needs the (empty) pixel data: keep it in the render world only.
target.asset_usage = RenderAssetUsages::RENDER_WORLD;
job.target = images.add(target);

commands.spawn((
    Camera3d::default(),
    RenderTarget::Image(job.target.clone().into()),
    // No tone curve: keep the colormap colors as close as possible.
    Tonemapping::Linear,
    // There is no window, so tell bevy_ui which camera to draw the UI on.
    IsDefaultUiCamera,
    Transform::from_xyz(1.9, 1.7, 2.4)
        .looking_at(Vec3::new(0.0, -0.2, 0.0), Vec3::Y),
));
```

`Tonemapping::Linear` is new in 0.20: it applies no tone curve, so the colors of
the colormap reach the file as unchanged as lighting allows. (In 0.20
`Tonemapping::None` became a full pass-through that also disables dithering and
color grading; `Linear` is the setting that older code meant by `None`.)

> [!NOTE]
> A headless *rendering* app still needs a graphics adapter. On a server
> without a GPU, wgpu can fall back to a software adapter: `bevy_render`
> documents the environment variable `WGPU_FORCE_FALLBACK_ADAPTER=1` for this,
> and logs a warning that software rendering is likely to be very slow. If you
> only need simulation and no images, use `MinimalPlugins` as in Part II and do
> not load the renderer at all.

## Getting pixels back: GPU readback

### Why it is not a simple copy

The GPU executes commands asynchronously. When a system "draws" something, it
only records commands into a buffer that is submitted later; the GPU runs them
some time after that, while the CPU is already preparing the next frame. GPU
memory is also, in general, not directly accessible to the CPU. To read a texture
you therefore have to:

1. allocate a *staging buffer* that the CPU is allowed to map (`MAP_READ`),
2. record a copy from the texture into that buffer, after the commands that draw
   the texture,
3. submit, and wait until the GPU has actually executed the copy,
4. *map* the buffer, which makes its memory readable from the CPU, copy the bytes
   out, and unmap it again.

Step 3 is the interesting one. Waiting by blocking the thread wastes time;
waiting asynchronously means the data arrives one or more frames later, in a
callback. Bevy's answer is a component that does all four steps for you and
delivers the bytes through an event.

### The Readback component

`bevy::render::gpu_readback` provides `Readback`, a component that names a GPU
resource to copy:

- `Readback::texture(handle)` for an `Image`,
- `Readback::buffer(handle)` for a `ShaderBuffer` (a storage buffer asset,
  Chapter 25),
- `Readback::buffer_range(handle, start, size)` for part of a buffer.

As long as an entity has a `Readback`, the copy is repeated every frame, and each
time the result arrives Bevy triggers `ReadbackComplete` on the entity. The event
has a `data: Vec<u8>` field (it also dereferences to it) and a helper
`to_shader_type::<T>()` that decodes the bytes into a type with a GPU layout, for
example `Vec<u32>`. For a single copy, spawn the bundle returned by
`ReadbackOnce::texture(handle)` (and its buffer siblings): it adds a marker that
removes the `Readback` again in the next frame's `First` schedule, so exactly one
copy is made.

The resource must allow being copied from: a texture needs the `COPY_SRC` usage,
which is why the figure exporter adds it to its target. `ShaderBuffer`'s default
usage already includes `COPY_SRC`.

### Under the hood

It is worth following one readback through both worlds, because it shows the
render world doing real work on your behalf. The plugin (`GpuReadbackPlugin`,
part of `RenderPlugin`) extracts `Readback` components like any other extracted
component and then:

![A readback requested in frame N is extracted, gets a staging buffer in PrepareResources, is copied after the frame's rendering, is mapped asynchronously in Cleanup, and is delivered to an observer in the main world by a later extraction.](../images/ch24-readback-flow.svg)

- in `RenderSystems::PrepareResources`, takes a staging buffer from a pool keyed
  by size (buffers unused for ten frames are freed),
- after the frame's render graph has run, records `copy_texture_to_buffer` (or a
  buffer-to-buffer copy) and submits it, in the same function that also submits
  screenshot copies,
- in `RenderSystems::Cleanup`, calls `map_async` with a callback that, once the
  GPU is done, copies the bytes into a `Vec<u8>` and sends it through a channel,
- in a later `ExtractSchedule`, when the main world is accessible, polls the
  channel and calls `main_world.trigger(ReadbackComplete { .. })`.

So nothing blocks: the main world keeps running, and your observer runs a frame
or two after the request. That latency is the price of not stalling the
pipeline.

### Rows come back padded

wgpu requires that when a texture is copied into a buffer, each row starts at a
multiple of 256 bytes (`COPY_BYTES_PER_ROW_ALIGNMENT`). A 1200-pixel row of
`Rgba8UnormSrgb` is 4,800 bytes, which is not a multiple of 256, so each row in
the buffer is padded to 4,864 bytes. `Readback` hands you the buffer as it is,
padding included. Before treating the bytes as an image you must strip the
padding again:

```rust
/// Copies from a texture to a buffer must use rows whose length is a multiple of
/// `COPY_BYTES_PER_ROW_ALIGNMENT` (256 bytes). Strip that padding again.
fn remove_row_padding(
    data: &[u8],
    width: u32,
    height: u32,
    bytes_per_pixel: u32,
) -> Vec<u8> {
    let row_bytes = (width * bytes_per_pixel) as usize;
    let padded_row_bytes = RenderDevice::align_copy_bytes_per_row(row_bytes);
    if padded_row_bytes == row_bytes {
        return data.to_vec();
    }
    data.chunks(padded_row_bytes)
        .take(height as usize)
        .flat_map(|row| &row[..row_bytes])
        .copied()
        .collect()
}
```

`RenderDevice::align_copy_bytes_per_row` rounds a row length up to the required
alignment; if the image width already gives aligned rows (for example 1024
pixels of 4 bytes), there is nothing to do. Forgetting this step produces a
classic artifact: an image that is sheared diagonally, because every row starts a
little further to the right than the previous one.

### The manual way

Before `Readback` existed, the only way was to write the render-world part
yourself, and the official `headless_renderer` example (in Bevy's
`examples/app` folder) still does so. Its core is a render-world system in the
`RenderGraph` schedule (Chapter 25 explains this schedule) that records the copy,
and a system in the `Render` schedule that maps the buffer and *blocks* until the
GPU is done:

```rust
// In the RenderGraph schedule, after RenderGraphSystems::Submit:
encoder.copy_texture_to_buffer(src_image.texture.as_image_copy(), buffer_info, size);
render_queue.submit(std::iter::once(encoder.finish()));

// In the Render schedule, after RenderSystems::Render:
let slice = image_copier.buffer.slice(..);
slice.map_async(MapMode::Read, move |result| tx.send(result).unwrap());
render_device.poll(PollType::wait_indefinitely())?; // block the render thread
rx.recv()?;
sender.send(slice.get_mapped_range().unwrap().to_vec())?; // to the main world
image_copier.buffer.unmap();
```

The bytes then travel to the main world over a `crossbeam_channel`, much like the
external threads of Chapter 13. Writing this yourself gives you full control,
for instance to stream every single frame into an encoder without gaps or to
reuse one buffer forever, at the price of about two hundred lines and some easy
ways to deadlock. For exporting figures, `Readback` is the better tool.

## Putting it together: batch figure export

The example renders the first six vibration modes of a square membrane, each as a
lit 3D surface with a diverging colormap, a title, the mode's frequency relative
to the fundamental and a colorbar, and writes them as PNG files into a folder in
the system's temporary directory. Then it exits. Run it with:

```sh
cargo run --example ch24_figure_export
```

The program is split into two files. `scene.rs` holds the content: the list of
figures (`FigureSpec`), the surface mesh $z = \sin(m\pi x)\sin(n\pi y)$ built with
the techniques of Chapter 20, the colormap and the UI labels. `main.rs` holds
the headless app and the export machinery, which is what this section is about.

### A state machine over frames

Exporting is a sequence of steps that each take one or more frames: warm up,
change the scene, let it settle, request a copy, wait for the bytes, save,
continue with the next figure. That is a state machine, kept in a resource:

```rust
#[derive(Resource)]
struct ExportJob {
    figures: Vec<FigureSpec>,
    out_dir: PathBuf,
    phase: Phase,
    /// The offscreen texture the camera renders into.
    target: Handle<Image>,
    frames: u32,
}
```

with a `Phase` enum of four states: `WarmingUp(frames_left)`,
`Settling { figure, frames_left }`, `WaitingForReadback { figure }` and
`Saved { figure }`. One system advances it every frame:

```rust
fn drive_export(
    mut commands: Commands,
    mut job: ResMut<ExportJob>,
    mut meshes: ResMut<Assets<Mesh>>,
    surface: Single<&Mesh3d, With<MembraneSurface>>,
    mut title: Single<&mut Text, (With<TitleText>, Without<SubtitleText>)>,
    mut subtitle: Single<&mut Text, (With<SubtitleText>, Without<TitleText>)>,
    mut exit: MessageWriter<AppExit>,
) {
    job.frames += 1;
    let next_figure = match job.phase {
        Phase::WarmingUp(0) => Some(0),
        Phase::WarmingUp(n) => {
            job.phase = Phase::WarmingUp(n - 1);
            None
        }
        Phase::Settling {
            figure,
            frames_left: 0,
        } => {
            // The scene for `figure` has been on screen for a few frames:
            // ask the render world to copy the target texture back to us.
            commands
                .spawn(ReadbackOnce::texture(job.target.clone()))
                .observe(save_figure);
            job.phase = Phase::WaitingForReadback { figure };
            None
        }
        Phase::Settling {
            figure,
            frames_left,
        } => {
            job.phase = Phase::Settling {
                figure,
                frames_left: frames_left - 1,
            };
            None
        }
        // `save_figure` moves us on to `Saved` when the pixels arrive.
        Phase::WaitingForReadback { .. } => None,
        Phase::Saved { figure } if figure + 1 < job.figures.len() => Some(figure + 1),
        Phase::Saved { .. } => {
            println!(
                "Done: {} files in {} frames.",
                job.figures.len(),
                job.frames
            );
            exit.write(AppExit::Success);
            None
        }
    };

    if let Some(index) = next_figure {
        // Change the scene: new surface mesh and new labels.
        let spec = &job.figures[index];
        if let Some(mut mesh) = meshes.get_mut(&surface.0) {
            *mesh = membrane_mesh(&spec.modes);
        }
        title.0 = spec.title.clone();
        subtitle.0 = spec.subtitle.clone();
        job.phase = Phase::Settling {
            figure: index,
            frames_left: SETTLE_FRAMES,
        };
    }
}
```

Walking through the states:

- **Warming up.** Ten frames pass before the first figure, to give shader
  loading and pipeline compilation time to finish.
- **Changing the scene.** When a figure is due, the system replaces the surface
  mesh through `Assets::get_mut` (the guard marks the asset as changed, so the
  renderer re-uploads it, Chapter 20) and rewrites the two text labels.
- **Settling.** Two more frames pass. Changes made in frame *N* are extracted at
  the end of frame *N* and drawn while the main world runs frame *N + 1*; asking
  for the copy a couple of frames later leaves a margin for everything that is
  prepared lazily.
- **Requesting the copy.** `ReadbackOnce::texture(...)` is spawned with
  `save_figure` as its observer, and the phase waits. Note that the system does
  not call anything to wait for the result; it simply does nothing in that phase.
- **Next.** When the observer has marked the figure as saved, the system moves
  to the next one, or writes `AppExit::Success` after the last.

### Saving the pixels

The observer turns the bytes into a PNG:

```rust
/// Observer: runs when the GPU -> CPU copy requested by `ReadbackOnce` is done.
fn save_figure(readback: On<ReadbackComplete>, mut job: ResMut<ExportJob>) {
    let Phase::WaitingForReadback { figure } = job.phase else {
        return;
    };
    // Rows in the copied buffer are padded to a multiple of 256 bytes.
    let pixels = remove_row_padding(&readback.data, WIDTH, HEIGHT, 4);

    let image = Image::new(
        Extent3d {
            width: WIDTH,
            height: HEIGHT,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        pixels,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::MAIN_WORLD,
    );
    let path = job.out_dir.join(&job.figures[figure].file_name);
    let rgba = image
        .try_into_dynamic()
        .expect("Rgba8UnormSrgb converts to an RGBA8 image")
        .to_rgba8();
    rgba.save(&path).expect("cannot write the PNG file");

    let kib = std::fs::metadata(&path)
        .map(|m| m.len() / 1024)
        .unwrap_or(0);
    println!(
        "  [{}/{}] {}  {}  ({kib} KiB)",
        figure + 1,
        job.figures.len(),
        job.figures[figure].file_name,
        job.figures[figure].title,
    );
    job.phase = Phase::Saved { figure };
}
```

After removing the row padding, it wraps the pixels in a Bevy `Image` with the
same format as the target and converts it with `try_into_dynamic()` into an
`image::DynamicImage` from the `image` crate, which Bevy uses for loading and
saving. `to_rgba8()` keeps the alpha channel (unlike `save_to_disk`), and
`save` picks the PNG encoder from the extension. Finally the observer updates the
job's phase, which `drive_export` picks up in the next frame. Observers may
mutate resources like any other system, which is what makes this hand-off so
short.

### The result

A run prints:

```text
Rendering 6 figures at 1200x800 into /var/folders/.../T/bevy-beyond-games-ch24
  [1/6] figure_00.png  Square membrane, mode (1, 1)  (256 KiB)
  [2/6] figure_01.png  Square membrane, mode (2, 1)  (266 KiB)
  [3/6] figure_02.png  Square membrane, mode (2, 2)  (269 KiB)
  [4/6] figure_03.png  Square membrane, mode (3, 1)  (272 KiB)
  [5/6] figure_04.png  Square membrane, mode (3, 2)  (275 KiB)
  [6/6] figure_05.png  Square membrane, mode (3, 3)  (291 KiB)
Done: 6 files in 47 frames.
```

and the fifth file looks like this:

![Mode (3, 2) of a square membrane, rendered without a window, read back from the GPU and saved as a PNG file by the example; the colorbar is a bevy_ui gradient with the same stops as the surface's vertex colors.](../images/ch24-membrane-mode-3-2.png)

Two observations from developing the example are worth passing on. First, the
output is deterministic: running the program several times produced
byte-identical PNG files. That makes rendered images usable in automated tests,
for example to detect an unintended change in a visualization by comparing
against a stored reference (allowing small differences if the test runs on
different GPUs or drivers). Second, on the machine used for this book (macOS,
Metal) the files were also byte-identical with zero warm-up and zero settle
frames. That is because
macOS compiles pipelines synchronously and the scene needs no slow assets. On
other platforms, or with textures and fonts loaded from disk, the first frames
can be incomplete, so keep a margin; it costs a few milliseconds per figure.

Frame counts are not fully deterministic, though: since the readback result
arrives asynchronously, the number of frames per figure can vary by one between
runs. Design export logic around events ("the pixels arrived"), not around a
fixed number of frames.

## From frames to video

A video is just a sequence of images with consistent names. The exporter has a
second mode that renders an animation instead of the mode gallery: a
superposition of modes (1, 1) and (2, 1), each oscillating at its own frequency,
sampled at evenly spaced times. The state machine is the same; only the list of
`FigureSpec`s differs.

```sh
cargo run --example ch24_figure_export -- --frames 60 --out membrane-frames
```

```text
Rendering 60 figures at 1200x800 into membrane-frames
  [1/60] frame_000.png  Square membrane, modes (1,1) + (2,1)  (256 KiB)
  [2/60] frame_001.png  Square membrane, modes (1,1) + (2,1)  (255 KiB)
...
Done: 60 files in 371 frames.
```

`ffmpeg` turns the sequence into an MP4 file that every player and presentation
program accepts:

```sh
ffmpeg -framerate 30 -i membrane-frames/frame_%03d.png \
       -c:v libx264 -pix_fmt yuv420p -crf 18 membrane.mp4
```

`-framerate 30` sets the playback rate of the input sequence, `%03d` matches the
three-digit frame numbers, `libx264` with `-pix_fmt yuv420p` produces the most
widely compatible H.264 stream (it requires even image dimensions), and `-crf 18`
asks for high quality (lower is better, 23 is the default). The 60 frames above
became a 113 KB file. For a GIF, for a wiki page or a chat message, scale it
down:
`ffmpeg -framerate 30 -i membrane-frames/frame_%03d.png -vf "scale=600:-1" membrane.gif`.

Rendering frames offline has a property that screen recording lacks: the time
step is exact. Each frame shows the simulation at precisely the intended time,
however long it took to render, so a slow, high-resolution render produces a
perfectly smooth video.

## Choosing a capture method

| Method | You get | Typical use |
|---|---|---|
| `Screenshot` + `save_to_disk` | a file, or an `Image` in your observer | user-facing screenshots of a window or image target |
| `ReadbackOnce` / `Readback` | raw bytes of a texture or buffer | batch export, analysis of pixels, results of GPU computations |
| your own render-world copy | full control over buffers and timing | streaming every frame, special formats, custom pipelines |

`Readback` is also the bridge back from GPU computations: in Chapter 25 the same
component carries the state of a reaction-diffusion simulation from a compute
shader to the CPU for statistics.

## Common pitfalls

- **Capturing at startup.** A screenshot or readback requested in `Startup` or
  in the first frame often shows an empty or partial image. Wait a few frames, or
  until your assets report that they are loaded.
- **Missing `COPY_SRC`.** A texture without `TextureUsages::COPY_SRC` cannot be
  read back. Removing that line from the figure exporter produces
  `Caught rendering error: Validation Error ... do not contain required usage
  flags TextureUsages(COPY_SRC)`, followed by `Quitting the application due to
  Validation RenderError`: in 0.20, the default `RenderErrorHandler` quits on
  any rendering error. You can install your own handler that returns a
  `RenderErrorPolicy` (`Ignore`, `StopRendering` or `Recover`), but a missing
  usage flag is a bug to fix, not to tolerate.
- **Forgetting row padding.** If an exported image looks sheared, the padding of
  each row was not removed. Image widths whose row size is a multiple of 256
  bytes hide the bug until someone changes the resolution.
- **Two screenshots of one target in one frame.** The second is skipped with a
  "Duplicate render target" warning and its observers never run.
- **Expecting transparency from `save_to_disk`.** It writes 8-bit images as RGB.
  To keep alpha, read the texture back and save it yourself, as the figure
  exporter does.
- **UI missing in offscreen renders.** Without a window there is no default UI
  camera; add `IsDefaultUiCamera` to the camera, or `UiTargetCamera` to the UI
  roots.
- **The app quits immediately or never.** Without windows, the default exit
  condition quits after the first frame; with `ExitCondition::DontExit` you must
  write `AppExit` yourself.
- **Assuming the target's CPU data is current.** The CPU-side `Image` of a render
  target does not follow what the GPU draws (with `RENDER_WORLD` usage it does
  not even keep its pixel data). Pixels from the GPU only reach the CPU through
  a copy.

## Summary

- A camera draws into a render target. A window is one kind; an `Image` created
  with `Image::new_target_texture` is another. Add `COPY_SRC` to read it back.
- Screenshots are entities: spawn `Screenshot::primary_window()` (or
  `Screenshot::image(handle)`) and observe `ScreenshotCaptured`. `save_to_disk`
  is a ready-made observer; you can attach more than one.
- Render to texture plus `ImageNode` gives you minimaps, picture-in-picture
  views and thumbnails. Use `Camera::order` to render the texture first and
  `RenderLayers` to show different things in different views.
- A rendering app without a window keeps `RenderPlugin`, disables `WinitPlugin`,
  sets `primary_window: None` and `ExitCondition::DontExit`, and drives the loop
  with `ScheduleRunnerPlugin`.
- `Readback`/`ReadbackOnce` copy a texture or buffer to the CPU asynchronously
  and deliver the bytes through `ReadbackComplete`. Texture rows come back padded
  to multiples of 256 bytes.
- Batch export is a small state machine over frames, advanced by a system and by
  the readback observer. Offline rendering is deterministic and gives exact time
  steps, which makes it suitable for tests and videos; `ffmpeg` turns numbered
  PNG files into a video.

## Exercises

1. **Transparent figures.** Export the membrane figures with a transparent
   background, for overlaying on slides.
   *Hint:* set the clear color's alpha to 0 (`ClearColor(Color::NONE)`), keep
   `to_rgba8()` in `save_figure`, and check whether the UI and the colorbar still
   look right on both light and dark slide backgrounds.
2. **Print resolution.** Add a `--scale 2` option that renders the figures at
   2400 by 1600 pixels without changing their layout.
   *Hint:* create the target with twice the size and set the `scale_factor` of
   the `ImageRenderTarget` to 2.0, so that the UI is laid out in the same logical
   size.
3. **Thumbnails of several runs.** Extend the screenshot example with three small
   views of the line from different angles, side by side, each rendered into its
   own texture.
   *Hint:* one camera and one image per view; give the cameras different
   negative orders and different `Transform`s.
4. **A visual regression test.** Write a test that renders one membrane figure
   and compares it with a reference PNG stored in the repository, failing if more
   than 0.1 % of the pixels differ by more than a small threshold.
   *Hint:* run the export logic in an `App` driven by `app.update()` (Chapter 4)
   until the `ReadbackComplete` observer has stored the pixels in a resource,
   then compare in plain Rust.
5. **Statistics without saving.** Use `Readback` (not `ReadbackOnce`) on the
   minimap texture and display, every frame, the fraction of minimap pixels that
   are red (machines in alarm).
   *Hint:* add `COPY_SRC` to the minimap image, observe `ReadbackComplete`,
   remove the row padding (512 pixels of 4 bytes need none, but check), and
   count pixels whose red channel dominates.
