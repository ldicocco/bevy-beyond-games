# Saving Scenarios

A what-if study starts from a state, not from an empty plant. "The mill has been
running for two hours, has broken down twice, and four parts wait in front of it: what
will the next hour bring, and would faster repairs help?" To ask that question you
have to bring the twin into that state, keep it, and start from it again and again:
once per alternative, and many times per alternative with different random draws. A
saved state that you can return to and branch from is a **scenario**.

Volume 1, Chapter 15 built the mechanism. `DynamicWorldBuilder` extracted chosen
entities and resources through reflection, filters kept runtime data out, and
restoring remapped every entity reference, so that conveyors still connected the right
stations in a fresh world. What it left to you were the policies: which entities
belong in a save, what happens to the entities already in the world when you load,
how views and derived data come back. `moonshine-save` packages one consistent set of
answers, borrowed from model-view-controller design: you save the model, and you
rebuild everything else.

Two things are new compared with Volume 1's snapshot. A resumed run is the same run
only if the scenario holds the model's clock and its random streams. And a scenario
file is meant to be opened after the code has changed, so versioning has to come
before the first file is saved, not after the first refactoring breaks them all. The
physical mode of Part II adds state of its own, bodies in motion and joints that hold
parts; Chapter 11 saves it with the mechanism built here.

**In this chapter you will learn:**

- the difference between a configuration, a state and a scenario
- how `moonshine-save` decides what is saved and what a load replaces, and how that
  compares with Volume 1's snapshots
- why entity references must be mapped, how Bevy 0.20 maps them, and what goes wrong
  when one is missed
- why a scenario must hold the model's clock and its random streams, and how to resume
  a run exactly or branch many runs from one state
- when to save, and how to keep scenario files loadable after the code changes

## Configuration, state, scenario

Three kinds of data look alike in a file and behave differently in a program:

| | Example | Changes | Lives in |
|---|---|---|---|
| Configuration | stations, cycle times, layout, tag map | when engineers edit it | TOML and CSV assets (Chapter 1) |
| State | parts in work slots, station status, time to the next failure, the clock, random streams | every tick | components, a few resources |
| Scenario | a state, the configuration it belongs to, a name and a note | when someone saves | a scenario file |

A scenario refers to its configuration; it does not repeat it. Loading a scenario
against a different configuration is an error to detect, not to paper over: a state
with three stations does not fit a line with four, and a state taken with 20-second
belts describes parts that would be somewhere else on 30-second belts. The scenario
therefore records which configuration it was taken under, by name and by a hash of its
content, and the program refuses a file whose hash does not match.

The code of this chapter is in `code/crates/ch03-scenarios`: a library in `src/` (the
line in `line.rs`, its view in `view.rs`, scenario files in `scenario.rs`), two
programs, two committed scenario files in `assets/scenarios/`, and tests. The line is
the twin of Volume 1, Chapter 27 in miniature: Saw, Mill and Drill with nearly the
twin's parameters (the Saw's cycle times vary a little more), conveyors for four parts
and 20 seconds, parts as entities, and Chapter 2's four random streams per station,
keyed on the station's name with `stream_rng` from the crate `ch02-randomness`.

## Save the model, rebuild the view

Volume 1's twin is already split: `twin-core` holds the model, and `twin-viz` decorates
its entities with meshes, materials and transforms. That is exactly the split saving
needs. Meshes, the selected station and the camera are not part of the plant; they are
derived from it and can be derived again. Saved, they make files larger, break
whenever the view changes, and come back as stale decorations on top of fresh ones.

`moonshine-save` turns the split into two marker components. `Save` marks the entities
that form the model, usually as a required component of a model type, so that a
station is saved because it is a station:

```rust
{{#include ../../code/crates/ch03-scenarios/src/line.rs:line_entity}}
```

`Station`, `Conveyor` and `Part` require `Save` in the same way. `Save` itself does not
derive `Reflect`, so it is never written to a file; on load it comes back through the
same `#[require]`. Everything else here is ordinary reflected data, with one addition:
`#[type_path = "line"]` gives every saved type a path of its own choosing,
`line::RunState` instead of `ch03_scenarios::line::RunState`, for reasons the section
"Files that outlive the code" makes plain. Note what sits on the line entity:
`RunState`, whether the line runs, and `SimClock`, the model's own clock. Both are
state, and both travel with a scenario.

`Unload` marks view entities, which a load despawns before it writes the saved state.
The view then rebuilds itself from the loaded model, with the same code that built it
the first time. The chapter's line has no window, so its view is a row of stack lights,
the colored lamp columns on top of real machines, one entity per station:

```rust
{{#include ../../code/crates/ch03-scenarios/src/view.rs:stack_light}}
```

`StackLight` does not derive `Reflect`, so it could not end up in a file even by
mistake: the world serializer skips every component without reflection data. And the
system that builds the lights reacts to `Added<Station>`, whether a station was spawned
by `spawn_line` or written into the world by a load. The section "Observers during a
load" explains why it is a system and not an observer.

![The model's entities require Save and go into the scenario file, together with a header resource; the view's stack lights require Unload and are built again by a system that reacts to every added station, spawned or loaded.](../images/ch03-model-view.svg)

A view can also attach to the model's own entities, as the 3D scene of Volume 1's twin
does: its stations carry `Mesh3d`, `MeshMaterial3d` and a `Transform` next to their
model components. A load despawns them with their entities, and the view decorates the
new ones. But Bevy's mesh, material and transform components are all reflected, so a
save would write them too. Such a view needs a component filter on the save, preferably
an allow-list of the model's types rather than a deny-list of the view's, which grows
with every view.

The plugins are split the same way: `LineModelPlugin` registers the model's types and
runs nothing, `LineSimPlugin` adds the fixed step and the systems of one tick. A tool
that only inspects or compares scenarios needs the first alone, as do the replication
clients of Volume 3; the twin makes the same split (refactoring 1 in the plan of this
series).

## Saving and loading with moonshine-save

### A save

`moonshine-save` 0.8 describes a save as an event. `SaveWorld` carries what to save
and where to write it, and an observer performs it. The chapter's library wraps it in a
function that also writes the scenario's header:

```rust
{{#include ../../code/crates/ch03-scenarios/src/scenario.rs:save}}
```

`SaveWorld::default_into_file(path)` selects every entity with `Save` and writes into a
file; `default_into_stream` takes any `Write` that is also `Send + Sync + 'static`
instead. The builder methods narrow or extend the selection:

- `include_resource::<R>()` adds a resource. None are saved by default: most of Bevy's
  own resources are not safely serializable. The header, `ScenarioInfo`, is one of this
  chapter's.
- `exclude_component::<T>()` leaves one component type out of every saved entity.
- `map_component::<T>(f)` writes a stand-in for a component that cannot be serialized
  as it is; the stand-in exists only for the duration of the save.
- The public fields `entities` (an `EntityFilter`) and `components` and `resources`
  (Bevy's `WorldFilter`) take allow-lists and block-lists directly.

`SaveWorld::<F>::into_file(path)` selects the entities that match another query filter
`F`, and `all_into_file` all of them. Each is an event type of its own, so it needs an
observer of its own, `save_on::<SaveWorld<F>>`; with only the default observers it
silently does nothing. Every save triggers `Saved`, which carries the saved
`DynamicWorld`; with `SaveOutput::Drop`, that event is the only output.

`trigger_save` exists on `Commands` and on `World`. `ScenarioPlugin` adds the observers
that do the work, the crate's `save_on_default_event` and `load_on_default_event`.
`SaveWorld` is a *single event*, an extension from `moonshine-util`: its one observer
takes the event by value, boxed output stream included. Without the observer,
`trigger_save` does nothing, silently; with two of them, the second finds the event
taken and panics. And the observer queues the save as a command, so a save triggered
from a system happens when the system's commands are applied, and one triggered on the
`World` waits for the next `flush`, which `save_scenario` calls.

### A load

Loading is the mirror image, with `LoadWorld` and `trigger_load`. The chapter wraps it
too, for reasons the section "Files that outlive the code" explains:

```rust
{{#include ../../code/crates/ch03-scenarios/src/scenario.rs:load}}
```

`LoadWorld::default_from_file(path)` reads a file; this function passes a
`DynamicWorld` it has already read and checked, through `LoadInput::World`. The type
parameter is the unload filter, and the default, `DefaultUnloadFilter`, is
`Or<(With<Save>, With<Unload>)>`: a load despawns every view entity marked `Unload`
*and every model entity marked `Save`* (the README mentions only the first; the code
and the documentation of `default_from_file` say both). That makes a load a
replacement: the model in the world before the load is gone after it, and entities with
neither marker, a camera, a UI panel, Chapter 2's global generator, stay. When the load
is done, `moonshine-save` triggers `Loaded`, with the entity map from the file's
entities to the new ones.

`load_scenario` returns a `Result`, but only for what it checks before the load;
`moonshine-save`'s own load cannot return one. Its observer queues the work as a
command, and a failing command only writes an error to the log, so `load_scenario`
returns `Ok` even when `write_to_world` fails afterwards. There is no failure event,
so a program that must tell the user why a file did not load has to find out before it
triggers the load.

### Under the hood

Both operations are short functions over the world serialization of Volume 1, Chapter
15. A save, in `save_world`:

1. queries the entities that match the event's filter (`With<Save>`) and the
   `EntityFilter`;
2. builds a `DynamicWorld` with `DynamicWorldBuilder::from_world`, the event's
   component and resource filters, `extract_resources` and `extract_entities`;
3. serializes it as RON with `DynamicWorld::serialize`, creates the file's folder if
   needed and writes the file with `std::fs::write`;
4. triggers `Saved`.

A load, in `load_world`:

1. reads the whole file and deserializes it with Bevy's `WorldDeserializer`, which
   needs a `LoadFromPath` for asset handles: `moonshine-save` passes the
   `AssetServer`, which is why even a headless app that loads needs `AssetPlugin`;
2. despawns every entity that matches the unload filter;
3. writes the `DynamicWorld` into the world with `write_to_world` and a fresh entity
   map;
4. triggers `Loaded` with that map.

The order of the first two steps is a gift: a file that does not parse, or names a type
the program does not have, fails before anything is despawned. The third step can still
fail and leave the world half replaced, as the section "Files that outlive the code"
shows. Everything runs in a command on the main thread, holding the frame while it
serializes and writes: nothing for this chapter's 13 entities, worth measuring for
thousands. Paths are relative to the process's working directory, not the asset folder.

| | Volume 1, Chapter 15 | `moonshine-save` |
|---|---|---|
| Which entities | any iterator, `extract_entities` | `With<Save>`, or the event's filter |
| Which components | `allow_component`, `deny_component` | all reflected; `exclude_component` |
| Which resources | all, unless denied | none, unless `include_resource` |
| The file | your code writes it | the save command writes it |
| Before a load | nothing is despawned | `Save` and `Unload` entities are despawned |
| Entity map | your `EntityHashMap` | built by the load, sent with `Loaded` |

> [!NOTE]
> **Older `moonshine-save` code** and some of the crate's doc comments use other
> names. `OnSave` and `OnLoad` became `Saved` and `Loaded` in 0.5.2, and the
> deprecated aliases remain; `LoadInput::Scene` is now `LoadInput::World`. The README
> still links to `DynamicScene` and `DynamicSceneBuilder`, the names that Bevy 0.19
> changed to `DynamicWorld` and `DynamicWorldBuilder` (Volume 1, Chapter 15).

## Entity references

An `Entity` is valid only in the world that issued it (Volume 1, Chapter 15). In a
fresh world the saved ids belong to other entities or to none, so `write_to_world`
translates every reference through the entity map, calling each component's
`map_entities` as it inserts it.

### What gets mapped

A component says which of its fields hold entities with the attribute `#[entities]` of
the `Component` derive, as Volume 1, Chapter 15 did for a conveyor's two ends. The
chapter's work slot is Volume 1's, with the attribute:

```rust
{{#include ../../code/crates/ch03-scenarios/src/line.rs:work_slot}}
```

The field is an `Option<Entity>`, and that is fine: the derive calls the field's own
`MapEntities` implementation, and Bevy implements the trait for `Entity`, `Option<T>`,
`Vec<T>`, `VecDeque<T>`, arrays, sets, `BTreeMap` and `SmallVec`, whenever the element
type implements it. The conveyor's load is a `VecDeque` of a struct that holds an
entity, so the struct implements `MapEntities` too, with the separate derive of the
same name and the same attribute:

```rust
{{#include ../../code/crates/ch03-scenarios/src/line.rs:conveyor}}
```

Relationships need no attribute. The derive maps the field of every `#[relationship]`
and `#[relationship_target]` component, so `StationOf` and its target `LineStations`,
and the conveyor's `FromStation` and `ToStation` with the stations' `Outfeed` and
`Infeed`, are translated on their own. One detail matters: `write_to_world` inserts
components with relationship hooks switched off. The target side, `LineStations` with
the stations in process order, is not rebuilt from the `StationOf` components; it comes
from the file, mapped like any other component. Both sides of a relationship must
therefore be saved, which the default component filter does.

> [!WARNING]
> The README of `moonshine-save` 0.8 shows `#[derive(Component, MapEntities, Reflect)]`
> and `#[reflect(Component, MapEntities)]` on a tuple struct whose `Entity` field has
> no attribute. With Bevy 0.20 that compiles and maps nothing: the `MapEntities` derive
> maps only fields marked `#[entities]`, and `write_to_world` calls the component's
> `Component::map_entities`, not the reflected `MapEntities`. The crate's own example,
> `army.rs`, marks the field. Tests in `tests/mapping.rs` check both: the README's
> recipe alone maps nothing, and a marked field is mapped.

### When a reference is not mapped

Without the attribute, nothing fails. The field keeps the id it had in the saving world,
and in the loading world that id may belong to anything:

```rust
{{#include ../../code/crates/ch03-scenarios/tests/mapping.rs:unmapped_test}}
```

A station whose work slot pointed at a bystander would go on "processing" it, and the
part would never be completed or counted: no error, just a line that loses parts. The
opposite mistake is a reference to an entity that was not saved, because it has no
`Save`. The field is mapped, but the map has no entry for it, and Bevy's
`SceneEntityMapper` then hands out an id that is guaranteed never to belong to a living
entity. The first lookup fails, which is the better of the two failures: it happens
during the first tick, not after a day of wrong KPIs. Code that only passes the id
along notices nothing, though.

### Testing the mapping

A test that loads into a fresh world proves little if that world allocates the same ids
as the saving one. The chapter's test spawns fifty entities and despawns every other
one, so that the load meets occupied indices and freed indices with a new generation,
then checks that every reference points at an entity of the right kind and that the
state is the one saved.

```rust
{{#include ../../code/crates/ch03-scenarios/src/line.rs:check_references}}
```

```rust
{{#include ../../code/crates/ch03-scenarios/tests/mapping.rs:mapping_test}}
```

`snapshot` replaces every entity by what identifies it across worlds, a station by its
name, a part by its serial number, so two snapshots compare equal if two worlds hold the
same line in exactly the same state, whatever their entity ids.

### Observers during a load

There is one more consequence of how `write_to_world` works, and it concerns the view.
It first spawns one empty entity per saved entity, then inserts the components of each
entity one at a time, in the order of the file, which is the order of their type paths.
Observers run as each component is inserted, so an observer of `Add<Station>` meets a
station that is not finished yet:

```rust
{{#include ../../code/crates/ch03-scenarios/tests/mapping.rs:observer_test}}
```

`bevy_ecs::name::Name` sorts before `line::Station`, so the name is there;
`line::StationOf` and `line::StationParams` sort after it and are not. The status is
there because `Station` requires it, but with its default value; the saved `Working`
comes a moment later. An observer that colored the station from its status would color
it wrong, and an observer of `Add<Conveyor>` may find the conveyor's stations still
empty. Observers suit entities spawned in one piece. For loaded ones, use a system with
an `Added` filter, like `build_stack_lights`, which runs after the load, or an observer
of `Loaded`.

## Time and randomness in a scenario

### The clock is state

Volume 1's twin reads the time from Bevy: a part's release time, the moment it got on a
conveyor and the start of a run are values of `Time<Fixed>::elapsed`. That clock belongs
to the process, like Chapter 1's application state. A fresh process starts it at zero,
so a scenario saved at two hours would come back with parts that got on their belts two
hours in the future, and `Time::advance_to` panics when asked to move a clock back. The
chapter's line therefore keeps its own clock, `SimClock` on the line entity, advanced by
the first system of every tick. Bevy's time says *how much* time passes per tick; the
model's clock says *what time it is*, and is saved like any other component.

### Random streams continue

Chapter 2 showed what a saved generator needs: its state, not its seed. `bevy_prng`'s
`ChaCha8Rng` reflects and serializes its 49 bytes of state, and in the scenario file
each stream is one RON byte string:

```ron
        "line::CycleTimeRng": ((
          state: b"6\x81\xb2\xdc\xcdQ\xe8\x94\xd6\x8f\x9e}\x95+ ... \xda\x00\x00\x00\x00\x00\x00\x00\x00",
        )),
```

Chapter 2 also found that a generator saved next to its `RngSeed` restarts on load,
because the seed's hook rebuilds it. `tests/streams.rs` repeats the experiment with
`moonshine-save` itself, and the remedy is one builder call:

```rust
{{#include ../../code/crates/ch03-scenarios/tests/streams.rs:exclude_seed}}
```

With the seed in the file, the loaded generator equals a fresh one built from the seed;
without it, it is the generator as saved, ten draws into its stream. The chapter's
stations keep their streams in components without seeds, so the question does not
arise for them. The global generator of `bevy_rand` has neither marker, so it is neither
saved nor unloaded: the process seeds it, and a scenario's streams are on its stations.

### Resume and branch

A what-if study needs two kinds of start from a saved state:

- **Resume** continues where the save left off. The streams, the clock and every
  counter are part of the scenario, and a resumed run matches an uninterrupted one tick
  for tick.
- **Branch** starts many runs from the same state with new random draws, one branch per
  replication. That is how you learn the distribution of outcomes from a state, instead
  of a single anecdote.

Resuming is a load. Branching is a load followed by new streams, and here a subtlety
of stochastic models appears. A state holds facts, such as the parts in the work slots
and the counters, and also *futures that were already drawn*: the time to each
station's next failure, the rest of a repair, the rest of the cycle in progress. The
scenario of this chapter knows that the mill will break down after 2,481 more seconds
of work. With new streams and these futures kept, every branch breaks the mill down
after those same 2,481 seconds, and none breaks down the saw or the drill within the
hour, because their drawn failures lie further ahead. The branches then differ less than reality
would, and teach you about the draws of one run, not about the line.

A branch must therefore decide which futures are knowledge and which are artifacts of
the simulation. Times to failure and repair times are exponential, and the exponential
distribution has no memory: however long a machine has run, its remaining time to
failure has the same distribution as a fresh one. Drawing them again is exactly right.
The rest of a log-normal cycle time is not memoryless, and it is closer to a fact (the
part is half done), so it stays:

```rust
{{#include ../../code/crates/ch03-scenarios/src/line.rs:branch}}
```

The new streams are keyed on the branch seed and the station's name, with Chapter 2's
scheme. That gives branching a property worth having: two alternatives branched with the
same seeds see the same random draws wherever they do not differ, the common random
numbers of Chapter 2, and a paired comparison of the two needs far fewer branches than
independent runs would (Exercise 3).

## When to save

A scenario should be a state between two ticks. In Bevy that comes almost for free: the
fixed-step schedules run as a whole before `Update`, so a save triggered from `Update`,
from a button's observer or between two calls of `app.update()` sees the world between
ticks. Only a save from inside `FixedUpdate` could catch a tick half done, with messages
written and not yet read, and messages are not saved.

Pausing first is still good practice, for another reason: the run state is part of the
scenario. Following decision 31 of the plan of this series, whether the line runs is the
`RunState` component on the line entity, written by buttons, keys and remote clients,
and saved with everything else. A line paused before saving comes back paused, so that
whoever loads it can look at the state before it moves. The application state of
Chapter 1, `Loading`, `Ready` or `Failed`, is never saved: each process loads its own
configuration first and only then a scenario.

Three moments to save are common: an operator saves by hand when the plant is in a
state worth studying; a long run saves checkpoints into a few rotating files, so that a
crash costs an hour, not a week (Exercise 1); and other programs save through the
Remote Protocol of Volume 1, Chapter 17, as the twin's section below shows.

## Files that outlive the code

A scenario is saved today and opened after the next release, when a component has a new
field, a module has been reorganized, or line-wide state has moved onto the line
entity. The README of `moonshine-save` says plainly that the crate supports neither
backward compatibility nor versioning nor validation, and suggests hooks that upgrade
components as they are inserted. Hooks help with one component at a time, but not with
a file that does not deserialize, and they run after the old line has been unloaded.
Versioning is your job, and it starts before the first file is saved.

### What old files survive

`tests/compatibility.rs` loads a file written for the first version of a type,
`Station { cycle_s: f64 }`, into a world that knows only a changed version, through
Bevy's world serialization, as `moonshine-save` does:

| Change to a saved type | Old files | What happens |
|---|---|---|
| a new component, required with a default | load | the loaded entity gets the default |
| a new field with `#[reflect(default)]` | load | the field gets its `Default` |
| a new field, type has `#[reflect(Default)]` | load | missing fields come from the type's `Default` |
| a new field, neither of the two | panic | "Couldn't create an instance of ..." while writing |
| a removed or renamed field | fail | "unknown field `cycle_s`, expected one of `cycle_cv`" |
| a moved or renamed type | fail | "no registration found for `old_module::Moved`" |
| the same move with a fixed `#[type_path]` | load | the path in the file is unchanged |
| a field changed from `f64` to `Option<f64>` | fail | "Expected option" |
| a renamed enum variant | fail | "unknown variant `Down`, expected one of `Working`, `Broken`" |

Two rows deserve a second look. A missing field does not fail when the file is read:
reflection builds a partial value, and only `write_to_world` finds that it cannot turn
it into a component, and panics, in the middle of a load whose model is already
unloaded. And the type path is the file's schema. Bevy derives it from the module path,
so moving a type renames it in every file; `#[type_path = "line"]` fixes the path for as
long as you keep the attribute. `bevy_prng` does the same: its generators are
`bevy_prng::ChaCha8Rng` wherever the crate keeps them. Bevy's own types carry Bevy's
paths, so a Bevy upgrade can rename components in your files too, as 0.19 did when world
serialization left `bevy_scene`.

### A format version, checked first

Rules for compatible changes reduce the breakage; they do not remove it. Some changes
are worth making even though old files do not survive them, and for those the program
needs to know which format a file has, and needs to know it *before* reflection reads
the file. The chapter's scenarios carry a header, saved as a resource:

```rust
{{#include ../../code/crates/ch03-scenarios/src/scenario.rs:header}}
```

The header can be read before reflection because Bevy's world format is plain RON with a
fixed structure: a map of resources and a map of entities, each entity a map of
components, every value keyed by its type path. The `ron` crate can keep any value as
unparsed text, `RawValue`, so a document type that mirrors the structure reads every
world file, whatever types it names:

```rust
{{#include ../../code/crates/ch03-scenarios/src/scenario.rs:document}}
```

`RawValue::into_rust` parses one value with serde, and `ScenarioInfo` derives serde's
`Deserialize` next to `Reflect` for exactly this use. The header is the one type whose
shape must never break, since everything else depends on reading it.

Loading then becomes a sequence of checks, each able to refuse the file while the world
is still untouched:

```rust
{{#include ../../code/crates/ch03-scenarios/src/scenario.rs:read}}
```

A newer format is refused, because this program cannot know what it means, and so is a
format older than the oldest it still upgrades. Another configuration is refused,
because its state does not fit. An older supported format is upgraded, and only the
result reaches reflection, which can still fail if the file names a type this program
does not have; that failure too comes before the load begins.

![Loading a scenario: the file is read as a document, its header checked, an older format upgraded and the state deserialized with today's types; any failure before the point of no return refuses the file and leaves the world untouched.](../images/ch03-load.svg)

### Migrations

A migration turns a document of one format into a document of the next. It works on the
document, not on the ECS: it can rename a type path, move a value from a resource to a
component, drop a component, or parse a value with `into_rust` into a struct that
mirrors its old shape and write it back with `RawValue::from_rust` in the new one.

The chapter's line went through such a change while this chapter was written. Its
counters (parts released, completed and scrapped, and the integral of the work in
progress) started as a resource, as Volume 1's twin keeps its KPIs, and then moved onto
the line entity, the twin's refactoring 10 in miniature. (The twin made the same move
later, in its own format 2: its KPIs, their history, the alarm log and the part serials,
resources until then, are components of its line entity, and its first migration moves
them there; Chapter 20 describes the refactoring.) A scenario saved before the move, by
the code of that time, is committed as `assets/scenarios/demo-line-format1.scn.ron`. Apart from
its header and its entity ids, it differs from a file of today in one place:

```ron
  resources: {
    "line::LineCounters": (
      released: 105,
      completed: 97,
      scrapped: 1,
      wip_area: 44485.5,
    ),
```

Today the same value is a component of the line entity. The migration moves it there:

```rust
{{#include ../../code/crates/ch03-scenarios/src/scenario.rs:migrations}}
```

`read_scenario` applies the migrations in order, from the file's format to the
program's, and writes the new format number into the header after each, so that the
world, once loaded, holds a header that describes it.

### A test that keeps old files alive

The last piece costs a dozen lines and is the one that makes the others hold. Every
format gets a scenario file in the repository, saved while that format was current, and
a test loads them all:

```rust
{{#include ../../code/crates/ch03-scenarios/tests/versions.rs:golden_test}}
```

A refactoring that breaks old files now fails in continuous integration, not in a
meeting with the person whose scenarios no longer open. The developer either makes the
change compatible or raises `FORMAT`, writes the migration and saves the new format's
file, with an ignored test that refuses to overwrite an existing one:

```rust
{{#include ../../code/crates/ch03-scenarios/tests/versions.rs:save_fixture}}
```

Fixtures are history. Regenerating the file of an old format with today's code would
test nothing.

### The checks at work

The second program, `examples/ch03_versions.rs`, loads the committed files, then tries
four files it must refuse on an app whose own line has run for an hour. It makes them
itself: today's file with a higher format number, as a newer program would write it; a
file saved under a configuration with 30-second belts; one saved with `moonshine-save`
alone, without a header; and one that names `line::Belt` where today's code has
`line::Conveyor`, what a renaming writes if nobody raises the format.

```rust
{{#include ../../code/crates/ch03-scenarios/examples/ch03_versions.rs:refuse}}
```

Last, it loads the format-1 file the plain way, with `moonshine-save`'s
`LoadWorld::default_from_file`, without the header check and the migration:

```rust
{{#include ../../code/crates/ch03-scenarios/examples/ch03_versions.rs:plain_load}}
```

```sh
cargo run -p ch03-scenarios --example ch03_versions
```

```text
== the scenarios committed with the crate ==
demo-line-format1.scn.ron  format 1, upgraded to 2: line at 2:00:00, 105 parts released
demo-line-format2.scn.ron  format 2: line at 2:00:00, 105 parts released

== files this program must refuse ==
newer-program.scn.ron
  saved by a newer program (format 3); this one reads formats 1 to 2
longer-belts.scn.ron
  saved under configuration `demo line, 30 s belts` (9683ebac), not `demo line` (077d4e65)
no-header.scn.ron
  a world file, but not a scenario: no header
renamed-type.scn.ron
  the state does not fit: no registration found for `line::Belt` (stack: )
the running line, at 1:00:00: untouched: yes

== the format-1 file through moonshine-save's own load ==
no error reached the program; the line is now at 2:00:00, with 0 parts released
```

The first block is the migration at work (a test in `tests/versions.rs` checks that the
upgraded file, run for one more hour, ends exactly where today's code ends after three).
The second is four refusals, each saying what it found, and a line left untouched.

The last line is the case for all of it. The format-1 file deserializes, since
`line::LineCounters` is still a registered type, so `moonshine-save` unloads the running
line and writes the new entities. Then `write_to_world` reaches the resources, finds that
`line::LineCounters` is no longer a resource, and stops. The log says
`load failed: Scene(UnregisteredResource { type_path: "line::LineCounters" })`, the
program hears nothing, and the line sits at two hours with its counters at zero, from
the `#[require]` default. Every KPI from now on is wrong, and nothing says so.

## Putting it together: a scenario saved, resumed and branched

The first program, `examples/ch03_scenarios.rs`, follows the life of one scenario. Its
apps come from the library's `build_app`: `MinimalPlugins`, `AssetPlugin` (for the
load), the model, the simulation, the view and `ScenarioPlugin`, with half-second steps
and one simulated hour per `app.update()`. The original run goes first:

```rust
{{#include ../../code/crates/ch03-scenarios/examples/ch03_scenarios.rs:original}}
```

Then a fresh app with a line of its own, run for an hour, and twenty unrelated entities
spawned first, so that the ids of the file cannot come back by coincidence. It loads
the scenario and lets one update pass, so that the view can react:

```rust
{{#include ../../code/crates/ch03-scenarios/examples/ch03_scenarios.rs:fresh}}
```

The resumed run continues for an hour and is compared, by snapshot, with a run of three
hours without a break:

```rust
{{#include ../../code/crates/ch03-scenarios/examples/ch03_scenarios.rs:resume}}
```

Last, twenty branches, each in an app of its own that loads the file, starts a branch
and runs one hour, first with the futures drawn again, then with the futures kept:

```rust
{{#include ../../code/crates/ch03-scenarios/examples/ch03_scenarios.rs:branches}}
```

```sh
cargo run -p ch03-scenarios --example ch03_scenarios
```

```text
== the original run: 2 h, paused and saved ==
station  status   holds      good scrapped failures
Saw      Working  part 105    104        0        2
Mill     Working  part 100     99        0        2
Drill    Starved  -            97        1        0
Saw -> Mill: parts 101, 102, 103, 104
Mill -> Drill: parts 99
saved after-2h.scn.ron: 13 entities and the header, 8298 bytes

== a fresh app with a line of its own and 20 unrelated entities ==
before the load: 1 line at 1:00:00, 3 stations, 2 parts, 3 stack lights, 20 unrelated
after the load:  1 line at 2:00:00, 3 stations, 7 parts, 3 stack lights, 20 unrelated
loaded "after 2 h", saved at 2:00:00
entity map, file -> this world (13 entities):
  demo line        32v0 -> 137v0
  Saw              33v0 -> 136v0
  Mill             34v0 -> 135v0
  Saw -> Mill      35v0 -> 134v0
  Drill            36v0 -> 133v0
  Mill -> Drill    37v0 -> 132v0
  and 7 parts
every entity reference points at an entity of the right kind: yes

== resume: 2 h, saved, loaded, 1 h more, against 3 h without a break ==
                 released  completed  scrapped  mean WIP
3 h straight          147        140         1     6.392
2 h + 1 h             147        140         1     6.392
the whole state, every generator included, is identical: yes

== twenty branches of one more hour from the saved state ==
parts completed in the third hour, branch seeds 101 to 120:
  futures drawn again  mean 54.4 +/- 5.4, sd 11.6, range 27 to 66; mill failed in 14 of 20
  futures kept         mean 54.3 +/- 3.4, sd 7.4, range 44 to 66; mill failed in 20 of 20
```

Read it from the top. After two hours the mill, the bottleneck at 55 seconds per part,
has broken down twice; four parts wait on its infeed belt, and the saw, which is faster,
has spent more than a third of the two hours blocked behind them. The file holds the
line, three stations, two conveyors and seven parts: 8 kB of readable RON, a third of
it the twelve generators.

The census shows the replacement policy: the fresh app's own line is gone, the saved one
is there at two hours with its seven parts, and the twenty unrelated entities are
untouched. The three stack lights are not the old ones: those had `Unload`, and the view
built new ones for the loaded stations (without `Unload` there would be six). And the
mill, `34v0` in the file, is `135v0` here: mapping is not optional.

The snapshots of the resumed and the uninterrupted run are equal down to every part on
every belt and the position of all twelve generators: saving and loading is invisible to
the simulation, which is the definition of a correct save.

The branches answer the opening question with a distribution instead of a number: from
this state, the next hour yields between 27 and 66 parts, 54 on average, plus or minus
5.4 at 95 %. Keeping the drawn futures distorts it: the mill then fails in every
branch, after the 41 minutes of work its saved time to failure says, the saw and the
drill never do, and the spread drops from 11.6 to 7.4 parts and the worst hour from 27
parts to 44. The averages happen to agree; the spreads, which are what a what-if study
is about, do not. With new failure clocks the mill failed in 14 of 20 branches,
although the chance of a failure within its 55 minutes or so of work per hour is
$1 - e^{-55/90}$, about 46 %. Fourteen or more of twenty would happen only about once
in forty such experiments: twenty branches are a small sample, and these drew more
failures than most.

## The twin, version 2

In this chapter's piece of the twin, the new module `scenario` of `twin2-scenarios`
saves and loads the model of `twin2-core`, which gets the chapter's preparations. Every
saved type has a fixed type path, `twin::Station`, `twin::CycleTimeRng` and so on, which
remote clients now use too (they pause the twin by writing `twin::RunState`).
`WorkSlot::part` and `Conveyor::load`, the twin's plain entity fields, carry
`#[entities]` (refactoring 5 in the plan of this series). And `TwinCorePlugin` is now
split into plugins (refactoring 1): `TwinModelPlugin` registers the types, resources and
messages and runs nothing; `TwinSimPlugin` adds run control, the line's construction
and the tick (Chapter 6 adds a third, for the signals).

### The model's clock

Until this chapter, version 2 of the twin took its time from `Time<Fixed>`, as Volume
1's does. The line entity now holds a `SimClock`, advanced by the first system of every
tick, and every system, the KPIs and the alarm log read the time from it:

```rust
{{#include ../../code/crates/twin2-core/src/control.rs:sim_clock}}
```

The change fixed a real bug. Pausing writes `RunState`, which `SimState` follows in
`PreUpdate`, after `First` has given the update its delta; under the `FixedTimesteps`
strategy of batch runs, the update in which a pause took effect still ran a chunk of
fixed steps with the simulation off, and the KPIs, which counted `Time<Fixed>`, jumped
ahead: a three-hour run paused once reported 174 good parts instead of 179. Now a tick
that does not run does not count; the test `pausing_and_resuming_do_not_change_the_run`
in `twin2-core/tests/line.rs` checks it, and the eight-hour report is unchanged.

### What a twin scenario contains

The model owns the list of what a scenario saves, as an allow-list that
`twin2-scenarios` hands to `moonshine-save`. Everything the twin saves is a component of
one of its entities, the line-wide measurements included: they are on the line entity
(refactoring 10), so a file holds no resource but its header.

```rust
{{#include ../../code/crates/twin2-core/src/saved.rs:saved_components}}
```

Later chapters extend the list: Chapter 4 adds the rules each station decides by
(`StationRules`), the versions of the rule files a run used (`RuleVersions`) and the
stream of due dates (`OrdersRng`); Chapter 11 adds the discrete mode's model of the
robot cell after the line, and lets the physical mode add where its parts are and how
fast they move (`SavedExtras`). The meshes, transforms and picking observers that
`twin2-viz` adds to the same entities never reach the file, and neither do `RngSeed`,
the global generator, `AppState` or `SimSpeed`. `twin2-core` does not even depend on `moonshine-save`: the scenario plugin
makes `Save` a required component of the model's types with
`App::register_required_components`:

```rust
{{#include ../../code/crates/twin2-scenarios/src/scenario/mod.rs:scenario_plugin}}
```

The file format is the chapter's: Bevy's world format with a `twin::ScenarioInfo` header
(the format, the line's name, a hash, the run and its time), read as a document,
checked, upgraded if it is older, and refused before anything changes. One thing differs, and it is Exercise 2 built in.
The twin hashes the line's *structure*, not its whole configuration:

```rust
{{#include ../../code/crates/twin2-scenarios/src/scenario/file.rs:structure_hash}}
```

A state saved yesterday then loads into today's configuration with a faster spindle, or
with the dispatch rules of Chapter 4: the what-if a twin is for. After the load,
`load_scenario` sets `BuiltLine` to the configuration as the loaded line holds it,
numbers the line as a new run, and marks `LineConfig` changed, so that the core patches
today's parameters in by the path of Chapter 1 (refactoring 6). A different set of
stations is refused. A field added to the configuration leaves old files loadable; one
added to a *saved* type still needs `#[reflect(default)]` or a new format, and the
committed files in `twin2-scenarios/tests/scenarios/`, one per format, make sure nobody
forgets.

### Save and load, like the run controls

Volume 1's twin was controlled the same way from a button, a key, a test and a remote
client. Saving and loading follow it: two events, defined next to `RunState`, which any
front end triggers and the scenario plugin performs.

```rust
{{#include ../../code/crates/twin2-core/src/control.rs:scenario_requests}}
```

In the window, the buttons "Save scenario" and "Load newest" under the legend and the S
and L keys trigger them, and the status line beside the buttons shows `ScenarioStatus`;
files go into `scenarios/` in the working directory. Remote clients have two custom
methods, which return the outcome or the reason for a refusal, and the reflected events
work with `world.trigger_event` too. Against `twin2-headless --serve`:

```text
-> {"jsonrpc":"2.0","id":1,"method":"twin/save","params":{"name":"remote","note":"saved over BRP"}}
<- {"jsonrpc":"2.0","id":1,"result":{"file":"scenarios/remote.scn.ron","format":2,"run":1,"run_hours":0.3363888888888889}}
-> {"jsonrpc":"2.0","id":2,"method":"twin/load","params":{"name":"remote"}}
<- {"jsonrpc":"2.0","id":2,"result":{"file":"scenarios/remote.scn.ron","format":2,"name":"remote","run_hours":0.3363888888888889}}
-> {"jsonrpc":"2.0","id":3,"method":"twin/load","params":{"name":"nothing"}}
<- {"jsonrpc":"2.0","id":3,"error":{"code":-23501,"message":"cannot read the file: No such file or directory (os error 2)"}}
```

The headless binary gets three options: `--save FILE` pauses the line at the end of the
run and saves it, `--scenario FILE` starts from a saved state and runs `--hours` more,
and `--branches N`, with `--scenario`, runs N branches on worker threads and summarizes
them. The twin's `branch` is the chapter's, extended for Chapter 4: it also reseeds the
stream of due dates, and draws a worn station's next failure from the life that remains
at its age (`sample_remaining_life`), since a Weibull life, unlike an exponential one,
remembers how long the machine has run:

```sh
cargo run -p twin2-app --bin twin2-headless -- --hours 2 --save after-2h.scn.ron --report
cargo run -p twin2-app --bin twin2-headless -- --scenario after-2h.scn.ron --hours 1 --report
cargo run -p twin2-app --bin twin2-headless -- --scenario after-2h.scn.ron --branches 20 --hours 1
```

```text
...
Hourly KPIs written to twin2_kpis.csv
Scenario saved to after-2h.scn.ron: run 1 at 2.0 h, format 2

Plant line1: Line 1 - pump housings, 5 stations, loaded in 0.01 s
Scenario after-2h.scn.ron: "after-2h", run 1 at 2.0 h, format 2
Simulated 1 h (seed 42) in 0.12 s of wall time: 28952x real time

Line KPIs after 3.0 h
  output        179 good, 8 scrapped, 5 failures
...

Plant line1: Line 1 - pump housings, 5 stations
Scenario after-2h.scn.ron: "after-2h", run 1 at 2.0 h, format 2
20 branches of 1 h, branch seeds 1 to 20, in 0.6 s of wall time
  good parts      mean   56.1, sd  10.9, min   26.0, max   67.0
  failures        mean    1.2, sd   0.8, min    0.0, max    3.0
  lead time, min  mean    9.8, sd   3.4, min    7.9, max   23.7
```

The resumed run reports, to the last digit of every station's figures, what `--hours 3`
reports without a break: 179 good parts. The branches give the same lesson as the
chapter's line, on the full twin: from this state, the third hour yields between 26 and
67 good parts. And the scenario refuses to load into the plant with two mills:

```text
after-2h.scn.ron: saved for another line: `Line 1 - pump housings` (e6bd0ab1), not `Line 1 - pump housings, two mills` (483403d3)
```

The tests in `twin2-scenarios/tests/scenarios.rs` cover the rest, from references in a
crowded world to refusals that leave the world untouched. And `twin2-viz` now builds
its station boxes and belts in systems with `Added` instead of `Add` observers, for the
reason the section "Observers during a load" gives: a belt's observer would have met a
conveyor without its stations.

## When not to use moonshine-save

- **A checkpoint or a test fixture inside one program.** Volume 1's
  `DynamicWorldBuilder` takes a few lines and no crate, keeps the snapshot in memory,
  and needs no policy for what a load replaces.
- **A headless model in which everything is state.** With no view to separate, the
  markers decide nothing; a snapshot with an allow-list says the same in less code.
- **Scenarios exchanged with other tools.** A reflected world is tied to your type paths
  and to Bevy's world format. A planning tool or a Python script should read a schema of
  its own, written and loaded like the configuration of Chapter 1.
- **Several users who must see the same twin.** That is replication (Volume 3), which
  sends changes as they happen, not whole states; the entity mapping serves both.
- **Large or frequent saves.** `moonshine-save` writes RON text, in one command on the
  main thread. A state of many megabytes saved every few seconds needs measuring first,
  and then perhaps a format of your own, written from the `DynamicWorld` that the
  `Saved` event carries, or simply fewer saves.

Volume 1's Appendix E advises looking at a crate's release history. `moonshine-save`
0.8.0 came out on 11 October 2026, three days after Bevy 0.20. The crate is small, three
source files of about 600, 500 and 130 lines with their documentation and tests, and
the fallback is the code of Volume 1, Chapter 15 with the same split into model and
view, so the dependency is a convenience you can always undo.

## Common pitfalls

- **No observer, or two.** `trigger_save` and `trigger_load` do nothing without
  `save_on_default_event` and `load_on_default_event`, and panic with two of them.
- **Reading the file right after `world.trigger_save`.** The save is a queued command;
  call `world.flush()` first.
- **A headless app without `AssetPlugin`.** A load asks for the `AssetServer` and panics
  without it, even for files without asset handles.
- **Entity fields without `#[entities]`.** They load without error and point at whatever
  has the old id now. Deriving and reflecting `MapEntities` is not enough.
- **Observers that read a loaded entity.** Components arrive one by one, in the order of
  their type paths. Build views in systems with `Added`, or after `Loaded`.
- **View entities without `Unload`.** They survive the load, next to their replacements.
- **Bevy's clock as the model's clock, or a seed next to its generator.** The first
  starts at zero in a new process, the second restarts its stream on load.
- **Branching with the saved run's futures.** New streams do not change failure times
  already drawn; draw the memoryless ones again.
- **Unfixed type paths, and a configuration hash that depends on code.** Moving a type
  renames it in every file; a new field in the configuration type changes every hash.
  Both are part of the format.
- **Trusting the log.** A failed load is only logged, possibly after the old model was
  unloaded. Check what you can before triggering it.

## Summary

- A scenario is a state plus a reference to its configuration, with a name and a note.
  It does not repeat the configuration; it records its hash and is refused elsewhere.
- `moonshine-save` saves the model and rebuilds the view. `Save`, required by the model's
  types, marks what goes into a file; `Unload` marks what a load despawns, and a default
  load despawns both. Everything else stays.
- `SaveWorld` and `LoadWorld` are single events performed by observers you add.
  Underneath they are Volume 1's `DynamicWorldBuilder` and `write_to_world`, run as
  commands on the main thread.
- Entity fields are mapped through `Component::map_entities`: mark them `#[entities]`,
  including fields that hold collections of structs that derive `MapEntities`.
  Relationships map themselves, and both of their sides come from the file.
- The model's clock and its random streams are state: keep the clock in a component and
  save the generators without their seeds. Resume is a load; a branch is a load with new
  streams and the memoryless futures drawn again.
- Save between ticks, ideally paused; the run state is saved, the application state never.
- Plan for old files from the first save: fixed type paths, defaults for new fields, a
  format version in a header that is read before anything else, migrations on the
  document, refusals that leave the world untouched, and committed files that a test
  loads.

## Exercises

1. **Checkpoints.** Save a checkpoint every simulated hour into three rotating files, and
   show that loading the newest one resumes exactly like the uninterrupted run.
   *Hint:* `save_scenario` needs the `World`: use an exclusive system in `Update` that
   compares the line's `SimClock` with the time of the last checkpoint.
2. **Parameters may differ.** Accept a scenario whose configuration differs from the
   current one only in station parameters, and patch the current parameters into the
   loaded stations, following Chapter 1's rule; keep refusing other stations.
   *Hint:* hash the structure (names, belts) and the parameters separately in the
   header, and after the load write each station's `StationParams` from the
   `StationSpec` of the same name.
3. **A paired what-if.** From the saved state, compare the mill's repairs taking 10 and
   6 minutes over 20 branches each, with the same branch seeds for both. How does the
   paired interval of the difference compare with one from independent seeds?
   *Hint:* change the mill's `StationParams::mttr_s` after `branch`, and use
   `Difference::paired` from `ch02_randomness::stats` (Chapter 2).
4. **A third format.** Rename the field `Carried::entered_at_s` of the conveyor's load
   to `on_belt_since_s`, raise `FORMAT` to 3, write the migration and add the format-3
   file. Check that the format-1 file still loads, through both migrations. *Hint:*
   parse each `line::Conveyor` value with `into_rust` into a serde struct with the old
   names and write it back with `RawValue::from_rust` from one with the new names; the
   ignored test in `tests/versions.rs` saves the new file.
5. **Undo in memory.** Keep the last ten states of the line in memory and add an "undo"
   that loads the newest of them.
   *Hint:* `SaveWorld::<With<Save>>::new(SaveOutput::Drop)` saves without a file, and an
   observer of `Saved` receives the `DynamicWorld`, which is not `Clone`: keep it as a
   RON string (`DynamicWorld::serialize`), and read it back as `read_scenario` does
   before a load with `LoadInput::World`.
