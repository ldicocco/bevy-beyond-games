# Chapter 3 · Saving Scenarios

> [!NOTE]
> **Sketch, 15 October 2026.** Part I, third chapter. Builds on Volume 1, Chapters
> 15 (world serialization, snapshots and entity remapping) and 27 (the twin), and on
> Chapters 1 and 2. Crates: `moonshine-save` 0.8. Bevy 0.20 status: `moonshine-save`
> 0.8.0 released for 0.20 (11 October); can be written now. Plan: Sections 5.1, 9.3
> (items 1, 5 and 6) and 9.5.

A what-if study starts from a state, not from an empty plant. "The mill breaks down
at 10:40 with three parts waiting in front of it: how long until the line recovers,
and would a second repair crew help?" To ask that question you have to bring the twin
into that state, keep it, and start from it again and again: once per alternative,
and many times per alternative with different random draws. A saved state that you
can return to and branch from is a **scenario**.

Volume 1, Chapter 15 built the mechanism. `DynamicWorldBuilder` extracted chosen
entities and resources through reflection, a filter kept runtime data out, and
restoring remapped every entity reference, so that conveyors still connected the
right stations in a fresh world. What it left to you were the policies: which
entities belong in a save, what happens to the entities already in the world when you
load, how views and derived data come back. `moonshine-save` packages one consistent
set of answers, borrowed from model-view-controller design: you save the model, and
you rebuild everything else.

One thing is new compared with Volume 1's snapshot: the twin's random streams must
be saved with it, or a resumed run is a different run. The physical mode that Part II
adds brings state of its own, bodies in motion and joints that hold parts; Chapter 11
saves it with the mechanism built here.

**In this chapter you will learn:**
- the difference between a configuration, a state and a scenario
- how `moonshine-save` decides what is saved and what is unloaded, compared with
  Volume 1's snapshots
- why entity references must be mapped, and which fields of the twin need it
- how to resume a run exactly, and how to branch many runs from one state
- when to save, and how to keep old scenario files loadable

## Configuration, state, scenario

|  | Example | Changes | Lives in |
|---|---|---|---|
| Configuration | stations, cycle times, layout, tag map | when engineers edit it | TOML assets (Chapter 1) |
| State | parts in work slots, station status, time to the next failure, the clock, random streams | every tick | components and resources |
| Scenario | a state, the configuration it belongs to, a name and a note | when someone saves | a scenario file |

A scenario refers to its configuration; it does not repeat it. Loading a scenario
against a different configuration is an error to detect, not to paper over: a state
with five stations does not fit a line with six. The scenario therefore records which
configuration it was taken under, by path and by a hash of its content.

## Save the model, rebuild the view

Volume 1's twin is already split: `twin-core` holds the model, and `twin-viz`
decorates the model's entities with meshes, materials and labels. That split is
exactly what saving needs. Meshes, materials, the selected station and the camera are
not part of the plant; they are derived from it and can be derived again. Saved, they
make files larger, break whenever the view changes, and come back as stale
decorations on top of fresh ones.

`moonshine-save` turns the split into two markers. `Save` marks the entities that
form the model, usually as a required component of model types
(`#[require(Save)]`), so a station is saved because it is a station. `Unload` marks
view entities, which are despawned before a load; the view plugin then rebuilds them
from the loaded model, with the same observers or `Added` queries that built them the
first time.

Plan:
- Refactoring 1: a model plugin (types, reflection, relationships, messages) apart
  from the simulation plugin (the tick), so a scenario browser loads without running.
- Derived data stays out (Volume 1, Chapter 15's `skip_serializing`).

## Saving and loading with moonshine-save

Plan:
- Triggers through `Commands` or `World`: `trigger_save` with a `SaveWorld` event
  (for example `SaveWorld::default_into_file`) and `trigger_load` with `LoadWorld`
  (`default_from_file`), handled by the default observers `save_on_default_event`
  and `load_on_default_event`. Names from the crate's README; check 0.8 signatures.
- Selection: allow or block entities, include resources (the clock, KPI
  accumulators), exclude components, and map a component to a serializable stand-in
  when it cannot be saved as it is.
- Under the hood: the crate builds on `bevy_world_serialization`, the `DynamicWorld`
  of Volume 1, Chapter 15 (its README still says `DynamicScene`, the name before
  0.19). A save is a filtered snapshot; a load is a despawn, a write with an entity
  map, and a rebuild. A side-by-side table with Volume 1's snapshot code.
- Where the file is written: in the observer or on a task (check).

## Entity references

An `Entity` is valid only in the world that issued it (Volume 1, Chapter 15).
Relationships map themselves, so the hierarchy, the station-to-line link and the
conveyors' ends survive a load. Plain fields that hold an `Entity` do not, unless you
say so. Volume 1's twin has two of them: `WorkSlot::part`, the part a station is
working on, and the `part` of every `Carried` entry in a conveyor's `load` queue.
Without mapping, a loaded station points at whatever entity now has the old index:
either nothing, which fails several ticks later with a confusing error, or an
unrelated entity, which does not fail at all.

Plan:
- The crate requires `MapEntities`, derived and reflected
  (`#[reflect(Component, MapEntities)]`). For `Conveyor`, the entities sit inside a
  `VecDeque<Carried>`: check that the derive reaches them, or implement it by hand.
- A test that loads into a world with extra entities, so indices shift, and checks
  that every reference points at an entity of the expected kind.
- Refactoring 5: the same mapping later serves replication (Volume 3, Chapter 14).

## Random streams in a scenario

Volume 1's `StationRng` is a plain component without `Reflect`, so no snapshot sees
it. Restore the twin without its streams and every station draws fresh numbers: the
run continues, but it is not the run you saved. Sometimes that is exactly what you
want, and a what-if study needs both kinds of start:

- **Resume** continues where the save left off. The generators' states are part of
  the scenario, and a resumed run matches an uninterrupted one tick for tick.
- **Branch** starts many runs from the same state with new seeds, one per
  replication. That is how you learn the distribution of outcomes from a state,
  instead of a single anecdote.

With `bevy_rand` (Chapter 2), generators are reflected components that can be
serialized, so resuming means including them, and branching means reseeding them
after the load.

Plan:
- A test for resume: two hours, save, load, one more; compare with three straight.
- Branching: a new run seed per replication, spread through seed relationships.

## When to save

Plan:
- At a tick boundary: pause (the run state on the line entity, which `SimState`
  follows; decision 31), save, resume; autosave checkpoints
  for long runs; saves triggered from outside through BRP (Volume 1, Chapter 17).

## Files that outlive the code

A scenario saved today will be opened after the next release, when a component has a
new field or a variant has been renamed. `moonshine-save` says plainly that it does
not support backward compatibility, versioning or validation, so that is your job. The
minimum is cheap: a format version and the configuration's hash in a resource that
every save includes, a check on load that refuses an incompatible file with a clear
message, and a test that loads a scenario file committed to the repository. A change
that breaks old files then fails in continuous integration, not in a meeting.

Plan:
- Which changes old files survive: added fields (check how missing fields load), not
  renamed types (type paths are your API, Volume 1, Chapter 17).

## The example

Plan:
- `ch03_scenarios` (headless): a three-station line runs for two simulated hours and
  is saved; a fresh app spawns unrelated entities, loads the file and continues. The
  output shows the entity map, a resumed run that matches an uninterrupted one, and
  twenty branched runs with the spread of their throughput.

## The twin, version 2

Plan:
- `twin2-scenarios` saves and loads what-if scenarios (Section 9.5): the model
  marked `Save`, the view marked `Unload`, and the streams of Chapter 2.
- Entity mapping for `WorkSlot` and `Carried` (Section 9.3, item 5); a loaded scenario
  rebuilds the line like a configuration change (item 6, Chapter 1).
- Save and load reach the twin the way its run controls do, where a button, a key, a
  test and a remote client all act alike (Volume 1, Chapter 27): a dashboard button
  and a key save to and load from a scenarios folder; command-line flags start the
  headless binary from a scenario, or branch a batch of runs from it; BRP clients
  trigger both (Volume 1, Chapter 17). File dialogs arrive with Volume 3's workbench
  (Volume 3, Chapter 2).

## When not to use moonshine-save

Plan:
- A checkpoint or a test fixture inside one program: Volume 1's `DynamicWorldBuilder`
  takes a few lines and no crate.
- A headless model in which everything is state: there is no view to separate.
- Scenarios exchanged with other tools: a reflected world is tied to your type paths;
  define a schema and load it like configuration (Chapter 1).
- Keeping several users in sync is replication (Volume 3, Chapter 14), not saving.

> [!IMPORTANT]
> **Open questions.** Check `moonshine-save` 0.8 against its README: trigger and
> event names, whether a load despawns existing `Save` entities or only `Unload`
> ones, how it uses `bevy_world_serialization`, and where files are written. Check
> that `MapEntities` reaches entities inside collections, and that `bevy_rand`
> generators round-trip through a save with identical output afterward. Risk:
> scenario files that break with every refactoring of `twin2-core` unless versioning
> comes first. Fallback: if `moonshine-save` fell behind, Volume 1's snapshot code with
> the same model and view split.
