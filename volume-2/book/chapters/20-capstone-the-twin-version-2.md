# Chapter 20 · Capstone: The Twin, Version 2

> [!NOTE]
> **Preliminary, 25 October 2026.** Part IV, second and last chapter. This chapter is
> written before the volume's cutoff for crates in mid-January 2027, so that Volume 3
> can build on the twin now: the `twin2-*` crates as it describes them are the twin's
> release 0.1.0, tagged `volume-2-twin-0.1.0` in the book's repository. One section of
> an earlier chapter runs on unreleased code, Chapter 18's Copper (written on 29
> November on Copper's default branch); it adds no piece to the twin, and neither did
> Chapter 12's mobile robots, written on 27 October. Whenever
> a chapter of this volume changes, this one is checked with it, and the twin's final
> release follows the cutoff. Since 18 November, the workspace's twin reads its rule
> files in Rune instead of Rhai, after `bevy_mod_scripting` 0.24 (Chapter 4); the
> release 0.1.0 and its tag keep Rhai.

Volume 1 ended with a twin of a five-step machining line: a simulation core with no
rendering, a 3D view with a hand-built inspector and dashboard, and a headless runner
that serves its world over BRP. It used almost nothing but Bevy, on purpose. This volume
has rebuilt it, one chapter at a time, as version 2: from files instead of code, with
random streams that survive a save, rules in scripts, sensors and actuators, protocol
servers, ESP32 nodes, recordings, a physical mode in Avian with a robot cell and
vehicles, and controllers outside the twin.

Every piece is already written, each in the chapter that needed it, and each chapter
ended with a section on what it added to the twin. This chapter writes little new code.
It looks at the whole: how the pieces meet, which structural changes made room for them
and in which order, and whether the result still computes what Volume 1's twin computed.
Few APIs here are new. What the chapter teaches is how a working application evolves,
and how you prove, with statistics, that it still does its job.

Looking at the whole also finds things no single chapter could. A profile of the
complete twin found it spending almost half of its time handing one tiny system of
Bevy's own to other threads, and a fix of a few lines made the discrete mode twice as
fast. The new code is one binary, `twin2-compare`, and its module in `twin2-app`.

**In this chapter you will learn:**

- how a working application was rebuilt piece by piece, and which twelve structural
  changes made room for the pieces
- how the twin's crates divide the work, and where its seams are
- how to show that a refactored stochastic model still describes the same system,
  when the two no longer agree run for run
- how to compare two models that share their random numbers, and why that takes far
  fewer runs
- what a profile of the whole application finds that each chapter's measurements did
  not
- how one twin answers a question in its discrete mode, looks closer in its physical
  mode, and hands a machine to a PLC

## Where version 1 left off

Volume 1's twin, at the tag `volume-1-twin`, is three crates. `twin-core` is the model,
1,355 lines with its tests, running under `MinimalPlugins`. `twin-viz` draws it, in 933
lines: a 3D view, picking, a hand-built inspector and a KPI dashboard in Feathers and
BSN. `twin-app` holds the binaries, `twin-app` with a window and `twin-headless` for
batch runs and a BRP server.

The model is time-stepped: one tick is 0.5 s of simulated time, a chain of system sets
in `FixedUpdate`. Stations have log-normal cycle times and exponential failures, each
drawing from its own `ChaCha8Rng`, seeded by hand. Conveyors are FIFO queues with a
capacity and a transit time. Parts have no position in the model: `twin-viz` places
them along a belt from the time they got on. The line is built in code, by
`LineConfig`'s default, and spawned at startup.

Volume 1, Chapter 27 includes 40 anchored regions of this code, so version 2 could not
simply edit it. It started from a copy, at the git tag `volume-1-twin`, in crates of its
own, `twin2-*`, in this volume's workspace. No `twin2-*` crate depends on Volume 1's,
and Volume 1's code has since changed only in style and tests, not in behaviour: its
runs give the same results, and the line counts in this chapter are the tag's.

## The assembled twin

Version 2 is twelve crates in the workspace and four in the firmware's, about 42,000
lines with their tests where Volume 1's three crates had 2,656 at the tag. The window's
binary shows how they meet. After `DefaultPlugins` and, with `--physical`, the physical
mode (Chapter 8), it adds the twin:

```rust
app.add_plugins((
    // The line comes from the plant's files (Volume 2, Chapter 1).
    TwinCorePlugin::default().with_speed(args.speed),
    args.scenarios(),
    // The stations' rules, built in or in files (Volume 2, Chapter 4).
    TwinControlPlugin,
    TwinVizPlugins,
    // Each station's sensors and actuators (Volume 2, Chapter 6).
    TwinSignalPanelPlugin,
))
.insert_resource(InitialSelection(args.inspect))
.add_systems(
    OnEnter(AppState::Ready),
    (
        // Start from a "warm" line: simulate the first hours before
        // the line is shown, so the KPIs on screen are meaningful.
        move |world: &mut World| fast_forward(world, warmup),
        select_initial_station,
    )
        .after(TwinStartup),
)
.add_systems(OnEnter(AppState::Failed), exit_on_failure);
```

Volume 1's binary added two plugins, the core and the view; version 2 adds five.
`TwinCorePlugin::default()` starts the core without a line, at the speed of `--speed`:
it waits in `AppState::Loading` until `args.scenarios()`, a `TwinScenariosPlugin`, has
read the plant's files and written the core's `LineConfig` (Chapter 1). The core
includes the signal layer (Chapter 6), so that every station has its sensors and
actuators whatever else the application adds. `TwinControlPlugin` answers the questions
the plant asks, from built-in rules or rule files (Chapter 4). `TwinVizPlugins` is
Volume 1's view as a group of six plugins, and `TwinSignalPanelPlugin` adds the panel
of Chapter 6. The warm-up is Volume 1's `fast_forward`, now run when the plant is
ready rather than at startup; `InitialSelection` holds the station that `--inspect`
names; and a plant that cannot be loaded ends the program with its reasons.

The headless binary builds the same twin on `MinimalPlugins`, without the view, and adds
what its options ask for: the terminal dashboard (Chapter 15), saved scenarios and
branches (Chapter 3), recordings and replays (Chapters 6 and 17), shadow mode (Chapter
17), protocol servers (Chapter 13), ESP32 nodes (Chapter 14) and a controller in the
loop (Chapter 19). `twin2-edge` compiles the same source for a Raspberry Pi, without
a window or physics (Chapter 16).

![Version 2 of the twin: the binaries add the crates they need; each crate meets the core at a seam (red), so that a piece can be replaced, or left out, without touching the model.](../images/ch20-architecture.svg)

The red edges are the seams, the places where the core lets another crate decide.
The physical mode replaces the transport and closes the line's exit (`Transport`,
`LineExit`); the controllers answer the plant's questions (`Controllers`); the scenarios
crate writes the configuration and adds to what a scenario saves (`LineConfig`,
`SavedExtras`); and a recording, a protocol client or a node replaces the simulation as
the source of a signal. Everything else reads the model, and writes it only through the
run state and the requests that a front end triggers.

## What version 2 replaces

The first kind of change applies Volume 1's organizing idea to a whole application:
where Volume 1 built something by hand, version 2 uses the crate that does the job.

| Volume 1's twin | Version 2 | Chapter |
|---|---|---|
| A `ChaCha8Rng` per station, seeded by hand | `bevy_rand` streams, one per purpose, seeded by name | 2 |
| The line built in code | TOML files, followed while the twin runs; a loading state with `bevy_asset_loader` | 1 |
| No saved state | scenarios with `moonshine-save`, branches from a saved state | 3 |
| Decisions fixed in the systems | rules per station, built in or in Rune and Lua files with `bevy_mod_scripting` | 4 |
| Batch runs that print a report | a terminal dashboard with `bevy_ratatui` | 15 |
| Mesh picking on station boxes | collider picking with Avian, in the physical mode | 10 |
| Conveyors as FIFO queues | kept as the discrete mode, next to a physical one in Avian | 7, 8 |

Every crate in the table has a release for Bevy 0.20; Avian's, 0.8, came on 20 October,
the day after the physics chapters were written on its merged port. The interface is the
exception to the idea. Version 2 keeps
Volume 1's: the Feathers and BSN panels with the hand-built inspector and the KPI
dashboard, the built-in `PanOrbitCamera` with its mouse mapping, and keys read
directly. It adds the signal panel (Chapter 6), drawn with egui. Volume 3 replaces the
hand-built interface with crates, starting from this twin.

## Twelve refactorings

The second kind of change is harder. Volume 1's structure is right for one discrete
model, a line fixed in code, and machines that decide for themselves. Each extension
of this volume cut the model somewhere new: physics must own the motion of parts,
saving needs entity references that survive leaving the world, an external controller
needs the decisions taken out of the machines. Twelve structural changes made room for
the pieces. The plan of this series numbered them before the first chapter was
written, and the chapters refer to them by those numbers:

| # | Change | Why | Chapter |
|---|---|---|---|
| 1 | The model's types apart from the simulation | scenarios and clients need the types, not the tick | 3 |
| 2 | A transport seam | physics decides when a part arrives | 8 |
| 3 | The layout in the model | the view and physics share one layout | 1 |
| 4 | Part positions from the transport | headless runs and clients read them | 8 |
| 5 | Entity references that survive | saving and replication map them | 3 |
| 6 | A configuration that changes at run time | files are followed, scenarios loaded | 1 |
| 7 | The view split into plugins | applications take what they need | this one |
| 8 | The plant apart from its control | rules, scripts, PLCs decide | 4 |
| 9 | A signal layer | recordings and devices replace the model | 6 |
| 10 | Line-wide state on the line entity | one place for saving, dashboards, clients | this one |
| 11 | Saveable random state | a scenario restores the streams | 2 |
| 12 | A loading state | the twin starts by loading its files | 1 |

Ten of them were described where they happened. Two were finished last, on the twin
alone, and this chapter describes them.

### The view as plugins (refactoring 7)

Volume 1's `TwinVizPlugin` added the camera, the scene, picking, the inspector and the
dashboard together. That was right for one application with one window. Version 2 has
several front ends, and Volume 3 has more: its workbench replaces the panels and the
keys, its station models replace the boxes, and a remote client keeps the scene but
has its own camera. So the view is now a plugin group, each plugin with one job:

```rust
/// The view of Volume 1's twin, as plugins that can be left out one by one.
pub struct TwinVizPlugins;

impl PluginGroup for TwinVizPlugins {
    fn build(self) -> PluginGroupBuilder {
        PluginGroupBuilder::start::<Self>()
            // The hall, the belts, the parts, and where each station stands.
            .add(TwinScenePlugin)
            // A box per station, in the color of its status.
            .add(TwinStationBoxesPlugin)
            // Bevy's pan-orbit camera with a mouse mapping.
            .add(TwinCameraPlugin)
            // A click on a station selects it; a box marks the selection.
            .add(TwinSelectionPlugin)
            // Feathers panels: the dashboard, the inspector, station labels.
            .add(TwinPanelsPlugin)
            // Space pauses, S and L save and load, Escape deselects.
            .add(TwinKeysPlugin)
    }
}
```

A `PluginGroup` adds its plugins in order, and lets an application change the set
before they are built: `TwinVizPlugins.build().disable::<TwinPanelsPlugin>()` keeps
everything but the Feathers panels. For that to work, no plugin may assume another.
The station boxes were the hardest part. In Volume 1 one observer gave each station its
transform, its mesh and its material; now `TwinScenePlugin` only places the station
entity at its footprint, unscaled, and `TwinStationBoxesPlugin` adds a box as a child,
which follows the station's `Pickable`. A model loaded from a CAD file (Volume 3) goes
in the same place, as another child, and the selection, which knows only the station
entity, works for both.

### Line-wide state on the line (refactoring 10)

Volume 1 kept the line's KPIs, their hourly history, the alarm log, the part serials
and the speed in resources, and the run state in `SimState`. Resources are the natural
home of things there is one of, and in one process there is one line. Three pieces of
version 2 disagreed. A scenario (Chapter 3) saves entities, and its resources would be
a second, separate part of the file with their own migrations. The terminal dashboard
(Chapter 15) and remote clients want the line's whole state in one place. And Volume 3,
Chapter 15 replicates the twin with `bevy_replicon`, which replicates entities and
their components, not resources. So the state moved onto the line entity, as
components that the line requires:

```rust
/// Marker for the entity that represents a whole production line.
/// Its human-readable name is stored in Bevy's `Name` component.
///
/// Since refactoring 10, the line-wide state lives on this entity too: the
/// KPIs and their history, the alarm log, the part serials and the speed,
/// next to the run state and the clock. A new line starts with fresh
/// values of all of them.
#[derive(Component, Reflect, Debug, Default, Clone)]
#[reflect(Component)]
#[type_path = "twin"]
#[require(LineKpis, KpiHistory, AlarmLog, PartSerials, SimSpeed)]
pub struct ProductionLine;

/// The component `T` of the line entity, for code that holds the world:
/// tests, batch runners, commands. Panics if there is no line, as
/// `World::resource` panics without its resource.
pub fn line_state<T: Component>(world: &World) -> &T {
    world
        .try_query_filtered::<&T, With<ProductionLine>>()
        .and_then(|mut lines| lines.single(world).ok())
        .unwrap_or_else(|| panic!("no line with a {}", std::any::type_name::<T>()))
}
```

Required components (Volume 1, Chapter 2) do the bookkeeping that resources needed
systems for. A new line, built at startup, rebuilt after a structural change of its
files (Chapter 1) or loaded from a scenario, gets fresh KPIs, an empty alarm log and
serials that start at one, with no reset system that could be forgotten. The rebuild
copies two things from the old line on purpose, its run state and its speed: a paused
twin stays paused, and the speed belongs to the process, not to the line, so a scenario
does not save it either.

The systems changed less than you might expect. The dashboard's KPI cards read the
resource in Volume 1, `kpis: Res<LineKpis>`; in version 2 they read the component:

```rust
/// Writes the line KPIs into the cards. Runs only when the KPIs changed.
pub(crate) fn update_kpi_cards(
    kpis: Single<&LineKpis>,
    mut texts: Query<(&KpiField, &mut Text)>,
) {
    for (field, mut text) in &mut texts {
        text.0 = match field {
            KpiField::Throughput => format!("{:.1}", kpis.throughput_per_hour),
            KpiField::Wip => format!("{} / {:.1}", kpis.wip, kpis.avg_wip),
            KpiField::LeadTime => format!("{:.1} min", kpis.avg_lead_time_min),
            KpiField::Oee => format!("{:.1} %", kpis.line_oee * 100.0),
            KpiField::Output => format!("{} / {}", kpis.completed, kpis.scrapped),
        };
    }
}
```

`Single` (Volume 1, Chapter 3) fails the system's validation, and skips it, while there
is no line, which is exactly the right behavior during loading. Code that holds the
world, tests and batch runners, uses `line_state::<LineKpis>(world)`, the counterpart of
`world.resource::<LineKpis>()`. The scenario format went from 1 to 2 with this change,
and its migration moves a format 1 file's resources onto the line entity (Chapter 3).
`SimState` stays, following the line's `RunState`, so every
`in_state(SimState::Running)` of Volume 1 still works.

### In which order

The order was the chapters', not the plan's numbers. Chapter 1 needed the layout, the
loading state and a configuration that changes (3, 12, 6); Chapter 2 saveable streams
(11); Chapter 3 the model's types and entity mapping (1, 5); Chapter 4 the plant apart
from its control (8); Chapter 6 the signal layer (9); Chapter 8 the transport seam and
the positions (2, 4). The view and the line-wide state (7, 10) came last, when Volume
3's chapters showed exactly what they needed. Each refactoring happened when a piece
needed it, and not before; a seam cut in advance is cut in the wrong place more often
than not.

Each was also made behind a test that pinned the old behavior. Volume 1's eight
integration tests became `twin2-core`'s first tests and still pass. Chapter 4's test
runs the twin with its controllers and checks that the built-in rules are Volume 1's,
for two seeds. Chapter 6 checked that the headless reports of five plants, with their
hourly CSV files, were byte for byte those of the twin without its signal layer.
Chapter 16 did the same for the slim build. And since Chapter 17, a recording of an
hour of the twin is a test fixture: any change that moves a single sample fails it, at
the first signal it touches. A refactoring that keeps every byte of the output needs no
further argument. The ones that cannot keep it need the next section.

## Two modes, one line

Decision 2 of the plan gave Avian a large role, and its largest effect is a second mode
of the whole twin:

| | Discrete (Volume 1's model) | Physical (Avian) |
|---|---|---|
| Conveyor | FIFO with a capacity and a transit time | a belt carrying parts as rigid bodies |
| A part arrives | when its transit time has elapsed | when it enters a barrier at the end of the belt |
| Step | 0.5 s (1/64 s for fast lines, Chapter 11) | 1/64 s, with six substeps |
| An hour of line 1 | 0.05 s, headless | 21 s, with the robot cell and the watch |
| Good for | capacity, KPIs, many seeds, months | mechanisms, collisions, jams, what a queue cannot see |

Physics does not replace the queueing model; it runs next to it, chosen at startup with
`--physical`, and the two are worth more together. After refactorings 2 and 4, the
transport is the only difference in the line itself: stations, failures, KPIs, signals
and control are the same code in both modes. The robot cell, the line's watch and the
vehicles are the physical mode's additions, and the discrete mode models what the line
sees of them (Chapters 11 and 12). In the window, `--view hall` starts the physical
mode's view above the whole plant:

```sh
cargo run -p twin2-app --bin twin2-app -- --physical --plant line1-agv --view hall --speed 1
```

![The twin in its physical mode on `line1-agv`, a quarter of an hour into a run: the five stations and their belts (top), the robot cell after Inspect, and below it the vehicles' one-way loop, with the dock's spur at the top right, the two drop docks at the bottom and two tote carriers waiting at their parking places, their scanner fields drawn in amber and red.](../images/screens/ch20_twin_hall.png)

The chapters of Part II settled the questions the plan left open. The twin owns the
fixed clock, and in the physical mode its step is the physics step (Chapter 7). The
fixed schedules run on the single-threaded executor (Chapter 7, and more on that
below). The physical mode repeats bit for bit on one machine, however the steps are
sliced into updates, and across platforms only with `enhanced-determinism` (Chapter
11). And the modes check each other: Chapter 8 found that an hour with seed 42 makes the
same 63 good parts in both, and Chapter 11 calibrated the discrete mode's model of the
robot cell from the physical mode until the two agreed within the spread between seeds.
One hour and eight seeds are examples, though. Whether the modes agree is a statistical
question, and it gets a statistical answer below.

## A signal layer, and four choices

The third kind of change connects the twin to the plant. In Volume 1, a station's
systems both modeled the machine and decided what it does. Version 2 separates the plant
from the logic that controls it (refactoring 8), and puts Chapter 6's signal layer
between the plant and everything outside (refactoring 9). Both modes produce readings
and consume commands, and a recording or a device can replace the model as their source.
The twin becomes four independent choices, made at startup:

| Choice | Options | Chapters |
|---|---|---|
| Plant model | discrete or physical | 7 to 12 |
| Signal source | simulation, replay or device, per signal | 6, 13, 14, 16, 17 |
| Control | built-in rules, a rule file, a controller outside the twin | 4, 13, 19 |
| Front end | window, headless batch, served, edge service | 13, 15, 16 |

The uses of a twin that Part III named are combinations of these choices. Shadow mode
is the simulation with one station's counters fed by a device or a recording, compared
part by part (Chapters 14, 16 and 17). Virtual commissioning is the physical mode with
the robot cell's control handed to a PLC over Modbus (Chapter 19). Hardware in the loop
is the same with an ESP32 running the cell's own firmware (Chapter 19). None of them
needed a mode of its own, and that is the point of the layer.

## Version 2 against version 1

Refactoring a simulation model is risky in a particular way: the code compiles, the
views look right, and the model computes something slightly different. The byte-for-byte
tests protect each step that keeps every random number where it was. Version 2 could
not keep them all: Chapter 2 replaced Volume 1's random streams, and the same seed now
draws different cycle times and failures. Volume 1's twin made 478 good parts in its
shift with seed 42; version 2 makes 421. What must still match is the distribution of
outcomes, and Chapter 2 showed how to test that: replications of both twins, Welch's
interval for each key figure, and an equivalence test against margins fixed before the
first run. It did so for `twin2-core` alone, as it was then.

`twin2-compare versions` repeats the comparison for the complete twin, as
`twin2-headless` runs it: the plant from its files, its rules, its signals. A
replication is one run of that twin, built by `run_twin` in `twin2-app/src/compare.rs`
exactly as the headless binary builds a batch run, and measured by Chapter 2's function.
Volume 1's runs come, as in Chapter 2, from a CSV file that Volume 1's own binary wrote,
so nothing here links Volume 1's code. The margins are Chapter 2's, in the module that
both comparisons share:

```rust
/// The key figures and their margins, fixed before any run: the same for
/// both comparisons. Relative to the reference's mean (Volume 1's twin, or
/// the discrete mode).
pub const FIGURES: [(&str, f64); 3] = [
    ("throughput, parts/h", 0.02),
    ("lead time, min", 0.05),
    ("WIP, parts", 0.05),
];
```

The program first runs the pilot seeds through the complete twin and through
`twin2-core` alone, the version 2 of Chapter 2's comparison. `twin` is a closure that
runs `run_twin` for each seed on worker threads, and `run_core` builds the core with
the demo line in code, as `ch02_compare_twins` does:

```rust
let pilot: Vec<u64> = PILOT_SEEDS.collect();
let pilot_twin = twin(&pilot);
let pilot_core = replicate(&pilot, |seed| run_core(seed, hours));
let same = pilot_twin
    .iter()
    .zip(&pilot_core)
    .filter(|(a, b)| a == b)
    .count();
println!(
    "pilot seeds where the complete twin and twin2-core alone give the same \
     hourly rows: {same} of {}",
    pilot.len()
);
```

```sh
cargo run -p twin2-app --bin twin2-compare -- versions
```

```text
Version 2 of the twin against Volume 1's twin, plant line1
each replication: 8 h after a 1 h warm-up
margins fixed in advance: throughput 2 %, lead time 5 %, WIP 5 %

pilot seeds where the complete twin and twin2-core alone give the same hourly rows: 20 of 20
pilot, 20 replications each; replications needed for 80 % power:
  throughput 269, lead time 40, WIP 34 -> 269 per model

throughput, parts/h   Volume 1 54.55 +/- 0.45   version 2 54.88 +/- 0.49
  difference +0.34, 90 % CI (-0.22, +0.89), margin +/- 1.09: equivalent
lead time, min        Volume 1 9.50 +/- 0.08   version 2 9.45 +/- 0.07
  difference -0.05, 90 % CI (-0.14, +0.04), margin +/- 0.48: equivalent
WIP, parts            Volume 1 8.87 +/- 0.08   version 2 8.94 +/- 0.09
  difference +0.07, 90 % CI (-0.03, +0.17), margin +/- 0.44: equivalent

269 replications each, version 2's in 13.9 s on worker threads; equivalent on every figure: yes
```

All twenty pilot seeds give the same hourly rows in both, to the last digit. Everything
added since Chapter 2, the plant's files, the rules, the signal layer with its noisy
process values, the scenario machinery, the second seam at the line's exit, changed
nothing in the model for this line. The comparison is therefore Chapter 2's, number for
number, and its verdict holds for the complete twin: on all three figures, the 90 %
interval of the difference lies inside the margin, and the twins are equivalent. A test
in `twin2-app/tests/compare.rs` keeps the identity for two seeds:

```rust
#[test]
fn the_complete_twin_gives_the_rows_of_the_core_alone() {
    for seed in [7, 42] {
        let twin = run_twin("line1", seed, 3.0, false);
        assert_eq!(twin.rows, run_core(seed, 3.0), "seed {seed}");
    }
}
```

The identity is stronger evidence than the equivalence, and cheaper: four runs of three
hours instead of 269 of nine. It holds only as long as version 2 keeps Chapter 2's
streams, though. A change that draws one more random number somewhere, a new failure
mode or a noisy sensor that shares a stream, breaks the identity, and then the
equivalence test is what remains. That is why the program runs both.

## The two modes against each other

The physical mode is a different model of the same line, and the plan asked that the
KPIs of both agree "within known bounds". Here the question differs from the last
section's in one way that matters a great deal: the two modes share their random
numbers. The same seed gives the same cycle times, failures and repairs in both,
because the streams belong to the stations and the stations are the same code. A seed
is a pair of runs that differ only in how parts move, and the experiment compares each
pair, Chapter 2's common random numbers.

```rust
// Discrete runs side by side; physical ones in turn (Chapter 11).
let run_pairs = |seeds: &[u64]| -> Vec<(Replication, Replication)> {
    let discrete = replicate(seeds, |seed| run_twin(plant, seed, hours, false));
    let physical = seeds.iter().map(|&seed| {
        let run = run_twin(plant, seed, hours, true);
        eprintln!("physical, seed {seed}: {:.0} s", run.wall_s);
        run
    });
    discrete.into_iter().zip(physical).collect()
};
```

```rust
let differences = |pairs: &[(Replication, Replication)]| -> Vec<[f64; 3]> {
    pairs
        .iter()
        .map(|(d, p)| {
            let (d, p) = (window.measure(&d.rows), window.measure(&p.rows));
            std::array::from_fn(|f| p[f] - d[f])
        })
        .collect()
};
```

The discrete runs go side by side on worker threads, as in the last section; the
physical ones go one after another, because they share Avian's compute pool, and side by
side they finish later (Chapter 11). Each pair gives one difference per figure, and the
test is on the mean of the differences: `Difference::paired`, from Chapter 2's
statistics. A pilot sizes the experiment, with the paired version of Chapter 2's
formula:

```rust
/// Pairs for an equivalence test on paired replications (the same seeds in
/// both models), when the true difference is zero and the differences have
/// standard deviation `sd`: Chapter 2's `replications_needed` without its
/// factor 2, because one sample of differences replaces two samples.
pub fn pairs_needed(sd: f64, margin: f64, alpha: f64, power: f64) -> usize {
    let z = normal_quantile(1.0 - alpha) + normal_quantile(0.5 + power / 2.0);
    ((z * sd / margin).powi(2)).ceil() as usize
}
```

The margins are the same as for the versions: the physical mode should describe the
line as closely as version 2 describes Volume 1's line. They were fixed in the program
before its first run.

```sh
cargo run -p twin2-app --bin twin2-compare -- modes
```

```text
The discrete mode against the physical mode, plant line1
each replication: 8 h after a 1 h warm-up, the same seed in both modes
margins fixed in advance: throughput 2 %, lead time 5 %, WIP 5 %

pilot, 8 pairs; pairs needed for 80 % power:
  throughput 1, lead time 1, WIP 3 -> 8 pairs

throughput, parts/h   discrete 52.89   physical 53.14
  difference +0.25, 90 % CI (+0.19, +0.31), margin +/- 1.06: equivalent
lead time, min        discrete 9.76   physical 9.72
  difference -0.04, 90 % CI (-0.05, -0.03), margin +/- 0.49: equivalent
WIP, parts            discrete 8.88   physical 8.95
  difference +0.08, 90 % CI (-0.08, +0.23), margin +/- 0.44: equivalent

Little's law, mean of 8 runs: discrete L = 8.82, lambda * W = 8.75; physical L = 8.83, lambda * W = 8.75
pairs whose hourly rows are the same in both modes: 0 of 8
wall time per replication: discrete 0.6 s (side by side), physical 198 s (one at a time)
8 pairs; equivalent on every figure: yes
```

The modes are equivalent on every figure, by a wide margin, from eight pairs. The
pilot asked for at most three, where the comparison with Volume 1 needed 269
replications per model: in each pair the same failures hit the same stations at the
same moments, and what is left to compare is small and steady. Little's law balances in
both modes, too.

Small and steady is a clue, though. The throughput's interval, (+0.19, +0.31), does not
contain zero: the physical mode makes a quarter of a part an hour more than the discrete
one, a difference too steady to be chance, and none of the eight pairs has the same
hourly table in both modes.
The transport is not the cause. The discrete mode ticks every half second and ends a
cycle at the first tick at or after its time (Chapter 11), so every cycle lasts a
quarter of a second longer than drawn, on average; the physical mode ticks at 1/64 s.
At the Mill, the bottleneck, a quarter of a second on a cycle of 55 s is 0.45 %, a
quarter of a part an hour at 53. The plant `line1-fine` is line 1 with the physical
mode's step in its line file, for both modes:

```toml
# 1/64 s, the physical mode's step, in the discrete mode too. The model ends a
# cycle at the first tick at or after its time, so Line 1's half-second tick
# ends every cycle a quarter of a second late on average; at the physical
# step the two modes differ only in how they move parts.
step_s = 0.015625
```

```sh
cargo run -p twin2-app --bin twin2-compare -- modes --plant line1-fine --pilot 3
```

```text
The discrete mode against the physical mode, plant line1-fine
each replication: 8 h after a 1 h warm-up, the same seed in both modes
margins fixed in advance: throughput 2 %, lead time 5 %, WIP 5 %

pilot, 3 pairs; pairs needed for 80 % power:
  throughput 0, lead time 1, WIP 0 -> 3 pairs

throughput, parts/h   discrete 53.62   physical 53.62
  difference +0.00, 90 % CI (+0.00, +0.00), margin +/- 1.07: equivalent
lead time, min        discrete 9.69   physical 9.69
  difference +0.00, 90 % CI (+0.00, +0.00), margin +/- 0.48: equivalent
WIP, parts            discrete 9.46   physical 9.46
  difference +0.00, 90 % CI (+0.00, +0.00), margin +/- 0.47: equivalent

Little's law, mean of 3 runs: discrete L = 8.91, lambda * W = 8.83; physical L = 8.91, lambda * W = 8.83
pairs whose hourly rows are the same in both modes: 2 of 3
wall time per replication: discrete 17.6 s (side by side), physical 196 s (one at a time)
3 pairs; equivalent on every figure: yes
```

At the same step, the differences vanish: every figure agrees to the second decimal, and
two of the three seeds write the same hourly table in both modes, to the last digit the
CSV file holds. The third differs in one cell of its 63, the average lead time after
seven hours: 10.63 minutes in the discrete mode, 10.64 in the physical one, and equal
again an hour later. Every count agrees in every hour, and so does the report at the end
of the run; somewhere before that hour, a belt timed one part's arrival a fraction of a
second differently from the queue. On line 1, then, the transport moves the results by
less than the CSV file's rounding, and the step moves them by a quarter of a part an
hour. That is the "known bound" between the modes the plan asked for, well inside the
margins. The bound belongs to this line, though. Where a station chooses among the parts
waiting on its belt, only the front part of a physical belt has arrived (Chapter 8), and
a dispatch rule sees a different queue; where the robot cell decides the throughput, the
discrete mode needs its calibrated model of the cell (Chapter 11). Exercise 2 runs the
comparison there. The fine step has its price in the discrete mode: a replication took
17.6 s instead of 0.6 s, still eleven times faster than the physical mode's 196 s.

## What the whole twin costs

The plan asked for one more measurement: the discrete mode's speed, on an idle machine,
with a profile. The chapters had measured it as they went. An eight-hour shift took 0.8
s when the twin started from Volume 1's code and 0.9 s with the signal layer (Chapter
6); the reports printed in Chapters 1 and 2 say 1.2 and 2.2 s, wall times that depend on
what else the machine is doing. On an idle machine, before the change below, the
complete twin took 0.96 s:

```sh
cargo run -p twin2-app --bin twin2-headless -- --hours 8 --seed 42 --report
```

```text
Simulated 8 h (seed 42) in 0.96 s of wall time: 30070x real time
```

Fast enough for most uses, but where does the time go? A sampling profiler answers
without changing the program. On macOS, `sample PID 8` records the stacks of a running
process every millisecond for eight seconds; on Linux, `perf record -g` does the same.
Sampling a 200-hour run gave a surprise: of the main thread's samples, 43 % were inside
Bevy's multithreaded executor, coordinating threads for a schedule with almost nothing
to do.

The core had switched `FixedUpdate`, where the tick runs, to the single-threaded
executor, as Volume 1 did. But every fixed step also runs `FixedFirst`,
`FixedPreUpdate`, `FixedPostUpdate` and `FixedLast`. The twin adds nothing to them in
the discrete mode; Bevy does. `bevy_time` puts one system into `FixedPostUpdate`,
`signal_message_update_system`, which tells the message queues that a fixed step has
run, so that messages are not cleared before the fixed systems have read them (in a
window, every group of gizmos adds one to `FixedFirst` and one to `FixedLast`). The
system sets one field. The multithreaded executor skips an empty schedule, but for one
system it opens a scope on the compute pool, hands the system to a worker and waits for
it, 7,200 times per simulated hour. Chapter 2 had met the same cost in its replications
and switched all five schedules for its own program, and Chapter 7 did it for the
physical mode. The core itself never had. Now it does:

```rust
// A tick is a short chain of small systems over a handful of
// entities: far too little work to spread over threads. The
// single-threaded executor skips the coordination overhead; it made
// headless runs three to four times faster on the author's machine.
// The other four fixed schedules run as often. In the discrete mode
// they hold only a few of Bevy's own systems (`FixedPostUpdate` one
// that tells the message queues a fixed step ran), and on the default
// executor they cost more than the tick (Volume 2, Chapter 20), so
// they get it too.
for schedule in [
    FixedFirst.intern(),
    FixedPreUpdate.intern(),
    FixedUpdate.intern(),
    FixedPostUpdate.intern(),
    FixedLast.intern(),
] {
    app.edit_schedule(schedule, |schedule| {
        schedule.set_executor(SingleThreadedExecutor::new());
    });
}
```

```text
Simulated 8 h (seed 42) in 0.43 s of wall time: 66623x real time
```

The same report, to the last digit, in less than half the time; every test of
`twin2-core`, the golden recording included, passes unchanged, because no system of the
twin runs in those four schedules, and Bevy's only sets a flag. The executor decides
how systems run, not what they compute. The physical mode, which had the fix since
Chapter 7, is unchanged.

A second profile shows where the time goes now. Two fifths of it is the signal layer,
which samples 55 signals, adds their noise and judges their quality at every half-second
step, whether anyone reads them or not; a fifth of it alone is the simulation source's
sampling. Another fifth is `ask_service`, the maintenance question of Chapter 4, and
nine tenths of that is not the question but its setup: `ask_service` is an exclusive
system that builds a new `QueryState` with `world.query` at every tick, which matches
the query against every archetype each time, and the `line_clock` it calls does the
same. The transfers, the core of Volume 1's model, take a tenth. Caching the query is
Exercise 1. None of it matters for a shift. All of it would, for a year of many seeds.

On the same idle machine, the same shift and the other configurations:

| Run of line 1, seed 42 | Wall time | Times real time |
|---|---|---|
| Volume 1's twin, 8 h | 0.64 s | 45,000 |
| version 2 before the fix, 8 h | 0.96 s | 30,000 |
| version 2, discrete, 8 h | 0.42 s | 69,000 |
| version 2, discrete at 1/64 s (`line1-fine`), 1 h | 1.67 s | 2,150 |
| version 2, physical, 1 h | 21.4 s | 168 |

The complete twin now runs a shift faster than Volume 1's twin, which does a fraction of
its work but still hands Bevy's system to another thread at every fixed step: Volume 1's
code is left as it is, as decision 7 of the plan requires, and its `twin-core` has the
same one-line setting. A year of line 1, 8,760 hours, takes about eight minutes in the
discrete mode and two days in the physical one. That ratio, more than the speed of
either, is why the discrete mode answers the questions of capacity and the physical one
is kept for the questions of geometry.

## Putting it together: a month, a closer look, a PLC

A study with the twin moves between its modes and front ends as the question narrows.
Here is one, with the binaries alone, from `volume-2/code`.

### A month in the discrete mode

The question starts wide: what does line 1 deliver in a month, and where does it lose
output? A month is 720 simulated hours, and the run saves its final state:

```sh
cargo run -p twin2-app --bin twin2-headless -- --hours 720 --seed 42 --report \
    --save month.scn.ron
```

```text
Plant line1: Line 1 - pump housings, 5 stations, loaded in 0.01 s
Simulated 720 h (seed 42) in 38.22 s of wall time: 67819x real time

Line KPIs after 720.0 h
  output        39139 good, 1601 scrapped, 979 failures
  throughput    54.4 parts/h
  lead time     9.5 min (average)
  WIP           8 now, 8.86 average
  line OEE      74.7 %
  Little's law  L = 8.86, lambda * W = 8.86

station   avail   perf   qual    OEE   util starved blocked fails
Saw       96.6%  58.6%  99.5%  56.3%  63.3%    0.0%   33.2%   231
Mill      90.2%  85.8%  99.0%  76.6%  86.4%    1.9%    2.0%   433
Drill     97.8%  64.1%  99.5%  62.4%  69.9%   26.7%    1.2%   170
Wash      98.2%  49.4% 100.0%  48.5%  54.3%   43.7%    0.2%    89
Inspect   99.5%  41.8%  98.0%  40.8%  46.6%   52.9%    0.0%    56

Hourly KPIs written to twin2_kpis.csv
Scenario saved to month.scn.ron: run 1 at 720.0 h, format 2
```

A month took 38 seconds. The line made 39,139 good parts, 54.4 an hour, close to the
54.9 of the replications above; the Mill, with 433 of the month's 979 failures, worked
86.4 % of the time, the bottleneck as in Volume 1, with the Saw blocked behind it a
third of the time. Over a month, Little's law balances to the second decimal: the line
is in its steady state. The last line is the month's end, saved.

### The next shift, two ways

The saved state is the line as it stands at the end of the month: parts on the belts,
stations in the middle of their cycles, the Mill's age. From there, branches answer a
what-if for the next shift, each with its own random inputs (Chapter 3). Suppose the
Mill's tools wear, so that its failures come more often the longer it runs. The plant
`line1-wear` is line 1 with that wear (Chapter 4), and `line1-rules` the same with a
rule file that services the Mill; their line files differ in that one line, and both
have line 1's stations, so the month's state loads into either:

```sh
cargo run -p twin2-app --bin twin2-headless -- --plant line1-wear \
    --scenario month.scn.ron --branches 40 --hours 8
cargo run -p twin2-app --bin twin2-headless -- --plant line1-rules \
    --scenario month.scn.ron --branches 40 --hours 8
```

```text
Plant line1-wear: Line 1 - pump housings, 5 stations
Scenario month.scn.ron: "month", run 1 at 720.0 h, format 2
40 branches of 8 h, branch seeds 1 to 40, in 3.3 s of wall time
  good parts      mean  441.1, sd  25.7, min  382.0, max  509.0
  failures        mean   10.5, sd   2.5, min    3.0, max   17.0
  lead time, min  mean    9.5, sd   0.5, min    8.4, max   10.5

Plant line1-rules: Line 1 - pump housings, 5 stations
Scenario month.scn.ron: "month", run 1 at 720.0 h, format 2
40 branches of 8 h, branch seeds 1 to 40, in 3.2 s of wall time
  good parts      mean  442.3, sd  17.6, min  394.0, max  474.0
  failures        mean    8.7, sd   2.3, min    4.0, max   16.0
  lead time, min  mean    9.4, sd   0.4, min    8.7, max   10.4
```

The service rule does not raise the output of a shift: 442 good parts on average against
441, a difference far inside the spread. It changes the spread. With services the line
has almost two failures fewer per shift, the worst of the forty shifts makes 394 parts
instead of 382, and the best 474 instead of 509, because the planned stops fall into the
good shifts too. Both plants drew the same forty branch seeds, so Chapter 2's paired
comparison would put an interval on each of these differences; whether the trade is
worth making is the plant's decision, and the twin's job is to show it.

### A closer look in the physical mode

A queue cannot show what happens on the belt in front of the Mill. The physical mode
can, and the line's watch (Chapter 10) reports a jam when a board falls across the
belt twenty minutes into the hour:

```sh
cargo run -p twin2-app --bin twin2-headless -- --hours 1 --seed 42 --report \
    --physical --obstacle-at 20
```

```text
Plant line1: Line 1 - pump housings, 5 stations, loaded in 0.01 s
Physical mode: conveyors as belts in Avian, 64 steps/s
Simulated 1 h (seed 42) in 20.47 s of wall time: 176x real time

Line KPIs after 1.0 h
  output        27 good, 1 scrapped, 1 failures
  throughput    27.0 parts/h
  lead time     5.8 min (average)
  WIP           5 now, 5.92 average
  line OEE      37.1 %
  Little's law  L = 5.92, lambda * W = 2.64

station   avail   perf   qual    OEE   util starved blocked fails
Saw       90.0%  27.8% 100.0%  25.0%  25.9%    0.0%   64.1%     1
Mill     100.0%  30.2% 100.0%  30.2%  33.9%   66.1%    0.0%     0
Drill    100.0%  27.0% 100.0%  27.0%  30.7%   69.3%    0.0%     0
Wash     100.0%  22.8% 100.0%  22.8%  26.2%   73.8%    0.0%     0
Inspect  100.0%  21.0%  96.4%  20.2%  23.6%   76.4%    0.0%     0

The line's watch:
   20.1 min  Mill: part 29 jammed on the infeed belt, 1.71 m before the stop, held by obstacle

Hourly KPIs written to twin2_kpis.csv
```

The run is Chapter 10's, to the last digit but the wall time: twenty minutes in, the
watch finds part 29 jammed 1.71 m before the Mill's stop, held by the obstacle; from
then on nothing reaches the Mill, the line makes 27 good parts in the hour instead of
63, and Little's law no longer balances, because a jammed line is not in a steady state.
The discrete mode cannot show this at all: its conveyor is a queue, and a queue does not
jam.

### The robot cell under a PLC

The last step hands a machine to a controller outside the twin. The plant
`line1-commissioning` gives the robot cell to whoever writes its actuators over Modbus
(Chapter 19); OpenPLC Runtime 4 runs Chapter 19's program, polling the twin as remote
I/O. The headless binary serves the physical twin at real time, for three minutes:

```sh
cd crates/ch19-commissioning/openplc && ./openplc.sh upload && cd -
cargo run -p twin2-app --bin twin2-headless -- --plant line1-commissioning --serve \
    --physical --speed 1 --hours 0.05 --modbus 0.0.0.0:5020 --modbus-watchdog 1 \
    --report
```

```text
Serving Modbus TCP at 0.0.0.0:5020
Line KPIs after 0.1 h
  output        35 good, 1 scrapped, 0 failures
  throughput    700.0 parts/h
  lead time     0.9 min (average)
  WIP           26 now, 17.69 average
  line OEE      63.0 %
  Little's law  L = 17.69, lambda * W = 10.76

station   avail   perf   qual    OEE   util starved blocked fails
Saw      100.0%  84.8% 100.0%  84.8%  93.8%    0.0%    6.2%     0
Mill     100.0%  86.4% 100.0%  86.4%  98.9%    1.1%    0.0%     0
Drill    100.0%  79.9% 100.0%  79.9%  90.0%    6.5%    3.5%     0
Wash     100.0%  60.9% 100.0%  60.9%  68.7%   15.8%   15.5%     0
Inspect  100.0%  46.2%  97.3%  45.0%  51.8%   16.1%   32.1%     0

Client writes: cell.arm 3484, cell.quill 3484, cell.vacuum_valve 3484
```

The PLC ran the cell: the Modbus master wrote each of its three actuators 3,484 times in
three minutes, twenty times a second, and the line made 35 good parts, 700 an hour.
Inspect was blocked a third of the time, because the PLC's sequence picks a part every
5.4 s, where the twin's own needs 4.3 (Chapter 19 measured both, and found why). Three
minutes are far from a steady state, so Little's law does not balance here either. The
binary is the one of the first step; the plant, the mode and the server are choices made
at startup.

## Crates and process

The twin's crates, with what each holds and the chapters that built it; the lines are
every Rust file of the crate, its tests included, counted the way Volume 1's 2,656 were:

| Crate | Contents | Chapters | Lines |
|---|---|---|---|
| `twin2-core` | the model, the tick, the transport and the line's exit, the plant's signals, the discrete cell and vehicles | 1–4, 6, 8, 9, 11, 12, 19, 20 | 5,558 |
| `twin2-scenarios` | the plant's files, the loading state, scenarios and their migrations | 1, 3, 11 | 2,732 |
| `twin2-control` | built-in rules, the scripting host, routing to external controllers | 4, 6 | 1,497 |
| `twin2-signals` | sensors, actuators, quality, the tag map, sources, faults on purpose | 6, 19 | 3,382 |
| `twin2-io` | the tokio runtime, drivers and their supervisor, link state | 5 | 1,129 |
| `twin2-protocols` | OPC UA, Modbus, MQTT, the node drivers, a controller in the loop | 13, 14, 16, 19 | 6,226 |
| `twin2-recording` | MCAP recording and replay | 17 | 3,242 |
| `twin2-physics` | the physics step, belts, the robot cell, the watch, vehicles, the cell as remote I/O | 7–12, 19 | 7,007 |
| `twin2-messages` | `no_std` messages shared with the firmware | 14 | 691 |
| `twin2-viz` | Volume 1's view as plugins, the signal panel, the physical view | 1, 3, 6, 8–10, 20 | 2,170 |
| `twin2-app` | the binaries, the terminal dashboard, the options, `twin2-compare` | 1, 3, 4, 6, 8–17, 19, 20 | 6,201 |
| `twin2-edge` | the headless binary for a Raspberry Pi | 16 | 207 |
| `twin2-node`, `-logic` | the station node's firmware (in `code/firmware/`) | 14 | 809 |
| `twin2-cell`, `-logic` | the robot cell's control firmware (in `code/firmware/`) | 19 | 1,046 |

Together, 41,897 lines and 326 tests, where Volume 1's twin had 2,656 lines. The
growth is the volume's subject, not bloat: every row is a capability with its own
chapter, and every crate can be used without the ones that depend on it. Three rules
kept it workable.

- **The core comes first, and stays small in its dependencies.** `twin2-core` uses a
  slim Bevy (Chapter 16), `bevy_rand`, `rand_distr` and the signal layer, which knows
  nothing of production lines; it knows no file format, no protocol and no physics
  engine. The crates above it depend on it, never the other way round, and its tests
  run without a window or a network.
- **Each chapter's piece goes into the crate it belongs to, with a test.** The chapter
  crates (`chNN-*`) teach with small examples; the twin's crates keep what the twin
  needs, and the chapter's text shows the twin's version in its last section.
- **No piece needs a crate that might miss a Bevy release, unless the piece is
  optional.** Copper has no Bevy 0.20 release yet, and the twin does without it.
  Chapter 12's mobile robots, whose crates came nineteen days after Bevy, stay in the
  chapter's crate, and the twin's vehicles keep their track. A crate that misses the
  cutoff takes its piece out of the twin, not the twin out of the book.

The twin's version is the workspace's, 0.1.0, and this preliminary release is tagged
`volume-2-twin-0.1.0`. Volume 3's crates depend on the twin at that tag and never edit
these crates; a fix that Volume 3 needs comes back here as release 0.1.1 and a tag of
its own. The final release, after the cutoff, is 1.0.0.

## What the capstone leaves out

- **Chapter 18's pieces.** The robots chapter adds none (decision 27 of the plan): the
  twin's robot cell is Chapter 9's arm in Avian, and a `ZenohSource` or a ROS 2
  subscription can feed its joint signals the day the line has a robot on the network.
- **The vehicles in the signal layer.** Chapter 12 left open how much of the vehicles'
  control the twin needs. For now, none: no controller outside the twin drives them in
  any of this volume's uses, and their fleet manager stays inside, a fixed dispatcher.
  Signals for them are Exercise 4; VDA 5050, the interface between a fleet manager and
  its vehicles, waits for a plant whose vehicles speak it.
- **Switching modes at run time.** A scenario saved in one mode loads only into that
  mode (Chapter 11). A study that needs both runs both.
- **Real-time control and safety,** which stay in the controllers (Chapters 6 and 19).
- **Production hardening:** authentication on the servers, TLS and over-the-air updates
  on the ESP32 (decision 17 of the plan).
- **The engineering tools:** the workbench, the schematic, several operators. That is
  Volume 3.
- **Any change to Volume 1's code,** and any attempt to match it run for run.

## When not to build the whole twin

- **When one piece answers the question.** A capacity study needs `twin2-core` in the
  discrete mode, which is what `ch02_compare_twins` runs. An operator panel needs the
  signal layer and a protocol, not physics. Each crate of the twin works without the
  ones above it.
- **When geometry does not decide the answer.** The physical mode costs a few hundred
  times the discrete one per simulated hour. Use it for jams, reach, collisions, the
  cell's sequence, and calibrate the discrete mode from it (Chapter 11).
- **When you cannot afford to follow Bevy.** Twelve crates and the firmware's move with
  each Bevy release, and every third-party crate in them must move too (Chapter 18's
  missing section shows what that means, and Chapter 12's mobile robots waited nineteen
  days for theirs). A twin that must run unchanged for years is safer as a smaller
  program.

## What Volume 3 adds

Volume 3 builds on this twin, at the tag this chapter describes, and replaces what
Volume 1 built by hand with the crates that do the job: a docked egui workbench with the
inspector, trends and tables, file dialogs, localization and input actions
(`twin2-workbench`); touch input for the camera, station models from CAD files with
colliders, and a realistic view beside the engineering one (`twin2-viz-extras`); console
commands and BRP tools (`twin2-studio`); several operators sharing one twin
(`twin2-net`); and a 2D schematic, if its vector crates follow Bevy 0.20. It adds crates
beside these ones rather than changing them, and it relies on refactorings 1, 5, 7 and
10 as they are. A fix that Volume 3 needs comes back here, as a new release of the twin.

## Common pitfalls

- **Comparing one run of each version.** Seed 42 gave Volume 1's twin 478 good parts and
  version 2's 421; the versions are equivalent. Compare distributions, never runs.
- **Independent seeds where common ones are possible.** When two models share their
  random streams, pair the runs by seed: the same precision takes a fraction of the runs.
- **Margins chosen after the results.** Fix them in the program before the first run,
  as `FIGURES` does, or the test proves nothing.
- **Trusting an executor default for tiny schedules.** Bevy's multithreaded executor
  pays to coordinate threads even for a single small system, and Bevy puts such systems
  into schedules you never touched; a fixed step that runs thousands of times per second
  of wall time pays it each time. Profile before you assume.
- **A query built in every call.** `world.query` in an exclusive system that runs every
  tick matches archetypes every tick. Keep the `QueryState`.
- **Physical replications side by side.** They compete for Avian's compute pool and
  finish later than one at a time.
- **A seam cut in advance.** Make the structural change when a piece needs it, behind a
  test that pins the old behavior.

## Summary

- Version 2 is Volume 1's twin rebuilt by the pieces of this volume, in twelve crates
  and four firmware crates, from a tagged copy that left Volume 1's code untouched.
- Twelve refactorings made room for the pieces, each when a chapter needed it, each
  behind a test that pinned the old behavior. The last two put the view into a plugin
  group and the line's state on the line entity.
- The core meets the other crates at a few seams: the transport and the line's exit,
  the controllers, the configuration and what a scenario saves, and the source of each
  signal. The twin's uses, shadow mode, virtual commissioning and hardware in the loop,
  are combinations of choices at those seams.
- The complete twin gives, seed for seed, the rows of `twin2-core` alone, and is
  equivalent to Volume 1's twin on throughput, lead time and WIP, with margins fixed in
  advance.
- The two modes share their random numbers, so they are compared in pairs, which takes
  a handful of seeds where independent runs would need hundreds. They are equivalent on
  line 1, and at the same step they agree to the rounding of the hourly table: what
  separates them there is the discrete mode's half-second tick, not the transport.
- A profile of the whole twin found one of Bevy's systems, which sets a flag, handed to
  another thread at every fixed step; the single-threaded executor on all five fixed
  schedules made the discrete mode more than twice as fast without changing a sample.

## Exercises

1. **Cache the queries.** Make `ask_service` and `line_clock` keep their `QueryState`
   instead of building one per call, and measure the eight-hour shift again. Check that
   the golden recording still passes.
   *Hint:* in Bevy 0.20, `&mut QueryState<D, F>` is a system parameter that can sit next
   to `&mut World` in an exclusive system; `line_clock`, which other code calls with only
   a world, can take the line entity from a resource that `spawn_line` writes.
2. **The fast line in both modes.** Run `twin2-compare modes --plant line1-fast-calibrated
   --hours 2 --warmup-hours 1` and compare its verdict with Chapter 11's table. Then run
   it on `line1-fast`, whose discrete mode has no model of the robot cell. Which figure
   fails first, and by how much?
   *Hint:* both plants step at 1/64 s, so a discrete hour takes seconds, not a tenth of
   one; start with `--pilot 4`.
3. **Profile the physical mode.** Sample an hour of `twin2-headless --physical` and find
   the three most expensive systems. How much of the time is Avian's step, and how much
   the twin around it?
   *Hint:* `sample PID 10 -file out.txt` on macOS or `perf record -g` on Linux; the
   physical mode's step is 1/64 s, so a profile of ten seconds covers 640 steps per
   second of wall time.
4. **Vehicles as signals.** Give each of Chapter 12's tote carriers signals: its position
   along the track as a sensor, and a "go" permissive as an actuator that a controller
   outside the twin can write.
   *Hint:* Chapter 9 mounts the robot cell's signals on the cell's entity; do the same on
   each vehicle, and add rows to the tag map only for the ones a protocol should reach.
5. **When the test should fail.** Run `twin2-compare versions --plant line1-scripted`,
   whose every decision goes through a Rune file that does what Volume 1's rules do, and
   then `--plant line1-rules`, with due dates, a wearing mill and its service rule. What
   do the identity line and the verdict say for each, and which result is a bug?
   *Hint:* Chapter 4 showed that `line1-scripted` reproduces `line1` byte for byte;
   `line1-rules` is a different line, and an equivalence test that passed for it would
   be the worrying result.
