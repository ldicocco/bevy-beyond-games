# Saving Scenarios

> [!NOTE]
> **Sketch, 15 October 2026.** Part II, second chapter. Builds on Volume 1, Chapters
> 15 (world serialization, snapshots and entity remapping) and 27 (the twin), and on
> Chapters 7, 11 and 13. Crates: `moonshine-save` 0.8; Avian's `serialize` feature
> for physics state. Bevy 0.20 status: `moonshine-save` 0.8.0 released for 0.20 (11
> October); the physics section waits for Avian, whose 0.20 release is promised for
> 17–18 October. Plan: Sections 5.1, 7.2, 9.3 (items 1, 5 and 6) and 9.5.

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

Two things are new compared with Volume 1's snapshot. The twin's random streams must
be saved with it, or a resumed run is a different run. And in the twin's physical
mode, the state of the physics simulation is part of the model: bodies have positions
and velocities, some are asleep, and a gripper's joint holds a part.

**In this chapter you will learn:**
- the difference between a configuration, a state and a scenario
- how `moonshine-save` decides what is saved and what is unloaded, compared with
  Volume 1's snapshots
- why entity references must be mapped, and which fields of the twin need it
- how to resume a run exactly, and how to branch many runs from one state
- what a physics scenario must store, and what Avian can rebuild
- when to save, and how to keep old scenario files loadable

## Configuration, state, scenario

|  | Example | Changes | Lives in |
|---|---|---|---|
| Configuration | stations, cycle times, layout, tag map | when engineers edit it | TOML assets (Chapter 7) |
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
- Refactoring 5: the same mapping serves replication (Chapter 33).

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

With `bevy_rand` (Chapter 11), generators are reflected components that can be
serialized, so resuming means including them, and branching means reseeding them
after the load.

Plan:
- A test for resume: two hours, save, load, one more; compare with three straight.
- Branching: a new run seed per replication, spread through seed relationships.

## Physics scenarios

Plan:
- What must be stored (Section 7.2): positions and rotations, linear and angular
  velocities, which bodies sleep, joint state (a gripper's fixed joint exists only
  while it holds a part), motor targets. In Avian 0.7 these are `Position`,
  `Rotation`, `LinearVelocity`, `AngularVelocity`, `Sleeping` and the joint
  components; check names and `serialize` support in the 0.20 release.
- What can be rebuilt: colliders from the configuration and from meshes (Chapter 10),
  mass properties, the broad phase, contact pairs.
- What is lost: contact and solver caches. A restored run is a valid continuation but
  may drift from the uninterrupted one; measure it and say so (Chapter 17).
- Joints are entities that reference two bodies: entity mapping again. Save between
  physics steps, never inside one.

## When to save

Plan:
- At a tick boundary: pause (`SimState::Paused`), save, resume; autosave checkpoints
  for long runs; saves triggered from outside through BRP (Volume 1, Chapter 17) or
  a console command (Chapter 6).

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
- `ch08_scenarios` (headless): a three-station line runs for two simulated hours and
  is saved; a fresh app spawns unrelated entities, loads the file and continues. The
  output shows the entity map, a resumed run that matches an uninterrupted one, and
  twenty branched runs with the spread of their throughput.
- `ch08_physics_snapshot` (headless, Avian): parts on a belt and a gripper holding
  one, saved in motion, restored, and compared step by step with an uninterrupted run.

## The twin, version 2

Plan:
- `twin2-scenarios` saves and loads what-if scenarios in both modes (Section 9.5):
  the model marked `Save`, the view marked `Unload`, the streams of Chapter 11, and
  physics state in the physical mode.
- Entity mapping for `WorkSlot` and `Carried` (Section 9.3, item 5); a loaded scenario
  rebuilds the line like a configuration change (item 6, Chapter 7).
- Save and load in the workbench (Chapter 2, with `rfd` dialogs); a headless option
  that branches a batch of runs from one scenario.

## When not to use moonshine-save

Plan:
- A checkpoint or a test fixture inside one program: Volume 1's `DynamicWorldBuilder`
  takes a few lines and no crate.
- A headless model in which everything is state: there is no view to separate.
- Scenarios exchanged with other tools: a reflected world is tied to your type paths;
  define a schema and load it like configuration (Chapter 7).
- Keeping several users in sync is replication (Chapter 33), not saving.

> [!IMPORTANT]
> **Open questions.** Check `moonshine-save` 0.8 against its README: trigger and
> event names, whether a load despawns existing `Save` entities or only `Unload`
> ones, how it uses `bevy_world_serialization`, and where files are written. Check
> that `MapEntities` reaches entities inside collections, and that `bevy_rand`
> generators round-trip through a save with identical output afterward. For physics:
> Avian 0.20's serializable components, entity mapping for joints, and how far a
> restored run drifts. Risks: Avian's release date; scenario files that break with
> every refactoring of `twin2-core` unless versioning comes first. Fallback: if Avian
> misses the cutoff, the physics section moves with Part IV to the next edition
> (Section 10) and the chapter covers the discrete mode; if `moonshine-save` fell
> behind, Volume 1's snapshot code with the same model and view split.
