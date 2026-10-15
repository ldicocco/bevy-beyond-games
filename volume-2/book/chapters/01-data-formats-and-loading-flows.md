# Chapter 1 · Data Formats and Loading Flows

> [!NOTE]
> **Sketch, 15 October 2026.** Part I, first chapter. Builds on Volume 1, Chapters
> 10 (states), 16 (assets: the hand-written CSV and RON loaders, hot reloading) and
> 27 (the twin). Crates: `bevy_common_assets` 0.18,
> `bevy_asset_loader` 0.28. Bevy 0.20 status: both released for 0.20 (9 and 13
> October); can be written now. Plan: Sections 5.1, 9.2 and 9.3 (items 3 and 6).

Volume 1, Chapter 16 wrote two asset loaders by hand. The CSV loader for sensor logs
earned its length: it had settings, a typed error, and one labeled sub-asset per
station. The RON loader for the line configuration did almost nothing: it read the
bytes, handed them to serde, and returned the value. Every configuration type you
add asks for another loader of that second kind, identical except for its name. And
Volume 1's twin used neither: its line was built in code, as the `Default` of a
`LineConfig` resource, and spawned once at `Startup`.

Version 2 of the twin cannot stay like that. Its line, the layout of the hall, and
the tag map that connects each signal to a device (Chapter 6) are files that
engineers edit, in formats their other tools already read and write: YAML, TOML, CSV.
The application has to wait for several of them before it can start, report clearly
when one is missing or wrong, and rebuild the line when one changes while it runs.

Two crates cover these two jobs. `bevy_common_assets` turns any type that implements
serde's `Deserialize` into an asset, for a dozen formats, with one line per type.
`bevy_asset_loader` turns "wait for these files, then start" into a declaration: a
struct of handles and a loading state, built on the states of Volume 1, Chapter 10.
Neither does anything you could not write yourself. Both remove code that is the same
in every application, so that the code that remains is the part that is yours.

**In this chapter you will learn:**
- which loaders are worth writing by hand, and which a generic serde loader replaces
- how `bevy_common_assets` loads YAML, TOML, JSON, RON and CSV files as typed assets
- how to choose a configuration format for the people who will edit it
- why a file that parses is not yet a valid configuration, and where to check it
- how `bevy_asset_loader` turns a set of files into a loading state with a failure path
- how to rebuild a running line when its configuration changes

## One loader per type

Look again at the two loaders of Volume 1, Chapter 16. The CSV loader knew things
about its data that the file did not say: that rows belong to stations, that each
station's series is worth its own sub-asset, that a malformed row may be skipped if
the settings allow it. The RON loader knew nothing about `LineConfig` except its
name. It was a *format* loader: bytes in, serde out. The CSV loader was a *domain*
loader.

The distinction decides what to keep. A format loader is generic over the type, and
generic code belongs in a library. A domain loader encodes knowledge about your data,
and stays yours. This chapter replaces the first kind; Volume 3 writes more of the
second, for engineering geometry.

## Serde formats as assets

Plan:
- One plugin per format and type, constructed with the file endings it claims:
  `YamlAssetPlugin::<LineConfig>::new(&["line.yaml"])`, and likewise
  `TomlAssetPlugin`, `RonAssetPlugin`, `JsonAssetPlugin` and a CSV plugin (check its
  name and the shape of the asset: a list of rows). Each format is a cargo feature.
- Double endings (`.line.yaml`, `.tags.csv`) keep several types in one format apart;
  typed loads choose by asset type first (Volume 1, Chapter 16).
- Under the hood: a generic `AssetLoader` that calls the format crate (`serde_yaml`,
  `toml`, `ron`, `serde_json`, `csv`); hot reloading works as in Volume 1.
- What you give up: loader settings and `.meta` files, labeled sub-assets, errors of
  your own type. Show the parse error each format produces for the same typo, and how
  much of its position survives into `AssetLoadFailedEvent` (check).

## Choosing a format for people

A configuration format is a user interface. RON was a good choice for Volume 1
because it maps one to one onto Rust types, enums included. But the people who
maintain a plant's configuration rarely know Rust, and the tools around them (diffs
in version control, checks in continuous integration, exports from spreadsheets,
deployment scripts) speak other formats.

| Format | Good for | Watch out for |
|---|---|---|
| RON | Rust-shaped data, enums with fields | unfamiliar outside Rust |
| YAML | nested configuration with comments | indentation mistakes; unquoted values read as another type |
| TOML | settings with comments, shallow structure | deep nesting and long lists of tables get awkward |
| JSON | exchange with other programs | no comments; noisy to edit by hand |
| CSV | tables: tag lists, parameter sets from spreadsheets | no nesting; types only as serde infers them |

The twin needs two shapes. The line is nested: a line has stations, a station has
parameters and a failure model, a conveyor connects two stations. That favors YAML or
TOML. The tag map is a table, often maintained in a spreadsheet by a controls
engineer, which favors CSV. The twin uses TOML: it reads as well for nested
configuration, and the YAML path of `bevy_common_assets` goes through `serde_yaml`,
which appears to be unmaintained.

## Parsed is not valid

Serde checks shape, not meaning. A conveyor can name a station that does not exist, a
cycle time can be negative, two tags can claim the same Modbus register. Volume 1's
RON loader checked such things inside the loader with `ensure!`, so an invalid file
failed to load and hot reloading kept the last good value. A generic loader has no
place for those checks, so they move into the application.

Plan:
- Two stages: the asset holds the file as written (a "raw" type); a system validates
  it on `AssetEvent::Added` or `Modified` and produces the validated configuration
  that the rest of the twin reads.
- Errors name the file and the element ("conveyor 3: unknown station `Wash2`"). An
  invalid edit keeps the last valid configuration running, as in Volume 1.
- Checks across files (the tag map refers to sensors the line defines) run once both
  files are loaded, which is the loading flow's job.

## Loading flows

Volume 1 waited for assets in two ways: a run condition that polled
`is_loaded_with_dependencies` (Volume 1, Chapter 16), and states that model an
application's modes (Volume 1, Chapter 10). Together they make the loading flow every
tool needs: a `Loading` state in which nothing simulates, a list of handles to wait
for, a transition when all of them have arrived, and a different transition when one
fails. Written once, that is thirty lines. Written in every application, it is the
same thirty lines with different bugs.

Plan:
- `#[derive(AssetCollection, Resource)]` on a struct of handles, one
  `#[asset(path = "...")]` per field; lists and folders with `collection`.
- `LoadingState::new(AppState::Loading)`, chained with
  `continue_to_state(AppState::Ready)` and `load_collection::<PlantFiles>()`, and
  registered with `add_loading_state`; `on_failure_continue_to` for the failure path
  (without it, the app stays in the loading state).
- `LoadingStateConfig` and `configure_loading_state`: each plugin adds its own
  collection, so the signal layer brings the tag map without the core knowing;
  `finally_init_resource` builds the validated configuration once the files are in.
- Progress with the `progress_tracking` feature and `iyes_progress` (check its 0.20
  release); `init_collection` for tests without a loading state.
- Which plant to load: `#[asset(key = "line")]` instead of a path, with keys from a
  `.assets.ron` file (`standard_dynamic_assets` feature), so the same binary loads
  "line 1" or "line 1 with a second mill" without a code change.

## Under the hood

Plan:
- The loading state's systems run in `Update`, in the `LoadingStateSystems` set; what
  they check each frame (check: the recursive dependency state of every handle).
- The collection holds strong handles: the assets stay loaded while the resource
  exists. Headless, add `StatesPlugin` and `AssetPlugin` (Volume 1, Chapters 10, 16).

## A configuration that changes at run time

Volume 1's twin spawns its line once, at `Startup`. With hot reloading, the file can
change, but the entities do not. Version 2 rebuilds (refactoring 6 in the plan). The
question is how much. Two kinds of edit behave differently. A parameter edit (a cycle
time, a failure rate, a belt speed) applies in place to the existing entities, and the
run continues. A structural edit (a station added, a conveyor rerouted) rebuilds the
line and restarts the run, because the KPIs measured so far describe a plant that no
longer exists. To tell the two apart, and to match old entities to new ones, every
element is identified by the name it has in the file, never by its `Entity`.

Plan:
- A system on `AssetEvent::Modified` compares old and new validated configurations,
  classifies the change, and patches components or respawns the line (Volume 1's
  `ProductionLine` root makes the despawn a single command).
- A structural change during a run: pause, rebuild, report; one run never mixes two
  configurations.
- Loading a saved scenario (Chapter 3) takes the same path.

## The example

Plan:
- `ch01_line_formats` (headless): the same line in YAML, TOML and RON, loaded with
  `bevy_common_assets` and printed side by side; a file with a dangling conveyor shows
  a validation error, and a typo shows each format's parse error.
- `ch01_loading_flow` (headless): a loading state with `bevy_asset_loader` for the
  line, its layout and a CSV tag map, with progress lines and a failure state for a
  missing file. A scripted operator, as in Volume 1's `ch16_hot_config`, then edits a
  cycle time (patched in place) and adds a station (rebuild and restart).

## The twin, version 2

Plan:
- `twin2-scenarios` holds the configuration assets: the line and layout in TOML
  replace `LineConfig`'s `Default` (Section 9.2, decision 26); the tag map of Chapter
  6 is a CSV or TOML asset.
- An application state with `Loading`, `Ready` and `Failed`; Volume 1's `SimState`
  becomes a sub-state of `Ready` (Volume 1, Chapter 10) and follows the run state on
  the line entity (Chapter 20, refactoring 10; decision 31). The application state
  belongs to the process and is never saved; the run state belongs to the twin.
- The layout moves into the configuration (Section 9.3, item 3): station and conveyor
  positions leave `twin-viz` (`station_position`, `STATION_SPACING`) and become data,
  in meters, shared by the 3D view and physics (Chapter 8); Volume 3's schematic
  (Volume 3, Chapters 8 and 9) and station models (Volume 3, Chapter 7) read it too.
- The line rebuilds on a configuration change or a loaded scenario (item 6), and a
  dynamic asset file chooses the plant.

## When not to use the crates

Plan:
- A command-line tool that reads one file at start: `std::fs` and serde.
- A format with structure of its own (Volume 1's CSV logs with per-station series,
  binary data, sub-assets, loader settings): write the loader (Volume 1, Chapter 16).
- One or two assets: a run condition on `is_loaded_with_dependencies` is shorter than
  a loading state.

> [!IMPORTANT]
> **Open questions.** Decide CSV or TOML for the tag map together with Chapter 6 (the
> line is TOML, decision 26). Confirm that `serde_yaml` 0.9 is unmaintained, and
> whether `bevy_common_assets` moves to a successor, for the YAML section. Check the CSV
> plugin's name and asset shape, how parse errors reach `AssetLoadFailedEvent`,
> whether `iyes_progress` has a 0.20 release, how collections behave under hot
> reloading, and whether dynamic asset keys can come from the command line. Risk:
> low; both crates are released and follow Bevy closely. Fallback: none needed
> (Section 10 lists none); Volume 1's hand-written loaders and a run condition remain
> the baseline.
