# Chapter 1 · Data Formats and Loading Flows

Volume 1, Chapter 16 wrote two asset loaders by hand. The CSV loader for sensor logs
earned its length: it had settings, a typed error, and one labeled sub-asset per
station. The RON loader for the line configuration did almost nothing: it read the
bytes, handed them to serde, checked that the line had a station, and returned the
value. Every configuration type you add asks for another loader of that second kind,
identical except for its name. And Volume 1's twin used neither: its line was built in
code, as the `Default` of a `LineConfig` resource, and spawned once at `Startup`.

Version 2 of the twin cannot stay like that. Its line, the layout of the hall and the
tag map that connects each signal to a device (Chapter 6) are files that engineers
edit, in formats their other tools already read and write. The application has to
wait for several of them before it can start, say clearly which one is missing or
wrong, and follow the files when someone edits them while the line runs.

Two crates cover these jobs. `bevy_common_assets` turns any type that implements
serde's `Deserialize` into an asset, in nine formats, with one line per type and
format. `bevy_asset_loader` turns "wait for these files, then start" into a
declaration: a struct of handles and a loading state, built on the states of Volume 1,
Chapter 10. Neither does anything you could not write yourself. Both remove code that
is the same in every application, so that what remains is the part that is yours: the
checks that decide whether a configuration makes sense, and what the running line does
when it changes.

**In this chapter you will learn:**

- which loaders are worth writing by hand, and which a generic serde loader replaces
- how `bevy_common_assets` loads TOML, YAML, RON, JSON and CSV files as typed assets,
  and what you give up in exchange
- how to choose a configuration format for the people who will edit it, and where
  YAML stands in Rust today
- why a file that parses is not yet a valid configuration, and where to check it
- how `bevy_asset_loader` and `iyes_progress` turn a set of files into a loading state
  with a failure path
- how to patch or rebuild a running line when its configuration changes

## One loader per type

Look again at the two loaders of Volume 1, Chapter 16. The CSV loader knew things about
its data that the file did not say: that rows belong to stations, that each station's
series deserves its own sub-asset, that a malformed row may be skipped if the settings
allow it. The RON loader knew nothing about `LineConfig` except its name. It was a
*format* loader: bytes in, serde out. The CSV loader was a *domain* loader.

The distinction decides what to keep. A format loader is generic over the type it
produces, and generic code belongs in a library, written once. A domain loader encodes
knowledge about your data, and stays yours. This chapter replaces the first kind with
`bevy_common_assets`; Volume 3 writes more of the second kind, for engineering
geometry.

The replacement has a cost that the RON loader hides in one line: its `ensure!` checked
the content, so an invalid file failed to load. A generic loader has no place for
checks about *your* data. The section "Parsed is not valid" finds them a better one.

The code of this chapter is in the crate `code/crates/ch01-data-formats`: a small
library with the file types and the checks (`src/files.rs` and `src/plant.rs`), two
programs in `examples/`, the data files in `assets/`, and tests in `tests/`.

## Serde formats as assets

### A type for the file

Everything starts with a Rust type that says what a file contains. Here is the line of
Volume 1, Chapter 27, as a file would describe it:

```rust
/// A production line as its file describes it.
#[derive(Asset, Reflect, Deserialize, Debug, Clone, PartialEq)]
#[reflect(Asset)]
#[serde(deny_unknown_fields)]
pub struct LineFile {
    pub name: String,
    /// Master seed of the stations' random streams.
    pub seed: u64,
    /// Parts already waiting on each conveyor when a run starts.
    #[serde(default)]
    pub initial_parts_per_conveyor: usize,
    pub stations: Vec<StationFile>,
    pub conveyors: Vec<ConveyorFile>,
}

/// One station, with the parameters of Volume 1's `StationConfig::new`.
#[derive(Reflect, Deserialize, Debug, Clone, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct StationFile {
    pub name: String,
    /// Mean processing time per part, in seconds.
    pub mean_cycle_s: f32,
    /// Coefficient of variation of the processing time.
    pub cycle_cv: f32,
    /// Mean operating time between failures, in hours.
    pub mtbf_h: f32,
    /// Mean time to repair, in minutes.
    pub mttr_min: f32,
    /// Share of the parts that fail the quality check. Optional: 0 if absent.
    #[serde(default)]
    pub scrap_rate: f32,
}

/// A conveyor from one station to another, both named as in `stations`.
#[derive(Reflect, Deserialize, Debug, Clone, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct ConveyorFile {
    pub from: String,
    pub to: String,
    /// How many parts fit on the belt.
    pub capacity: usize,
    /// Time a part needs from one end to the other, in seconds.
    pub transit_s: f32,
}
```

The type describes the file, not the simulation. Its names and units are the ones the
people who edit the file use (`mtbf_h` in hours, `mttr_min` in minutes, as Volume 1's
`StationConfig::new` took them), with the unit in every key, and conveyors refer to
stations by name. Turning hours into seconds and names into entities is the program's
business.

Two serde attributes do real work. `#[serde(default)]` makes `scrap_rate` optional: a
station that scraps nothing need not say so. And `#[serde(deny_unknown_fields)]` turns
an unknown key into an error. Without it, serde ignores keys it does not know, and
together with `default` that would hide a typo perfectly: write `scarp_rate = 0.01`,
and the station silently gets the default, 0. For a configuration edited by people, an
unknown key is almost always a mistake, so every type in this chapter denies them.

`Asset` and `Reflect` are derived as in Volume 1, Chapter 16, with `#[reflect(Asset)]`.
The nested types derive `Reflect` but not `Asset`: only the whole file is an asset.

In TOML, the twin's format (the section "Choosing a format for people" says why), the
beginning of the file looks like this:

```toml
# Line 1: a five-step machining line for pump housings, the line of
# Volume 1, Chapter 27. Times are in seconds unless the key says otherwise.
name = "Line 1 - pump housings"
seed = 42
initial_parts_per_conveyor = 2

# Conveyors connect stations by name. They come before the stations because
# every key after a [[stations]] header would belong to that station.
conveyors = [
    { from = "Saw", to = "Mill", capacity = 4, transit_s = 20.0 },
    { from = "Mill", to = "Drill", capacity = 4, transit_s = 20.0 },
    { from = "Drill", to = "Wash", capacity = 4, transit_s = 20.0 },
    { from = "Wash", to = "Inspect", capacity = 4, transit_s = 20.0 },
]
```

Five tables follow, one per station, each starting with `[[stations]]`. The second one
is the mill:

```toml
[[stations]]
name = "Mill"
mean_cycle_s = 55.0
cycle_cv = 0.20
mtbf_h = 1.5
mttr_min = 10.0
scrap_rate = 0.01
```

### One plugin per type and format

`bevy_common_assets` 0.18 has one module per format, each behind a cargo feature of the
same name: `cbor`, `csv`, `json`, `msgpack`, `postcard`, `ron`, `toml`, `xml` and
`yaml`. None is enabled by default. The chapter's crate enables five, and the features
of `bevy_asset_loader` that the second half of the chapter uses; only that half's
program uses it, so it is a dev-dependency:

```toml
# One cargo feature per file format. `yaml` pulls in `serde_yaml` 0.9, which is
# no longer maintained; the chapter explains why the twin uses TOML instead.
bevy_common_assets = { workspace = true, features = [
    "toml",
    "yaml",
    "ron",
    "json",
    "csv",
] }

[dev-dependencies]
# Only `ch01_loading_flow` uses these. `standard_dynamic_assets` reads asset
# keys from `.assets.ron` files; `progress_tracking` reports loading progress
# to `iyes_progress`.
bevy_asset_loader = { workspace = true, features = [
    "standard_dynamic_assets",
    "progress_tracking",
] }
iyes_progress = { workspace = true }
```

Each module has a plugin that is generic over the asset type and takes the file
endings it claims. The first program, `examples/ch01_line_formats.rs`, registers the
same type for four formats:

```rust
fn main() -> AppExit {
    App::new()
        .add_plugins((MinimalPlugins, AssetPlugin::default()))
        // Four generic loaders for one asset type, one per format. The
        // double extension says both what the file is and how it is written.
        .add_plugins((
            TomlAssetPlugin::<LineFile>::new(&["line.toml"]),
            YamlAssetPlugin::<LineFile>::new(&["line.yaml"]),
            RonAssetPlugin::<LineFile>::new(&["line.ron"]),
            JsonAssetPlugin::<LineFile>::new(&["line.json"]),
        ))
        .init_resource::<Failures>()
        .add_systems(Startup, load_files)
        .add_systems(Update, (record_failures, report_when_settled).chain())
        .run()
}
```

That is the whole setup. `TomlAssetPlugin::<LineFile>::new(&["line.toml"])` registers
a loader that produces `LineFile` values from files whose names end in `.line.toml`,
and from then on `asset_server.load::<LineFile>(..)` works like any load in Volume 1,
Chapter 16: a handle at once, the value later, an `AssetEvent` when it arrives, an
`AssetLoadFailedEvent` when it fails, a reload when the file changes.

The double extension does two jobs: its last part says how the file is written, its
first part what it describes, so `.line.toml` and `.layout.toml` keep a plant's two
kinds of TOML files apart. Bevy takes the extension from the first dot of the file
name (`line.toml` for `line1.line.toml`) and falls back to shorter ones (`toml`). For
a typed load, it first looks for the loaders of the requested type and uses the
extension only to choose among them (Volume 1, Chapter 16); untyped loads, which
`bevy_asset_loader` uses, have only the extension to go by. The section "Under the
hood" comes back to this.

### Inside a generic loader

Each plugin is a few lines. This is the TOML one, from `src/toml.rs` of
`bevy_common_assets` 0.18.0, abridged (the crate imports the `toml` crate under the
name `serde_toml`):

```rust
impl<A> Plugin for TomlAssetPlugin<A>
where
    for<'de> A: serde::Deserialize<'de> + Asset,
{
    fn build(&self, app: &mut App) {
        app.init_asset::<A>()
            .register_asset_loader(TomlAssetLoader::<A> {
                extensions: self.extensions.clone(),
                _marker: PhantomData,
            });
    }
}

impl<A> AssetLoader for TomlAssetLoader<A>
where
    for<'de> A: serde::Deserialize<'de> + Asset,
{
    type Asset = A;
    type Settings = ();
    type Error = TomlAssetError;

    async fn load(
        &self,
        reader: &mut dyn Reader,
        _settings: &(),
        _load_context: &mut LoadContext<'_>,
    ) -> Result<Self::Asset, Self::Error> {
        let mut bytes = Vec::new();
        reader.read_to_end(&mut bytes).await?;
        let asset = serde_toml::from_str::<A>(from_utf8(&bytes)?)?;
        Ok(asset)
    }

    fn extensions(&self) -> &[&str] {
        &self.extensions
    }
}
```

It is Volume 1's RON loader with the type made generic and the check removed. The
other formats differ only in the parser they call and in their error enum
(`YamlAssetError`, `RonAssetError`, `JsonAssetError`, ...). One detail hides in
`build`: `init_asset` is not idempotent, so registering one type for four formats
creates its `Assets<LineFile>` four times, keeps the last, and adds its bookkeeping
systems four times. That costs a little on every frame, and nothing worse.

What a generic loader gives up follows from its signature:

- **No settings.** `Settings` is `()`: nothing to configure in a `.meta` file or with
  `load_builder().with_settings(..)`. The few options are per plugin: the RON plugin
  enables RON's `IMPLICIT_SOME` extension (an `Option` field without `Some(...)`), and
  `with_options` replaces that with options of your own; the CSV plugin takes a
  delimiter.
- **No sub-assets.** The loader never touches its `LoadContext`, so a file is one
  asset. Per-station series, as in Volume 1's CSV loader, need a loader of your own.
- **No errors or checks of your own.** A failure is the parser's message inside the
  crate's enum. That is the RON loader's `ensure!`, gone.

In return, every format except CSV also has an asset saver (`TomlAssetSaver` and so
on, since version 0.16), for `save_using_saver` (Volume 1, Chapter 16).

### CSV: a table of rows

CSV is the odd one out, because a CSV file is not one value but a list of rows. The
plugin is generic over the *row* type, and the asset it produces is a `LoadedCsv<A>`,
a struct with one public field, `rows: Vec<A>`. The twin's tag map is such a table:

```rust
/// One row of a tag map: a signal of a station and its external address.
/// `CsvAssetPlugin` requires the row type to be an `Asset`, although only
/// the whole file, a `LoadedCsv<TagRow>`, is ever stored as one.
#[derive(Asset, TypePath, Deserialize, Debug, Clone, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct TagRow {
    /// The signal's name, unique in the plant: `mill.spindle_temp`.
    pub tag: String,
    /// The station the sensor or actuator belongs to.
    pub station: String,
    pub kind: SignalKind,
    /// Engineering unit of the value: `degC`, `rpm`, `bool`.
    pub unit: String,
    /// Where a device publishes or expects the value (Chapters 6 and 13).
    pub address: String,
}

#[derive(Reflect, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[serde(rename_all = "lowercase")]
pub enum SignalKind {
    /// Reports a value: a temperature, a light barrier, a speed.
    Sensor,
    /// Accepts a command: a motor, a heater, a gate.
    Actuator,
}
```

The header row of the file names the fields, and serde maps each column to the field
of the same name, `kind` to an enum through its lowercase variant names:

```text
tag,station,kind,unit,address
saw.part_present,Saw,sensor,bool,di:0
saw.blade_motor,Saw,actuator,bool,coil:0
mill.spindle_temp,Mill,sensor,degC,ir:100
mill.spindle_speed,Mill,sensor,rpm,ir:101
mill.coolant_pump,Mill,actuator,bool,coil:1
drill.part_present,Drill,sensor,bool,di:1
wash.tank_temp,Wash,sensor,degC,ir:102
wash.heater,Wash,actuator,bool,coil:2
inspect.reject_gate,Inspect,actuator,bool,coil:3
```

The bound on the row type is a quirk of the crate: `CsvAssetPlugin<A>` requires
`A: Asset`, although only `LoadedCsv<TagRow>` is ever stored, so `TagRow` derives
`Asset` too. `with_delimiter(b';')` reads the semicolon-separated files that
spreadsheets write where the comma is the decimal separator, although a number written
with a decimal comma, such as `0,5`, still does not parse as a float. A misspelled kind
fails the whole file, with the row and line in the message of the `csv` crate (this is
the message that the chapter's tests expect; they parse the files with the same `toml`
and `csv` crates that the loaders use):

```text
CSV deserialize error: record 1 (line: 2, byte: 30): unknown variant `sensr`, expected `sensor` or `actuator`
```

The twin's three file types are registered together by a small plugin in the
chapter's library, the one the second program uses:

```rust
/// The twin's file formats: TOML for the line and its layout, CSV for the
/// tag map. The double extensions keep the two TOML types apart.
pub struct PlantFilesPlugin;

impl Plugin for PlantFilesPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((
            TomlAssetPlugin::<LineFile>::new(&["line.toml"]),
            TomlAssetPlugin::<LayoutFile>::new(&["layout.toml"]),
            CsvAssetPlugin::<TagRow>::new(&["tags.csv"]),
        ));
    }
}
```

## Choosing a format for people

A configuration format is a user interface. RON was a good choice for Volume 1 because
it maps one to one onto Rust types, enums included. But the people who maintain a
plant's configuration rarely know Rust, and the tools around them (diffs in version
control, checks in continuous integration, exports from spreadsheets, deployment
scripts written in Python) speak other formats.

| Format | Good for | Watch out for |
|---|---|---|
| TOML | settings with comments, shallow nesting | long lists of tables; key order |
| YAML | deeply nested configuration with comments | indentation; values that change type |
| RON | Rust-shaped data, enums with fields | unfamiliar outside Rust |
| JSON | exchange with other programs | no comments; noisy to edit by hand |
| CSV | tables: tag lists, parameter sets | no nesting; types only as serde infers them |

The mill of the TOML file above looks like this in the three other formats. In YAML,
as an item of the `stations` list:

```yaml
- name: Mill
  mean_cycle_s: 55.0
  cycle_cv: 0.20
  mtbf_h: 1.5
  mttr_min: 10.0
  scrap_rate: 0.01
```

In RON, a struct in parentheses, without its type name, which RON allows:

```ron
(name: "Mill", mean_cycle_s: 55.0, cycle_cv: 0.20, mtbf_h: 1.5,
 mttr_min: 10.0, scrap_rate: 0.01),
```

And in JSON, where comments do not exist, so nothing in the file can say that times
are in seconds:

```json
{ "name": "Mill", "mean_cycle_s": 55.0, "cycle_cv": 0.20, "mtbf_h": 1.5,
  "mttr_min": 10.0, "scrap_rate": 0.01 },
```

The first program loads the line in all four formats, compares the four values, and
then loads the same typo in each format: Mill's `scrap_rate` with two letters swapped,
`scarp_rate`. Each failure is recorded with the loader's own message, unwrapped from
Bevy's `AssetLoadError` as in Volume 1, Chapter 16:

```rust
fn record_failures(
    mut events: MessageReader<AssetLoadFailedEvent<LineFile>>,
    mut failures: ResMut<Failures>,
) {
    for event in events.read() {
        // The loader's own error is inside Bevy's; its message is the
        // parser's, without Bevy's "Failed to load asset ..." around it.
        let message = match &event.error {
            AssetLoadError::AssetLoaderError(error) => error.error().to_string(),
            other => other.to_string(),
        };
        failures.0.insert(event.path.to_string(), message);
    }
}
```

```sh
cargo run -p ch01-data-formats --example ch01_line_formats
```

```text
file                       stations conveyors  bottleneck
formats/line1.line.toml           5         4  Mill (55 s): at most 65.5 parts/h
formats/line1.line.yaml           5         4  Mill (55 s): at most 65.5 parts/h
formats/line1.line.ron            5         4  Mill (55 s): at most 65.5 parts/h
formats/line1.line.json           5         4  Mill (55 s): at most 65.5 parts/h
the four files describe the same line: true

broken/typo.line.toml:
  Could not parse TOML: TOML parse error at line 30, column 1
     |
  30 | scarp_rate = 0.01
     | ^^^^^^^^^^
  unknown field `scarp_rate`, expected one of `name`, `mean_cycle_s`, `cycle_cv`, `mtbf_h`, `mttr_min`, `scrap_rate`

broken/typo.line.yaml:
  Could not parse/serialize YAML: stations[1]: unknown field `scarp_rate`, expected one of `name`, `mean_cycle_s`, `cycle_cv`, `mtbf_h`, `mttr_min`, `scrap_rate` at line 19 column 5

broken/typo.line.ron:
  Could not parse RON: 11:26-11:36: Unexpected field named `scarp_rate` in `StationFile`, expected one of `name`, `mean_cycle_s`, `cycle_cv`, `mtbf_h`, `mttr_min`, or `scrap_rate` instead

broken/typo.line.json:
  Could not parse/serialize JSON: unknown field `scarp_rate`, expected one of `name`, `mean_cycle_s`, `cycle_cv`, `mtbf_h`, `mttr_min`, `scrap_rate` at line 9 column 36
...
```

The first block is the point of the program: four files, four parsers, one value,
equal field by field down to the last float (`LineFile` derives `PartialEq`). The
format is a question of who edits the file, not of what the program receives.

The error messages are where the formats differ. All four name the unknown key and
list the allowed ones, which is `deny_unknown_fields` at work, and all four give a
position: TOML a line and column, with the line itself and the key underlined; YAML a
line and column and the *path* in the document, `stations[1]`, "the second station";
RON a span and the Rust type; JSON a line and column. All of it survives into
`AssetLoadFailedEvent`, so an application can show it as it is. What none of them can
say is "the mill": a message locates the mistake in the text, not in the plant.

### YAML in Rust today

YAML is the configuration format of many teams, so it deserves a straight answer.

> [!WARNING]
> `bevy_common_assets` 0.18 reads YAML with `serde_yaml` 0.9, and `serde_yaml` is no
> longer maintained. Its author archived the repository in March 2024 and published a
> last release whose version says so: `0.9.34+deprecated`. Its parser is
> `unsafe-libyaml`, a machine translation of the C library libyaml into unsafe Rust,
> which RustSec flagged as unmaintained on 12 October 2026 (advisory
> RUSTSEC-2024-0449). Tools that check dependencies against the RustSec database, such
> as `cargo audit`, now warn about every project whose `Cargo.lock` includes it.

The crate still works, as the program above shows, and crates.io counted about 96
million downloads of `serde_yaml` in the 90 days before this edition. But its bugs will
not be fixed, and no successor has taken its place. `serde_yml`, an early fork, was
declared unsound and unmaintained in 2025 (RUSTSEC-2025-0068). `serde_yaml_ng` and
`serde_norway` keep `serde_yaml`'s API, but have published nothing since 2024 and still
build on `unsafe-libyaml` or a fork of it. The active work is in parsers written in
safe Rust: the advisory points to `saphyr` and its serde front end `serde-saphyr`,
which released version 2.0 on 13 October 2026. Exercise 2 builds a YAML loader on it;
the section "Inside a generic loader" shows how little code that takes.

YAML's format problems are older than its Rust crates. Its structure is in the
indentation, so a line indented one level too few silently moves a key to another
object. And an unquoted value gets its type from how it looks. Typed deserialization
protects you from most of that: with `serde_yaml` 0.9, a `String` field receives
`Off`, `40001` and `1.10` as written. But two tools can read one file differently.
YAML 1.1 read `yes`, `no`, `on` and `off` as booleans; YAML 1.2, which `serde_yaml` 0.9
follows, reads them as strings. Python's PyYAML (6.0.3, tested for this chapter) follows
1.1 and reads `enabled: yes` as `True`, `country: NO` as `False` and `version: 1.10` as
the number 1.1, while `serde_yaml` rejects `enabled: yes` for a `bool` field ("invalid
type: string "yes", expected a boolean"). A file that a Python deployment script and
the Rust application both read had better not depend on that.

### Why the twin uses TOML

The twin's line and layout are TOML files (decision 26 in the plan of this series).
TOML makes every type visible: strings are quoted, numbers are not, booleans are
`true` and `false`, and a value that does not fit is an error, not a reinterpretation.
It has comments, so the file can say that cycle times are in seconds and why washing
has no scrap rate, and indentation means nothing. It is the format of `Cargo.toml` and
of Python's `pyproject.toml`, so Rust developers know it and Python's standard library
reads it (`tomllib`).

Its weak side is nesting. Every element of a list of tables repeats `[[stations]]`,
which is why the conveyors are one-line *inline tables* instead. Keys belong to the
last table header above them, which is why the conveyors come before the first
station: placed after it, they would belong to the last station, and
`deny_unknown_fields` would reject the file. And TOML has versions. The `toml` crate
(1.1) implements TOML 1.1, which allows line breaks inside an inline table; Python
3.13's `tomllib` implements TOML 1.0 and rejects such a table ("Invalid initial
character for a key part"). Files that other tools read should stay within TOML 1.0,
as the chapter's files do.

### CSV for the tag map

The tag map is not a tree but a table: one row per signal, the same columns in every
row. Such tables usually live in a spreadsheet kept by a controls engineer, next to the
PLC program, and CSV is what every spreadsheet writes. The columns are `tag`,
`station`, `kind`, `unit` and `address`. Chapter 6 builds the signal model on them and
adds columns for scaling, timing and limits, and Chapter 13 explains the addresses:
`di`, `ir`, `coil` and `hr` are Modbus's four data
tables (discrete inputs, input registers, coils, holding registers). This chapter only
checks that every tag belongs to a station and that no two tags share an address.

## Parsed is not valid

Serde checks shape, not meaning. The last file the first program loads,
`broken/dangling.line.toml`, parses without complaint, and describes a line that
cannot exist: its third conveyor runs from Drill to a station called Wash2, and its
drill takes minus five minutes to repair.

Volume 1's RON loader would have caught such mistakes; the generic loader cannot. But
the loader was never the best place for them, because some checks need more than one
file: whether the layout places every station, or whether every tag belongs to a
station, can only be decided once both files are loaded, and a loader sees one file at
a time. So the checks become a second stage, in the application:

![Two stages: generic loaders turn files into assets that hold the files as written; the checks turn them into the configuration the line runs with, and a change is either patched in or rebuilds the line.](../images/ch01-two-stages.svg)

The assets hold the files as written: `LineFile`, `LayoutFile` and
`LoadedCsv<TagRow>`. A check turns them into a configuration that has passed every
test, and the rest of the application reads only that. For the line alone:

```rust
/// A line that passed every check. Unlike the file, it is ordered: the
/// stations in process order, and `conveyors[i]` runs from `stations[i]` to
/// `stations[i + 1]`.
#[derive(Debug, Clone, PartialEq)]
pub struct LineConfig {
    pub name: String,
    pub seed: u64,
    pub initial_parts_per_conveyor: usize,
    pub stations: Vec<StationFile>,
    pub conveyors: Vec<ConveyorFile>,
}

impl LineConfig {
    pub fn check(file: &LineFile) -> Result<Self, Problems> {
        let mut problems = Problems::default();
        if file.stations.is_empty() {
            problems.push("a line needs at least one station");
        }
        let mut names = HashSet::new();
        for station in &file.stations {
            if !names.insert(station.name.as_str()) {
                problems.push(format!("station `{}` is defined twice", station.name));
            }
            check_station(station, &mut problems);
        }
        for (index, conveyor) in file.conveyors.iter().enumerate() {
            let at = format!(
                "conveyor {} ({} -> {})",
                index + 1,
                conveyor.from,
                conveyor.to
            );
            for end in [&conveyor.from, &conveyor.to] {
                if !names.contains(end.as_str()) {
                    problems.push(format!("{at}: unknown station `{end}`"));
                }
            }
            if conveyor.capacity == 0 {
                problems.push(format!("{at}: capacity must be at least 1"));
            }
            if !is_positive(conveyor.transit_s) {
                problems.push(format!("{at}: transit_s must be positive"));
            }
        }
        // Only look for one line through stations that all exist.
        let order = if problems.0.is_empty() {
            process_order(file, &mut problems)
        } else {
            Vec::new()
        };
        problems.into_result(|| Self {
            name: file.name.clone(),
            seed: file.seed,
            initial_parts_per_conveyor: file.initial_parts_per_conveyor,
            stations: order
                .iter()
                .map(|&(s, _)| file.stations[s].clone())
                .collect(),
            conveyors: order
                .iter()
                .filter_map(|&(_, c)| c.map(|c| file.conveyors[c].clone()))
                .collect(),
        })
    }
}
```

The checked `LineConfig` is not a copy of the file. It is *ordered*: the stations come
in process order, found by following the conveyors from the one station that has no
incoming conveyor, whatever the order in the file. Its consumers never have to search
for a station by name or wonder whether a conveyor leads anywhere. The function that
finds that order (`process_order` in `src/plant.rs`) also reports a station with two
outgoing or two incoming conveyors, a line with no start or several, and stations that
the conveyors do not reach.

Two rules shape the code. First, **report every problem, not only the first**: the
person reading the message fixes the file, and a list of five problems costs one round
trip instead of five. Only the search for the process order waits until everything
else is right, because on a broken file its result would be noise. Second,
**name the element**, as the file names it: "conveyor 3 (Drill -> Wash2)", not "index
2". The first program prints:

```text
broken/dangling.line.toml parses, but:
  station `Drill`: mttr_min must be positive, found -5
  conveyor 3 (Drill -> Wash2): unknown station `Wash2`
```

One check deserves a closer look. TOML has a literal for "not a number":
`mttr_min = nan` parses into an `f32` NaN, which fails every comparison. A check
written as `value <= 0.0` would let it through; `src/plant.rs` writes "must be
positive" as `!is_positive(value)`, with `is_positive` testing `value > 0.0`, which
NaN fails.

The whole plant is checked by `PlantConfig::check`, which runs the line's checks and
then the checks across files:

```rust
/// A plant whose three files passed their own checks and agree with each
/// other. This, not the files, is what the rest of the application reads.
#[derive(Debug, Clone, PartialEq)]
pub struct PlantConfig {
    pub line: LineConfig,
    pub station_size_m: Vec3,
    /// The floor position of `line.stations[i]`, in meters.
    pub positions: Vec<FloorPosition>,
    pub tags: Vec<TagRow>,
}

impl PlantConfig {
    pub fn check(
        line: &LineFile,
        layout: &LayoutFile,
        tags: &[TagRow],
    ) -> Result<Self, Problems> {
        let mut problems = Problems::default();
        let line = LineConfig::check(line).unwrap_or_else(|errors| {
            problems.absorb("line", errors);
            LineConfig::check_names_only(line)
        });
        problems.absorb("layout", check_layout(&line, layout));
        problems.absorb("tags", check_tags(&line, tags));
        problems.into_result(|| Self {
            positions: line
                .stations
                .iter()
                .map(|station| layout.stations[&station.name])
                .collect(),
            station_size_m: Vec3::from_array(layout.station_size_m),
            tags: tags.to_vec(),
            line,
        })
    }
}
```

If the line has problems, its station names are still used to check the other two
files, so that one round trip reports the problems of all three. The checks across
files:

```rust
fn check_layout(line: &LineConfig, layout: &LayoutFile) -> Problems {
    let mut problems = Problems::default();
    let [width, height, depth] = layout.station_size_m;
    if ![width, height, depth].into_iter().all(is_positive) {
        problems.push("station_size_m must be positive in all three directions");
    }
    for station in &line.stations {
        if !layout.stations.contains_key(&station.name) {
            problems.push(format!("station `{}` has no position", station.name));
        }
    }
    let names: HashSet<&str> = line.stations.iter().map(|s| s.name.as_str()).collect();
    let mut placed: Vec<(&String, FloorPosition)> = Vec::new();
    for (name, position) in &layout.stations {
        if !names.contains(name.as_str()) {
            problems.push(format!("position for unknown station `{name}`"));
        }
        // Two boxes of the same size overlap if they are closer than one
        // size in both directions.
        for (other, at) in &placed {
            let (dx, dz) = (position.x - at.x, position.z - at.z);
            if dx.abs() < width && dz.abs() < depth {
                problems.push(format!("stations `{other}` and `{name}` overlap"));
            }
        }
        placed.push((name, *position));
    }
    problems
}

fn check_tags(line: &LineConfig, tags: &[TagRow]) -> Problems {
    let mut problems = Problems::default();
    let stations: HashSet<&str> =
        line.stations.iter().map(|s| s.name.as_str()).collect();
    let mut tag_rows: HashMap<&str, usize> = HashMap::new();
    let mut addresses: HashMap<&str, &str> = HashMap::new();
    for (row, tag) in tags.iter().enumerate() {
        // Line 1 of the file is the header, so row 0 is on line 2.
        let at = format!("line {} (`{}`)", row + 2, tag.tag);
        if let Some(first) = tag_rows.insert(&tag.tag, row) {
            problems.push(format!("{at}: tag already defined on line {}", first + 2));
        }
        if !stations.contains(tag.station.as_str()) {
            problems.push(format!("{at}: unknown station `{}`", tag.station));
        }
        if let Some(owner) = addresses.insert(&tag.address, &tag.tag) {
            problems.push(format!(
                "{at}: address `{}` is already used by `{owner}`",
                tag.address
            ));
        }
    }
    problems
}
```

`check_tags` counts lines as a spreadsheet user sees them, the header as line 1. The
tests in `tests/plant.rs` exercise the main checks on modified copies of the plant's
files.

## Loading flows

Volume 1 suggested waiting for assets with a run condition that polls
`is_loaded_with_dependencies` (Volume 1, Chapter 16), and modeled an application's
modes with states (Volume 1, Chapter 10). Together they make the loading flow that
every tool needs: a state in which nothing runs yet, handles to wait for, a transition
when all of them have arrived, and another when one fails. Written in every
application, it is the same few dozen lines with different bugs. The second program,
`examples/ch01_loading_flow/main.rs`, builds it with `bevy_asset_loader` 0.28.

### The application's state

```rust
/// What the application is doing about its configuration. This belongs to
/// the process: it is never saved, and never shared with other processes.
#[derive(States, Default, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AppState {
    #[default]
    Loading,
    Ready,
    Failed,
}
```

Three modes, with setup and teardown on the transitions: what Volume 1, Chapter 10
recommends states for. The doc comment records a decision that matters for the twin
(decision 31 in the plan of this series): the application state is about *this
process* getting ready. It is not saved with a scenario (Chapter 3), and a second
process watching the same twin loads its own files. Whether the simulation runs or is
paused is a question about the twin, not the process, and the twin keeps it elsewhere
(the section "The twin, version 2").

### A collection of files

The files that `Loading` waits for are declared as a struct of handles:

```rust
/// The files of one plant. The keys are resolved through a `.assets.ron`
/// file, so the same program can load another plant.
#[derive(AssetCollection, Resource)]
pub struct PlantFiles {
    #[asset(key = "line")]
    pub line: Handle<LineFile>,
    #[asset(key = "layout")]
    pub layout: Handle<LayoutFile>,
    #[asset(key = "tags")]
    pub tags: Handle<LoadedCsv<TagRow>>,
}
```

`#[derive(AssetCollection)]` generates the code that starts the loads and builds the
struct once they are done, and the finished struct is inserted as a resource. Each
field names its asset in an `#[asset(...)]` attribute. The simplest is a path,
`#[asset(path = "plant/line1.line.toml")]`; this collection uses *keys*,
`#[asset(key = "line")]`, which a separate file resolves to paths, so that one program
can load different plants. Several files go into one field with `paths("a.csv",
"b.csv")` or a folder path, combined with `collection` (a `Vec<UntypedHandle>`),
`collection(typed)` (a `Vec<Handle<T>>`) or `collection(typed, mapped)` (a map by file
name). A key marked `optional` fills an `Option<Handle<T>>`, and a field without
attributes is built with `FromWorld`.

### The loading state

```rust
impl Plugin for LoadingFlowPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(PlantFilesPlugin)
            .init_state::<AppState>()
            .add_loading_state(
                LoadingState::new(AppState::Loading)
                    // A file that cannot be read or parsed ends here.
                    .on_failure_continue_to_state(AppState::Failed)
                    // Where the keys of `PlantFiles` point to.
                    .with_dynamic_assets_file::<StandardDynamicAssetCollection>(
                        &self.plant_file,
                    )
                    .load_collection::<PlantFiles>(),
            )
            // No `continue_to_state`: `iyes_progress` moves on to `Ready` once
            // every tracked task is done, the loading state's and our own.
            .add_plugins(
                ProgressPlugin::<AppState>::new()
                    .with_state_transition(AppState::Loading, AppState::Ready),
            )
            .add_systems(
                Update,
                (
                    check_plant.track_progress_and_stop::<AppState>(),
                    print_progress,
                )
                    .chain()
                    .after(LoadingStateSystems(AppState::Loading))
                    .run_if(in_state(AppState::Loading)),
            )
            .init_resource::<LoadErrors>()
            .add_systems(
                Update,
                collect_load_errors.run_if(in_state(AppState::Loading)),
            )
            .add_systems(OnEnter(AppState::Failed), report_failure);
    }
}
```

`add_loading_state` takes a `LoadingState` for the state in which loading happens,
configured with a builder:

- `load_collection::<PlantFiles>()` adds a collection. Each collection is inserted as
  soon as all its files are loaded, and the state is done when all of them are.
- `on_failure_continue_to_state(AppState::Failed)` is the failure path. Without it, a
  missing or broken file leaves the application in `Loading` forever, silently.
- `continue_to_state(AppState::Ready)` would be the success path. This program leaves
  it out on purpose, because loading is not finished when the files have arrived; the
  next section explains.
- `with_dynamic_assets_file::<StandardDynamicAssetCollection>(path)` names the file
  that resolves the keys (crate feature `standard_dynamic_assets`).

The loading state's type must be one you can set (`FreelyMutableState`): an ordinary
state or a sub-state, not a computed state.

The dynamic asset file is RON, and maps each key to a path:

```ron
// The files that make up line 1. The keys are the ones the application's
// asset collection asks for; the paths are relative to the asset folder.
({
    "line": File(path: "plant/line1.line.toml"),
    "layout": File(path: "plant/line1.layout.toml"),
    "tags": File(path: "plant/line1.tags.csv"),
})
```

`File(path: ...)` is one variant of `StandardDynamicAsset`; `Files(paths: [...])` and
`Folder(path: ...)` are others, plus images and materials with the crate features `2d`
or `3d`. The program takes the name of this file from its command line: `--plant
line1-mill2` loads `plants/line1-mill2.assets.ron`, a line with milling split over two
stations, with its own line and layout files and the same tag map. One binary, another
plant, no code change. Keys can also come from code: the builder method
`add_standard_dynamic_assets` takes a map from keys to `StandardDynamicAsset` values,
and the command `RegisterStandardDynamicAsset { key, asset }` registers one at run
time. `bevy_asset_loader` reads `.assets.ron` files, by the way, with
`bevy_common_assets`' `RonAssetPlugin`.

### Progress, and the last loading task

The files arriving is not the end of loading. They still have to pass the checks, and
if they fail, the application belongs in `Failed`, not `Ready`. `bevy_asset_loader`
cannot express that: its only hook at the end is `finally_init_resource::<R>()`, which
creates a resource with `R`'s `FromWorld` once every collection is in, and `FromWorld`
cannot fail.

`iyes_progress` 0.18 can. Its `ProgressPlugin::<AppState>` keeps a `ProgressTracker` to
which systems report how much of their work is done, and with
`with_state_transition(AppState::Loading, AppState::Ready)` it moves on once every
reported piece of work is complete (it checks in `Last`, every frame). With the crate
feature `progress_tracking`, `bevy_asset_loader` reports to that tracker: one entry for
the loading state, done when it finishes, and one per collection, counting its loaded
files. The program adds one more task, the check:

```rust
/// The last loading task: the files are in, but do they make sense
/// together? Its progress is done once the plant has passed every check.
fn check_plant(
    files: Option<Res<PlantFiles>>,
    assets: PlantAssets,
    mut errors: ResMut<LoadErrors>,
    mut next: ResMut<NextState<AppState>>,
    mut commands: Commands,
) -> Progress {
    // `bevy_asset_loader` inserts the collection once all its files are in.
    let Some(files) = files else {
        return false.into();
    };
    match assets.check(&files) {
        Ok(plant) => {
            commands.insert_resource(CurrentPlant(plant));
            true.into()
        }
        Err(problems) => {
            errors.0.extend(problems.0);
            next.set(AppState::Failed);
            false.into()
        }
    }
}
```

A system that returns `Progress` becomes a tracked task with `.track_progress::<S>()`;
the `_and_stop` variant also stops running it once it reported "done", so the check
does not run again while the loading state finishes. `true.into()` and `false.into()`
are progress values of one unit. When the check fails, the system requests `Failed`
itself and stays "not done", so the tracker never moves to `Ready`. (`PlantAssets` is
a small `SystemParam`, defined in the same file, that bundles the three `Assets`
storages with a `check` method.)

The check runs from the first frame, returning "not done" while the collection is
missing, on purpose: the tracker is complete when every entry it knows is complete,
and a task that has not reported yet is not known. A task that began reporting only
once the files were in could let the transition happen before it existed.

### When loading fails

`bevy_asset_loader` switches to `Failed`, but does not say why. Bevy does: every failed
load writes an `UntypedAssetLoadFailedEvent` with the path and the error, which the
program collects while it is loading:

```rust
/// `bevy_asset_loader` only says *that* a file failed; Bevy's failure
/// messages say which one and why.
fn collect_load_errors(
    mut failures: MessageReader<UntypedAssetLoadFailedEvent>,
    mut errors: ResMut<LoadErrors>,
) {
    for failure in failures.read() {
        let reason = match &failure.error {
            // The full message would print the absolute path on this machine.
            AssetLoadError::AssetReaderError(AssetReaderError::NotFound(_)) => {
                "file not found".to_string()
            }
            other => other.to_string(),
        };
        let error = format!("{}: {reason}", failure.path);
        // A missing file fails both its own load and the loads that wait
        // for it, so the same message can arrive more than once.
        if !errors.0.contains(&error) {
            errors.0.push(error);
        }
    }
}

fn report_failure(errors: Res<LoadErrors>, mut exit: MessageWriter<AppExit>) {
    println!("failed: the plant cannot be loaded");
    for error in &errors.0 {
        println!("  {error}");
    }
    exit.write(AppExit::error());
}
```

The plant `line1-typo` has a typo in a path of its `.assets.ron` file, `line_1.tags.csv`
instead of `line1.tags.csv`:

```sh
cargo run -p ch01-data-formats --example ch01_loading_flow -- --plant line1-typo
```

```text
loading: 0 of 2 done
loading: 0 of 5 done
loading: 2 of 5 done
failed: the plant cannot be loaded
  plant/line_1.tags.csv: file not found
```

The progress lines tell the story: two entries known at first (the loading state and
the check), five once the collection's three files are counted, two files in, then the
failure. The program exits with status 1. A plant whose files load but disagree fails
through `check_plant` instead, and lists every problem of every file.

One failure does not take either path. If the `.assets.ron` file itself is missing,
because the plant's name is misspelled, no key is ever defined, and the code that
`bevy_asset_loader` 0.28.1 derives panics when it asks for the first one: `--plant
nothing` stops the program with "Failed to get asset for key 'line'". Keys marked
`optional`, on fields of type `Option<Handle<T>>`, avoid the panic: the collection is
built with `None` in those fields, the failed `.assets.ron` load leads to `Failed`, and
the check can say which file is missing. The twin does that (the section "The twin,
version 2").

### Plugins that bring their own files

In an application made of plugins, each plugin should bring its own files: a signal
layer, say, should be able to add its tag map without the core listing it.
`configure_loading_state` adds collections to a loading state that another plugin
created:

```rust
// In the signal layer's plugin, not in the core:
app.configure_loading_state(
    LoadingStateConfig::new(AppState::Loading).load_collection::<SignalFiles>(),
);
```

The plugin that calls it must come after the one that calls `add_loading_state`, or
it panics with a message that says so. For tests and small tools,
`app.init_collection::<C>()` starts the loads and inserts the collection at once,
without a loading state and without waiting. That suits a collection of paths: one with
keys, such as `PlantFiles`, panics, because no `.assets.ron` file has registered them
(register them first with `DynamicAssets::register_asset`).

> [!NOTE]
> **Changed in `bevy_asset_loader` 0.28:** the system set `LoadingStateSet` is now
> `LoadingStateSystems`, following Bevy's own naming of system sets. Older code and
> tutorials also call `init_resource::<R>()` on a loading state; the method was
> renamed `finally_init_resource` to set it apart from Bevy's `init_resource`, and the
> old name is deprecated.

## Under the hood

A loading state is built from the pieces of Volume 1, and knowing them explains its
behavior:

![The loading flow: the keys are read first, then the collection's files; once all are in, the collection is inserted and the check runs as a tracked task. Ready follows when every task is done; a failed file or a failed check leads to Failed.](../images/ch01-loading-flow.svg)

`add_loading_state` adds a resource that holds, per loading state, the next and the
failure state, a "failed" flag and the collections still loading. It adds an internal
state machine with the phases `Initialize`, `LoadingDynamicAssetCollections`,
`LoadingAssets`, `Finalize` and `Done`, which is not a registered Bevy state: its
`State` and `NextState` are plain resources, advanced by one system of the crate in the
`StateTransition` schedule. And it adds a schedule with the checking systems, which an
exclusive system runs every frame in `Update`, in the set
`LoadingStateSystems(AppState::Loading)`, while in that state; `check_plant` is ordered
after that set.

Frame by frame: entering `Loading` runs the crate's reset system in
`OnEnter(AppState::Loading)` (set `ResetLoadingStateSystems`), so re-entering the state
starts over, `.assets.ron` files included. The next phase loads the dynamic asset files
and registers their keys in the `DynamicAssets` resource. Then the collections start
their loads, and every frame after that the crate asks the asset server, for each
handle, whether it `is_loaded_with_dependencies` and whether its recursive dependency
load state has failed. A complete collection is built and inserted as a resource; a
failed one raises the flag, and the failure state is requested. When no collection is
left, `Finalize` runs the `finally_init_resource` systems and requests
`continue_to_state`, or parks in `Done`.

One detail of the generated code can trip you up. The collection's loads are
*untyped*: for a `path` field, the derive calls
`asset_server.load_builder().load_untyped(path)`, and a `File` dynamic asset does the
same; typed
handles come only when the struct is built. An untyped load has nothing but the
extension to choose a loader by, and when several loaders claim it, the one registered
last wins. Register the line and the layout both for plain `toml`, and the collection
fails like this (from an experiment made while writing this chapter):

```text
Failed to load asset 'plant/line1.line.toml' with asset loader 'bevy_common_assets::toml::TomlAssetLoader<ch01_data_formats::files::LayoutFile>': Could not parse TOML: TOML parse error at line 9, column 1
...
unknown field `conveyors`, expected `station_size_m` or `stations`
```

The line file was parsed as a layout. Without `deny_unknown_fields`, a file whose
fields happened to fit would even have loaded as the wrong type, and building the
collection would then panic on its typed handle. Distinct double
extensions make the choice unambiguous for typed and untyped loads alike.

Two more properties follow. The collection holds strong handles, so its assets stay
loaded while the resource exists. And the crate's work ends with the loading state:
when a file is reloaded later, its value is replaced under the same handle, the
collection stays valid, and an `AssetEvent::Modified` is all that happens. Following
the change is your code. Headless, all of this needs `MinimalPlugins`, `AssetPlugin`
(Volume 1, Chapter 16) and `StatesPlugin` (Volume 1, Chapter 10).

## A configuration that changes at run time

Volume 1's twin spawns its line once, at `Startup`. With hot reloading, the file can
change, but the entities do not. Version 2 follows the file (refactoring 6 in the plan
of this series), and one rule decides how: **a value that is read again and again can
be patched; a value read only when the line is built needs a rebuild.** A cycle time,
a failure rate or a belt's capacity is read on every step, a station's position on
every frame of the view, so a new value takes effect in place and the run continues.
The list of stations, the route of the conveyors, the seed of the random streams and
the parts placed on the belts at the start are read once, when the line is spawned.
Changing them means building the line again and starting a new run, because the
measurements of the old run describe a plant that no longer exists.

To tell the two apart, and to match old entities to new ones, every element is
identified by the name it has in the files, never by its `Entity`:

```rust
/// How a new configuration differs from the one the line runs with.
#[derive(Debug, Clone, PartialEq)]
pub enum Change {
    /// Values the simulation reads every step: apply them to the running
    /// line, and the run continues.
    Parameters(Vec<String>),
    /// What the line is made of, or values read only when it is built: the
    /// line must be built again, and a new run starts.
    Structure(Vec<String>),
}

/// Compares two valid configurations element by element, matching
/// elements by the names they have in the files.
pub fn compare(old: &PlantConfig, new: &PlantConfig) -> Option<Change> {
    let names = |config: &PlantConfig| -> Vec<String> {
        config
            .line
            .stations
            .iter()
            .map(|s| s.name.clone())
            .collect()
    };
    let belts = |config: &PlantConfig| -> Vec<String> {
        let belt = |c: &ConveyorFile| format!("{} -> {}", c.from, c.to);
        config.line.conveyors.iter().map(belt).collect()
    };
    let mut structure = Vec::new();
    list_differences("station", &names(old), &names(new), &mut structure);
    list_differences("conveyor", &belts(old), &belts(new), &mut structure);
    if old.line.seed != new.line.seed {
        structure.push(format!("seed {} -> {}", old.line.seed, new.line.seed));
    }
    if old.line.initial_parts_per_conveyor != new.line.initial_parts_per_conveyor {
        structure.push("initial_parts_per_conveyor changed".to_string());
    }
    if !structure.is_empty() {
        return Some(Change::Structure(structure));
    }
    // Same stations and conveyors in the same order: compare them pairwise.
    let mut parameters = Vec::new();
    for (a, b) in old.line.stations.iter().zip(&new.line.stations) {
        let fields = [
            ("mean_cycle_s", a.mean_cycle_s, b.mean_cycle_s),
            ("cycle_cv", a.cycle_cv, b.cycle_cv),
            ("mtbf_h", a.mtbf_h, b.mtbf_h),
            ("mttr_min", a.mttr_min, b.mttr_min),
            ("scrap_rate", a.scrap_rate, b.scrap_rate),
        ];
        for (key, before, after) in fields {
            if before != after {
                parameters.push(format!("{}.{key} {before} -> {after}", b.name));
            }
        }
    }
    for (a, b) in old.line.conveyors.iter().zip(&new.line.conveyors) {
        if (a.capacity, a.transit_s) != (b.capacity, b.transit_s) {
            parameters.push(format!(
                "conveyor {} -> {}: capacity or transit_s",
                b.from, b.to
            ));
        }
    }
    let stations = new.line.stations.iter();
    for ((a, b), station) in old.positions.iter().zip(&new.positions).zip(stations) {
        if a != b {
            parameters.push(format!(
                "{} moved to x = {}, z = {}",
                station.name, b.x, b.z
            ));
        }
    }
    if old.station_size_m != new.station_size_m {
        parameters.push("station_size_m changed".to_string());
    }
    if old.tags != new.tags {
        parameters.push(format!(
            "tag map: {} -> {} tags",
            old.tags.len(),
            new.tags.len()
        ));
    }
    (!parameters.is_empty()).then_some(Change::Parameters(parameters))
}
```

Structure first: if the stations, in process order, or the conveyors' routes differ,
nothing else matters. Otherwise the elements are compared pairwise, and every
difference is listed in words a person can check. The program builds the line from a
checked configuration, with stations and conveyors as children of a line entity:

```rust
/// Builds the line's entities from a checked configuration. Elements are
/// named as in the files: that name, never the `Entity`, is how a later
/// configuration finds them again.
fn spawn_line(commands: &mut Commands, plant: &PlantConfig, run: u32) {
    let line = commands
        .spawn((Name::new(plant.line.name.clone()), Line { run }))
        .id();
    let height = plant.station_size_m.y;
    for (station, at) in plant.line.stations.iter().zip(&plant.positions) {
        commands.spawn((
            Name::new(station.name.clone()),
            StationParams(station.clone()),
            Transform::from_xyz(at.x, height / 2.0, at.z),
            ChildOf(line),
        ));
    }
    for conveyor in &plant.line.conveyors {
        commands.spawn((
            Name::new(format!("{} -> {}", conveyor.from, conveyor.to)),
            ConveyorParams(conveyor.clone()),
            ChildOf(line),
        ));
    }
    println!(
        "run {run} starts: {} stations, {} conveyors",
        plant.line.stations.len(),
        plant.line.conveyors.len()
    );
}
```

A system in `Ready` follows the three files. When one of the plant's handles was
modified, it checks the whole plant again, with the files as they are now:

```rust
/// Re-checks the whole plant whenever one of its files was reloaded.
/// An invalid edit changes nothing: the line keeps its last valid
/// configuration until the files agree again.
#[allow(clippy::too_many_arguments)]
fn recheck_on_file_change(
    mut line_events: MessageReader<AssetEvent<LineFile>>,
    mut layout_events: MessageReader<AssetEvent<LayoutFile>>,
    mut tag_events: MessageReader<AssetEvent<LoadedCsv<TagRow>>>,
    files: Res<PlantFiles>,
    assets: PlantAssets,
    asset_server: Res<AssetServer>,
    current: Res<CurrentPlant>,
    mut changed: MessageWriter<PlantChanged>,
    mut handled: ResMut<HandledChanges>,
) {
    let mut modified = Vec::new();
    if line_events
        .read()
        .any(|event| event.is_modified(&files.line))
    {
        modified.push(files.line.id().untyped());
    }
    if layout_events
        .read()
        .any(|event| event.is_modified(&files.layout))
    {
        modified.push(files.layout.id().untyped());
    }
    if tag_events
        .read()
        .any(|event| event.is_modified(&files.tags))
    {
        modified.push(files.tags.id().untyped());
    }
    if modified.is_empty() {
        return;
    }
    let paths: Vec<String> = modified
        .iter()
        .filter_map(|&id| asset_server.get_path(id))
        .map(|path| path.to_string())
        .collect();
    print!("{} changed: ", paths.join(", "));
    handled.0 += 1;

    match assets.check(&files) {
        Err(problems) => {
            println!("rejected, the line runs on unchanged");
            print!("{problems}");
        }
        Ok(plant) => match compare(&current.0, &plant) {
            None => println!("nothing that the line uses"),
            Some(change) => {
                changed.write(PlantChanged { change, plant });
            }
        },
    }
}
```

Here the second stage pays off. A file that fails to parse never reaches this system:
its reload fails, and the asset keeps its last value (Volume 1, Chapter 16). A file
that parses but makes the plant invalid is caught by the check, reported, and changes
nothing. Either way, the line runs on with the last valid configuration, held in the
`CurrentPlant` resource. Only a valid configuration that differs from it is passed on,
as a `PlantChanged` message, to the system that applies it:

```rust
/// Patches the running line, or replaces it.
fn apply_plant_change(
    mut changes: MessageReader<PlantChanged>,
    mut current: ResMut<CurrentPlant>,
    line: Single<(Entity, &Line)>,
    mut stations: Query<(&Name, &mut StationParams, &mut Transform)>,
    mut conveyors: Query<&mut ConveyorParams>,
    mut commands: Commands,
) {
    let Some(PlantChanged { change, plant }) = changes.read().last() else {
        return;
    };
    let (line, &Line { run }) = *line;
    match change {
        Change::Parameters(details) => {
            println!("parameters, patched into run {run}");
            for detail in details {
                println!("  {detail}");
            }
            patch_line(plant, &mut stations, &mut conveyors);
        }
        Change::Structure(details) => {
            println!("structure, run {run} ends");
            for detail in details {
                println!("  {detail}");
            }
            // Children are despawned with their parent: one command removes
            // the whole line, and the new one appears at the same sync point.
            commands.entity(line).despawn();
            spawn_line(&mut commands, plant, run + 1);
        }
    }
    current.0 = plant.clone();
}

/// Writes the new values into the existing entities, found by name.
fn patch_line(
    plant: &PlantConfig,
    stations: &mut Query<(&Name, &mut StationParams, &mut Transform)>,
    conveyors: &mut Query<&mut ConveyorParams>,
) {
    let line = &plant.line;
    for (name, mut params, mut transform) in stations.iter_mut() {
        let Some(i) = line.stations.iter().position(|s| s.name == name.as_str()) else {
            continue;
        };
        // `set_if_neq` marks only the stations whose values really changed.
        params.set_if_neq(StationParams(line.stations[i].clone()));
        let at = plant.positions[i];
        let floor = Vec3::new(at.x, transform.translation.y, at.z);
        if transform.translation != floor {
            transform.translation = floor;
        }
    }
    for mut conveyor in conveyors.iter_mut() {
        let new = line
            .conveyors
            .iter()
            .find(|c| c.from == conveyor.0.from && c.to == conveyor.0.to);
        if let Some(new) = new {
            conveyor.set_if_neq(ConveyorParams(new.clone()));
        }
    }
}
```

A patch writes the new values into the existing entities, found by name, with
`set_if_neq` so that change detection (Volume 1, Chapter 5) marks only the stations
whose values changed. A rebuild despawns the line entity with its children and spawns
a new one with the next run number, both as commands applied at one sync point: no
system sees half a line, and one run never mixes two configurations. Values derived
from the line follow the entities through change detection, whatever changed them:

```rust
/// Derived data follows the entities through change detection, whether
/// they were just spawned or patched.
fn print_bottleneck(
    changed: Query<(), Changed<StationParams>>,
    stations: Query<&StationParams>,
) {
    if changed.is_empty() {
        return;
    }
    let slowest = stations
        .iter()
        .map(|station| &station.0)
        .max_by(|a, b| a.mean_cycle_s.total_cmp(&b.mean_cycle_s))
        .unwrap();
    println!(
        "  bottleneck {} ({} s): at most {:.1} parts/h",
        slowest.name,
        slowest.mean_cycle_s,
        3600.0 / slowest.mean_cycle_s
    );
}
```

One subtlety shows only with several files. A structural edit often spans two of
them: a new station needs a row in the line and a position in the layout. The files are
saved one after the other, and in between, the plant is invalid. The check treats that
like any invalid edit, and keeps the last valid configuration until the second file
arrives. Loading a saved scenario (Chapter 3) is a different matter: it brings a whole
line, state included, and replaces the running one as a new run.

## Putting it together: a plant that loads and changes

The program's `main` puts the pieces together:

```rust
fn main() -> AppExit {
    let plant = plant_from_args();
    // The operator edits copies of the files; the asset folder of this run
    // is a temporary copy of the crate's `assets` folder.
    let assets = operator::copy_assets_to_temp_folder();
    let exit = App::new()
        .add_plugins((
            MinimalPlugins
                .set(ScheduleRunnerPlugin::run_loop(Duration::from_millis(10))),
            AssetPlugin {
                file_path: assets.to_string_lossy().into_owned(),
                // Hot reloading needs the `file_watcher` feature (part of
                // the workspace's `dev` feature); this makes it explicit.
                watch_for_changes_override: Some(true),
                ..default()
            },
            StatesPlugin,
        ))
        .add_plugins((
            loading::LoadingFlowPlugin {
                plant_file: format!("plants/{plant}.assets.ron"),
            },
            line::LinePlugin,
        ))
        .add_plugins(operator::OperatorPlugin {
            // Only the default plant has a script; the others just load.
            script_folder: (plant == "line1").then(|| assets.clone()),
        })
        .run();
    std::fs::remove_dir_all(&assets).ok();
    exit
}
```

Its plugins live in three modules next to it: `loading.rs`
(states, collection, loading state), `line.rs` (the line and the change pipeline) and
`operator.rs`, a scripted operator, so that the example runs unattended, as Volume 1's
`ch16_hot_config` did. The operator edits copies: the program copies the crate's plant
files into a temporary folder and points `AssetPlugin::file_path` at it (an absolute
path replaces the default `assets` folder), canonicalized because file watchers report
canonical paths (Volume 1, Chapter 16). The script waits until each edit was handled,
and at least half a second after making it, because the watcher bundles events that
come close together:

```rust
#[derive(Resource)]
struct Script {
    /// The folder with the line, layout and tag map files.
    plant: PathBuf,
    step: Step,
    /// When the current step began, in seconds of real time.
    since: f32,
    /// The count of handled changes that the last edit waits for.
    awaited: u32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Step {
    LetItRun,
    FasterMill,
    SecondMillInLine,
    SecondMillInLayout,
    Done,
}

fn run_script(
    mut script: ResMut<Script>,
    handled: Res<HandledChanges>,
    line: Option<Single<&Line>>,
    time: Res<Time<Real>>,
    mut exit: MessageWriter<AppExit>,
) {
    let now = time.elapsed_secs();
    // Each edit waits until the previous one was handled, and a moment
    // more, because the file watcher bundles events that come close.
    let ready = handled.0 == script.awaited && now - script.since > 0.5;
    let previous = script.step;
    let plant = script.plant.clone();
    match script.step {
        Step::LetItRun if line.is_some() && ready => {
            println!("operator: the mill gets a faster spindle, 55 s -> 50 s");
            edit(
                &plant.join("line1.line.toml"),
                "name = \"Mill\"\nmean_cycle_s = 55.0",
                "name = \"Mill\"\nmean_cycle_s = 50.0",
            );
            script.step = Step::FasterMill;
        }
        Step::FasterMill if ready => {
            println!("operator: splits milling over two stations, saves the line");
            save_as(&plant, "line1-mill2.line.toml", "line1.line.toml");
            script.step = Step::SecondMillInLine;
        }
        Step::SecondMillInLine if ready => {
            println!("operator: places the second mill, saves the layout");
            save_as(&plant, "line1-mill2.layout.toml", "line1.layout.toml");
            script.step = Step::SecondMillInLayout;
        }
        Step::SecondMillInLayout if ready => script.step = Step::Done,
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
        // Every edit is answered by exactly one handled change.
        if script.step != Step::Done {
            script.awaited = handled.0 + 1;
        }
    }
}
```

```sh
cargo run -p ch01-data-formats --example ch01_loading_flow
```

```text
loading: 0 of 2 done
loading: 0 of 5 done
loading: 4 of 5 done
loading: 5 of 5 done
ready: Line 1 - pump housings, 5 stations, 4 conveyors, 9 tags
run 1 starts: 5 stations, 4 conveyors
  bottleneck Mill (55 s): at most 65.5 parts/h
operator: the mill gets a faster spindle, 55 s -> 50 s
plant/line1.line.toml changed: parameters, patched into run 1
  Mill.mean_cycle_s 55 -> 50
  bottleneck Mill (50 s): at most 72.0 parts/h
operator: splits milling over two stations, saves the line
plant/line1.line.toml changed: rejected, the line runs on unchanged
  layout: station `Mill 2` has no position
operator: places the second mill, saves the layout
plant/line1.layout.toml changed: structure, run 1 ends
  + station Mill 2
  - conveyor Mill -> Drill
  + conveyor Mill -> Mill 2
  + conveyor Mill 2 -> Drill
run 2 starts: 6 stations, 5 conveyors
  bottleneck Drill (45 s): at most 80.0 parts/h
```

The four progress lines are the loading flow: the loading state's and the check's
entries, the three files counted, the files and the check done, and the loading
state's own entry completing in `Finalize` (on a slower machine, files that arrive in
different frames add lines). Then run 1, with the mill as the bottleneck at the 65.5
parts per hour of Volume 1, Chapter 27.

The first edit changes one number. It passes the checks and differs only in a value
read on every step, so it is patched into run 1, and the bottleneck, recomputed from
the patched entities, moves to 72 parts per hour. The second edit saves a line with
milling split over Mill and Mill 2. The line file is fine on its own, but the plant is
not, because the layout has no place for Mill 2: the edit is rejected, and run 1
continues. The third edit saves the matching layout. The files agree again, the
structure differs (a station added, a conveyor replaced by two), and the line is
rebuilt as run 2. The drill is now the bottleneck, at 80 parts per hour: splitting the
mill helped, and the next improvement is elsewhere.

The other plant loads with the same binary and no script:

```sh
cargo run -p ch01-data-formats --example ch01_loading_flow -- --plant line1-mill2
```

```text
loading: 0 of 2 done
loading: 0 of 5 done
loading: 4 of 5 done
loading: 5 of 5 done
ready: Line 1 - pump housings, two mills, 6 stations, 5 conveyors, 9 tags
run 1 starts: 6 stations, 5 conveyors
  bottleneck Drill (45 s): at most 80.0 parts/h
```

## The twin, version 2

Volume 1's twin built its line in code and spawned it at `Startup`. Version 2 reads it
from the files of this chapter, waits for them in a loading state, and follows them
while it runs. The work is split between a new crate and the core:

- `twin2-scenarios` turns files into configuration. Its `config` module holds the file
  types of `ch01-data-formats`, the checks, the loading state and the system that
  follows the files, and gives the line file one optional key, its step `step_s`
  (0.5 s by default). Later chapters add more keys (rules in Chapter 4, a signal
  program in Chapter 6) and columns to the tag map (Chapter 6). The plugin is
  `TwinScenariosPlugin { plant, seed }`; Chapter 3 adds saved scenarios beside it.
- `twin2-core` turns configuration into a line. It knows nothing about files: whoever
  writes its `LineConfig` resource, the core builds, patches or rebuilds the line.

The plants live in `code/crates/twin2-app/assets`, the binaries' asset folder.
`plants/line1.assets.ron` names this chapter's line and layout files, unchanged, and a
tag map that has moved on: since Chapter 6, the twin generates the standard signals of
every station from the line itself, so its `line1.tags.csv` lists only three process
values, with Chapter 6's extra columns. `plants/line1-mill2.assets.ron` is the plant
with two mills; later chapters add more.

### The same line, from files

The checks end where the core begins: `check_plant` (in
`code/crates/twin2-scenarios/src/config/check.rs`) puts the stations in process order,
converts hours and minutes into seconds with Volume 1's `StationConfig::new`, places
each station where the layout says, and returns a `Plant`: the core's `LineConfig`,
with the checked tag map. A test pins down what
that means for the book's plant:

```rust
#[test]
fn the_plant_files_describe_volume_1s_demo_line() {
    let line: LineFile = toml::from_str(&read("plant/line1.line.toml")).unwrap();
    let layout: LayoutFile = toml::from_str(&read("plant/line1.layout.toml")).unwrap();
    let plant = check_plant(&line, &layout, &tags("plant/line1.tags.csv")).unwrap();
    // Field by field, floats included: the files reproduce the line that
    // Volume 1 built in code.
    assert_eq!(plant.line, LineConfig::default());
    // Eleven standard signals per station and its infeed, less the first
    // station's infeed, and the file's three process values (Chapter 6).
    assert_eq!(plant.tags.signals.len(), 5 * 11 - 3 + 3);
}
```

`LineConfig::default()` is still the demo line of Volume 1, now with the stations'
positions and per-conveyor capacities and transit times (the layout of refactoring 3,
and two fields that Volume 1 kept line-wide), plus what later chapters add, each with a
default that keeps Volume 1's behavior. The files reproduce it field by field, so the
twin runs Volume 1's line, with exactly its parameters. The headless twin first loads
the plant, then runs as in Volume 1, Chapter 27 (`--report` prints the plain report;
in a terminal, the twin otherwise shows the dashboard of Chapter 15):

```sh
cargo run -p twin2-app --bin twin2-headless -- --hours 8 --seed 42 --report
```

```text
Plant line1: Line 1 - pump housings, 5 stations, loaded in 0.01 s
Simulated 8 h (seed 42) in 1.23 s of wall time: 23492x real time

Line KPIs after 8.0 h
  output        421 good, 22 scrapped, 14 failures
  throughput    52.6 parts/h
  lead time     8.7 min (average)
  WIP           6 now, 8.20 average
  line OEE      72.4 %
  Little's law  L = 8.20, lambda * W = 8.02

station   avail   perf   qual    OEE   util starved blocked fails
Saw       93.5%  59.0%  99.8%  55.0%  61.8%    0.0%   31.7%     6
Mill      86.6%  86.5%  98.4%  73.7%  83.3%    3.3%    0.0%     7
Drill    100.0%  60.6%  99.8%  60.5%  67.7%   32.3%    0.0%     0
Wash     100.0%  47.2% 100.0%  47.2%  53.1%   46.9%    0.0%     0
Inspect   99.7%  40.8%  97.0%  39.5%  45.3%   54.4%    0.0%     1

Hourly KPIs written to twin2_kpis.csv
```

The numbers differ from those Volume 1 printed for the same line and seed (478 good
parts, 59.8 per hour), because Chapter 2 replaced the twin's random streams: the same
seed now draws different cycle times and failures. Chapter 2 shows that the two
versions agree statistically over many seeds. `--plant line1-mill2` runs the plant
with milling split over two stations, without a code change. The chapter's example
predicted at most 80 parts per hour from the cycle times alone; with failures and
variable cycle times, the twin delivers 68:

```text
Plant line1-mill2: Line 1 - pump housings, two mills, 6 stations, loaded in 0.01 s
Simulated 8 h (seed 42) in 1.60 s of wall time: 17970x real time

Line KPIs after 8.0 h
  output        546 good, 29 scrapped, 17 failures
  throughput    68.2 parts/h
  lead time     9.1 min (average)
  WIP           17 now, 10.96 average
  line OEE      76.8 %
...
```

### Loading is a state; running is data

The core's run control (`code/crates/twin2-core/src/control.rs`) now has two parts. The
application state handles loading, and Volume 1's `SimState` becomes its sub-state:

```rust
/// What the process is doing about its configuration.
#[derive(States, Reflect, Debug, Default, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AppState {
    /// Waiting for the configuration (`twin2-scenarios` loads it from files).
    #[default]
    Loading,
    /// The configuration is valid and the line exists.
    Ready,
    /// The configuration could not be loaded or is invalid.
    Failed,
}

/// Whether the simulation advances. Exists only while the app is `Ready`,
/// and follows the line's `RunState`: never set it directly.
#[derive(SubStates, Reflect, Debug, Default, Clone, Copy, PartialEq, Eq, Hash)]
#[source(AppState = AppState::Ready)]
pub enum SimState {
    #[default]
    Running,
    Paused,
}
```

Whether the twin runs is a component on the line entity, and one system mirrors it into
`SimState`, so that every `in_state(SimState::Running)` and `OnEnter(SimState::Paused)`
of Volume 1 works unchanged:

```rust
/// On the line entity: whether the twin runs. This is what a pause button,
/// a key, a script or a remote client writes.
#[derive(Component, Reflect, Debug, Default, Clone, Copy, PartialEq, Eq, Hash)]
#[reflect(Component)]
#[type_path = "twin"]
pub enum RunState {
    #[default]
    Running,
    Paused,
}

/// On the line entity: which run of this process the line belongs to, and
/// the simulated time at which it started. A rebuilt line starts a new run.
#[derive(Component, Reflect, Debug, Clone, Copy, PartialEq)]
#[reflect(Component)]
#[type_path = "twin"]
pub struct LineRun {
    pub number: u32,
    pub started_at_s: f64,
}

/// Keeps `SimState` in step with the line's `RunState`. Runs in `PreUpdate`,
/// so a change written during frame N takes effect in the state transition
/// of frame N + 1, as a write to `NextState` did in Volume 1.
pub(crate) fn follow_run_state(
    lines: Query<&RunState, (With<ProductionLine>, Changed<RunState>)>,
    mut next: ResMut<NextState<SimState>>,
) {
    for run_state in &lines {
        next.set_if_different(match run_state {
            RunState::Running => SimState::Running,
            RunState::Paused => SimState::Paused,
        });
    }
}
```

The pause button, the Space key and remote clients write `RunState`; nothing writes
`NextState<SimState>` any more. A BRP client finds the line entity with `world.query`
and pauses the twin with `world.mutate_components` on its `twin::RunState` (an empty
path and the value `"Paused"`), as you can try against `twin2-headless --serve`. (The
short type path `twin::` is Chapter 3's: saved types keep stable names that do not
depend on the module they live in.) A run state saved with a scenario (Chapter 3), or
replicated to another process (Volume 3), is now just a component like the others.
`LineRun` numbers the runs of the process and records when the current one started, so
that a rebuilt line measures its KPIs from zero.

`TwinCorePlugin` starts in one of two ways. `TwinCorePlugin::default()` starts in
`AppState::Loading` and leaves the line to `TwinScenariosPlugin`; the clock stands still
until the line exists, so a run starts at simulated time zero however long loading
takes. `TwinCorePlugin { config: Some(config) }` starts in `Ready` with a line built in
code, which is how the core's tests start, unchanged except for that one field. The
line is spawned in `OnEnter(AppState::Ready)`, in the set `TwinStartup`, instead of at
`Startup`.

The plant's collection marks its keys `optional`, as the section "When loading fails"
recommends, so a misspelled plant ends in `Failed` with a message, and the binaries
exit:

```text
the plant could not be loaded:
  plants/line_1.assets.ron: file not found
  plants/line_1.assets.ron must name a `line`, a `layout` and a `tags` file
```

### The layout in the model

Station positions leave the view (refactoring 3). Volume 1's `twin-viz` computed them
from a station's index with `station_position` and a constant `STATION_SPACING`; in
version 2, every station carries a `Placement` from the configuration:

```rust
/// Where a station stands in the hall (refactoring 3 of the plan of this
/// series): the center of its footprint on the floor and its size, in
/// meters, with `x` along the hall, `y` up and `z` across it. It comes from
/// the line's layout. The discrete simulation never reads it; the 3D view
/// and, in the physical mode, the physics place the station from it.
#[derive(Component, Reflect, Debug, Clone, Copy, PartialEq)]
#[reflect(Component)]
#[type_path = "twin"]
pub struct Placement {
    /// The center of the footprint, at floor level (`y` = 0).
    pub floor: Vec3,
    /// Width (along `x`), height and depth (along `z`).
    pub size: Vec3,
}
```

`twin2-viz` draws each station's box from it and runs each belt from one station to
the next, in whatever direction the layout puts them. The physics of Part II will
read the same component.

### Following the files

The follower of `twin2-scenarios` is the `recheck` system of this chapter's example,
with one difference: a valid configuration is not applied here but written to the
core's resource, and only if it differs:

```rust
/// Re-checks the whole plant whenever one of its files was reloaded. An
/// invalid edit changes nothing; a valid one becomes the new `LineConfig`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn follow_plant_files(
    mut line_events: MessageReader<AssetEvent<LineFile>>,
    mut layout_events: MessageReader<AssetEvent<LayoutFile>>,
    mut tag_events: MessageReader<AssetEvent<LoadedCsv<TagRow>>>,
    files: Res<PlantFiles>,
    assets: PlantAssets,
    asset_server: Res<AssetServer>,
    mut line_config: ResMut<LineConfig>,
    mut tag_map: ResMut<TagMap>,
    mut reloaded: MessageWriter<PlantReloaded>,
) {
    // In `Ready`, the three handles exist: the check made sure of it.
    let (Some(line), Some(layout), Some(tags)) =
        (&files.line, &files.layout, &files.tags)
    else {
        return;
    };
    let mut modified = Vec::new();
    if line_events.read().any(|e| e.is_modified(line)) {
        modified.push(line.id().untyped());
    }
    if layout_events.read().any(|e| e.is_modified(layout)) {
        modified.push(layout.id().untyped());
    }
    if tag_events.read().any(|e| e.is_modified(tags)) {
        modified.push(tags.id().untyped());
    }
    if modified.is_empty() {
        return;
    }
    let files_changed = modified
        .iter()
        .filter_map(|&id| asset_server.get_path(id))
        .map(|path| path.to_string())
        .collect();
    let outcome = match assets.check(&files) {
        Ok(plant) => {
            // Written only if different, so that an edit that changes
            // nothing (a comment) does not look like a change to the core.
            line_config.set_if_neq(plant.line);
            tag_map.set_if_neq(plant.tags);
            Ok(())
        }
        Err(problems) => {
            warn!("plant files rejected, the line runs on unchanged:\n{problems}");
            Err(problems)
        }
    };
    reloaded.write(PlantReloaded {
        files: files_changed,
        outcome,
    });
}
```

The core compares the new `LineConfig` with the one the line was built from, by name,
and patches or rebuilds (refactoring 6); since Chapter 4, a patch also carries each
station's rules:

```rust
/// Follows `LineConfig` while the twin is ready. Whoever writes the resource
/// (the configuration files of `twin2-scenarios`, a loaded scenario, a test,
/// a remote client) takes this one path.
pub(crate) fn follow_line_config(
    config: Res<LineConfig>,
    mut built: ResMut<BuiltLine>,
    mut stations: Query<(
        Entity,
        &Station,
        &mut StationParams,
        &mut Placement,
        Option<&mut StationRules>,
    )>,
    mut conveyors: Query<(&ToStation, &mut Conveyor)>,
    mut line_name: Single<&mut Name, With<ProductionLine>>,
    mut reconfigured: MessageWriter<LineReconfigured>,
    mut commands: Commands,
) {
    let Some(change) = config.change_from(&built.config) else {
        return;
    };
    match change {
        LineChange::Parameters => {
            // Same stations in the same order: `Station::index` finds each
            // one's new values; `set_if_neq` marks only what changed.
            let size = config.station_size_m;
            for (entity, station, mut params, mut placement, rules) in &mut stations {
                let new = &config.stations[station.index];
                params.set_if_neq(new.params.clone());
                placement.set_if_neq(Placement {
                    floor: Vec3::new(new.position.x, 0.0, new.position.y),
                    size,
                });
                // Rules are read at every decision: a new rule takes over
                // at the next one (Volume 2, Chapter 4).
                match rules {
                    Some(mut rules) => {
                        rules.set_if_neq(new.rules.clone());
                    }
                    None => {
                        commands.entity(entity).insert(new.rules.clone());
                    }
                }
            }
            for (to, mut conveyor) in &mut conveyors {
                let Ok((_, station, ..)) = stations.get(to.0) else {
                    continue;
                };
                // The conveyor into station i is conveyor i - 1.
                let belt = config.conveyors[station.index - 1];
                if (conveyor.capacity, conveyor.transit_s)
                    != (belt.capacity, belt.transit_s)
                {
                    conveyor.capacity = belt.capacity;
                    conveyor.transit_s = belt.transit_s;
                }
            }
            line_name.set_if_neq(Name::new(config.name.clone()));
            built.config = config.clone();
            reconfigured.write(LineReconfigured {
                change,
                run: built.run,
            });
        }
        LineChange::Structure => {
            commands.queue(RebuildLine);
            reconfigured.write(LineReconfigured {
                change,
                run: built.run + 1,
            });
        }
    }
}
```

A rebuild is a command, so that any code can ask for one. A loaded scenario (Chapter
3) does not need it: it replaces the line with the saved one, as a new run, and records
the configuration in `BuiltLine` so that no rebuild follows.

```rust
/// Replaces the line with a new one built from `LineConfig`, as a new run,
/// in the same run state (running or paused) as the line it replaces. A
/// command, so that any code with `Commands` can ask for it.
pub struct RebuildLine;

impl Command for RebuildLine {
    type Out = ();

    fn apply(self, world: &mut World) {
        let now = line_clock(world).unwrap_or_default();
        let speed = world
            .try_query_filtered::<&SimSpeed, With<ProductionLine>>()
            .and_then(|mut lines| lines.single(world).ok().copied())
            .unwrap_or_default();
        let run_state = despawn_line(world).unwrap_or_default();
        // The new line brings fresh KPIs, history, alarm log and serials of
        // its own (refactoring 10): the new run's measurements describe only
        // the new line. Its run state and speed are the old line's.
        spawn_line_as(world, run_state, speed, now);
    }
}

/// The line's simulated time, if there is a line.
pub fn line_clock(world: &mut World) -> Option<f64> {
    let mut clocks = world.query_filtered::<&SimClock, With<ProductionLine>>();
    clocks.iter(world).next().map(|clock| clock.now_s)
}

/// Despawns the line (its stations and conveyors go with it, through
/// `linked_spawn`) and every part, and returns the line's run state.
pub fn despawn_line(world: &mut World) -> Option<RunState> {
    let mut lines = world.query_filtered::<(Entity, &RunState), With<ProductionLine>>();
    let lines: Vec<(Entity, RunState)> = lines
        .iter(world)
        .map(|(entity, run_state)| (entity, *run_state))
        .collect();
    let mut parts = world.query_filtered::<Entity, With<Part>>();
    let parts: Vec<Entity> = parts.iter(world).collect();
    for part in parts {
        world.despawn(part);
    }
    for (line, _) in &lines {
        world.despawn(*line);
    }
    lines.first().map(|(_, run_state)| *run_state)
}
```

The new run starts at the line's current simulated time: `line_clock` reads the
`SimClock` that Chapter 3 put on the line entity, and the new line's `LineRun` records
it, so that its KPIs count from zero. The KPIs themselves, their history, the alarm log
and the part serials are on the line entity too (refactoring 10, Chapter 20): the new
line brings fresh ones, and only its run state and its speed are the old line's.

The tests exercise the path end to end. `twin2-scenarios` edits the loaded files in
memory, which writes the same `AssetEvent::Modified` as a reload from disk, and checks
the three outcomes of this chapter's example: a patch, a rejection, and a rebuild as
run 2. `twin2-core` checks that a patch keeps every entity, and that a rebuild starts
a new run with fresh KPIs, paused if the old line was.

## When not to use the crates

Both crates remove code that every application would otherwise repeat. They are not
always the shortest path:

- **A tool that reads one file at start.** A command-line program that loads a
  configuration and exits needs neither the asset system nor these crates:
  `toml::from_str(&std::fs::read_to_string(path)?)` is the whole job.
- **A format with structure of its own.** Per-station series, binary data, several
  assets in one file, loader settings, or a load that should fail on wrong content:
  write the loader (Volume 1, Chapter 16).
- **One or two assets.** A run condition on `is_loaded_with_dependencies` is shorter
  than a loading state. `bevy_asset_loader` pays off with several collections, plugins
  that contribute files, a failure path and progress.
- **YAML, for new files.** Prefer TOML or RON (the section "YAML in Rust today"). For
  existing YAML files, consider a loader over a maintained parser (Exercise 2).

Volume 1's Appendix E advises looking at a crate's release history before depending on
it. Both crates, and `iyes_progress`, followed each of the last three Bevy releases
within two days: Bevy 0.18, 0.19 and 0.20 came out on 13 January, 19 June and
8 October 2026, and `bevy_common_assets` 0.15, 0.17 and 0.18 and `bevy_asset_loader`
0.25, 0.27 and 0.28 on 14 January, 21 June and 9 October, after release candidates
that tracked Bevy's own. The two crates have the same author and move together, since
`bevy_asset_loader` uses `bevy_common_assets` for its `.assets.ron` files. That
concentrates the risk, but both are small enough that the fallback is the code of
Volume 1, Chapter 16.

## Common pitfalls

- **One extension for two types.** The collection's loads are untyped, so a plain
  `toml` registered for two asset types loads one of them with the other's loader. Give
  each type its own double extension.
- **Forgetting `deny_unknown_fields`.** Together with `#[serde(default)]`, a misspelled
  optional key is silently ignored, and the default takes its place.
- **No failure state.** Without `on_failure_continue_to_state`, a missing file keeps
  the application in its loading state forever.
- **A missing `.assets.ron` file.** With required keys, it panics instead of failing.
  Mark the keys `optional` and check them.
- **A progress task that reports late.** An empty tracker, or one that does not know
  every task yet, counts as done. Let tracked tasks report "not done" from the first
  frame.
- **Accepting an edit half made.** A structural change spread over two files is
  invalid in between. Keep the last valid configuration until the files agree again.
- **Matching elements by `Entity`.** After a rebuild, every entity is new. Match
  stations and conveyors by the names in the files.
- **NaN.** TOML can write `nan`. Write range checks so that NaN fails them.

## Summary

- A format loader (bytes in, serde out) is generic and belongs in a library; a loader
  that knows your data stays yours.
- `bevy_common_assets` registers one generic loader per asset type and format, such as
  `TomlAssetPlugin::<LineFile>::new(&["line.toml"])`, each format behind a cargo
  feature. CSV files load as `LoadedCsv<A>`, a list of rows.
- A generic loader has no settings, no sub-assets and no content checks; the format's
  parser reports errors, with positions that survive into `AssetLoadFailedEvent`.
- Choose a format for the people who edit the files. The twin uses TOML for the line and
  its layout and CSV for the tag map. YAML works through `serde_yaml`, which is no
  longer maintained, and its successors have not settled.
- Parsing checks shape; meaning needs checks of your own, after loading and across
  files, that report every problem by the name of the element.
- `bevy_asset_loader` declares the files as an `AssetCollection` and the flow as a
  `LoadingState` with `load_collection`, `on_failure_continue_to_state` and optionally
  `continue_to_state`; keys in `.assets.ron` files choose the plant at run time.
- With `progress_tracking` and `iyes_progress`, loading is a set of tasks, and a task of
  your own, such as the check, decides between `Ready` and `Failed`.
- A running line follows its files: values read on every step are patched in place,
  values read when the line is built make it rebuild, and an invalid edit leaves the
  last valid configuration running.

## Exercises

1. **Try again.** Make `Failed` retry: after two seconds, clear the collected errors
   and return to `Loading`, so that a file fixed in the meantime lets the plant load.
   (Bevy loads a path again when a load of it failed before.)
   *Hint:* `bevy_asset_loader` resets itself in `OnEnter(AppState::Loading)`, and
   `ProgressPlugin` clears the tracker there too, so a plain
   `NextState::set(AppState::Loading)` starts a fresh attempt.
2. **YAML on a maintained parser.** Write a generic `SaphyrAssetPlugin<A>` with a
   loader that parses YAML with `serde-saphyr`, register it for `line.yaml` in place
   of `YamlAssetPlugin`, and compare its message for the typo with `serde_yaml`'s.
   *Hint:* copy the shape of `TomlAssetLoader` from the section "Inside a generic
   loader", call `serde_saphyr::from_slice::<A>(&bytes)`, and use `BevyError` as the
   error type.
3. **Room for a belt.** In the layout of the second mill, Mill 2 stands 3.5 m from Mill
   and from Drill, and with boxes 2.6 m wide, each belt between them is 0.9 m long.
   Report every conveyor shorter than 1.5 m in `check_layout`, watch the plant
   `line1-mill2` fail, and fix its layout by moving the stations from Mill 2 onward.
   *Hint:* the conveyors' ends are station names, and the layout file has the
   positions by name. A belt's length is the distance between the two centers minus
   one station width; `tests/plant.rs` will tell you which tests need new numbers.
4. **The plant from the command line.** Add `--line`, `--layout` and `--tags` options
   that name the three files directly, without an `.assets.ron` file.
   *Hint:* build a `HashMap<String, StandardDynamicAsset>` of `File { path }` values
   and pass it to the builder method `add_standard_dynamic_assets`; the map type is
   `bevy::platform::collections::HashMap`.
5. **Test the flow.** Write an integration test that runs the loading flow headless
   for all three plants and asserts that two reach `Ready` with the expected number of
   stations and one reaches `Failed`.
   *Hint:* move `LoadingFlowPlugin` into the crate's library first (tests cannot import
   an example's modules), then call `app.update()` in a loop until the state is not
   `Loading`, with a limit on the number of frames (Volume 1, Chapter 14).
