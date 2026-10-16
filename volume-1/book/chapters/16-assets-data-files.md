# Chapter 16 · Assets: Data Files as First-Class Citizens

Non-game applications are full of files: configuration, recipes and machine
parameters, calibration tables, CSV logs from yesterday's shift, reference
datasets, colormaps, meshes of a plant layout, shaders. The obvious way to use them
is `std::fs::read_to_string` at startup. That works until you notice what it does
not give you. The read blocks the thread that runs your systems, so a large file
freezes the app. Two parts of the program that need the same file read and parse it
twice. Nobody is told when the file changes on disk, so every parameter tweak means
a restart. Errors are reported however each call site sees fit. And the same code
cannot read the file from inside the executable, from a temporary folder, or from
the network.

Bevy's **asset system** solves exactly these problems. It was built for textures
and models, but nothing in it is specific to graphics: an asset is any Rust value
that is loaded from bytes, shared through handles, stored in a typed collection,
and announced with events when it appears, changes or fails to load. This chapter
treats your own data formats as first-class assets.

**In this chapter you will learn:**

- the asset model: `Asset`, `Handle<T>`, `Assets<T>` and `AssetServer`, and why
  loading is asynchronous
- what a headless app needs in order to load assets
- how to write an `AssetLoader` for a domain format, with settings, a typed error
  and labeled sub-assets
- asset paths, labels and sources, including assets embedded in the executable
- how to follow a load with load states, `AssetEvent` messages and failure messages
- hot reloading with the `file_watcher` feature, and how to react to modified
  assets
- where reflection and asset saving fit in

## The asset model

Four types do almost all the work. It helps to compare them with a database again
(Chapter 2): `Assets<T>` is a table of values of one type, a `Handle<T>` is a
reference-counted foreign key into that table, and `AssetServer` is the loader
that fills the table from files.

### `Asset`: a type that can be loaded and stored

Any type that implements the `Asset` trait can be managed by the asset system. You
derive it. These types come from the chapter's first example,
`code/examples/examples/ch16_csv_dataset.rs`, which loads CSV sensor logs:

```rust
/// One row of a sensor log.
#[derive(Debug, Clone, Deserialize, Reflect)]
struct Sample {
    time_s: f32,
    station: String,
    temperature_c: f32,
    vibration_mm_s: f32,
}

/// A whole sensor log file, loaded as one asset.
#[derive(Asset, Reflect, Debug)]
#[reflect(Asset)]
struct SensorLog {
    samples: Vec<Sample>,
    stations: Vec<String>,
    /// One labeled sub-asset per station, in the order of `stations`.
    series: Vec<Handle<StationSeries>>,
    skipped_rows: usize,
}

/// The temperature series of one station, stored as a labeled sub-asset:
/// `press_line_log.csv#oven`.
#[derive(Asset, Reflect, Debug)]
#[reflect(Asset)]
struct StationSeries {
    time_s: Vec<f32>,
    temperature_c: Vec<f32>,
}
```

`Asset` requires `TypePath` (a stable type name, used in metadata and messages) and
`VisitAssetDependencies` (which other assets this one depends on; the derive
generates it, and fields marked `#[dependency]` are visited). Bevy's own examples
derive `TypePath` alone. The course derives `Reflect`, which includes `TypePath`,
and adds `#[reflect(Asset)]`, which registers the `ReflectAsset` type data. That
type is not in the prelude: import it with `use bevy::asset::ReflectAsset;`, or
the attribute fails to compile.

> [!NOTE]
> **Changed in 0.19:** asset *handles* can be serialized and deserialized through
> reflection (the asset path is stored, and loading the data reloads the asset).
> For that to work, the asset type must be reflected with
> `#[derive(Asset, Reflect)]` and `#[reflect(Asset)]`. Older code, and Bevy's
> examples, use `#[derive(Asset, TypePath)]`, which still compiles and loads fine;
> it just cannot take part in reflection-based tools. Chapter 15 explains
> reflection, the type registry and `#[reflect(...)]` type data in depth.

Reflecting your assets costs little and pays off as soon as a world snapshot
(Chapter 15), an inspector, or a BRP client (Chapter 17) needs to look at a
component that holds a `Handle<SensorLog>`.

### `Handle<T>`: a cheap, shared reference

A `Handle<T>` identifies an asset; it does not contain it. Cloning a handle is
cheap: a strong handle (`Handle::Strong`) is an `Arc` around the asset's id and
metadata, so a clone increments a reference count. When the last strong handle to
an asset is dropped, the asset is removed from its `Assets<T>` collection, and an
`AssetEvent::Unused` message is written. That is the asset system's garbage
collection: keep a handle (in a resource or a component) for as long as you need
the data.

A handle's `id()` is an `AssetId<T>`, a small `Copy` value that you can store and
compare without keeping the asset alive, for example to match it against events.
Handles can also be built from a constant UUID (`Handle::Uuid`), which never keeps
an asset alive; Bevy uses that for built-in default assets.

### `Assets<T>`: the typed storage

Each asset type has one `Assets<T>` resource holding all loaded values of that
type. Systems access it like any resource:

- `assets.get(&handle)` returns `Option<&T>`: `None` until the asset is loaded;
- `assets.get_mut(&handle)` returns `Option<AssetMut<T>>`, a smart pointer that
  writes an `AssetEvent::Modified` only if you actually mutate through it;
- `assets.add(value)` stores a value created in code and returns a new strong
  handle, so generated data (a computed mesh, a derived table) lives in the same
  system as loaded data;
- `iter()`, `ids()`, `len()`, `remove(..)` and `insert(id, value)` do what their
  names say.

Mutating an asset changes it for every handle that points to it. If one machine's
parameters should diverge from the shared recipe, give it its own asset (or a
component), do not edit the shared one.

### `AssetServer`: asynchronous loading

`asset_server.load::<T>(path)` does not load anything while you wait. It returns a
handle *immediately* and starts a task on the IO task pool (Chapter 13) that reads
the bytes and runs the loader. Several consequences follow from that design:

- **A handle is not data.** Right after `load`, `assets.get(&handle)` is `None`.
  Code that uses assets must cope with "not there yet": skip, show a placeholder,
  or wait in a loading state (Chapter 10).
- **Loads are deduplicated.** Loading the same path again while a strong handle is
  alive returns the same handle and does not read the file again (labeled
  sub-assets, below, are an exception worth knowing). Several systems can ask for
  `"recipes/default.ron"` without coordinating.
- **The app keeps running.** Parsing a 100 MB log happens on another thread;
  frames, simulation steps and UI continue.

![An asset load: the handle comes back at once, an IO task reads the bytes, the loader produces the value, and events announce the result.](../images/ch16-asset-lifecycle.svg)

When the loader finishes, the value is moved into `Assets<T>` by a system in
`PreUpdate`, and a system in `PostUpdate` turns the queued changes into
`AssetEvent<T>` messages. Your systems read them like any other message
(Chapter 7).

## Assets in a headless app

`DefaultPlugins` includes `AssetPlugin`; `MinimalPlugins` does not. A headless
tool adds it explicitly, then registers its asset types and loaders:

```rust
fn main() {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, AssetPlugin::default()))
        .init_asset::<SensorLog>()
        .init_asset::<StationSeries>()
        .init_asset_loader::<SensorLogLoader>();
    embed_reference_run(&mut app);
    app.add_systems(Startup, request_loads)
        .add_systems(
            Update,
            (log_asset_events, log_load_failures, report_when_settled).chain(),
        )
        .run();
}
```

`MinimalPlugins` already contains `TaskPoolPlugin`, which creates the IO task pool
that loaders run on. `init_asset::<T>()` creates the `Assets<T>` resource, registers
the `AssetEvent<T>` and `AssetLoadFailedEvent<T>` messages and adds the
bookkeeping systems. `init_asset_loader::<L>()` creates the loader with
`FromWorld` (a `Default` type is enough) and registers it with the server;
`register_asset_loader(loader)` takes an already constructed loader instead, which
is useful when the loader needs configuration.

By default, paths are relative to a folder named `assets` inside a base directory,
which Bevy determines in this order: the `BEVY_ASSET_ROOT` environment variable,
the `CARGO_MANIFEST_DIR` environment variable (set by `cargo run`, which is why the
course examples find `code/examples/assets`), and finally the directory of the
executable. A
deployed tool usually ships its `assets` folder next to the binary. To use another
folder, set `AssetPlugin { file_path: "data".into(), ..default() }`.

## Writing an asset loader

An **asset loader** turns bytes into a value. It is a type that implements
`AssetLoader`; the asset type itself stays a plain data structure. The full loader
for the sensor logs reads CSV files with the `csv` crate:

```rust
#[derive(Default, TypePath)]
struct SensorLogLoader;

/// Per-load options. They can also come from a `.meta` file next to the asset.
#[derive(Debug, Default, Clone, Serialize, Deserialize)]
struct SensorLogSettings {
    skip_malformed_rows: bool,
}

#[derive(Debug, thiserror::Error)]
enum SensorLogError {
    #[error("could not read the file: {0}")]
    Io(#[from] std::io::Error),
    #[error("malformed row: {0}")]
    Row(#[from] csv::Error),
    #[error("the log contains no samples")]
    Empty,
}

impl AssetLoader for SensorLogLoader {
    type Asset = SensorLog;
    type Settings = SensorLogSettings;
    type Error = SensorLogError;

    async fn load(
        &self,
        reader: &mut dyn Reader,
        settings: &SensorLogSettings,
        load_context: &mut LoadContext<'_>,
    ) -> Result<SensorLog, SensorLogError> {
        // Runs on the IO task pool, never on the thread that runs your systems.
        let mut bytes = Vec::new();
        reader.read_to_end(&mut bytes).await?;

        let mut samples = Vec::new();
        let mut skipped_rows = 0;
        for row in csv::Reader::from_reader(bytes.as_slice()).deserialize::<Sample>() {
            match row {
                Ok(sample) => samples.push(sample),
                Err(_) if settings.skip_malformed_rows => skipped_rows += 1,
                Err(error) => return Err(error.into()),
            }
        }
        if samples.is_empty() {
            return Err(SensorLogError::Empty);
        }

        let mut stations: Vec<String> = Vec::new();
        for sample in &samples {
            if !stations.contains(&sample.station) {
                stations.push(sample.station.clone());
            }
        }
        // One labeled sub-asset per station, addressable as `path#station`.
        // Keeping the handles in the root asset gives users direct access.
        let mut series = Vec::new();
        for station in &stations {
            let rows = samples.iter().filter(|sample| &sample.station == station);
            let station_series = StationSeries {
                time_s: rows.clone().map(|sample| sample.time_s).collect(),
                temperature_c: rows.map(|sample| sample.temperature_c).collect(),
            };
            series
                .push(load_context.add_labeled_asset(station.clone(), station_series));
        }

        Ok(SensorLog {
            samples,
            stations,
            series,
            skipped_rows,
        })
    }

    fn extensions(&self) -> &[&str] {
        &["csv"]
    }
}
```

Each associated type and method has a job:

- **`type Asset`** is the type the loader produces.
- **`type Settings`** configures one load. It must implement `Default`,
  `Serialize` and `Deserialize`, because settings can also come from a `.meta`
  file stored next to the asset (`night_shift.csv.meta`), which is how tools
  configure loads without code. Loaders that need no options use `()`.
- **`type Error`** is anything that converts into `BevyError`. A `thiserror` enum,
  as here, lets the code that observes failures recover the precise cause; a loader
  can also simply use `BevyError` and `?` everything (the hot-reload example below
  does that).
- **`load`** is an `async fn`. It reads the whole input with
  `reader.read_to_end(&mut bytes).await` and parses it. Because it runs on the IO
  task pool, it may take its time without stalling the app. Blocking CPU work in a
  loader (parsing, even heavy computation) is acceptable; the pool exists for
  exactly that.
- **`extensions`** lists file extensions without the dot. When you call
  `asset_server.load::<SensorLog>("log.csv")`, the server looks for loaders of
  that asset type first and uses the extension only to choose among several, so
  two loaders can share the `csv` extension for different asset types. Untyped
  loads and paths with a `#label` are resolved by extension.

The loader type itself must implement `TypePath` (derived here), because its name
is written into `.meta` files. And a panicking loader does not take down the app:
the server catches the panic and reports an `AssetLoadError::AssetLoaderPanic`
failure for that asset.

### Labeled sub-assets

One file often contains several useful things. A glTF scene contains meshes and
materials; our sensor log contains one time series per station. The loader can
register each of them as a **labeled sub-asset** with
`load_context.add_labeled_asset(label, value)`, which returns the sub-asset's
handle. Each sub-asset gets its own entry in `Assets<StationSeries>` and its own
path, the file's path plus `#label`, so it can be loaded directly:

```rust
let oven: Handle<StationSeries> = asset_server.load("ch16/press_line_log.csv#oven");
```

That is convenient when a consumer needs only one part (a plot of the oven series)
and does not care about the rest. But requesting a labeled path makes the server
(re)load the whole file, even if a load of the same file is already in progress.
In Bevy 0.20, loading both `log.csv` and `log.csv#oven`, or two labels of the same
file, can therefore read and parse the file more than once; the first version of
this chapter's example did exactly that and reported the root asset as loaded
twice. The robust pattern, the one Bevy's glTF loader uses, is to load only the
root and to keep the handles returned by `add_labeled_asset` *inside* the root
asset, which is what the `series` field of `SensorLog` is for. Users then reach
any sub-asset through the root, and the file is parsed once.

## Paths, labels and sources

An `AssetPath` has three parts, written like a URL:

```text
embedded://ch16/reference_run.csv#oven
└─source─┘ └──────── path ──────┘└label┘
```

- The **source** says where the bytes come from. Without a `source://` prefix, the
  default source is used (the `assets` folder). `embedded://` is built in. You can
  register your own sources, for example a second data folder, a network location
  or a folder in the temporary directory, as the hot-reload example below does.
- The **path** is relative to the source's root and uses `/` on every platform.
- The **label** selects a sub-asset.

A `&str`, `String`, `Path` or `PathBuf` converts into an `AssetPath`. If a file
name genuinely contains `#`, pass a `Path` so that the `#` is not read as a label.

For safety, the asset server refuses paths that escape their source's folder (with
`..`) or are absolute, unless you change `AssetPlugin::unapproved_path_mode`. Keep
that default in any tool that loads paths from user input or scripts.

### Embedded assets

Some files belong in the executable: default settings, a reference dataset, a
built-in colormap, the shaders of a plugin crate. **Embedded assets** are compiled
into the binary with `include_bytes!` and served by the `embedded://` source, so a
tool can never be shipped without them.

The `embedded_asset!` macro is the usual way. In a plugin crate, called from
`src/lib.rs` as `embedded_asset!(app, "reference_run.csv")`, it embeds the file next
to `lib.rs` and serves it as `embedded://<crate_name>/reference_run.csv`, deriving
the path from the crate layout. A cargo example is not laid out like a crate (it
lives in `examples/`, not `src/`). The macro has a three-argument form for such
cases, whose second argument replaces the `src` directory it looks for; the course
example instead calls the registry that the macro uses under the hood, choosing the
path explicitly:

```rust
/// Ships a known-good reference run inside the executable.
///
/// In a plugin crate you would write `embedded_asset!(app, "reference_run.csv")`
/// next to `lib.rs`; that macro derives the asset path from the crate layout.
/// A cargo example lives outside `src/`; calling the registry directly lets us
/// choose the asset path.
fn embed_reference_run(app: &mut App) {
    let registry = app.world().resource::<EmbeddedAssetRegistry>();
    registry.insert_asset(
        PathBuf::from(file!()), // only used when the `embedded_watcher` feature is on
        Path::new("ch16/reference_run.csv"),
        include_bytes!("../assets/ch16/reference_run.csv").as_slice(),
    );
}
```

From then on, `asset_server.load("embedded://ch16/reference_run.csv")` behaves
exactly like a file load: same loader, same events, same handles. With the
`embedded_watcher` feature, even embedded files are hot-reloaded during development
(Bevy then reads the original file from disk when it changes).

## Following a load

You can watch an asset's progress in three ways, depending on what your code needs.

**Polling the server.** `asset_server.load_state(&handle)` returns a `LoadState`:
`NotLoaded`, `Loading`, `Loaded` or `Failed(error)`, with helpers `is_loading()`,
`is_loaded()` and `is_failed()`. Assets can depend on other assets (a recipe that
references a material), so there are two more states,
`dependency_load_state` and `recursive_dependency_load_state`, and the convenience
`asset_server.is_loaded_with_dependencies(&handle)`, which is what "ready to use"
usually means. Polling is ideal for a loading screen or a run condition that waits
for a known set of handles.

**Reading `AssetEvent<T>` messages.** Every `Assets<T>` writes messages about its
contents:

| Event | Written when |
| --- | --- |
| `Added { id }` | a value is inserted for the first time |
| `Modified { id }` | a value is replaced (reload) or mutated (`get_mut`) |
| `LoadedWithDependencies { id }` | the asset and all its dependencies are loaded |
| `Removed { id }` | a value is removed |
| `Unused { id }` | the last strong handle was dropped |

Events carry an `AssetId<T>`, not a handle; compare it with `handle.id()`, or ask
the server for the path with `asset_server.get_path(id)`. Events are the right tool
when you react to *changes*, which is the subject of the hot-reloading section.

**Reading failures.** A failed load writes an `AssetLoadFailedEvent<T>` message
with the `path` and the `AssetLoadError`. When the cause is your loader's error,
the variant is `AssetLoadError::AssetLoaderError`, whose `error()` is a
`BevyError` you can downcast to your own type:

```rust
fn log_asset_events(
    mut events: MessageReader<AssetEvent<SensorLog>>,
    asset_server: Res<AssetServer>,
) {
    for event in events.read() {
        if let AssetEvent::LoadedWithDependencies { id } = event {
            let path = asset_server.get_path(*id).unwrap();
            println!("loaded  {path}");
        }
    }
}

fn log_load_failures(mut failures: MessageReader<AssetLoadFailedEvent<SensorLog>>) {
    for failure in failures.read() {
        // Our loader's error type is inside; downcast to get it back.
        let reason = match &failure.error {
            AssetLoadError::AssetLoaderError(error) => error
                .error()
                .downcast_ref::<SensorLogError>()
                .map(ToString::to_string),
            _ => None,
        };
        let reason = reason.unwrap_or_else(|| failure.error.to_string());
        println!("FAILED  {}: {reason}", failure.path);
    }
}
```

## Putting it together: a CSV sensor dataset

The first example loads four datasets in one go: today's log, a night-shift log
with two broken rows (loaded with `skip_malformed_rows` enabled through
`load_builder().with_settings(..)`), a log with a typo in a temperature (loaded
with default settings, so it fails), and an embedded reference run.

```rust
/// Strong handles keep the assets alive for as long as this resource exists.
#[derive(Resource)]
struct Datasets {
    current: Handle<SensorLog>,
    night: Handle<SensorLog>,
    corrupt: Handle<SensorLog>,
    baseline: Handle<SensorLog>,
}

fn request_loads(mut commands: Commands, asset_server: Res<AssetServer>) {
    commands.insert_resource(Datasets {
        // A path relative to the `assets` folder (the default source).
        current: asset_server.load("ch16/press_line_log.csv"),
        // Loader settings for this one load.
        night: asset_server
            .load_builder()
            .with_settings(|settings: &mut SensorLogSettings| {
                settings.skip_malformed_rows = true;
            })
            .load("ch16/night_shift.csv"),
        // This file has a bad row and the default settings: the load fails.
        corrupt: asset_server.load("ch16/corrupt_log.csv"),
        // An asset compiled into the binary, served by the `embedded` source.
        baseline: asset_server.load("embedded://ch16/reference_run.csv"),
    });
}
```

`load_builder()` is the general form of `load`: `with_settings` changes the
loader settings for this one load, `override_unapproved` allows an unapproved
path, and `with_guard` attaches a value that is dropped when the load completes or
fails (useful to count outstanding loads). The settings closure receives a
`&mut SensorLogSettings` that starts from `Default` (or from the `.meta` file).

> [!NOTE]
> **Changed in 0.20:** `load_with_settings`, `load_acquire` and their
> `_override` variants were removed (deprecated in 0.19). Use
> `asset_server.load_builder().with_settings(..).load(path)` and friends.

The report waits until no load is in progress anymore, then prints statistics. It
compares today's mean temperatures with the embedded baseline and reaches the oven
series through the handle stored in the root asset:

```rust
/// Waits until every load has either finished or failed, then reports.
fn report_when_settled(
    datasets: Res<Datasets>,
    asset_server: Res<AssetServer>,
    logs: Res<Assets<SensorLog>>,
    series: Res<Assets<StationSeries>>,
    mut exit: MessageWriter<AppExit>,
) {
    let handles = [
        &datasets.current,
        &datasets.night,
        &datasets.corrupt,
        &datasets.baseline,
    ];
    if handles
        .iter()
        .any(|handle| asset_server.load_state(*handle).is_loading())
    {
        return;
    }
    assert!(asset_server.load_state(&datasets.corrupt).is_failed());

    let current = logs.get(&datasets.current).unwrap();
    let night = logs.get(&datasets.night).unwrap();
    let baseline = logs.get(&datasets.baseline).unwrap();
    println!("\ndataset        rows  skipped");
    for (name, log) in [
        ("current", current),
        ("night", night),
        ("baseline", baseline),
    ] {
        println!(
            "{name:<12} {:>6}  {:>7}",
            log.samples.len(),
            log.skipped_rows
        );
    }

    println!("\nstation  mean temp (C)  baseline   delta  max vib (mm/s)");
    for station in &current.stations {
        let now = mean_temperature(current, station);
        let reference = mean_temperature(baseline, station);
        let delta = now - reference;
        let vibration = max_vibration(current, station);
        println!(
            "{station:<8} {now:>13.1} {reference:>9.1} {delta:>+7.1} {vibration:>15.2}"
        );
    }

    // A sub-asset, reached through the handle stored in its root asset.
    let index = current.stations.iter().position(|s| s == "oven").unwrap();
    let oven_handle = &current.series[index];
    let oven = series.get(oven_handle).unwrap();
    let (peak_index, peak) = oven
        .temperature_c
        .iter()
        .enumerate()
        .max_by(|a, b| a.1.total_cmp(b.1))
        .unwrap();
    println!(
        "\n{}: {} points, peak {peak:.1} C at t = {} s",
        asset_server.get_path(oven_handle).unwrap(),
        oven.time_s.len(),
        oven.time_s[peak_index]
    );
    exit.write(AppExit::Success);
}

fn mean_temperature(log: &SensorLog, station: &str) -> f32 {
    let values: Vec<f32> = log
        .samples
        .iter()
        .filter(|sample| sample.station == station)
        .map(|sample| sample.temperature_c)
        .collect();
    values.iter().sum::<f32>() / values.len() as f32
}

fn max_vibration(log: &SensorLog, station: &str) -> f32 {
    log.samples
        .iter()
        .filter(|sample| sample.station == station)
        .map(|sample| sample.vibration_mm_s)
        .fold(0.0, f32::max)
}
```

```sh
cargo run --example ch16_csv_dataset
```

```text
loaded  embedded://ch16/reference_run.csv
FAILED  ch16/corrupt_log.csv: malformed row: CSV deserialize error: record 4 (line: 5, byte: 97): field 2: invalid float literal
loaded  ch16/press_line_log.csv
loaded  ch16/night_shift.csv

dataset        rows  skipped
current         540        0
night           358        2
baseline        540        0

station  mean temp (C)  baseline   delta  max vib (mm/s)
press             77.9      78.0    -0.1            2.71
oven             188.0     182.0    +6.0            0.91
pack              31.1      31.1    -0.0            1.46

ch16/press_line_log.csv#oven: 180 points, peak 191.4 C at t = 430 s
```

The first four lines come from the event systems, in the order the loads happened
to finish. Run the example a few times and the order changes: each file is read
and parsed by its own task on the IO pool, and they race. The embedded file, which
needs no disk access, usually wins. Code that depends on several assets must
therefore never assume an order; it waits until all of them are settled, as
`report_when_settled` does.

The `FAILED` line shows the failure path end to end: the `csv` crate reports the
bad field with its record and line number, the loader wraps it in
`SensorLogError::Row`, the asset server wraps that in an `AssetLoadError`, and the
downcast in `log_load_failures` unwraps it again. The night shift, loaded with
`skip_malformed_rows`, has 358 rows instead of 360. The comparison table shows what
the data was generated to show: the oven runs 6 degrees hotter than in the
reference run, while the other stations are unchanged. Finally, the oven series
was found through the root asset, and `asset_server.get_path` prints its full
labeled path.

## Hot reloading

Hot reloading closes the loop between editing a file and seeing the result. For a
simulation or a dashboard that means changing a cycle time, an alarm threshold or a
color scale in a text editor while the model keeps running, and seeing the effect
within a second, without losing the state the app has accumulated.

It needs two things:

1. **A watcher for the source.** For files on desktop platforms this is the
   `file_watcher` cargo feature of `bevy`, included in the `dev` feature the course
   workspace enables. (`embedded_watcher` does the same for embedded assets.)
2. **Watching switched on.** `AssetPlugin::watch_for_changes_override` is `None` by
   default, which means "watch if a watcher feature is enabled". `Some(true)` or
   `Some(false)` overrides that at runtime, which is handy if a release build should
   ignore file changes.

When a watched file changes, the watcher waits for the burst of file-system
events to settle (it debounces for about 300 ms), and the server reloads every
asset loaded from that path, labeled sub-assets included. The new value *replaces*
the old one under the same id: every existing handle now points to the new data,
and an `AssetEvent::Modified` is written.

### Reacting to a modified asset

Values derived from an asset must be recomputed when it changes. Reading
`AssetEvent<T>` and matching your handle's id is the general pattern:

```rust
/// Re-derives everything that depends on the config whenever it changes.
fn apply_config_changes(
    mut events: MessageReader<AssetEvent<LineConfig>>,
    configs: Res<Assets<LineConfig>>,
    handle: Res<ConfigHandle>,
    mut version: Local<u32>,
) {
    for event in events.read() {
        let (AssetEvent::Added { id } | AssetEvent::Modified { id }) = *event else {
            continue;
        };
        if id != handle.0.id() {
            continue;
        }
        let config = configs.get(id).unwrap();
        *version += 1;
        print_config(*version, event, config);
    }
}

fn print_config(version: u32, event: &AssetEvent<LineConfig>, config: &LineConfig) {
    let kind = if matches!(event, AssetEvent::Added { .. }) {
        "Added"
    } else {
        "Modified"
    };
    let stations: Vec<String> = config
        .stations
        .iter()
        .map(|station| format!("{} {:.1} s", station.name, station.cycle_time_s))
        .collect();
    println!(
        "config v{version} ({kind}): {} | takt {:.1} s, alarm at {:.0} C",
        stations.join(", "),
        config.takt_time_s,
        config.alarm_temperature_c
    );
    let bottleneck = config
        .stations
        .iter()
        .max_by(|a, b| a.cycle_time_s.total_cmp(&b.cycle_time_s))
        .unwrap();
    let verdict = if bottleneck.cycle_time_s <= config.takt_time_s {
        "meets"
    } else {
        "MISSES"
    };
    println!(
        "  bottleneck {} -> at most {:.0} parts/h, {verdict} the takt time",
        bottleneck.name,
        3600.0 / bottleneck.cycle_time_s
    );
}

fn report_failed_reloads(
    mut failures: MessageReader<AssetLoadFailedEvent<LineConfig>>,
    configs: Res<Assets<LineConfig>>,
    handle: Res<ConfigHandle>,
    mut script: ResMut<Script>,
) {
    for failure in failures.read() {
        // Bevy may report one failed reload more than once; react only once.
        if script.step != Step::WaitForFailure {
            continue;
        }
        let error = failure.error.to_string();
        println!("reload of {} FAILED: {}", failure.path, error.trim_end());
        // The previous, valid value is still in `Assets<LineConfig>`.
        let kept = configs.get(&handle.0).unwrap();
        let oven = kept.stations.iter().find(|s| s.name == "oven").unwrap();
        println!(
            "  still running with the last good config (oven {:.1} s)",
            oven.cycle_time_s
        );
        script.step = Step::Done;
    }
}
```

Treat `Added` and `Modified` the same way ("the value is now this"), so that the
first load and every reload go through the same code path. `Modified` is also
written when code mutates the asset through `Assets::get_mut`, so the same system
handles an operator override made in a UI.

If a component holds the handle (for example a `MachineRecipe(Handle<Recipe>)`
that implements the `AsAssetId` trait), the `AssetChanged<Recipe>` query filter
selects exactly the entities whose asset changed, which saves you from matching
ids by hand.

A **failed reload** writes an `AssetLoadFailedEvent`, and the load state becomes
`Failed`, but the old value stays in `Assets<T>`. A typo in a config file
therefore does not take the running line down; it keeps working with the last
good configuration until the file is fixed. Just do not use
`asset_server.is_loaded(..)` as "the data is usable" after a reload: check
`assets.get(..)` instead.

## Putting it together: a hot-reloaded line configuration

The second example, `code/examples/examples/ch16_hot_config.rs`, loads the line
configuration `assets/ch16/line_config.ron`:

```ron
// Production-line parameters, loaded as a `LineConfig` asset (Chapter 16).
// Edit this file while an app that loads it is running: the asset is reloaded.
(
    takt_time_s: 4.0,
    alarm_temperature_c: 220.0,
    stations: [
        (name: "press", cycle_time_s: 2.0),
        (name: "oven", cycle_time_s: 3.5),
        (name: "pack", cycle_time_s: 1.5),
    ],
)
```

Its asset type and loader are short; RON maps directly onto the `Deserialize`
derive, and the loader uses `BevyError` with `?` and `ensure!` (Chapter 14):

```rust
#[derive(Asset, Reflect, Debug, Clone, Deserialize)]
#[reflect(Asset)]
struct LineConfig {
    takt_time_s: f32,
    alarm_temperature_c: f32,
    stations: Vec<StationConfig>,
}

#[derive(Reflect, Debug, Clone, Deserialize)]
struct StationConfig {
    name: String,
    cycle_time_s: f32,
}

#[derive(Default, TypePath)]
struct LineConfigLoader;

impl AssetLoader for LineConfigLoader {
    type Asset = LineConfig;
    type Settings = ();
    // Any error type that converts into `BevyError` works, including `BevyError`.
    type Error = BevyError;

    async fn load(
        &self,
        reader: &mut dyn Reader,
        _settings: &(),
        _load_context: &mut LoadContext<'_>,
    ) -> Result<LineConfig, BevyError> {
        let mut bytes = Vec::new();
        reader.read_to_end(&mut bytes).await?;
        let config: LineConfig = ron::de::from_bytes(&bytes)?;
        ensure!(
            !config.stations.is_empty(),
            "a line needs at least one station"
        );
        Ok(config)
    }

    fn extensions(&self) -> &[&str] {
        &["ron"]
    }
}
```

Apart from its checks, this loader only hands the bytes to serde, and it would look
the same for every configuration type. Volume 2, Chapter 1 replaces loaders of this
kind with the `bevy_common_assets` crate, one line per type and format, and keeps
hand-written ones, like the CSV loader above, for formats with a structure of their
own. It also builds full loading flows with `bevy_asset_loader`.

To demonstrate hot reloading without a human at the keyboard, and without ever
modifying the file in the repository, the example copies the config into a
temporary folder and serves that folder as an extra asset source called `live`:

```rust
fn main() -> AppExit {
    let live_folder = prepare_live_folder();

    let exit = App::new()
        // Asset sources must be registered *before* `AssetPlugin` is added.
        .register_asset_source(
            "live",
            AssetSourceBuilder::platform_default(live_folder.to_str().unwrap(), None),
        )
        .add_plugins((
            MinimalPlugins
                .set(ScheduleRunnerPlugin::run_loop(Duration::from_millis(10))),
            AssetPlugin {
                // On by default when the `file_watcher` feature is enabled;
                // spelled out here because this example depends on it.
                watch_for_changes_override: Some(true),
                ..default()
            },
        ))
        .init_asset::<LineConfig>()
        .init_asset_loader::<LineConfigLoader>()
        .insert_resource(Script {
            file: live_folder.join(FILE_NAME),
            step: Step::WaitForFirstLoad,
            since: 0.0,
        })
        .add_systems(Startup, load_config)
        .add_systems(
            Update,
            (apply_config_changes, report_failed_reloads, run_script).chain(),
        )
        .run();

    std::fs::remove_dir_all(&live_folder).ok();
    exit
}

/// Copies the original config into a fresh temporary folder.
fn prepare_live_folder() -> PathBuf {
    let folder = std::env::temp_dir().join("bevy-beyond-games-ch16-hot-config");
    std::fs::create_dir_all(&folder).unwrap();
    // File watchers report canonical paths (on macOS `/var` is really
    // `/private/var`), so hand the asset source the canonical form too.
    let folder = folder.canonicalize().unwrap();
    let original = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(ORIGINAL);
    std::fs::copy(original, folder.join(FILE_NAME)).unwrap();
    folder
}
```

Two details matter here. Asset sources are built when `AssetPlugin` is added, so
`register_asset_source` must come first. And file watchers report canonical paths;
on macOS the temporary directory `/var/...` is really `/private/var/...`, so the
example canonicalizes the folder before registering it. Without that, the watcher's
event paths do not start with the source's root: on this book's test machine the
watcher thread panicked with *"failed to strip prefix from absolute path"*, and
the edit was never noticed.

The app then loads `live://line_config.ron`, and a small script plays the part of
an operator: once the first version is loaded, it changes the oven's cycle time and
the alarm threshold; after the reload, it saves the file with a typo.

```rust
/// The "operator" who edits the file while the app runs.
#[derive(Resource)]
struct Script {
    file: PathBuf,
    step: Step,
    since: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Step {
    WaitForFirstLoad,
    EditValid,
    WaitForReload,
    EditBroken,
    WaitForFailure,
    Done,
}

fn run_script(
    mut script: ResMut<Script>,
    mut events: MessageReader<AssetEvent<LineConfig>>,
    time: Res<Time<Real>>,
    mut exit: MessageWriter<AppExit>,
) {
    let now = time.elapsed_secs();
    let changed = events.read().any(|event| {
        matches!(
            event,
            AssetEvent::Added { .. } | AssetEvent::Modified { .. }
        )
    });
    let previous = script.step;
    match script.step {
        Step::WaitForFirstLoad if changed => script.step = Step::EditValid,
        Step::WaitForReload if changed => script.step = Step::EditBroken,
        // Give the file watcher a moment between edits (it debounces events).
        Step::EditValid if now - script.since > 0.5 => {
            println!("operator: oven 3.5 s -> 2.5 s, alarm 220 C -> 235 C");
            edit_file(
                &script.file,
                &[
                    ("cycle_time_s: 3.5", "cycle_time_s: 2.5"),
                    ("220.0", "235.0"),
                ],
            );
            script.step = Step::WaitForReload;
        }
        Step::EditBroken if now - script.since > 0.5 => {
            println!("operator: saves the file with a typo");
            edit_file(&script.file, &[("cycle_time_s: 2.5", "cycle_time_s: fast")]);
            script.step = Step::WaitForFailure;
        }
        Step::Done => {
            exit.write(AppExit::Success);
        }
        _ if now - script.since > 10.0 => {
            println!("timed out in step {:?}", script.step);
            exit.write(AppExit::error());
        }
        _ => {}
    }
    if script.step != previous {
        script.since = now;
    }
}

fn edit_file(path: &PathBuf, replacements: &[(&str, &str)]) {
    let mut text = std::fs::read_to_string(path).unwrap();
    for (from, to) in replacements {
        text = text.replace(from, to);
    }
    std::fs::write(path, text).unwrap();
}
```

```sh
cargo run --example ch16_hot_config
```

```text
config v1 (Added): press 2.0 s, oven 3.5 s, pack 1.5 s | takt 4.0 s, alarm at 220 C
  bottleneck oven -> at most 1029 parts/h, meets the takt time
operator: oven 3.5 s -> 2.5 s, alarm 220 C -> 235 C
config v2 (Modified): press 2.0 s, oven 2.5 s, pack 1.5 s | takt 4.0 s, alarm at 235 C
  bottleneck oven -> at most 1440 parts/h, meets the takt time
operator: saves the file with a typo
reload of live://line_config.ron FAILED: Failed to load asset 'live://line_config.ron' with asset loader 'ch16_hot_config::LineConfigLoader': 8:37-8:38: Expected float
  still running with the last good config (oven 2.5 s)
```

Version 1 arrives as `Added`, the edit as `Modified`, and both go through the same
code in `apply_config_changes`, which recomputes the bottleneck and the maximum
throughput. Between "operator: ..." and "config v2" lie a few hundred milliseconds of
debouncing and the reload itself; the handle never changed, only the value behind
it.

The broken save produces an `AssetLoadFailedEvent` with the RON parser's position
(`8:37`, line 8, column 37, where `fast` is not a float), and the old value is
still there: the line keeps running with the 2.5 s oven. One detail of 0.20 is
visible only in the code: after a failed reload, the server retries with an untyped
load, which fails again, so the same failure can arrive twice.
`report_failed_reloads` therefore reacts only to the first one. Make your own
failure handling idempotent in the same way.

In your own tools you do not need any of the scripting: load the config from the
default source, run the app, edit `assets/ch16/line_config.ron` in your editor, and
`apply_config_changes` runs on every save.

## Saving assets

Loading is the common direction, but tools also write data: an editor saves a
recipe, an analysis exports a cleaned dataset. Since 0.19, any asset can be saved
at runtime with an `AssetSaver`, the mirror image of a loader, and the async
function `save_using_saver`. It writes through the asset source's writer, so the
same path syntax and sources apply, and it also writes the `.meta` file that tells
the matching loader how to read the result back. Saving runs on the IO task pool:

```rust
let asset_server = asset_server.clone();
IoTaskPool::get()
    .spawn(async move {
        let result = save_using_saver(
            asset_server,
            &RecipeSaver,                     // implements AssetSaver
            &"recipes/night_shift.ron".into(),
            SavedAsset::from_asset(&recipe),   // a clone of the asset value
            &RecipeSaverSettings::default(),
        )
        .await;
        if let Err(error) = result {
            error!("could not save the recipe: {error}");
        }
    })
    .detach();
```

`AssetSaver` has the same shape as `AssetLoader`: an associated `Asset`,
`Settings`, `Error`, the `OutputLoader` that will read the file back, and an async
`save` method that receives a `Writer`. Bevy's `asset_saving` example saves an
image this way. For a small text format such as RON, writing the file with
`std::fs` from a task and letting hot reloading pick it up is often all a tool
needs.

## Common pitfalls

- **Dropping the only handle.** `asset_server.load("x.csv");` without storing the
  handle starts a load whose result is thrown away as soon as it arrives (the
  compiler warns: the handle is `#[must_use]`). Keep strong handles in a resource or
  component for as long as you need the data.
- **Assuming the data is there.** `assets.get(&handle)` is `None` for at least one
  frame after `load`. Design every consumer for "not yet".
- **Expecting different settings for the same path.** If an asset at a path is
  already loaded or loading, a second `load_builder().with_settings(..)` call for
  that path returns the existing handle and ignores the new settings.
- **Loading a file and its labels separately.** Each request for a labeled path
  reloads the whole file. Load the root and keep sub-asset handles in it.
- **Assuming one failure event per failure.** A failed reload can be reported more
  than once. Make reactions to `AssetLoadFailedEvent` idempotent.
- **Registering a source too late.** `register_asset_source` after `AssetPlugin`
  logs an error and the source does not exist.
- **Forgetting `AssetPlugin` in a headless app.** `Res<AssetServer>` then fails
  validation, and `init_asset` panics because there is no server to register with.
- **Hot reloading that never fires.** Check that `file_watcher` is enabled, that
  you edit the file Bevy loaded (the asset root may not be where you think), and,
  for custom sources, that the folder path is canonical.
- **Treating `Modified` as "the file changed".** It also fires for code changes
  through `get_mut`. If you need to know the origin, record it yourself.

## Summary

- An asset is any `T: Asset` (derive `Asset` plus `TypePath` or, better,
  `Reflect` with `#[reflect(Asset)]`), stored in the `Assets<T>` resource and
  referenced by reference-counted `Handle<T>`s. When the last strong handle drops,
  the asset is unloaded.
- `AssetServer::load` returns a handle immediately and loads on the IO task pool;
  loads are deduplicated by path. `load_builder()` adds per-load settings, guards
  and unapproved paths.
- Headless apps add `AssetPlugin` to `MinimalPlugins` and register types and
  loaders with `init_asset` and `init_asset_loader` / `register_asset_loader`.
- An `AssetLoader` declares `Asset`, `Settings` (serializable, also from `.meta`
  files) and `Error` (into `BevyError`), and implements an `async fn load` and
  `extensions`. Loaders can add labeled sub-assets, addressed as `path#label`.
- Paths are `source://path#label`; the default source is the `assets` folder,
  `embedded://` serves files compiled into the binary, and you can register more
  sources before adding `AssetPlugin`.
- Follow loads with `load_state` and `is_loaded_with_dependencies`, with
  `AssetEvent<T>` messages (`Added`, `Modified`, `LoadedWithDependencies`,
  `Removed`, `Unused`), and with `AssetLoadFailedEvent<T>`.
- With `file_watcher`, changed files are reloaded in place and announce
  themselves with `AssetEvent::Modified`; a failed reload keeps the last good
  value.
- `save_using_saver` and `AssetSaver` write assets back out (since 0.19).

## Exercises

1. **Per-station labels for vibration.** Extend `SensorLogLoader` so that each
   station also gets a `vibration/<station>` labeled sub-asset, and print the
   maximum vibration of the press from `press_line_log.csv#vibration/press`.
   *Hint:* `add_labeled_asset` accepts any `String` label; define a second asset
   type or reuse `StationSeries` with a different field.

2. **A `.meta` file instead of code.** Remove the `with_settings` call for
   `night_shift.csv` and put the setting into `night_shift.csv.meta` instead.
   *Hint:* `AssetServer::write_default_loader_meta_file_for_path` writes a
   template you can edit; set `skip_malformed_rows: true` in it.

3. **Wait in a state.** Turn the CSV example into a two-state app (Chapter 10):
   `Loading`, which polls `is_loaded_with_dependencies` for every handle, and
   `Report`, whose `OnEnter` system prints the statistics.
   *Hint:* failed loads never become "loaded"; treat `load_state(..).is_failed()`
   as settled too.

4. **Reload-driven simulation.** Combine the hot-reloaded `LineConfig` with the
   `LinePlugin` from Chapter 14's `sim-testing` crate: when the config changes,
   update the `cycle_time` of the matching `Station` entities by name.
   *Hint:* do it in a small crate of your own with `sim-testing` as a path
   dependency, and query `(&Name, &mut Station)` in the system that reads
   `AssetEvent<LineConfig>`.

5. **Save a cleaned dataset.** Write the night-shift samples (without the
   malformed rows) back to `ch16/night_shift_clean.csv` from a task on the
   `IoTaskPool`, then load the new file and check that it has no skipped rows.
   *Hint:* the `csv` crate's `Writer` can serialize `Sample` if you also derive
   `Serialize` for it.
