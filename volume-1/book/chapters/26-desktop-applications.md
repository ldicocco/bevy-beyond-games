# Chapter 26 · Desktop Applications

A game owns the machine while it runs: one fullscreen window, every frame rendered as
fast as possible, settings in a menu of its own. A desktop tool is a guest. It shares
the screen with a dozen other windows, it is left open for hours while the user works
elsewhere, it opens files the user drags onto it, copies results to the clipboard,
remembers how it was configured last time, and asks before throwing away work when
the close button is pressed. Users notice immediately when a tool does not behave like
this: the laptop fan spins up, the window forgets its layout, a stray click on the red
button closes an hour-long session.

Bevy can do all of this, but several of the behaviors are not the defaults, because
the defaults are tuned for games. This chapter goes through the desktop-specific parts
of Bevy 0.20: window configuration and multiple windows, the reactive low-power update
mode, file drag-and-drop, the clipboard, persistent settings, close confirmation and
cursor icons. The running example is a small but complete tool, a **CSV viewer** that
plots every numeric column of a file dropped on it.

**In this chapter you will learn:**

- how windows are entities, what `Window` and `WindowPlugin` let you configure, and how
  logical and physical sizes relate;
- how to open additional windows and point cameras and UI at them;
- how `WinitSettings::desktop_app()` saves power, what wakes the app up, and how to
  keep animations and background work running in reactive mode;
- how to receive dropped files, and how to use `bevy_clipboard` (and why the course
  build only has an in-process clipboard);
- how to persist user settings with `SettingsPlugin` and `SettingsGroup`, and where the
  files end up;
- how to intercept window close requests to ask for confirmation, and how to show
  cursor icons per entity with `bevy_picking::cursor`.

## The example: a CSV viewer

The viewer lives in `code/examples/examples/ch26_csv_viewer/`, in four modules:
`main.rs` (app setup, windows, keys, clipboard, settings, closing), `data.rs` (CSV
loading), `plot.rs` (drawing with gizmos) and `inspector.rs` (the second window). Run
it with `cargo run --example ch26_csv_viewer`. At startup it opens the file you viewed
last, or the sample data in `code/examples/assets/ch26/line_sensors.csv`: one hour of
sensor readings from a production line, sampled every 15 seconds.

![The CSV viewer showing the sample file: one lane per column (oven temperature, conveyor speed, vibration, power) over a shared time axis, and a notification that fades out.](../images/screens/ch26_csv_viewer.png)

You can read the story of that hour in the plot: the oven heats up during the first
quarter of an hour, the conveyor starts at minute 10, stops between minutes 40 and 43
while the oven door is open (temperature dips, heating power rises), and a bearing
causes a vibration spike shortly after minute 50. Drop any other CSV file with a
header row onto the window and it replaces the plot; the first numeric column becomes
the x axis.

The `App` shows most of the chapter at a glance:

```rust
fn main() {
    App::new()
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: "CSV Viewer".into(),
                resolution: (1100, 680).into(),
                position: WindowPosition::Centered(MonitorSelection::Primary),
                resize_constraints: WindowResizeConstraints {
                    min_width: 640.0,
                    min_height: 420.0,
                    ..default()
                },
                ..default()
            }),
            // Closing a window only sends `WindowCloseRequested`; we decide.
            close_when_requested: false,
            ..default()
        }))
        // Loads `ViewerSettings` from disk while the app is being built.
        .add_plugins(SettingsPlugin::new(APP_NAME))
        // Applies `EntityCursor` components to the window cursor (see plot.rs).
        .add_plugins(CursorIconPlugin)
        // Update only on input/window events (or every 5 s), not 60 times a second.
        .insert_resource(WinitSettings::desktop_app())
        .add_plugins((
            data::DataPlugin,
            plot::PlotPlugin,
            inspector::InspectorPlugin,
        ))
        .init_resource::<Toast>()
        .init_resource::<QuitPrompt>()
        .insert_resource(ClearColor(Color::srgb_u8(18, 20, 25)))
        .add_systems(Startup, (setup, open_initial_file))
        .add_systems(
            Update,
            (
                handle_file_drops,
                handle_keys,
                handle_close_requests,
                answer_quit_prompt,
                show_toast,
                update_header,
                update_status_bar,
                keep_animating,
            ),
        )
        .run();
}
```

## Windows are entities

A window is an entity with a `Window` component. `WindowPlugin` (part of
`DefaultPlugins`) spawns the *primary* window from its `primary_window` field and marks
it with `PrimaryWindow`; `WinitPlugin` notices new `Window` components and asks the
operating system for a window. Changing the component changes the real window: the
viewer sets `window.title` whenever it loads a file, and `window.set_maximized(true)`
or a new `window.mode` work the same way. Despawning the entity closes the window.

The fields you are most likely to set for a tool:

| Field | Purpose |
|---|---|
| `title`, `name` | title bar text; `name` is the app ID or window class (Linux, Windows) |
| `resolution` | requested size, e.g. `(1100, 680).into()` |
| `position` | `Automatic`, `Centered(MonitorSelection::Primary)`, or `At(IVec2)` |
| `resize_constraints`, `resizable` | minimum and maximum size; whether the user may resize |
| `mode` | `Windowed`, `BorderlessFullscreen(..)`, `Fullscreen(..)` |
| `present_mode` | vsync behavior: `Fifo` (default, vsync on), `AutoVsync`, `AutoNoVsync`, ... |
| `window_level` | `Normal`, `AlwaysOnTop` (handy for small monitor windows) |
| `focused`, `visible` | whether to take focus on creation, whether to show it |
| `decorations`, `transparent` | frameless and see-through windows |

Cursor visibility and grabbing live in a separate component, `CursorOptions`
(`visible`, `grab_mode`, `hit_test`), with `WindowPlugin::primary_cursor_options` for
the primary window.

**Sizes come in two units.** On a HiDPI display, one *logical* pixel is two or more
*physical* pixels. Window sizes you request, the cursor position, UI layout and picking
positions are logical; render targets, camera viewports and screenshots are physical.
`Window::size()` and `Window::physical_size()` give you both, `scale_factor()` the
ratio. The viewer's 1100 x 680 window is 2200 x 1360 physical pixels on a typical Mac.
The plot is drawn in world units of a 2D camera, which by default correspond to logical
pixels, so the layout code can work with `window.size()`:

```rust
fn plot_rect(window: &Window) -> Rect {
    let half = window.size() / 2.0;
    Rect::new(-half.x + 84.0, -half.y + 58.0, half.x - 28.0, half.y - 52.0)
}
```

Because every system recomputes the layout from the window size, resizing the window
just works: the plot area, lanes and labels follow.

Two `WindowPlugin` fields decide what happens at the end: `exit_condition`
(`OnAllClosed` by default, or `OnPrimaryClosed`, or `DontExit`), and
`close_when_requested`, which you will meet again when the viewer asks before closing.

## A second window

A tool often wants a second window: a detail view, a log, an inspector on a second
monitor. In Bevy that takes three entities: a window, a camera that renders into it, and
whatever the camera should show. The viewer's inspector window lists the statistics of
every column:

```rust
fn open_inspector(mut commands: Commands, asset_server: Res<AssetServer>) {
    // A window is just an entity with a `Window` component.
    let window = commands
        .spawn((
            InspectorPart,
            Window {
                title: "Inspector".into(),
                resolution: (400, 520).into(),
                // Do not take the focus away from the main window (on macOS this
                // also decides whether the app is activated, see the chapter).
                focused: false,
                ..default()
            },
        ))
        .id();
    // A camera renders to one target. This one draws only UI into the new
    // window; render layer 1 keeps the plot's gizmos and sprite (layer 0) out.
    let camera = commands
        .spawn((
            InspectorPart,
            Camera2d,
            RenderTarget::Window(WindowRef::Entity(window)),
            RenderLayers::layer(1),
        ))
        .id();
    commands.spawn((
        InspectorPart,
        InspectorText,
        Text::default(),
        TextFont {
            font: FontSource::Handle(asset_server.load("fonts/FiraMono-Medium.ttf")),
            font_size: FontSize::Px(14.0),
            ..default()
        },
        Node {
            padding: UiRect::all(px(16)),
            ..default()
        },
        // UI roots render to the default UI camera unless told otherwise.
        UiTargetCamera(camera),
    ));
}
```

The pieces fit together as in this diagram:

![Two windows, two cameras: each camera renders to one window through its RenderTarget; render layers decide which world entities each camera sees, and UiTargetCamera decides where a UI tree is drawn.](../images/ch26-windows-cameras.svg)

- **`RenderTarget`** is a component on the camera (in `bevy::camera`). The default,
  `RenderTarget::Window(WindowRef::Primary)`, is the primary window;
  `RenderTarget::Window(WindowRef::Entity(window))` is any other window. Images and
  texture views are also render targets (Chapter 24).
- **Render layers** decide which world entities a camera sees. The plot's sprite and
  gizmos are on the default layer 0; the inspector camera is on layer 1 only, so the
  plot does not appear a second time in the inspector.
- **UI targeting.** A UI tree is drawn by exactly one camera. Roots with
  `UiTargetCamera(camera)` go to that camera; all others go to the *default UI camera*.
  Without help, Bevy picks the highest-order camera on the primary window, which is
  easy to get wrong with several cameras (Chapter 18 has the details). The viewer marks
  its plot camera with `IsDefaultUiCamera` and points the inspector's text at the
  inspector camera explicitly.

The inspector window is created with `focused: false`, so it does not steal focus from
the main window. On macOS that flag means a little more since Bevy 0.20.

> [!NOTE]
> **Changed in 0.20 (macOS):** an app now asks macOS to *activate* it (to become the
> frontmost application) on startup only if the primary window, or another window
> that exists before `WinitPlugin` is built, has `focused: true`, which is the default.
> Windows created later activate the app if they are visible and `focused: true`. A
> tool that should start in the background, or a helper window that should not pull
> the app to the front, sets `focused: false`.

Closing the inspector despawns its window, camera and UI together, and `I` opens it
again. With the default `exit_condition`, the app keeps running as long as one window
is open.

### Which window is the input for?

With two windows, input needs a little more thought. `ButtonInput<KeyCode>` and
`ButtonInput<MouseButton>` are global: they tell you that `C` was pressed, not in which
window. That is fine for the viewer, whose shortcuts mean the same everywhere. When it
matters, read the messages instead of the resources: `KeyboardInput` has a `window`
field, as do `CursorMoved`, `CursorEntered` and `CursorLeft`, and the `focused` field of
each `Window` tells you which window has the keyboard focus. Picking (Chapter 22) is
already per window, because every pointer location includes its render target.

The window messages are also how a tool reacts to what the user does with its windows:

| Message | Fields | Typical use |
|---|---|---|
| `WindowResized` | `window`, `width`, `height` (logical) | relayout, save the size |
| `WindowMoved` | `window`, `position` (physical) | save the position |
| `WindowFocused` | `window`, `focused` | pause polling, dim the UI |
| `WindowOccluded` | `window`, `occluded` | stop expensive rendering when hidden |
| `WindowScaleFactorChanged` | `window`, `scale_factor` | rebuild pixel-exact content after a monitor change |
| `WindowThemeChanged` | `window`, `theme` | follow the system's light or dark mode |
| `WindowCloseRequested` | `window` | ask before closing (below) |

## Reactive, low-power updates

By default, Bevy updates as fast as the display allows: 60 or 120 times a second,
whether or not anything changed. That is right for a game and wasteful for a tool that
shows a static plot for minutes at a time. The update policy belongs to `bevy_winit`, in
the `WinitSettings` resource, with one `UpdateMode` for focused windows and one for
unfocused ones:

| Preset | Focused | Unfocused |
|---|---|---|
| `WinitSettings::game()` (default) | `Continuous` | `reactive_low_power(1/60 s)` |
| `WinitSettings::desktop_app()` | `reactive(5 s)` | `reactive_low_power(60 s)` |
| `WinitSettings::mobile()` | `reactive(1/60 s)` | `reactive_low_power(1 s)` |
| `WinitSettings::continuous()` | `Continuous` | `Continuous` |

`UpdateMode::Continuous` runs `app.update()` back to back. `UpdateMode::Reactive {
wait, .. }` puts the event loop to sleep after each update until something happens, or
until `wait` has elapsed. The `reactive` constructor wakes up for window events, device
events (raw mouse motion anywhere on screen) and user events; `reactive_low_power`
ignores device events, so the app sleeps while the mouse moves over *other* windows.

![What wakes a reactive app: input and window events, a RequestRedraw message, a WakeUp sent through the event loop proxy, or the end of the wait time.](../images/ch26-update-modes.svg)

With `desktop_app()`, the viewer uses almost no CPU while you look at the plot: it
updates once every five seconds while focused and once a minute otherwise. The frame
counter in its status bar makes this visible: it stands still until you press a key or
move the mouse. While the viewer has focus, a move anywhere on screen counts, since
`reactive` wakes for device events (winit delivers them only to the focused app); once
it loses focus, only a move over its window does.

Reactive mode changes how you write a few things:

- **Animations must ask for frames.** Nothing redraws by itself, so an animation that
  plays after a single click would stop after one frame. A system that writes the
  `RequestRedraw` message gets another update immediately. The viewer animates two
  things, the left-to-right reveal of a newly loaded plot and the fading notification,
  and requests frames exactly while they run:

  ```rust
  /// In reactive mode the app only updates when something happens. Animations
  /// (the plot reveal, the fading toast) must ask for the next frame themselves.
  fn keep_animating(
      time: Res<Time>,
      toast: Res<Toast>,
      reveal: Res<plot::Reveal>,
      mut redraw: MessageWriter<RequestRedraw>,
  ) {
      let now = time.elapsed_secs();
      if now - toast.since < TOAST_SECS || reveal.is_running(now) {
          redraw.write(RequestRedraw);
      }
  }
  ```

- **Background work must wake the loop.** A task on the `AsyncComputeTaskPool`
  (Chapter 13) that finishes while the app sleeps is not noticed until the next event.
  Either keep requesting redraws while tasks are pending, or let the task wake the app
  through the `EventLoopProxyWrapper` resource. It dereferences to winit's
  `EventLoopProxy`, which can be cloned and sent to other threads, so a network or
  serial-port reader can wake the app exactly when new data arrives:

  ```rust
  fn start_reader(proxy: Res<EventLoopProxyWrapper>, channel: Res<SensorChannel>) {
      let proxy = (*proxy).clone(); // a winit EventLoopProxy<WinitUserEvent>
      let sender = channel.sender.clone();
      std::thread::spawn(move || loop {
          let reading = read_sensor(); // blocks until data arrives
          sender.send(reading).ok();
          // Wake the event loop so a system drains the channel now.
          let _ = proxy.send_event(WinitUserEvent::WakeUp);
      });
  }
  ```
- **Time jumps.** After a 5-second sleep, the next frame's real delta is 5 seconds.
  `Time<Virtual>` clamps each step to its `max_delta` (250 ms by default), so
  simulation code sees a small step, but the virtual clock falls behind the wall
  clock. Anything that must track real time should use `Time<Real>`.
- **Simulations want `Continuous`.** A model in `FixedUpdate` (Chapter 9) only advances
  when the app updates. Switch the resource at runtime: `WinitSettings::continuous()`
  while a simulation runs, `desktop_app()` when it is paused. Bevy notices the change
  and adapts on the next frame.

## Opening files by drag and drop

When the user drags a file over a window, `bevy_winit` sends `FileDragAndDrop`
messages with the window entity and the path:

- `HoveredFile { window, path_buf }` while a file hovers over the window,
- `HoveredFileCanceled { window }` when it leaves again,
- `DroppedFile { window, path_buf }` when it is dropped.

The viewer shows an overlay while a file hovers and turns a drop into a load request:

```rust
fn handle_file_drops(
    mut drops: MessageReader<FileDragAndDrop>,
    mut overlay: Single<&mut Node, With<DropOverlay>>,
    mut load: MessageWriter<LoadCsv>,
) {
    for drop in drops.read() {
        match drop {
            FileDragAndDrop::HoveredFile { .. } => overlay.display = Display::Flex,
            FileDragAndDrop::HoveredFileCanceled { .. } => {
                overlay.display = Display::None
            }
            FileDragAndDrop::DroppedFile { path_buf, .. } => {
                overlay.display = Display::None;
                load.write(LoadCsv(CsvSource::File(path_buf.clone())));
            }
        }
    }
}
```

`LoadCsv` is a message of the viewer's own. Startup, drops and the clipboard all go
through it, so there is one place that loads, reports errors and updates the window
title, the notification and the "last file" setting. Its `Notifier` parameter, a custom
`SystemParam` defined in `main.rs`, holds the `Toast` resource and the clock that
stamps it; the keyboard handler below takes it too:

```rust
fn load_requested(
    mut requests: MessageReader<LoadCsv>,
    mut dataset: ResMut<Dataset>,
    mut settings: ResMut<ViewerSettings>,
    notifier: Notifier,
    mut reveal: ResMut<crate::plot::Reveal>,
    mut window: Single<&mut Window, With<PrimaryWindow>>,
    mut commands: Commands,
) {
    let Notifier { mut toast, time } = notifier;
    for LoadCsv(source) in requests.read() {
        let now = time.elapsed_secs();
        match load(source) {
            Ok(loaded) => {
                let message = format!(
                    "Loaded {}: {} rows, {} series (x = {})",
                    loaded.source,
                    loaded.x.len(),
                    loaded.columns.len(),
                    loaded.x_name
                );
                println!("{message}");
                window.title = format!("CSV Viewer - {}", loaded.source);
                *dataset = loaded;
                *toast = Toast {
                    text: message,
                    since: now,
                };
                reveal.since = now;
                // Remember the file for the next start (debounced save).
                if let CsvSource::File(path) = source {
                    let path = absolute(path);
                    if settings.last_file.as_deref() != Some(path.as_str()) {
                        settings.last_file = Some(path);
                        commands.queue(SaveSettingsDeferred(Duration::from_secs(1)));
                    }
                }
            }
            Err(error) => {
                let message = format!("Could not load the data: {error}");
                println!("{message}");
                *toast = Toast {
                    text: message,
                    since: now,
                };
            }
        }
    }
}
```

The file is read with `std::fs` and parsed with the `csv` crate, synchronously:

```rust
pub fn parse_csv(
    reader: impl std::io::Read,
    source: String,
) -> anyhow::Result<Dataset> {
    let mut csv = csv::Reader::from_reader(reader);
    let headers: Vec<String> = csv
        .headers()?
        .iter()
        .map(|h| h.trim().to_string())
        .collect();
    let mut table = vec![Vec::new(); headers.len()];
    for record in csv.records() {
        for (column, field) in table.iter_mut().zip(record?.iter()) {
            column.push(field.trim().parse::<f64>().unwrap_or(f64::NAN));
        }
    }
    // Keep only the columns in which every value is a number.
    let mut numeric = headers.into_iter().zip(table).filter(|(_, values)| {
        !values.is_empty() && values.iter().all(|v| v.is_finite())
    });
    let (x_name, x) = numeric
        .next()
        .ok_or_else(|| anyhow::anyhow!("no numeric columns"))?;
    let columns: Vec<Column> = numeric
        .map(|(name, values)| {
            let min = values.iter().copied().fold(f64::INFINITY, f64::min);
            let max = values.iter().copied().fold(f64::NEG_INFINITY, f64::max);
            let mean = values.iter().sum::<f64>() / values.len() as f64;
            Column {
                name,
                values,
                min,
                max,
                mean,
            }
        })
        .collect();
    anyhow::ensure!(
        !columns.is_empty() && x.len() >= 2,
        "need two numeric columns and two rows"
    );
    Ok(Dataset {
        source,
        x_name,
        x,
        columns,
    })
}
```

Why not the `AssetServer` (Chapter 16)? Dropped files can be anywhere on disk, while
asset paths are relative to asset sources, and a viewer has no use for hot reloading
or handles here. For files of a few megabytes, reading synchronously in a system is
fine; beyond that, move the parse to the `AsyncComputeTaskPool` and wake the loop
when it is done, as described above. If you want a classic "Open..." dialog in
addition to drag and drop, Bevy has none built in; the `rfd` crate provides native
file dialogs, and Volume 3 uses it in a tool workbench.

## The clipboard

Copying results is a basic courtesy of a tool. Bevy 0.20 has a small platform-neutral
crate for it, `bevy_clipboard`. Its `ClipboardPlugin` is in `DefaultPlugins` (cargo
feature `bevy_clipboard`, part of the default platform features), and the `Clipboard`
resource has two main methods: `set_text(text)`, which returns a `Result`, and
`fetch_text()`, which returns a `ClipboardRead`. On desktop the read completes
immediately; in a browser it is asynchronous, which is why the result is polled:

```rust
if keys.just_pressed(KeyCode::KeyC) {
    let summary = dataset.summary();
    let lines = summary.lines().count();
    let message = match clipboard.set_text(summary) {
        Ok(()) => format!("Copied {lines} lines of statistics"),
        Err(error) => format!("Clipboard error: {error:?}"),
    };
    println!("{message}");
    *toast = Toast {
        text: message,
        since: time.elapsed_secs(),
    };
}
if keys.just_pressed(KeyCode::KeyV) {
    // On desktop the read completes immediately; on the web it may be pending.
    if let Some(Ok(text)) = clipboard.fetch_text().poll_result() {
        load.write(LoadCsv(CsvSource::Text(text)));
    }
}
```

`C` copies the column statistics as tab-separated text, ready to paste into a
spreadsheet; `V` loads CSV text from the clipboard instead of a file.

There is a catch, and it is deliberate. Access to the *operating system's* clipboard is
behind the cargo feature **`system_clipboard`** (which pulls in the `arboard` crate),
and it is **off by default**. Without it, `Clipboard` reads and writes an in-process
buffer: copy and paste work *within* your application, but nothing reaches other
programs, and the first read logs a warning that says so. The course's workspace does
not enable the feature, so in the viewer, `C` followed by `V` round-trips through that
buffer. The Bevy documentation calls this "secure-by-default": a library that every
Bevy app links should not read the user's clipboard unless the app asks for it. A real
tool enables it in its `Cargo.toml`:

```toml
bevy = { version = "0.20", features = ["system_clipboard"] }
```

The `clipboard_image` feature adds image support on top. Note that egui (Chapter 23)
brings its own clipboard integration for its text fields, and that the text input
widgets of `bevy_ui_widgets` use `bevy_clipboard`.

## Persistent settings

A tool should start the way the user left it. Bevy's settings framework, the
`bevy_settings` cargo feature (enabled in the course's workspace), stores user settings
as TOML files and loads them into ordinary resources. A settings type is a resource
that also implements `SettingsGroup`:

```rust
/// Everything in here is saved to `settings.toml` in the user's preferences
/// directory and loaded again on the next start.
#[derive(Resource, SettingsGroup, Reflect, Clone, PartialEq, Debug)]
#[reflect(Resource, SettingsGroup, Default)]
#[settings_group(group = "viewer")]
pub struct ViewerSettings {
    pub last_file: Option<String>,
    pub line_width: f32,
    pub show_grid: bool,
}

impl Default for ViewerSettings {
    fn default() -> Self {
        Self {
            last_file: None,
            line_width: 2.0,
            show_grid: true,
        }
    }
}
```

The derive and the reflect attributes are the contract: `SettingsGroup` requires
`Resource + Reflect + Default`, and `#[reflect(SettingsGroup, Default)]` registers the
type data the plugin looks for in the type registry. Each type becomes a TOML section,
named after the type in snake case or by `#[settings_group(group = "...")]`; with
`file = "..."` a group goes to a different file. Several types can share a section.

> [!NOTE]
> **Changed in 0.20:** the `SettingsGroup` trait now requires `Reflect` and `Default`,
> and the plugin panics with a list of all offending types if a group is not
> `#[reflect(Default)]`. In 0.19, such a type silently did nothing.

`SettingsPlugin::new(app_name)` does the loading, **while the app is being built**: when
the plugin is added, it scans the type registry for settings groups, reads the file,
and inserts each group as a resource (default values for anything missing). That has
two consequences. The types must be registered before the plugin is added, which the
`reflect_auto_register` feature (on by default) takes care of. And plugins added *after*
`SettingsPlugin` can already read the values while they are being built, for example to
restore a window size; plugins added before it cannot.

The file lives in the platform's preferences directory, in a folder named after the app
(use a reverse domain name to make it unique): `~/.config/<app>/settings.toml` on Linux
(or under `$XDG_CONFIG_HOME`), `~/Library/Preferences/<app>/settings.toml` on macOS,
`%LocalAppData%\<app>\settings.toml` on Windows, and the browser's `localStorage` on the
web. The function behind it is public, `bevy::platform::dirs::preferences_dir()`, and
the viewer prints the path at startup. From a run of the viewer:

```text
Settings file: /Users/.../Library/Preferences/org.bevy-beyond-games.csv-viewer/settings.toml
Loaded line_sensors.csv: 241 rows, 4 series (x = time_s)
```

```toml
[viewer]
last_file = ".../code/examples/assets/ch26/line_sensors.csv"
line_width = 2.0
show_grid = true
```

**Saving is explicit.** Nothing is written until you queue a command:
`SaveSettingsDeferred(duration)` saves after a quiet period and restarts the timer each
time it is issued (a debounce, made for sliders that change many times per second),
`SaveSettings` saves now, doing the file work on the I/O task pool, and
`SaveSettingsSync` saves now on the calling thread, for the last moment before
exiting. `IfChanged` variants write a file only if one of its
groups *changed since the last save*, which is decided by change ticks. That makes the
change-detection discipline of Chapter 23 matter here too: a system that dereferences
the settings mutably in every frame turns "if changed" into "always". The viewer edits a
copy and uses `set_if_neq`:

```rust
fn handle_keys(
    keys: Res<ButtonInput<KeyCode>>,
    mut settings: ResMut<ViewerSettings>,
    mut clipboard: ResMut<Clipboard>,
    dataset: Res<Dataset>,
    mut load: MessageWriter<LoadCsv>,
    notifier: Notifier,
    mut commands: Commands,
) {
    let Notifier { mut toast, time } = notifier;
    let mut changed = settings.clone();
    if keys.any_just_pressed([KeyCode::Equal, KeyCode::NumpadAdd]) {
        changed.line_width = (changed.line_width + 0.5).min(6.0);
    }
    if keys.any_just_pressed([KeyCode::Minus, KeyCode::NumpadSubtract]) {
        changed.line_width = (changed.line_width - 0.5).max(1.0);
    }
    if keys.just_pressed(KeyCode::KeyG) {
        changed.show_grid = !changed.show_grid;
    }
    // Only a real change marks the resource as changed, and only then do we
    // schedule a (debounced) save.
    if settings.set_if_neq(changed) {
        commands.queue(SaveSettingsDeferred(Duration::from_millis(500)));
    }
```

Writes are crash-safe: the plugin writes a temporary file and renames it over the old
one. Because users can and will edit these files by hand, treat the loaded values as
untrusted input: clamp numbers, check that paths exist (the viewer falls back to the
sample if `last_file` is gone).

## Asking before closing

When the user clicks a window's close button, `bevy_winit` sends a
`WindowCloseRequested` message. By default, `WindowPlugin` adds the
`close_when_requested` system, which closes the window right away (it marks it
`ClosingWindow` and despawns it in the next frame); if that was the last window, the
exit condition sends `AppExit`. To ask first, turn that system off with
`close_when_requested: false`, as the viewer's `main` does, and handle the message
yourself:

```rust
/// With `close_when_requested: false`, the close button only sends a message.
fn handle_close_requests(
    mut requests: MessageReader<WindowCloseRequested>,
    primary: Query<(), With<PrimaryWindow>>,
    mut prompt: ResMut<QuitPrompt>,
    mut commands: Commands,
) {
    for request in requests.read() {
        if primary.contains(request.window) {
            prompt.0 = true; // ask before quitting
        } else {
            // Secondary windows close right away (together with their camera).
            commands.trigger(inspector::CloseInspector);
        }
    }
}

fn answer_quit_prompt(
    keys: Res<ButtonInput<KeyCode>>,
    mut prompt: ResMut<QuitPrompt>,
    mut overlay: Single<&mut Node, With<QuitOverlay>>,
    mut exit: MessageWriter<AppExit>,
    mut commands: Commands,
) {
    if prompt.is_changed() {
        overlay.display = if prompt.0 {
            Display::Flex
        } else {
            Display::None
        };
    }
    if !prompt.0 {
        return;
    }
    if keys.just_pressed(KeyCode::KeyY) {
        // Write pending settings synchronously: there will be no next frame.
        commands.queue(SaveSettingsSync::IfChanged);
        exit.write(AppExit::Success);
    } else if keys.any_just_pressed([KeyCode::KeyN, KeyCode::Escape]) {
        prompt.0 = false;
    }
}
```

The close button of the inspector closes the inspector immediately. The close button
of the main window shows an overlay: `Y` saves pending settings synchronously and
exits, `N` or `Escape` dismisses the question. The same structure works for "you have
unsaved changes" dialogs: keep a dirty flag, and only ask when it is set.

Not every way of quitting goes through this path. On macOS, quitting from the
application menu (Command-Q) may end the process without a `WindowCloseRequested`, and
an operating system shutdown certainly does. That is why the viewer *also* saves its
settings with a debounced `SaveSettingsDeferred` whenever they change, instead of only
at exit, the approach the `SettingsPlugin` documentation recommends.

## Cursor icons

A cursor that changes shape tells the user what will happen: a crosshair over a plot, a
hand over a link, a resize arrow over a splitter. The window's cursor is the
`CursorIcon` component on the window entity: `CursorIcon::System(SystemCursorIcon::..)`
for the operating system's cursors, or `CursorIcon::Custom(..)` for an image (cargo
feature `custom_cursor`, enabled by default). Inserting it on the window changes the
cursor.

Usually you do not want to manage the window's cursor by hand, but to say "this entity
shows that cursor". That is what the `bevy_picking::cursor` module does: put an
`EntityCursor` component on any pickable entity, add `CursorIconPlugin`, and the cursor
follows the hover map. The `DefaultCursor` resource sets the cursor for everything else,
and `OverrideCursor` forces one cursor everywhere (useful while the app is busy).

> [!NOTE]
> **Changed in 0.20:** the cursor module moved from `bevy_feathers::cursor` to
> `bevy_picking::cursor` (with its `custom_cursor` feature), so it no longer requires
> Feathers. `CursorIconPlugin` is not part of `DefaultPlugins`; Feathers still adds it
> for its own widgets.

The viewer's plot area is a sprite behind the plot. It carries the crosshair cursor and
observes pointer movement to drive a readout:

```rust
fn spawn_plot_area(mut commands: Commands) {
    commands
        .spawn((
            PlotArea,
            Sprite::from_color(Color::srgb_u8(26, 29, 36), Vec2::ONE),
            Transform::from_xyz(0.0, 0.0, -1.0),
            // The sprite backend only considers sprites that have `Pickable`.
            Pickable::default(),
            // `CursorIconPlugin` shows this cursor while the pointer is over us.
            EntityCursor::System(SystemCursorIcon::Crosshair),
        ))
        .observe(|movement: On<PointerMove>, mut readout: ResMut<Readout>| {
            // The sprite backend reports hit positions in world space.
            readout.0 = movement.hit.position.map(|position| position.x);
        })
        .observe(|_: On<PointerOut>, mut readout: ResMut<Readout>| readout.0 = None);
}
```

Remember from Chapter 22 that the sprite backend only considers sprites with a
`Pickable` component. The `PointerMove` event carries a `HitData`; the sprite backend
fills `hit.position` with the world position under the pointer, which the drawing code
turns back into a data value.

## Putting it together: drawing the plot

The plot itself is drawn with gizmos (Chapter 19) in two passes. `draw_frames` draws
lane frames, grid lines and labels with the default gizmo group; `draw_series` draws the
data lines with their own config group, so that `+` and `-` change only the width of the
data lines:

```rust
fn draw_series(
    dataset: Res<Dataset>,
    reveal: Res<Reveal>,
    readout: Res<Readout>,
    time: Res<Time>,
    window: Single<&Window, With<PrimaryWindow>>,
    mut series: Gizmos<SeriesGizmos>,
    mut gizmos: Gizmos,
) {
    let rect = plot_rect(&window);
    let (x_min, x_max) = dataset.x_range();
    let count = dataset.columns.len();
    // Reveal animation: draw only the first `shown` fraction of every series.
    let shown = ((time.elapsed_secs() - reveal.since) / REVEAL_SECS).clamp(0.0, 1.0);
    let points = (shown * dataset.x.len() as f32).ceil() as usize;
    let to_x =
        |x: f64| rect.min.x + ((x - x_min) / (x_max - x_min)) as f32 * rect.width();
    for (index, column) in dataset.columns.iter().enumerate() {
        let lane = lane_rect(rect, index, count);
        let span = (column.max - column.min).max(1e-9);
        let (bottom, top) = data_range(lane);
        let to_y = |v: f64| bottom + ((v - column.min) / span) as f32 * (top - bottom);
        let color = SERIES_COLORS[index % SERIES_COLORS.len()];
        let line = dataset.x.iter().zip(&column.values).take(points);
        series.linestrip_2d(line.map(|(x, v)| vec2(to_x(*x), to_y(*v))), color);
        // Readout: mark the sample nearest to the pointer.
        if let Some(cursor_x) = readout.0 {
            let data_x = x_min
                + f64::from((cursor_x - rect.min.x) / rect.width()) * (x_max - x_min);
            if let Some(i) = nearest_index(&dataset.x, data_x) {
                let point = vec2(to_x(dataset.x[i]), to_y(column.values[i]));
                gizmos.circle_2d(point, 4.0, Color::WHITE);
                let text = format!("{:.2}", column.values[i]);
                gizmos.text_2d(
                    point + vec2(8.0, 8.0),
                    &text,
                    12.0,
                    vec2(-0.5, -0.5),
                    Color::WHITE,
                );
            }
        }
    }
    if let Some(x) = readout.0 {
        gizmos.line_2d(
            vec2(x, rect.min.y),
            vec2(x, rect.max.y),
            Color::srgba(1.0, 1.0, 1.0, 0.4),
        );
    }
}
```

Each column gets its own lane with its own y range, a common layout for multichannel
recordings whose units differ by orders of magnitude (degrees, meters per minute,
millimeters per second, kilowatts). The reveal animation is a single line: only the
first `shown` fraction of the samples is drawn, and `keep_animating` requests frames
until it reaches 1. While the pointer is over the plot, a vertical cursor line and the
nearest sample of every series are drawn; in reactive mode this costs nothing until the
mouse actually moves, because each mouse movement is an event that wakes the app.

Taken together, the viewer behaves like a desktop citizen: it sleeps when nothing
happens, opens files the way users expect, remembers its configuration, keeps a second
window for details, asks before quitting, and tells the user with the cursor where the
interactive area is.

## Common pitfalls

- **The app burns CPU while idle.** The default is `WinitSettings::game()`. Insert
  `WinitSettings::desktop_app()` for tools.
- **An animation or a background job freezes in reactive mode.** Write `RequestRedraw`
  while animating, and wake the loop with `WinitUserEvent::WakeUp` through the
  `EventLoopProxyWrapper` when a task finishes.
- **The second window shows the main scene, or nothing at all.** Cameras render all
  layers they share with entities; give the extra camera its own `RenderLayers`, and
  give its UI a `UiTargetCamera`. Mark the main camera `IsDefaultUiCamera` so ordinary
  UI does not jump to the wrong window.
- **Copy and paste does not reach other applications.** Enable the `system_clipboard`
  cargo feature; without it, `Clipboard` is an in-process buffer.
- **Settings are not saved, or saved every frame.** Saving needs an explicit command;
  "if changed" relies on change ticks, so do not dereference the settings mutably
  unless you change them.
- **A settings type is ignored, or the app panics at startup.** The type must derive
  `Reflect` and be `#[reflect(SettingsGroup, Default)]` (adding `Resource` to the list
  is optional: `SettingsGroup` registers it too).
- **The close button does nothing.** With `close_when_requested: false`, you are
  responsible for closing windows and exiting.
- **Cursor icons flicker between two values.** Two systems set the window's
  `CursorIcon`, for example `CursorIconPlugin` and bevy_egui (which updates the cursor
  for its widgets unless `enable_cursor_icon_updates` is turned off).

## Summary

- A window is an entity with a `Window` component; `WindowPlugin` configures the
  primary window and what closing and exiting mean. Requested sizes, cursor and UI
  positions are logical pixels; viewports and render targets are physical.
- More windows are more entities: a `Window`, a camera with
  `RenderTarget::Window(WindowRef::Entity(..))`, render layers for its world content and
  `UiTargetCamera` for its UI. Use `focused: false` for windows that should not take the
  focus or, on macOS since 0.20, activate the app.
- `WinitSettings::desktop_app()` makes the app sleep until something happens; animations
  write `RequestRedraw`, other threads send `WinitUserEvent::WakeUp`.
- `FileDragAndDrop` messages deliver hovered and dropped file paths.
- `Clipboard` (`bevy_clipboard`) offers `set_text` and `fetch_text`; the OS clipboard
  needs the `system_clipboard` feature.
- `SettingsPlugin` loads `SettingsGroup` resources from TOML files in the user's
  preferences directory while the app is built; saving is explicit
  (`SaveSettingsDeferred`, `SaveSettings`, `SaveSettingsSync`) and depends on change
  detection.
- `close_when_requested: false` plus a `WindowCloseRequested` reader implements close
  confirmation.
- `bevy_picking::cursor` (moved there in 0.20) maps `EntityCursor` components on
  hovered entities to the window's `CursorIcon`.

## Exercises

1. **Remember the window.** Persist the main window's size and position in a second
   settings group and restore them at startup.
   *Hint:* follow the `persisting_window_settings` example in Bevy's repository: a
   function plugin added after `SettingsPlugin` copies the loaded values into the
   `Window`, and a system listening to `WindowResized` and `WindowMoved` updates the
   group with `set_if_neq` and a deferred save.
2. **Load in the background.** Generate a CSV file with a million rows and make the
   viewer load it without freezing.
   *Hint:* spawn the parse on the `AsyncComputeTaskPool` (Chapter 13), store the `Task`
   in a component, poll it in a system, and send `WinitUserEvent::WakeUp` through a
   clone of the `EventLoopProxyWrapper` when it completes.
3. **A busy cursor.** While a file loads, show the system's "wait" cursor everywhere.
   *Hint:* set `OverrideCursor(Some(EntityCursor::System(SystemCursorIcon::Wait)))`
   when the load starts and reset it to `None` when it ends.
4. **Recent files.** Keep the last five opened files in the settings and open them with
   the keys `1` to `5`.
   *Hint:* a `Vec<String>` field serializes as a TOML array; move an opened file to the
   front and truncate.
5. **Only one inspector per monitor.** Add a key that moves the inspector window to the
   monitor the main window is not on.
   *Hint:* monitors are entities with a `Monitor` component (see Bevy's
   `monitor_info` example); set the inspector's `position` to
   `WindowPosition::Centered(MonitorSelection::Entity(..))`.
