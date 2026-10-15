# Chapter 2 · The World: Entities, Components and Archetypes

Every program that models something has to keep its state somewhere. In an
object-oriented design that state is spread over many objects, each owning its
fields and pointing at its neighbors. In Bevy, *all* of it lives in a single
container called the **World**: every machine on the production line, every part on
every conveyor, every sensor reading, every global setting. Systems, schedules,
plugins and the renderer are all ways of reading and changing that one World.

So before writing any systems, it pays to understand the World itself: what an
entity really is, how components are stored, why adding a component to an entity is
more expensive than changing a value, and what Bevy does to make iterating over
millions of components fast. This chapter does that with no `App`, no schedule and
no systems at all. `bevy_ecs` is an ordinary Rust library, and you can create a
`World` and drive it by hand like any other data structure. That is exactly what
we will do.

**In this chapter you will learn:**

- what the World is and how entities, components and resources fit into it;
- what an `Entity` is made of (an index and a generation) and why that matters;
- how to define components, including markers, newtypes and `Name`;
- the direct `World` API: spawning, reading, writing, inserting, removing and
  despawning, plus `world.query()` for many entities at once;
- how required components give entities sensible defaults;
- how archetypes, tables and sparse sets store your data, and what an insert costs;
- immutable components, disabled entities, and a first look at resources.

## The World as an in-memory database

Chapter 1 compared the ECS to a relational database: entities are row IDs,
component types are columns, and a query is a `SELECT` over the columns you need.
Keep that picture in mind, because the World is quite literally the database.

A `World` owns:

- **entities**: identifiers, nothing more;
- **components**: the data attached to entities, at most one value per component
  type per entity;
- **resources**: values that exist once per World rather than once per entity;
- **metadata** that makes the rest fast: a registry of all component types, the
  archetypes and tables described later in this chapter, and the bookkeeping that
  tracks where each entity's data lives.

Creating one takes a single line, and you need nothing but `bevy::prelude::*`:

```rust
let mut world = World::new();
println!("A fresh world holds {} entity", world.entity_count());
```

This snippet, and most of the code in this chapter, comes from
`code/examples/examples/ch02_world_inventory.rs`, a small inventory of a production
line built with nothing but the World API. You can run it from the `code/` directory
with `cargo run --example ch02_world_inventory`. Its first line of output already
holds a surprise:

```text
A fresh world holds 1 entity
```

A brand-new World is not empty. We will come back to that entity at the end of the
chapter: it holds a resource.

## Entities are just identifiers

Let us spawn three stations: a press, a drill and a paint booth.

```rust
// A tuple of components is a bundle: all of them are inserted at once.
let press = world
    .spawn((Station, Name::new("Press"), CycleTime(4.0)))
    .id();
let drill = world
    .spawn((Station, Name::new("Drill"), CycleTime(6.5)))
    .id();
// Values given explicitly win over the defaults of required components.
let paint = world
    .spawn((
        Station,
        Name::new("Paint"),
        CycleTime(9.0),
        OperatingState::Down,
    ))
    .id();
println!("Spawned stations {press}, {drill}, {paint}");
println!(
    "  press: index {}, generation {}",
    press.index(),
    press.generation()
);
```

```text
Spawned stations 1v0, 2v0, 3v0
  press: index 1, generation 0
```

`world.spawn(...)` creates a new entity, attaches the given components to it and
returns an `EntityWorldMut`, a temporary handle for further changes. Calling `.id()`
on that handle gives you the entity's `Entity` value, which is what you keep.

An `Entity` is a 64-bit value made of two 32-bit halves:

- the **index** says which slot in the World's entity bookkeeping this entity
  occupies;
- the **generation** counts how many times that slot has been freed for reuse.

`Entity` prints as `{index}v{generation}`, so `1v0` is index 1, generation 0. The
type is `Copy`, cheap to hash, and contains no pointer and no data. It does not even
know which components the entity has; only the World knows that. Think of it as a
primary key, not as an object reference.

Why the generation? Entities come and go. When an entity is despawned, its index is
freed and will eventually be handed out again to some later entity. If you kept the
old `Entity` value around (in a list, in another component, in a UI widget) and used
it after the slot was reused, you would silently read the wrong entity. This is the
classic ABA problem of handle-based designs. The generation solves it: freeing a slot
increments its generation, so the stale value `5v0` no longer matches the new
occupant `5v1`, and the World reports an error instead of returning someone else's
data. We will see this happen shortly.

> [!NOTE]
> **Changed in 0.18:** older code calls the index a "row" (`EntityRow`,
> `Entity::row()`) and uses `entity.index()` as a plain `u32`. Since 0.18,
> `Entity::index()` returns an `EntityIndex` (use `index_u32()` for the number) and
> `generation()` returns an `EntityGeneration`; both implement `Display`. Treat
> `Entity` as opaque: its bit layout is explicitly not stable across Bevy versions, so
> never write it to a file as a long-term identifier. Use a component of your own,
> such as a serial number, for that.

## Components: plain Rust data

A component is any Rust type that is `Send + Sync + 'static` and derives
`Component`. Here are the station components of the inventory example:

```rust
/// Marks an entity as a machine (station) on the production line.
/// Every station automatically receives an `OperatingState` and a `PartCounter`.
#[derive(Component)]
#[require(OperatingState, PartCounter)]
struct Station;

/// Seconds a station needs per part. The newtype gives a bare `f32` a meaning.
#[derive(Component, Debug, Clone, Copy)]
struct CycleTime(f32);

#[derive(Component, Debug, Default, Clone, Copy, PartialEq)]
enum OperatingState {
    #[default]
    Idle,
    Running,
    Down,
}

#[derive(Component, Debug, Default)]
struct PartCounter {
    good: u32,
    scrap: u32,
}
```

They illustrate the four shapes components usually take:

- **Markers**, such as `Station`: a unit struct with no data. A marker costs no
  memory per entity. Its job is to say what an entity *is*, so that queries can
  select "all stations" without any data to read.
- **Newtypes**, such as `CycleTime(f32)`: a single value wrapped in a type of its own.
  Because an entity can have at most one value per component type, you cannot attach
  two plain `f32`s; wrapping each in a newtype (`CycleTime`, `Setpoint`,
  `Temperature`) gives every number a name and a unit. Newtypes are also the way
  to store a type from another crate, because Rust's orphan rule prevents you from
  implementing `Component` for, say, `std::time::Duration` directly.
- **Enums**, such as `OperatingState`: a natural fit for state machines. (Chapter 10
  shows Bevy's app-wide `States`, which are a different tool.)
- **Structs** with several fields, such as `PartCounter`, when the fields are
  always read and written together.

How big should a component be? A good rule is: put data in the same component when
systems always use it together, and split it when different systems use different
parts. A system that only needs `CycleTime` should not have to borrow a 200-byte
"station" struct to read it; besides being wasteful, that broader borrow would
prevent other systems from running in parallel (Chapter 3 explains why).

Bevy itself provides many components. One you will use constantly is `Name`, a
human-readable label that tools such as the remote protocol and inspectors display.
`Name::new("Press")` accepts a `&'static str` without allocating, or a `String`.

## Spawning, reading and writing

With the components defined, the World API is small and predictable. You have
already seen `spawn`. Its argument is a **bundle**: a single component, or a tuple
of components (tuples can be nested, which helps when a tuple would exceed the
15-element limit). `spawn_empty()` creates an entity with no components, and
`spawn_batch(iter)` spawns many entities of the same shape efficiently.

### Reading

To look at an entity, ask the World for a reference to it:

```rust
// `entity` returns an `EntityRef`: read-only access to one entity.
let press_ref = world.entity(press);
println!(
    "  press has {:?} and {:?} (added by #[require])",
    press_ref.get::<OperatingState>().unwrap(),
    press_ref.get::<PartCounter>().unwrap()
);
// `World::get` is a shortcut for a single component.
println!(
    "  paint is {:?}",
    world.get::<OperatingState>(paint).unwrap()
);
```

```text
  press has Idle and PartCounter { good: 0, scrap: 0 } (added by #[require])
  paint is Down
```

There are three kinds of entity handles, and the difference matters:

| Handle | Obtained with | Can do |
|---|---|---|
| `EntityRef` | `world.entity(e)` | read any component |
| `EntityMut` | `world.entity_mut([a, b])` | read and write component values |
| `EntityWorldMut` | `world.entity_mut(e)` | read, write, insert, remove, despawn |

`world.entity(e)` panics if `e` does not exist; `world.get_entity(e)` returns a
`Result` instead. Both also accept an array or slice of entities and return one
handle per entity. `EntityRef::get::<T>()` returns `Option<&T>`: `None` if the entity
has no `T`. Shortcuts such as `world.get::<T>(e)` skip the handle when you need one
component. `contains::<T>()` tells you whether a component is present without reading
it.

Notice the output: the press has an `OperatingState` and a `PartCounter` although we
never gave it one. That is the work of the `#[require(...)]` attribute on `Station`,
which we look at in a moment.

### Writing

```rust
// `get_mut` returns `Mut<T>`, a smart pointer that also records the change.
if let Some(mut state) = world.get_mut::<OperatingState>(press) {
    *state = OperatingState::Running;
}
// `entity_mut` returns an `EntityWorldMut`: read, write and reshape one entity.
let mut drill_mut = world.entity_mut(drill);
drill_mut.get_mut::<PartCounter>().unwrap().good += 12;
drill_mut.insert(OperatingState::Running); // replaces the old value
// Two parts move on to the drill: inserting an existing component overwrites it.
for &part in &parts[..2] {
    world.entity_mut(part).insert(AtStation(drill));
}
```

`world.get_mut::<T>(e)` returns `Option<Mut<T>>`. `Mut<T>` behaves like `&mut T`
(it implements `DerefMut`), but every mutable dereference also records *when* the
component was changed. That is the basis of change detection, covered in Chapter 5.

`world.entity_mut(e)` returns an `EntityWorldMut`, the most powerful handle: besides
reading and writing values, it can change the entity's *shape*. `insert(bundle)`
adds components; if the entity already has a component of that type, the old value
is **replaced** without warning. (Use `insert_if_new` to keep existing values.) In
the example, moving two parts to the drill is just inserting a new `AtStation`
value over the old one.

`EntityWorldMut` holds a mutable borrow of the whole World. While it is alive, you
cannot use `world` for anything else, which is why the example keeps these handles
short-lived. If the borrow checker complains about `world` being borrowed, look for a
handle that is still in scope.

### Holding references to other entities

`AtStation(Entity)` stores the ID of another entity inside a component:

```rust
/// Marks a work item flowing through the line.
#[derive(Component)]
struct Part;

/// Serial numbers are stamped once. Immutable components can be replaced,
/// but never edited in place through `&mut`.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
#[component(immutable)]
struct SerialNumber(u32);

/// The station a part is currently waiting at. A component that holds an
/// `Entity` is how one entity points at another (Chapter 8 goes further).
#[derive(Component, Debug, Clone, Copy, PartialEq)]
struct AtStation(Entity);

/// A quality flag that is added and removed often. Sparse-set storage makes
/// adding and removing it cheap (see the archetype section of the chapter).
#[derive(Component)]
#[component(storage = "SparseSet")]
struct QualityHold;
```

This is how ECS data models relationships: like a foreign key in a database, a
component holds the ID of the related entity. It is simple and fast, and it has the
same weakness as an unenforced foreign key: nothing stops the referenced station from
being despawned while parts still point at it. Chapter 8 introduces Bevy's
*relationships*, which keep both sides consistent automatically. For now, remember
that a stored `Entity` may become stale, and that the generation makes staleness
detectable.

## Querying the World

Looking up entities one by one is fine for a handful of known IDs, but most work
in an ECS is done in bulk: "for every station, ...". That is what queries are for.

```rust
// A query reads many entities at once. `QueryState` caches which archetypes match.
let mut stations =
    world.query::<(&Name, &CycleTime, &OperatingState, &PartCounter)>();
println!("Stations:");
for (name, cycle, state, counter) in stations.iter(&world) {
    let state = format!("{state:?}");
    println!(
        "  {name:<6} cycle {:>4.1} s  {state:<8} good {:>2} scrap {}",
        cycle.0, counter.good, counter.scrap
    );
}
```

```text
Stations:
  Press  cycle  4.0 s  Running  good  0 scrap 0
  Drill  cycle  6.5 s  Running  good 12 scrap 0
  Paint  cycle  9.0 s  Down     good  0 scrap 0
```

`world.query::<D>()` creates a `QueryState<D>`, where `D` (the *query data*)
describes what to fetch for each matching entity. Here it is a tuple of four
component references, so the query matches every entity that has *all four*
components and yields a tuple of references for each. `iter(&world)` gives
read-only access; for `&mut T` in `D` you use `iter_mut(&mut world)` instead.

Why is there a separate "state" object instead of a simple method on the World?
Because a query does real work up front. It resolves component types to internal
IDs, then finds every archetype (a group of entities with the same components; see
below) that contains all requested components. The `QueryState` caches that list
and, on each later use, only checks archetypes created since the last time. Creating
a `QueryState` once and reusing it is cheap; creating a new one for every lookup is
not. Systems, as you will see in Chapter 3, keep their `QueryState` between runs
automatically.

Queries can also *filter*. A filter restricts which entities match without fetching
any data:

```rust
// Flag one part. `QualityHold` lives in a sparse set, so this is cheap.
world.entity_mut(parts[2]).insert(QualityHold);

// `query_filtered` adds a filter; `Has<T>` reports presence without fetching data.
let mut waiting = world
    .query_filtered::<(&SerialNumber, &AtStation, Has<QualityHold>), With<Part>>();
println!("Parts:");
for (serial, at, on_hold) in waiting.iter(&world) {
    let station = world.get::<Name>(at.0).unwrap();
    let hold = if on_hold { "  [quality hold]" } else { "" };
    println!("  #{} at {station}{hold}", serial.0);
}
```

```text
Parts:
  #1001 at Drill
  #1002 at Drill
  #1005 at Press
  #1004 at Press
  #1003 at Press  [quality hold]
```

`world.query_filtered::<D, F>()` takes the filter as a second type parameter. The
filter `With<Part>` requires the `Part` marker but does not fetch it (there is
nothing to fetch). The query data uses `Has<QualityHold>`, which does not filter at
all: it matches entities with or without the component and yields a `bool`.
`Option<&T>` (which you met in Chapter 1) is the same idea but yields the value.
Chapter 3 covers the full query language: `Without`, `Or`, `Entity`, and more.

Two properties of queries are worth stating explicitly:

- **Iteration order is not guaranteed.** In practice, entities come out grouped by
  archetype and in storage order, which is deterministic for a given sequence of
  operations, but any structural change can reorder them. In the output above, #1005
  comes before #1004: when #1003 received its `QualityHold`, it left its archetype and
  the last entity of that archetype took its place (you will see why in the section
  on archetypes). Sort the results when order matters.
- **A query is a typed view, not a copy.** The references point straight into the
  World's storage; nothing is cloned.

## Despawning and stale IDs

Part #1003 failed inspection. We count it as scrap and remove it from the World
entirely:

```rust
// The held part is scrapped: count it and remove the entity entirely.
let scrapped = parts[2];
world.get_mut::<PartCounter>(press).unwrap().scrap += 1;
world.despawn(scrapped);
match world.get_entity(scrapped) {
    Ok(_) => println!("still there?"),
    Err(error) => println!("Looking up {scrapped} after despawn:\n  {error}"),
}
```

```text
Looking up 6v0 after despawn:
  Entity despawned: The entity with ID 6v0 is invalid; its index now has generation 1.
Note that interacting with a despawned entity is the most common cause of ...
```

`world.despawn(e)` removes the entity and all its components and returns `true` if
it existed. (`try_despawn` returns a `Result` instead; `entity_mut(e).despawn()` works
on a handle.) After that, `get_entity` reports a despawned entity, quoting the ID we
asked for and the generation its index has now: the despawn already bumped it from 0
to 1.

When is the index reused? Not immediately. Bevy's entity allocator collects freed
IDs and returns them to its free list in batches, which keeps despawning cheap and
lets entity IDs be allocated concurrently from several threads (that is how
`Commands`, introduced in Chapter 5, can give you the ID of an entity before it is
actually spawned). In a real simulation, parts are created and destroyed all the
time, so reuse happens soon enough. The example simulates a busy shift:

```rust
// Freed indices are recycled in batches. After a busy shift in which 200 parts
// came and went, a new part reuses an old index with a newer generation.
for serial in 3000..3200 {
    let part = world.spawn((Part, SerialNumber(serial))).id();
    world.despawn(part);
}
let replacement = world
    .spawn((Part, SerialNumber(1006), AtStation(press)))
    .id();
println!("Replacement part is {replacement}");
```

```text
Replacement part is 63v1
```

The new part landed on a recycled index, 63, with generation 1. Somewhere in your
program, a stale `63v0` may still be stored; thanks to the generation, using it
produces the error above instead of quietly reading part #1006.

## Bundles and required components

A tuple of components is called a **bundle**, and every method that inserts or
removes components accepts one: `spawn`, `insert`, `remove`, `take`. You can also
name a bundle by deriving `Bundle` on a struct whose fields are components. Older
Bevy code used such bundles heavily (`TransformBundle`, `PbrBundle`, ...) to make
sure entities got all the components they needed.

Since Bevy 0.15 there is a better tool for that job: **required components**. Look
again at the station marker:

```rust
#[derive(Component)]
#[require(OperatingState, PartCounter)]
struct Station;
```

This says: *whenever `Station` is inserted, also insert `OperatingState` and
`PartCounter` if the entity does not already have them.* Missing components are
created with `Default::default()`. That is why the press came out `Idle` with a
zeroed counter, while the paint booth, which was spawned with an explicit
`OperatingState::Down`, kept its value: explicitly provided components always win.

The attribute supports other ways to build the value:

```rust
#[derive(Component)]
#[require(
    OperatingState::Running,           // an enum variant or associated constant
    CycleTime(5.0),                    // a tuple-struct value
    PartCounter { good: 0, scrap: 0 }, // a struct literal
    Name = Name::new("unnamed"),       // any expression after `=`
)]
struct Station;
```

Requirements are recursive: if `B` requires `C` and `A` requires `B`, spawning `A`
gives you all three. The full list is worked out once, when the component is first
registered, and cached, so spawning with required components costs about the same as
spawning the complete bundle by hand. (You can also register requirements at runtime with
`world.register_required_components::<A, B>()`, before `A` is first used.)

Required components turn a convention ("every station must have a counter") into an
invariant the World enforces. Bevy itself relies on them everywhere; in Part III you
will spawn a camera with a single component and find that it brings a transform,
a projection and a dozen other components along. Note that the relation is one-way:
removing `Station` later does *not* remove the components it brought in
(`remove_with_requires` does).

## Archetypes: how the World stores your data

So far we have used the World like a black box. To use it *well*, especially for
large simulations, you need to know how it lays out data. Run the second example
of this chapter, which prints the World's internal bookkeeping as it changes:

```sh
cargo run --example ch02_archetypes
```

It works with temperature sensors on the line, defined in
`code/examples/examples/ch02_archetypes.rs`:

```rust
#[derive(Component)]
struct Sensor;

/// Latest measured value, in degrees Celsius.
#[derive(Component)]
struct Temperature(f32);

/// An active alarm. Table storage (the default).
#[derive(Component)]
struct Alarm {
    limit: f32,
}

/// Set while a technician calibrates the sensor. Sparse-set storage.
#[derive(Component)]
#[component(storage = "SparseSet")]
struct Calibrating;
```

### One archetype per combination of components

An **archetype** is a unique set of component types. Every entity belongs to exactly
one archetype at any moment: the one matching the exact set of components it has. All
entities with `{Sensor, Temperature}` share an archetype; an entity with
`{Sensor, Temperature, Alarm}` belongs to a different one.

Each archetype stores its entities' data in a **table**. A table is a
structure-of-arrays: one column per component type, one row per entity. The
`Temperature` values of all entities in the table sit next to each other in one
contiguous array, as do the `Sensor` values (which take no space, being a marker).
Row 3 of every column belongs to the same entity.

This is the layout that makes queries fast. To run a query over `&Temperature`, Bevy
walks the list of matching tables (cached in the `QueryState`) and, for each, simply
iterates down the `Temperature` column. No hashing, no pointer chasing, no skipping
over entities that do not match: the CPU streams through contiguous memory, and the
prefetcher does the rest. Chapter 12 measures the effect.

The example prints every archetype that has entities, using `world.archetypes()`:

```rust
/// Prints every archetype that has at least one entity, skipping the archetypes
/// that hold resources (unless `show_resources` is set).
fn print_archetypes(world: &World, title: &str, show_resources: bool) {
    println!(
        "--- {title} ({} archetypes in total)",
        world.archetypes().len()
    );
    let components = world.components();
    for archetype in world.archetypes().iter() {
        let holds_resource = archetype.contains(IS_RESOURCE);
        if archetype.is_empty() || (holds_resource && !show_resources) {
            continue;
        }
        // Component ids are opaque numbers; `Components` knows their names.
        let names: Vec<String> = archetype
            .iter_components()
            .map(|id| components.get_name(id).unwrap().shortname().to_string())
            .collect();
        println!(
            "  archetype {:>2} | table {:>2} | entities: {} | {}",
            archetype.id().index(),
            archetype.table_id().as_usize(),
            archetype.len(),
            names.join(", ")
        );
    }
}
```

Archetypes and tables are identified by small integers (`ArchetypeId`,
`TableId`), and the components of an archetype by `ComponentId`s, which the
`Components` registry translates back to names. Here is what it prints after
spawning three sensors (the first block lists every non-empty archetype of a fresh
World, including the one holding a resource):

```rust
// Three sensors with the same component set share one archetype and one table.
let sensors: Vec<Entity> = [85.3, 21.5, 22.0]
    .into_iter()
    .map(|t| world.spawn((Sensor, Temperature(t))).id())
    .collect();
let (hot, calibrated, last) = (sensors[0], sensors[1], sensors[2]);
print_archetypes(&world, "after spawning 3 sensors", false);
for (entity, label) in [(hot, "hot"), (calibrated, "calibrated"), (last, "last")] {
    print_location(&world, entity, label);
}
```

```text
--- fresh world (2 archetypes in total)
  archetype  1 | table  1 | entities: 1 | IsResource, DefaultQueryFilters
--- after spawning 3 sensors (3 archetypes in total)
  archetype  2 | table  2 | entities: 3 | Sensor, Temperature
  hot        1v0: archetype 2, table 2 row 0
  calibrated 2v0: archetype 2, table 2 row 1
  last       3v0: archetype 2, table 2 row 2
```

All three sensors share one archetype and one table, in rows 0, 1 and 2.
(`print_location` reads `world.entity(e).location()`, which reports exactly where an
entity's data lives.)

> [!NOTE]
> Component names are only available when Bevy's `debug` feature is enabled. The
> course workspace enables it through the `dev` feature. Without it, names print as a
> message asking you to enable the feature.

### Inserting a component moves the entity

Now the first sensor reads 85.3 °C and gets an `Alarm`:

```rust
// Adding a table component moves the entity to a new archetype AND a new table:
// every column value is copied into a row of the other table.
let reading = world.get::<Temperature>(hot).unwrap().0;
println!("Sensor {hot} reads {reading} C: raising an alarm");
world.entity_mut(hot).insert(Alarm { limit: 80.0 });
print_archetypes(&world, "after inserting Alarm into the hot sensor", false);
print_location(&world, hot, "hot");
// The last row of the old table was swapped into the row that became free.
print_location(&world, last, "last");
```

```text
Sensor 1v0 reads 85.3 C: raising an alarm
--- after inserting Alarm into the hot sensor (4 archetypes in total)
  archetype  2 | table  2 | entities: 2 | Sensor, Temperature
  archetype  3 | table  3 | entities: 1 | Sensor, Temperature, Alarm
  hot        1v0: archetype 3, table 3 row 0
  last       3v0: archetype 2, table 2 row 0
```

The hot sensor now has a different set of components, so it must belong to a
different archetype, one that did not exist until now. Bevy created it (with a new
table that has an `Alarm` column), then **moved** the entity: it copied the sensor's
`Sensor` and `Temperature` values into a new row of the new table, wrote the `Alarm`
value into that row, and removed the old row. Removing a row from the middle of a
column is done with a *swap-remove*: the last row of the table is moved into the
hole, so the columns stay contiguous. That is why the "last" sensor jumped from
row 2 to row 0 even though nobody touched it.

![Inserting Alarm into sensor 1v0 moves its row to the table of another archetype; the old table fills the gap by swapping its last row in.](../images/ch02-archetype-tables.svg)

This has three practical consequences:

1. **Structural changes cost more than value changes.** Changing a `Temperature`
   value is a write into a column. Inserting or removing a component copies all of the
   entity's table components to another table. For a few entities that is nothing;
   for a hundred thousand entities toggling a component every tick, it adds up.
2. **Row positions are not stable.** Any entity's row can change when *another*
   entity leaves its table. Never cache a row or a reference across structural
   changes; keep the `Entity` and look it up again.
3. **The first transition creates an archetype.** Bevy caches the result of "add
   `Alarm` to archetype X" as an edge in an *archetype graph*, so later transitions
   along the same edge are a lookup. But the archetype itself, once created, is never
   deleted, even when it becomes empty.

### Sparse-set storage

Tables are ideal for data you iterate over often and rarely add or remove. Some
components behave the opposite way: flags that are switched on and off frequently,
or components that only a few entities ever have. For those, Bevy offers a second
storage type, selected per component type:

```rust
#[derive(Component)]
#[component(storage = "SparseSet")]
struct Calibrating;
```

A sparse-set component does not live in the table. Each sparse-set component type has
its own storage: a dense array of values plus an index from entity to position, so
that insert, remove and lookup are all cheap and nothing else moves. The entity still
changes archetype (the archetype records *all* of its components), but its table row
stays where it is:

```rust
// Adding a sparse-set component creates a new archetype, but the entity keeps
// its table row: the table only stores table components.
world.entity_mut(calibrated).insert(Calibrating);
print_archetypes(
    &world,
    "after inserting Calibrating into another sensor",
    false,
);
print_location(&world, calibrated, "calibrated");
```

```text
--- after inserting Calibrating into another sensor (5 archetypes in total)
  archetype  2 | table  2 | entities: 1 | Sensor, Temperature
  archetype  3 | table  3 | entities: 1 | Sensor, Temperature, Alarm
  archetype  4 | table  2 | entities: 1 | Sensor, Temperature, Calibrating
  calibrated 2v0: archetype 4, table 2 row 1
```

The new archetype points to the *same* table as the plain sensors, and the
calibrated sensor kept its row. Two archetypes sharing a table is exactly what
happens when they differ only in sparse-set components.

![Archetypes are nodes of a graph whose edges are "insert" and "remove" operations. Archetypes that differ only by sparse-set components share a table.](../images/ch02-archetype-graph.svg)

The price is paid on iteration: a query over a sparse-set component has to look up
each entity in the sparse set instead of streaming down a column. The rule of thumb:

| Use table storage (default) for | Use sparse-set storage for |
|---|---|
| data read or written every tick (`Temperature`, `Position`) | markers and flags toggled often (`Calibrating`, `QualityHold`, `Selected`) |
| components most entities of a kind have | components only a few entities have at a time |

### Archetypes stay

Finally, the example removes both components again:

```rust
// Removing components moves the entities back. The archetypes they leave
// behind become empty, but they are never deleted.
world.entity_mut(hot).remove::<Alarm>();
world.entity_mut(calibrated).remove::<Calibrating>();
print_archetypes(&world, "after removing both again", false);
let empty = world
    .archetypes()
    .iter()
    .filter(|archetype| archetype.is_empty())
    .count();
println!("  ({empty} archetypes are now empty but still registered)");
```

```text
--- after removing both again (5 archetypes in total)
  archetype  2 | table  2 | entities: 3 | Sensor, Temperature
  (3 archetypes are now empty but still registered)
```

The entities are back in their original archetype, and the two archetypes they
visited remain registered, empty. Queries match archetypes, not entities:

```rust
// A query matches archetypes, not individual entities.
let mut alarms = world.query::<&Alarm>();
let limits: Vec<f32> = alarms.iter(&world).map(|alarm| alarm.limit).collect();
println!(
    "Query<&Alarm> matches {} archetype(s) and finds {} entities",
    alarms.matched_archetypes().count(),
    limits.len()
);
```

```text
Query<&Alarm> matches 1 archetype(s) and finds 0 entities
```

Empty archetypes cost little: a query skips an empty table almost for free. What
does cost is *fragmentation*: if your program creates thousands of different
component combinations (for example, by encoding many independent boolean states as
separate table components), there are many small tables, each query has many
archetypes to visit, and iteration loses its contiguity. Chapter 12 returns to this
with measurements. For now, the guideline is: model *what an entity is* with
components that rarely change, model *what an entity is doing right now* with
fields (an enum such as `OperatingState`) or with sparse-set markers.

## Immutable components

Back to the inventory. A serial number is stamped onto a part once, and nobody
should edit it in place:

```rust
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
#[component(immutable)]
struct SerialNumber(u32);
```

`#[component(immutable)]` makes it impossible to obtain a `&mut SerialNumber` while the
component is attached to an entity. The check happens at compile time: `get_mut`
and `&mut T` in queries require `Component<Mutability = Mutable>`, so

```rust
let mut serial = world.get_mut::<SerialNumber>(part).unwrap();
```

does not compile:

```text
error[E0271]: type mismatch resolving `<SerialNumber as Component>::Mutability == Mutable`
    --> src/main.rs:12:38
     |
  12 |     let mut serial = world.get_mut::<SerialNumber>(part).unwrap();
     |                                      ^^^^^^^^^^^^ type mismatch resolving ...
...
note: required by a bound in `bevy::bevy_ecs::world::World::get_mut`
...
1365 |     pub fn get_mut<T: Component<Mutability = Mutable>>(
     |                                 ^^^^^^^^^^^^^^^^^^^^ required by this bound ...
```

You can still *replace* the value, which is what you do to correct a mistake:

```rust
// `world.get_mut::<SerialNumber>(..)` would not compile: the component is
// immutable. To correct a serial number, replace the whole value.
world.entity_mut(replacement).insert(SerialNumber(2006));
println!(
    "Re-stamped: {:?}",
    world.get::<SerialNumber>(replacement).unwrap()
);
```

```text
Re-stamped: SerialNumber(2006)
```

(For read-modify-write, `world.modify_component(entity, |s: &mut SerialNumber| ...)`
removes the value, lets you change it, and puts it back.) Why would you want this
restriction? Because every change to an immutable component goes through an insert
or a replacement, and Bevy can run code on each of those events (component *hooks*
and *observers*, Chapter 7). That makes it possible to maintain an index, say a map
from serial number to entity, that is guaranteed to stay in sync. Doing the same for
a mutable component would require intercepting every `&mut` access, which would be
far too expensive.

## Taking and removing

```rust
// The first part is shipped: `take` removes a component and hands it back.
let last_stop = world.entity_mut(parts[0]).take::<AtStation>();
let last_name = world.get::<Name>(last_stop.unwrap().0).unwrap();
println!("Shipped #1001, last seen at {last_name}");
// `remove` drops components without returning them (missing ones are ignored).
world
    .entity_mut(parts[0])
    .remove::<(AtStation, QualityHold)>();
```

```text
Shipped #1001, last seen at Drill
```

`take::<B>()` removes a bundle and returns its values, which is handy when you want
to move data elsewhere; it returns `None` (and removes nothing) unless the entity has
every component of the bundle. `remove::<B>()` drops the components and silently
ignores the ones that are missing. Like `insert`, both move the entity to another
archetype.

## Disabled entities

Sometimes you want an entity to vanish from the simulation temporarily without
losing its data: a station under maintenance, a sensor taken offline, a template
that should be cloned but never simulated. Bevy has a built-in marker for that,
`Disabled` (in `bevy::ecs::entity_disabling`):

```rust
// Paint goes into maintenance: `Disabled` hides it from ordinary queries.
world.entity_mut(paint).insert(Disabled);
let mut all_stations = world.query_filtered::<&Name, With<Station>>();
let visible: Vec<&str> = all_stations.iter(&world).map(Name::as_str).collect();
println!("Visible stations while paint is disabled: {visible:?}");
// The entity still exists and can be reached directly or by asking for it.
let mut disabled = world.query_filtered::<&Name, With<Disabled>>();
let hidden: Vec<&str> = disabled.iter(&world).map(Name::as_str).collect();
println!(
    "Disabled: {hidden:?}, still readable: {:?}",
    world.get::<CycleTime>(paint).unwrap()
);
world.entity_mut(paint).remove::<Disabled>();
println!(
    "After re-enabling: {} stations",
    all_stations.iter(&world).count()
);
```

```text
Visible stations while paint is disabled: ["Press", "Drill"]
Disabled: ["Paint"], still readable: CycleTime(9.0)
After re-enabling: 3 stations
```

Every World has a set of *default query filters*, and `Disabled` is in it: queries
that do not mention `Disabled` behave as if they had an implicit
`Without<Disabled>`. Queries that do mention it, with `With<Disabled>`,
`Has<Disabled>` or the special filter `Allow<Disabled>`, see disabled entities.
Direct access through `world.get` and entity handles is unaffected, so nothing is
lost, and removing the marker brings the entity back. You can register your own
disabling components with `world.register_disabling_component::<T>()`. Note that
disabling affects only the entity itself, not its children or other related entities
(Chapter 8 introduces hierarchies; `EntityCommands::insert_recursive` can disable a
whole tree).

## A first look at resources

Some data exists once per World rather than once per entity: the line's name, the
current shift, a configuration, a random-number generator. Those are **resources**:

```rust
/// Line-wide data that exists exactly once: a resource (Chapter 5).
#[derive(Resource)]
struct LineInfo {
    name: &'static str,
    shift: u32,
}
```

```rust
world.insert_resource(LineInfo {
    name: "Line 1",
    shift: 1,
});
world.resource_mut::<LineInfo>().shift += 1;
let info = world.resource::<LineInfo>();
println!("{} is on shift {}", info.name, info.shift);
// Since Bevy 0.19 a resource is stored on its own entity.
let holder = world.resource_entity::<LineInfo>().unwrap();
println!(
    "LineInfo lives on entity {holder}; the world now holds {} entities",
    world.entity_count()
);
```

```text
Line 1 is on shift 2
LineInfo lives on entity 62v1; the world now holds 10 entities
```

`insert_resource` adds or replaces the value, `resource::<R>()` and
`resource_mut::<R>()` access it (and panic if it is missing), and `get_resource` and
`get_resource_mut` return `Option`s. `init_resource::<R>()` creates it from `Default`.

The output answers the riddle from the beginning of the chapter. **Since Bevy 0.19,
resources are stored as components on entities of their own**, marked with an
`IsResource` component. A fresh World already contains one resource,
`DefaultQueryFilters` (the list of disabling components you just used), and therefore
one entity. Inserting `LineInfo` created another. Most of the time you do not need to
care, but it has visible effects: entity counts include resource entities, and a
query that matches *every* entity (for example `world.query::<Entity>()`) visits them
too. Chapter 5 covers resources properly, including why this design was chosen.

## Putting it together: the line inventory

Here is the complete output of `ch02_world_inventory`, which you have now seen
section by section:

```text
A fresh world holds 1 entity
Spawned stations 1v0, 2v0, 3v0
  press: index 1, generation 0
  press has Idle and PartCounter { good: 0, scrap: 0 } (added by #[require])
  paint is Down
Spawned 5 parts at the press
Stations:
  Press  cycle  4.0 s  Running  good  0 scrap 0
  Drill  cycle  6.5 s  Running  good 12 scrap 0
  Paint  cycle  9.0 s  Down     good  0 scrap 0
Parts:
  #1001 at Drill
  #1002 at Drill
  #1005 at Press
  #1004 at Press
  #1003 at Press  [quality hold]
Looking up 6v0 after despawn:
  Entity despawned: The entity with ID 6v0 is invalid; its index now has generation 1.
Note that interacting with a despawned entity is the most common cause of ...
Replacement part is 63v1
Re-stamped: SerialNumber(2006)
Shipped #1001, last seen at Drill
Visible stations while paint is disabled: ["Press", "Drill"]
Disabled: ["Paint"], still readable: CycleTime(9.0)
After re-enabling: 3 stations
Line 1 is on shift 2
LineInfo lives on entity 62v1; the world now holds 10 entities
```

Reading it from top to bottom retells the chapter: a World with one resource entity,
three stations whose missing components were filled in by `#[require]`, five parts
that point at stations through `AtStation`, writes through `Mut<T>`, a query with
`With` and `Has`, a despawn that frees an index for reuse with a new generation, an
immutable serial number replaced as a whole, `take` and `remove`, a station hidden by
`Disabled`, and finally a resource that turns out to be an entity.

Everything in this program is plain Rust calling methods on a value. There is no
framework calling back into your code, no global state, and no hidden thread. That
is worth remembering when you test code (Chapter 14 builds unit tests on exactly
this API) or when you use `bevy_ecs` on its own as a data structure in a non-Bevy
program (Chapter 28).

## Common pitfalls

- **Borrowing the World twice.** `EntityWorldMut`, `Mut<T>` and query iterators
  borrow the World. Finish with one before starting another; extract plain values
  (`Copy` types, clones) when you need them across operations.
- **Keeping stale `Entity` values.** After a despawn, the ID is dead forever. Check
  the result of `get_entity`/`get` instead of unwrapping when an ID may be stale.
- **Expecting `insert` to fail on duplicates.** It replaces the existing value. Use
  `insert_if_new` when you mean "only if missing".
- **Relying on iteration order.** Sort query results when order matters.
- **Toggling table components every tick.** Each toggle moves the entity between
  tables. Use an enum field or a sparse-set marker for fast-changing state.
- **Counting entities to count "things".** `world.entity_count()` and queries over
  all entities include resource entities. Count with a query over the marker you
  care about (`With<Station>`).
- **Persisting `Entity` values.** They are only meaningful inside one running World.
  Give entities your own stable identifiers when you save or exchange data.

## Summary

- The **World** is an in-memory database owning entities, components, resources and
  the metadata that indexes them. `bevy_ecs` can be used directly, with no `App`.
- An **`Entity`** is an opaque 64-bit ID made of an index and a generation; the
  generation makes reused indices distinguishable, so stale IDs produce errors
  instead of wrong data.
- **Components** are plain `Send + Sync + 'static` Rust types: markers, newtypes,
  enums and structs. An entity has at most one component of each type.
- The direct API covers everything: `spawn`, `entity`/`get_entity`, `entity_mut`,
  `get`/`get_mut`, `insert`/`remove`/`take`, `despawn`, and `query`/`query_filtered`
  returning a reusable `QueryState`.
- **Required components** (`#[require(...)]`) insert missing components with
  defaults or given values, turning conventions into invariants.
- An **archetype** is a unique set of component types; its table stores components
  column by column. Inserting or removing a table component moves the entity to
  another table; sparse-set components avoid that move at some iteration cost.
  Archetypes are never deleted.
- **Immutable components** can only be replaced, never mutated in place, which lets
  hooks and observers see every change.
- **`Disabled`** hides entities from queries that do not ask for it.
- **Resources** are per-World singletons, stored on their own entities since 0.19.

## Exercises

1. **Station lookup by name.** Write a function
   `fn find_station(world: &mut World, name: &str) -> Option<Entity>` that uses a
   query over `(Entity, &Name)` with a `With<Station>` filter.
   *Hint:* `Name` dereferences to `str`, and `Iterator::find` does the rest.
2. **Required conveyor.** Add a `Conveyor { from: Entity, to: Entity }` component and
   make it require a `Speed(f32)` with a default of 0.5 m/s, using the `=` syntax.
   Spawn two conveyors and print their speeds.
   *Hint:* `#[require(Speed = Speed(0.5))]`.
3. **Counting moves.** In `ch02_archetypes`, insert `Alarm` into all three sensors
   one after the other and print each sensor's location after every insert. Predict
   the rows before you run it.
   *Hint:* every insert is a swap-remove from the old table and a push onto the new.
4. **Sparse or table?** Turn `Alarm` into a sparse-set component and rerun
   `ch02_archetypes`. Which archetypes still get their own table?
   *Hint:* look at the table column of the output.
5. **Dangling references.** Despawn the drill in `ch02_world_inventory` while parts
   still point at it, then print every part's station name without panicking.
   *Hint:* `world.get::<Name>(at.0)` returns an `Option`.
