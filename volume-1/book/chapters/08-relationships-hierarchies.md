# Chapter 8 · Relationships, Hierarchies and Hooks

Almost nothing in an industrial system stands alone. A plant contains lines, a line
contains stations, a station owns its sensors. Electricity flows from a substation
through a feeder to a customer; a pallet sits on a conveyor that feeds a machine. Some
of these structures are trees, some are general graphs, and all of them must stay
consistent while the program runs: when a station is removed, its sensors go with it;
when a feeder is re-routed, both the old and the new supplier must know about it.

In an object-oriented program you would reach for references between objects, which
in Rust quickly turns into a thicket of `Rc<RefCell<...>>` and `Weak` pointers. In a
relational database you would use foreign keys, indexes and `ON DELETE` rules, and the
database would keep everything consistent for you. Bevy takes the database route.
Its **relationships** are ordinary components that store an `Entity`, paired with a
second component on the other end that Bevy maintains automatically. Under the hood,
that maintenance is done by **component hooks**, the same mechanism you can use to
enforce your own invariants.

**In this chapter you will learn:**

- why `ChildOf` is the source of truth and `Children` only a mirror, and how hooks keep
  the two in sync
- the different ways to spawn and connect related entities: `children!`, `related!`,
  `with_children`, `with_related_entities`, `add_related` and friends
- what happens when you despawn an entity that takes part in a relationship
  (`linked_spawn` cascades versus detaching)
- how to walk trees with `iter_ancestors`, `iter_descendants` and `root_ancestor`
- how to declare your own relationships, control their ordering and allow
  self-references
- how to model many-to-many graphs with edge entities
- how to write component hooks that enforce invariants such as unique identifiers

## Entities that point at entities

The obvious way to say "this feeder is supplied by that substation" is a component
holding the substation's `Entity`:

```rust
#[derive(Component)]
struct SuppliedBy(Entity); // a plain component, not (yet) a relationship
```

This works, and `Entity` is a safe thing to store: as you saw in Chapter 2, an entity ID
contains a generation, so if the substation is despawned and its slot reused, a lookup
with the old ID fails instead of silently returning the new occupant. But the plain
component leaves three problems for you to solve:

1. **Reverse lookups.** "Which feeders does this substation supply?" requires scanning
   every entity with `SuppliedBy`. With thousands of assets and many such questions per
   frame, that is the ECS equivalent of a full table scan.
2. **Consistency.** If you also store a `Vec<Entity>` of feeders on the substation to
   speed things up, every piece of code that changes a `SuppliedBy` must remember to
   update the list on both the old and the new substation.
3. **Deletion rules.** When a substation is despawned, should its feeders disappear too,
   or should they just lose their supply? Either way, somebody has to do it.

A database solves exactly these problems with a *foreign key* (the `SuppliedBy`
column), an *index* on that column (the reverse lookup) and `ON DELETE CASCADE` or
`ON DELETE SET NULL` rules. Bevy relationships are the same idea:

| Database concept           | Bevy relationship                                  |
|----------------------------|----------------------------------------------------|
| foreign key column         | `Relationship` component on the source, e.g. `ChildOf` |
| index on that column       | `RelationshipTarget` component on the target, e.g. `Children` |
| `ON DELETE SET NULL`       | default: sources lose their relationship component |
| `ON DELETE CASCADE`        | `linked_spawn`: sources are despawned too          |

The rule to remember is that **the relationship side is the truth and the target side
is derived**. You change the structure by inserting or removing the relationship
component; you never edit the target's list. Bevy enforces this: relationship
components are immutable (you cannot query them with `&mut`), and the collection inside
a target component must be a private field.

## The built-in hierarchy: `ChildOf` and `Children`

Bevy ships one relationship out of the box: `ChildOf(pub Entity)` and its target
`Children`. It is used throughout the engine. Transforms and visibility propagate down
it (Chapter 18), UI layout is a hierarchy of nodes (Chapter 21), and scenes are trees of
entities. For your own data it is the natural choice whenever one entity *owns* others.

Let's explore it with the raw `World` API, without an `App`. The full program is in
`code/examples/examples/ch08_hierarchy_basics.rs`:

```rust
let line = world.spawn(Name::new("Line 1")).id();
let press = world.spawn((Name::new("Press"), ChildOf(line))).id();
let oven = world.spawn((Name::new("Oven"), ChildOf(line))).id();
// The hooks of ChildOf have already filled in the parent's Children.
println!("Line 1 children: {}", children_of(&world, line));

// Re-parenting is just inserting a new ChildOf value.
let line2 = world.spawn(Name::new("Line 2")).id();
world.entity_mut(oven).insert(ChildOf(line2));
println!("after re-parenting the oven:");
println!("  Line 1: {}", children_of(&world, line));
println!("  Line 2: {}", children_of(&world, line2));

// Removing the last ChildOf removes the (now empty) Children component.
world.entity_mut(press).remove::<ChildOf>();
println!(
    "after detaching the press, Line 1: {}",
    children_of(&world, line)
);
```

Running it prints (the first five lines are from this part):

```text
Line 1 children: Press, Oven
after re-parenting the oven:
  Line 1: Press
  Line 2: Oven
after detaching the press, Line 1: -
```

Notice what you did *not* do: you never touched `Children`. Inserting `ChildOf(line)`
on the press made `Children` appear on the line, with the press in it. Inserting a
different `ChildOf` on the oven moved it from one list to the other. Removing the
press's `ChildOf` removed it from the line's list, and because the list became empty,
Bevy removed the `Children` component altogether. "Has children" is therefore a
structural property you can filter on with `With<Children>`.

![The relationship component on each source is the truth; hooks maintain the mirror component on the target.](../images/ch08-mirror.svg)

How does this work? `ChildOf` derives `Component` with a `#[relationship(...)]`
attribute, and that attribute installs two **component hooks** (introduced in
Chapter 7): an `on_insert` hook that adds the entity to the target's collection
(creating the target component if needed), and an `on_discard` hook that removes it
again and deletes the target component once it is empty. `Children` in turn carries an
`on_discard` hook (removing `Children` detaches all children) and an `on_despawn` hook
(despawning the parent despawns the children). Hooks run synchronously as part of the
insert, remove or despawn operation, which is why the mirror is up to date the moment
`world.spawn(...)` returns.

> [!NOTE]
> When you use `Commands` instead of the `World` directly, nothing happens until the
> commands are applied at the next sync point (Chapter 5). A system that spawns a child
> with `commands.spawn(ChildOf(parent))` will not see it in the parent's `Children`
> during the same system. Hooks themselves also queue some of their work as commands,
> which the `World` flushes before the operation returns.

### Spawning hierarchies

Writing `ChildOf(parent)` on every child works, but it is verbose and requires the
parent's ID up front. Bevy offers more convenient forms:

```rust
// Declarative: a parent and its children in one bundle.
let cell = world
    .spawn((
        Name::new("Cell A"),
        children![
            Name::new("Robot"),
            (Name::new("Fixture"), children![Name::new("Clamp")]),
        ],
    ))
    .id();
// Imperative: a closure that receives a spawner bound to the parent.
world.entity_mut(cell).with_children(|cell| {
    for name in ["Camera", "Light curtain"] {
        cell.spawn(Name::new(name));
    }
});
// Existing entities can be attached at a given position.
world.entity_mut(cell).insert_children(0, &[press]);
println!("Cell A children: {}", children_of(&world, cell));

// Children is ordered and can be sorted in place (membership is untouched).
let names: HashMap<Entity, String> = world
    .query::<(Entity, &Name)>()
    .iter(&world)
    .map(|(entity, name)| (entity, name.to_string()))
    .collect();
let mut children = world.get_mut::<Children>(cell).unwrap();
children.sort_by_cached_key(|entity| names[entity].clone());
println!("sorted by name:  {}", children_of(&world, cell));
```

```text
Cell A children: Press, Robot, Fixture, Camera, Light curtain
sorted by name:  Camera, Fixture, Light curtain, Press, Robot
```

- **`children![...]`** is a bundle. Spawning it together with the parent's other
  components inserts `Children` and spawns every listed bundle as a child, recursively.
  It is the declarative form: the structure of the code mirrors the structure of the
  data. It accepts any number of entries (internally, long lists are nested into
  tuples of at most 12).
- **`with_children(|spawner| ...)`** takes a closure that receives a `ChildSpawner`
  (or a `ChildSpawnerCommands` when called on `EntityCommands`). Everything spawned
  through it becomes a child. Use it when the children come from data, as in a loop.
- **`add_child`/`add_children`** attach entities that already exist, appending them;
  **`insert_child`/`insert_children`** put them at a given index; **`with_child(bundle)`**
  spawns a single child.

The remaining hierarchy methods on `EntityWorldMut` and `EntityCommands` are named
consistently: `detach_child`, `detach_children` and `detach_all_children` break the link
without despawning anything, `replace_children` swaps the whole set (dropping duplicates),
and `despawn_children` despawns the children but keeps the parent.

> [!NOTE]
> **Changed in 0.20:** the deprecated `clear_children`, `remove_children` and
> `remove_child` methods were removed. Use `detach_all_children`, `detach_children` and
> `detach_child` instead. Older tutorials also show `Parent` and `despawn_recursive()`;
> those are from before relationships existed (Bevy 0.15 and earlier). Today the
> component is `ChildOf` and a plain `despawn()` is recursive.

`Children` is an *ordered* list: children appear in the order they were added, removing
one preserves the order of the others, and `insert_children` places entities at a
position. Order matters whenever children represent a sequence: the stations along a
line, the rows of a table in a UI, the layers of a stack. When you need a different
order, `Children` offers `sort_by`, `sort_by_key`, `sort_by_cached_key`, their unstable
variants and `swap`. They only permute the list, so they cannot break the relationship.

### Despawning

Despawning a parent despawns its whole subtree. The last part of the program despawns
`Cell A` and compares the entity count before and after:

```rust
let before = world.entity_count();
world.entity_mut(cell).despawn();
let after = world.entity_count();
println!("despawning Cell A removed {} entities", before - after);
```

```text
despawning Cell A removed 7 entities
```

`Cell A` had the press, the robot, the fixture with its clamp, a camera and a light
curtain below it, so the despawn removes seven entities including itself. This cascade is the
`linked_spawn` behavior of `Children`, which you will meet again when you declare your
own relationships. Despawning a *child*, on the other hand, simply removes it from its
parent's list.

### Walking the tree

Many questions about a hierarchy are traversals: "which line is this sensor on?",
"list everything below this cell". Bevy provides traversal helpers as methods on
`Query`. They need a query whose data is exactly the relationship component (for walking
up) or the target component (for walking down):

```rust
let clamp = world
    .run_system_once(|names: Query<(Entity, &Name)>| {
        names.iter().find(|(_, n)| n.as_str() == "Clamp").unwrap().0
    })
    .unwrap();
world
    .run_system_once(
        move |parents: Query<&ChildOf>,
              children: Query<&Children>,
              names: Query<&Name>| {
            let name = |e: Entity| names.get(e).unwrap().as_str();
            let up: Vec<_> = parents.iter_ancestors(clamp).map(name).collect();
            println!("ancestors of Clamp: {}", up.join(" <- "));
            let root = parents.root_ancestor(clamp);
            let down: Vec<_> = children.iter_descendants(root).map(name).collect();
            println!(
                "descendants of {} (breadth-first): {}",
                name(root),
                down.join(", ")
            );
        },
    )
    .unwrap();
```

```text
ancestors of Clamp: Fixture <- Cell A
descendants of Cell A (breadth-first): Camera, Fixture, Light curtain, Press, Robot, Clamp
```

The helpers available in 0.20 are:

| Method on `Query`                   | Query data          | Yields                                       |
|-------------------------------------|---------------------|----------------------------------------------|
| `iter_ancestors(e)`                 | `&R` (e.g. `&ChildOf`) | parent, grandparent, ... (not `e` itself) |
| `root_ancestor(e)`                  | `&R`                | the topmost ancestor (or `e`)                |
| `related(e)`                        | `&R`                | `Option<Entity>`: the direct target          |
| `iter_descendants(e)`               | `&S` (e.g. `&Children`) | all descendants, breadth-first          |
| `iter_descendants_depth_first(e)`   | `&S`                | all descendants, depth-first                 |
| `iter_leaves(e)`                    | `&S`                | descendants without children                 |
| `relationship_sources(e)`           | `&S`                | the direct sources (children)                |
| `iter_siblings(e)`                  | `(Option<&R>, Option<&S>)` | other children of the same parent     |

These helpers are thin: each step is a `query.get(entity)`, a hash-free random access
into the archetype tables. They do not cache anything and they assume a tree. On a graph
with a cycle, `iter_ancestors` and `root_ancestor` loop forever; the documentation says
so explicitly, and you will see shortly when cycles can occur.

If you need the components of the children rather than their IDs, combine `Children`
with a second query: `for child in children { if let Ok(x) = sensors.get(*child) ... }`.
The batch form `sensors.iter_many(children)` also works, but note the 0.20 change below.

> [!NOTE]
> **Changed in 0.20:** `Query::iter_many` and its variants now yield
> `Result<Item, QueryEntityError>` for each entity instead of silently skipping entities
> that do not match. Call `.matched()` on the iterator to get the old behavior:
> `sensors.iter_many(children).matched()`.

## Custom relationships

`ChildOf` means "is owned by". Most domains have other relations that are *not*
ownership: an asset is supplied by another, a part is routed to a machine, a sensor
monitors a conveyor. Using `ChildOf` for those would be wrong in two ways. You could
only have one such relation per entity (an entity has at most one `ChildOf`), and
despawning the "parent" would delete things that should survive.

Declaring your own relationship takes two derives. Here is the supply relation of the
power grid example in `code/examples/examples/ch08_power_grid.rs`:

```rust
/// "I am supplied by that asset." Lives on the downstream entity and is the
/// source of truth: to re-route power you insert a new `PoweredBy`.
#[derive(Component, Debug)]
#[relationship(relationship_target = Powers)]
struct PoweredBy(Entity);

/// "These assets are supplied by me." Maintained by Bevy's hooks; the field
/// is private so nobody can edit the list by hand.
#[derive(Component, Debug)]
#[relationship_target(relationship = PoweredBy)]
struct Powers(Vec<Entity>);
```

- `#[relationship(relationship_target = Powers)]` on the source component generates the
  `Relationship` trait implementation and the two hooks you saw for `ChildOf`.
- `#[relationship_target(relationship = PoweredBy)]` on the target component generates
  `RelationshipTarget`. Each side names the other, so the compiler checks that they
  match.
- The target's collection must be private. Writing `pub struct Powers(pub Vec<Entity>)`
  is a compile error ("The collection in RelationshipTarget must be private...").
  Reading is fine: every target component has `iter()`, `len()` and `is_empty()`.

That is all. From now on, `commands.spawn((Feeder, PoweredBy(substation)))` makes the
feeder appear in the substation's `Powers`, inserting a different `PoweredBy` re-routes
it, and all the spawning and traversal APIs work with your relationship. The generic
forms take the relationship type as a parameter: `with_related::<PoweredBy>(bundle)`,
`with_related_entities::<PoweredBy>(|spawner| ...)`, `add_related::<PoweredBy>(&[..])`,
`remove_related`, `replace_related`, `detach_all_related`, `despawn_related::<Powers>()`
and `related!(Powers[...])`. The `children!` macro is literally
`related!(Children[...])`.

### Despawn behavior: `linked_spawn`

By default, a relationship behaves like `ON DELETE SET NULL`: when the target is
despawned, its `on_discard` hook removes the relationship component from every source.
The sources survive, now unattached. Add `linked_spawn` to get `ON DELETE CASCADE`:

```rust
#[derive(Component)]
#[relationship_target(relationship = PoweredBy, linked_spawn)]
struct Powers(Vec<Entity>);
```

With it, the target also gets an `on_despawn` hook that despawns all sources, which
cascades further if they have linked relationships of their own. `Children` is declared
this way; that is the whole secret behind recursive despawn. The flag also controls
cloning: when entity cloning is configured with linked cloning, cloning a target clones
its linked sources too.

Choose by asking what the relation *means*. Ownership (a station and its sensors, a
document and its pages) wants `linked_spawn`. Association (supply, routing, monitoring)
does not: when a feeder is decommissioned, the customers are still there, they just
lack supply, and you want to find them.

### Data on the relationship and other collections

The relationship component may carry extra fields, as long as they implement `Default`
(Bevy must be able to build the component from just an `Entity`). Mark the entity field
with `#[relationship]` when there is more than one field:

```rust
#[derive(Component)]
#[relationship(relationship_target = Feeds)]
struct FedBy {
    #[relationship]
    conveyor: Entity,
    lane: u8, // defaults to 0 when created by add_related and friends
}
```

Similarly, the target can use other collections than `Vec<Entity>`: `SmallVec<[Entity;
N]>` avoids an allocation for small fan-outs, `EntityHashSet` and `BTreeSet<Entity>`
give set semantics, `EntityIndexSet` keeps insertion order with fast removal, and a
single `Entity` turns the relationship into **one-to-one**: when a second source points
at the same target, the first one loses its relationship. Only `Vec` and `SmallVec`
are *ordered* collections in Bevy's sense (they implement
`OrderedRelationshipSourceCollection`), which `insert_related::<R>(index, &[...])`
requires.

### Self-referential relationships

By default a relationship may not point at its own entity: the insert hook logs a
warning and removes the component again. That protects the traversal helpers, which
would otherwise loop forever. Some relations are legitimately reflexive, for example a
station that is its own backup or a sensor that monitors itself. For those, opt in:

```rust
#[derive(Component)]
#[relationship(relationship_target = BackedUpBy, allow_self_referential)]
struct BackupFor(Entity);

#[derive(Component)]
#[relationship_target(relationship = BackupFor)]
struct BackedUpBy(Vec<Entity>);
```

> [!NOTE]
> **New in 0.19:** the `allow_self_referential` option. If you use it, never call
> `iter_ancestors` or `root_ancestor` on that relationship without a visited set.

## Graphs: many-to-many with edge entities

A relationship is one-to-many: each source points at exactly one target, because an
entity can have only one component of a given type. Real networks are many-to-many:
substations are meshed by tie lines, conveyors merge and split, a product can be
processed on several machines and each machine processes many products.

The ECS answer is the same as the relational one, a *join table*: make every edge an
**entity**. The edge entity carries the edge's data and points at both ends through two
different relationships:

```rust
/// An edge entity: a tie line between two substations. The edge carries its
/// own data (capacity) and points at both ends through two relationships.
#[derive(Component)]
struct TieLine {
    capacity_kw: f32,
}

#[derive(Component)]
#[relationship(relationship_target = LinesOut)]
struct LineFrom(Entity);

/// `linked_spawn`: despawning a substation also despawns its tie lines,
/// because an edge with a missing endpoint is meaningless.
#[derive(Component)]
#[relationship_target(relationship = LineFrom, linked_spawn)]
struct LinesOut(Vec<Entity>);

#[derive(Component)]
#[relationship(relationship_target = LinesIn)]
struct LineTo(Entity);

#[derive(Component)]
#[relationship_target(relationship = LineTo, linked_spawn)]
struct LinesIn(Vec<Entity>);
```

A substation now has a `LinesOut` list and a `LinesIn` list, both maintained by hooks.
Finding the neighbors of a node means walking from the node to its edges and from each
edge to the other end. You will see that code in the restoration step below. Because
the edge is an entity, it can have any components you like: capacity, impedance, an
in-service flag, a `Name`, even an observer. And because both target components are
`linked_spawn`, despawning a substation removes its tie lines, so no edge ever dangles.

![The power grid example: supply relationships form a tree, ChildOf attaches sensors, and a tie line is an edge entity with two relationships.](../images/ch08-power-grid.svg)

Edge entities are a good default for graphs whose structure changes at runtime and whose
edges have data. For large, mostly static graphs on which you run heavy algorithms
(shortest paths, max-flow), consider keeping a dedicated graph structure in a resource,
such as a `petgraph` graph whose nodes store `Entity` IDs, and rebuild it when the
topology changes. The ECS stays the source of truth; the resource is a cache optimized
for the algorithm.

## Hooks for invariants

Relationships showed what hooks are good at: keeping derived data consistent with the
truth, no matter which code path changed it. You can use the same mechanism for your
own invariants. Chapter 7 compared hooks with observers; the short version is that
hooks are part of the component's *definition*, there is at most one hook of each kind
per component, they run first and synchronously inside the world operation, and they
cannot be removed. That makes them the right tool for rules that must never be
violated, and the wrong tool for application logic.

A hook is a plain function `fn(DeferredWorld, HookContext)`. `HookContext` tells you
which `entity` and `component_id` triggered it (plus the source `caller` location when
the `track_location` feature is on). `DeferredWorld` lets you read and write components
and resources, write messages and trigger events, but not change the world's structure
directly: spawning, inserting and removing must go through `world.commands()`. There are
five kinds:

| Hook         | Runs when                                                   |
|--------------|-------------------------------------------------------------|
| `on_add`     | the component is added to an entity that did not have it    |
| `on_insert`  | the component is inserted, whether or not it was there      |
| `on_discard` | a value is about to go away: replaced, removed or despawned |
| `on_remove`  | the component is removed or despawned (not when replaced)   |
| `on_despawn` | the entity is despawned                                     |

On insertion, `on_add` runs before `on_insert`. On despawn the order is `on_despawn`,
then `on_discard`, then `on_remove`. All of them run while the data is still present,
so a discard hook can read the old value.

> [!NOTE]
> **Changed in 0.19:** the hook formerly called `on_replace` is now `on_discard`, and
> the matching lifecycle event `Replace` is now `Discard`. **Changed in 0.20:**
> lifecycle observers name the component inside the event type,
> `On<Discard<MyComponent>>` instead of `On<Discard, MyComponent>`.

Here is a *unique index*, the ECS version of a `UNIQUE` constraint. Every grid asset has
an `AssetTag`; a resource maps tags to entities, and the hooks guarantee that the map
is always right and that no two entities share a tag:

```rust
/// A unique asset identifier, like a UNIQUE column in a database table.
/// Immutable: the only way to change it is to insert a new value, and that
/// always runs the hooks, so the index below can never go stale.
#[derive(Component, Debug)]
#[component(immutable, on_insert = register_tag, on_discard = unregister_tag)]
struct AssetTag(&'static str);

/// The "index": tag -> entity, maintained exclusively by the hooks.
#[derive(Resource, Default)]
struct AssetRegistry(HashMap<&'static str, Entity>);

fn register_tag(mut world: DeferredWorld, ctx: HookContext) {
    let tag = world.get::<AssetTag>(ctx.entity).unwrap().0;
    let owner = world.resource::<AssetRegistry>().0.get(tag).copied();
    match owner {
        Some(owner) if owner != ctx.entity => {
            // Reject the duplicate. Hooks cannot change the world's structure
            // directly, but they can queue commands.
            let name = world.get::<Name>(ctx.entity).map_or("?", Name::as_str);
            println!("  rejected duplicate tag {tag} on '{name}'");
            world.commands().entity(ctx.entity).remove::<AssetTag>();
        }
        _ => {
            world
                .resource_mut::<AssetRegistry>()
                .0
                .insert(tag, ctx.entity);
        }
    }
}

fn unregister_tag(mut world: DeferredWorld, ctx: HookContext) {
    let tag = world.get::<AssetTag>(ctx.entity).unwrap().0;
    let mut registry = world.resource_mut::<AssetRegistry>();
    // Only remove the entry we own: a rejected duplicate being discarded
    // must not unregister the original holder of the tag.
    if registry.0.get(tag) == Some(&ctx.entity) {
        registry.0.remove(tag);
    }
}
```

Three details make this robust:

- **The component is immutable** (`#[component(immutable)]`). If it were mutable,
  someone could write `tag.0 = "X"` through a `&mut AssetTag` and no hook would run.
  With an immutable component, the only way to change the value is to insert a new one,
  which runs `on_discard` for the old value and `on_insert` for the new one. Bevy
  applies the same reasoning to relationship components, which are always immutable.
- **`on_discard`, not `on_remove`.** Discard runs on replacement, removal and despawn,
  so the index can never keep a stale entry. Remove would miss replacements.
- **Rejection is a command.** The hook cannot remove a component directly, so it queues
  `remove::<AssetTag>()`. That removal runs the discard hook, which is why
  `unregister_tag` only deletes the entry when the entry belongs to the entity being
  discarded. Otherwise rejecting a duplicate would unregister the original.

Hooks can be declared in the derive, as here (`on_add = path`, or just `on_add` for
`Self::on_add`), or registered at runtime with
`world.register_component_hooks::<T>().on_insert(...)`, which panics if the component
already has that hook or is already in use. When you put your own hooks on a
relationship component, Bevy runs yours first and then the relationship's own. Be
careful there: removing the relationship from inside your `on_insert` hook races with
the bookkeeping the relationship hook queues right after it. Validate relationships
before inserting them, in the code that creates them.

## Putting it together: a power grid

The example `ch08_power_grid` models a small distribution grid: two substations, three
feeders, five consumers, sensors owned by assets, and a tie line between the
substations. A scripted sequence then builds the grid, inspects it, simulates a fault,
restores supply over the tie line, decommissions a feeder and checks the invariants.
Like the official relationship example, it uses a plain `World` and runs each step as a
system with `run_system_once` (Chapter 3), so you can see the effect of every step
in isolation.

### Components and bundles

The asset kinds are marker components, and two small bundle functions keep the spawning
code readable:

```rust
/// Kind markers: every grid asset carries exactly one of these.
#[derive(Component)]
struct Substation;

#[derive(Component)]
struct Feeder;

/// A customer connection with its present demand.
#[derive(Component)]
struct Consumer {
    load_kw: f32,
}

/// A measurement device. Sensors are *owned* by an asset: they are its children.
#[derive(Component)]
struct Sensor;

/// The protection of this asset has tripped.
#[derive(Component)]
struct Faulted;

/// This asset currently has no supply.
#[derive(Component)]
struct Deenergized;
```

```rust
fn feeder(tag: &'static str) -> impl Bundle {
    (
        Feeder,
        Name::new(tag),
        AssetTag(tag),
        // Every feeder owns a current sensor (ChildOf/Children).
        children![(Sensor, Name::new("current"))],
    )
}

fn consumer(name: &'static str, tag: &'static str, load_kw: f32) -> impl Bundle {
    (Consumer { load_kw }, Name::new(name), AssetTag(tag))
}
```

`feeder` returns `impl Bundle` that already contains a `children!` bundle. Bundles with
related entities compose like any other bundle, so every feeder comes with its current
sensor.

### Building the grid

```rust
fn build_grid(mut commands: Commands) {
    // Declarative: the whole North subtree in a single spawn.
    let north = commands
        .spawn((
            Substation,
            Name::new("SS North"),
            AssetTag("SS-N"),
            children![(Sensor, Name::new("bus voltage"))],
            related!(Powers[
                (
                    feeder("F-N1"),
                    related!(Powers[
                        consumer("Bakery", "C-101", 40.0),
                        consumer("School", "C-102", 120.0),
                    ]),
                ),
                (
                    feeder("F-N2"),
                    related!(Powers[consumer("Clinic", "C-103", 80.0)]),
                ),
            ]),
        ))
        .id();

    // Data-driven: South's consumers come from a table, spawned in a loop.
    let south = commands
        .spawn((Substation, Name::new("SS South"), AssetTag("SS-S")))
        .with_related_entities::<PoweredBy>(|feeders| {
            feeders
                .spawn(feeder("F-S1"))
                .with_related_entities::<PoweredBy>(|consumers| {
                    for &(name, tag, kw) in SOUTH_CONSUMERS {
                        consumers.spawn(consumer(name, tag, kw));
                    }
                });
        })
        .id();

    // Many-to-many: an edge entity with two relationships.
    commands.spawn((
        TieLine { capacity_kw: 500.0 },
        Name::new("TL-1"),
        LineFrom(north),
        LineTo(south),
    ));
}
```

The North substation is spawned *declaratively*: one `spawn` call contains the
substation's own components, its sensor (`children!`), its feeders (`related!(Powers[..])`)
and, nested inside each feeder, the feeder's consumers. Two different relationships,
`Children` and `Powers`, appear side by side in the same bundle; they do not interfere.

The South substation is spawned *imperatively*: `with_related_entities::<PoweredBy>`
gives a spawner whose `spawn` adds `PoweredBy(south)` automatically, and the consumers
come from a table in a loop. Both styles produce identical data. Finally, the tie line is
a separate entity whose two relationship components point at the substations.

### Printing the tree

```rust
fn print_grid(
    substations: Query<(Entity, &Name), With<Substation>>,
    powers: Query<&Powers>,
    supplied_by: Query<&PoweredBy>,
    assets: Query<(
        &Name,
        Option<&Consumer>,
        Has<Deenergized>,
        Option<&Children>,
    )>,
    sensors: Query<&Name, With<Sensor>>,
) {
    let line = |entity: Entity, depth: usize| {
        let (name, consumer, dead, children) = assets.get(entity).unwrap();
        let load = consumer.map_or(String::new(), |c| format!(" {:.0} kW", c.load_kw));
        let state = if dead { " (de-energized)" } else { "" };
        // Children of a grid asset are its sensors.
        let owned: Vec<&str> = children
            .into_iter()
            .flatten()
            .filter_map(|&child| sensors.get(child).ok().map(Name::as_str))
            .collect();
        let owned = if owned.is_empty() {
            String::new()
        } else {
            format!("  [sensors: {}]", owned.join(", "))
        };
        println!("{}{name}{load}{state}{owned}", "  ".repeat(depth + 1));
    };

    let mut roots: Vec<_> = substations.iter().collect();
    roots.sort_by_key(|(_, name)| name.as_str());
    for (root, _) in roots {
        line(root, 0);
        // Depth-first walk down the supply tree...
        for node in powers.iter_descendants_depth_first(root) {
            // ...and the depth is simply the number of ancestors.
            line(node, supplied_by.iter_ancestors(node).count());
        }
    }
}
```

The walk combines two helpers. `iter_descendants_depth_first` on a `Query<&Powers>`
visits the supply tree in the natural reading order, and for each node
`iter_ancestors` on a `Query<&PoweredBy>` counts the levels above it, which is the
indentation. That costs one short walk per node, which is fine for a report; a system
that runs every frame on a large tree would rather pass the depth down in a recursive
function. Sensors are found through each asset's `Children`, filtered by a second query.
The `(de-energized)` marker is shown for assets carrying the `Deenergized` component.

After building, `main` prints the tree and a small inventory. Consumers without a
`PoweredBy` are listed with a `Without<PoweredBy>` filter: being unsupplied is a
structural property, so the query visits only those entities:

```rust
fn print_inventory(
    unsupplied: Query<&Name, (With<Consumer>, Without<PoweredBy>)>,
    sensors: Query<(), With<Sensor>>,
    registry: Res<AssetRegistry>,
) {
    for name in &unsupplied {
        println!("  unsupplied consumer: {name}");
    }
    println!(
        "  sensors in world: {}, tags in registry: {}",
        sensors.iter().count(),
        registry.0.len()
    );
}
```

```text
== Grid as built ==
  SS North  [sensors: bus voltage]
    F-N1  [sensors: current]
      Bakery 40 kW
      School 120 kW
    F-N2  [sensors: current]
      Clinic 80 kW
  SS South
    F-S1  [sensors: current]
      Laundry 60 kW
      Depot 150 kW
  sensors in world: 4, tags in registry: 10
```

Both spawning styles produced the same shape. Count the tags: five consumers, three
feeders and two substations make ten entries in the registry, all inserted by the
`on_insert` hook without a single line of registration code in `build_grid`. The four
sensors are North's bus-voltage sensor plus one current sensor per feeder.

### Following the supply path

```rust
fn print_supply_path(
    In(customer): In<&'static str>,
    registry: Res<AssetRegistry>,
    supplied_by: Query<&PoweredBy>,
    names: Query<&Name>,
) {
    let entity = registry.0[customer];
    let path: Vec<&str> = std::iter::once(entity)
        .chain(supplied_by.iter_ancestors(entity))
        .map(|e| names.get(e).unwrap().as_str())
        .collect();
    let root = names.get(supplied_by.root_ancestor(entity)).unwrap();
    println!("  {}   (root: {root})", path.join(" <- "));
}
```

The registry doubles as a lookup index: `registry.0["C-103"]` finds the clinic without
scanning. `iter_ancestors` then yields the feeder and the substation, and
`root_ancestor` jumps straight to the top:

```text
== Supply path of a consumer ==
  Clinic <- F-N2 <- SS North   (root: SS North)
```

### Propagating a fault

When the North substation trips, everything downstream loses supply:

```rust
fn propagate_outage(
    faulted: Query<(Entity, &Name), With<Faulted>>,
    powers: Query<&Powers>,
    assets: Query<(&Name, Option<&Consumer>)>,
    mut commands: Commands,
) {
    for (source, source_name) in &faulted {
        let mut affected = Vec::new();
        let mut lost_kw = 0.0;
        // Breadth-first: feeders first, then their consumers.
        for downstream in powers.iter_descendants(source) {
            commands.entity(downstream).insert(Deenergized);
            let (name, consumer) = assets.get(downstream).unwrap();
            affected.push(name.as_str());
            lost_kw += consumer.map_or(0.0, |c| c.load_kw);
        }
        println!("  {source_name} tripped; lost: {}", affected.join(", "));
        println!("  load not served: {lost_kw:.0} kW");
    }
}
```

`iter_descendants` walks breadth-first, so the feeders come before their consumers. The
system marks every downstream asset with `Deenergized` (a command, applied when the
system finishes) and adds up the load that is no longer served:

```text
== Fault at SS North ==
  SS North tripped; lost: F-N1, F-N2, Bakery, School, Clinic
  load not served: 240 kW
```

This is the kind of question that would require recursive joins in SQL. Here it is a
loop over a ready-made index.

### Restoring supply over the tie line

```rust
fn restore_via_tie_lines(
    faulted: Query<(Entity, Option<&LinesOut>, Option<&LinesIn>), With<Faulted>>,
    lines: Query<(&Name, &TieLine, &LineFrom, &LineTo)>,
    healthy: Query<&Name, (With<Substation>, Without<Faulted>)>,
    powers: Query<&Powers>,
    consumers: Query<&Consumer>,
    mut commands: Commands,
) {
    for (failed, out, inc) in &faulted {
        // A substation that supplies nothing (any more) has nothing to move.
        let Ok(supplied) = powers.get(failed) else {
            continue;
        };
        let feeders: Vec<Entity> = supplied.iter().collect();
        let load: f32 = feeders
            .iter()
            .flat_map(|&f| powers.iter_descendants(f))
            .filter_map(|e| consumers.get(e).ok())
            .map(|c| c.load_kw)
            .sum();
        // Walk the edges: every tie line touching the failed substation.
        let edges = out.into_iter().flat_map(LinesOut::iter);
        let edges = edges.chain(inc.into_iter().flat_map(LinesIn::iter));
        for edge in edges {
            let (line, tie, from, to) = lines.get(edge).unwrap();
            let other = if from.0 == failed { to.0 } else { from.0 };
            let Ok(other_name) = healthy.get(other) else {
                continue;
            };
            if load > tie.capacity_kw {
                continue;
            }
            println!(
                "  {line}: moving {} feeders ({load:.0} of {:.0} kW) to {other_name}",
                feeders.len(),
                tie.capacity_kw
            );
            // Re-parenting is just inserting a new relationship value;
            // both `Powers` lists are updated by the hooks.
            commands.entity(other).add_related::<PoweredBy>(&feeders);
            for feeder in feeders {
                commands
                    .entity(feeder)
                    .remove_recursive::<Powers, Deenergized>();
            }
            break;
        }
    }
}
```

This system walks the graph. For each faulted substation that still supplies
something, it adds up the load below its feeders (a substation without a `Powers`
component has nothing to move, which is also what keeps a second run harmless). It then
collects the edges from both `LinesOut` and `LinesIn`, and for each edge takes whichever
end is not the failed substation. If that neighbor is healthy and the line has enough
capacity for the load, it moves the feeders with a single `add_related::<PoweredBy>`. That
call inserts a new `PoweredBy(south)` on each feeder; the hooks remove the feeders from
North's `Powers` (which then disappears, because it is empty) and append them to
South's. Finally, `remove_recursive::<Powers, Deenergized>()` clears the outage marker
from each moved feeder and everything below it, following the `Powers` relationship.

```text
== Restoration over tie lines ==
  TL-1: moving 2 feeders (240 of 500 kW) to SS South
  SS North  [sensors: bus voltage]
  SS South
    F-S1  [sensors: current]
      Laundry 60 kW
      Depot 150 kW
    F-N1  [sensors: current]
      Bakery 40 kW
      School 120 kW
    F-N2  [sensors: current]
      Clinic 80 kW
```

The North substation still exists, with its sensor, but it no longer supplies
anything. The South substation now supplies three feeders, the moved ones appended
after its own, and none of the assets is marked de-energized anymore. Notice that the
consumers did not need to be touched: they still point at their feeders, and the
feeders' subtrees moved with them.

### Decommissioning a feeder

```rust
fn decommission(
    In(tag): In<&'static str>,
    registry: Res<AssetRegistry>,
    children: Query<&Children>,
    mut commands: Commands,
) {
    let feeder = registry.0[tag];
    let owned = children.get(feeder).map_or(0, Children::len);
    println!("  despawning {tag} (owns {owned} sensor)");
    // Children (linked_spawn) are despawned with it; the consumers it
    // powers only lose their `PoweredBy` component.
    commands.entity(feeder).despawn();
}
```

One `despawn` triggers both deletion rules at once. The feeder's sensor is despawned
with it, because `Children` is `linked_spawn`. The clinic is *not* despawned, because
`Powers` is not; the hook of `Powers` removes its `PoweredBy` instead. The `on_discard`
hook of `AssetTag` removes `F-N2` from the registry:

```text
== Decommission feeder F-N2 ==
  despawning F-N2 (owns 1 sensor)
  unsupplied consumer: Clinic
  sensors in world: 3, tags in registry: 9
```

### Checking the invariants

The final step tries to break two rules on purpose:

```rust
println!("\n== Invariants ==");
// A duplicate tag is rejected by the hook.
let annex = world
    .spawn((
        Consumer { load_kw: 5.0 },
        Name::new("Bakery annex"),
        AssetTag("C-101"),
    ))
    .id();
println!(
    "  annex keeps its tag: {}",
    world.entity(annex).contains::<AssetTag>()
);

// By default a relationship may not point at its own entity.
let loopback = world.spawn((Feeder, Name::new("F-X"))).id();
world.entity_mut(loopback).insert(PoweredBy(loopback));
let kept = world.entity(loopback).contains::<PoweredBy>();
println!("  self-referential PoweredBy kept: {kept}");
```

```text
== Invariants ==
  rejected duplicate tag C-101 on 'Bakery annex'
  annex keeps its tag: false
  self-referential PoweredBy kept: false
```

The annex reused the bakery's tag `C-101`, so the hook rejected it and removed its
`AssetTag`. The bakery keeps its entry. The loopback feeder tried to power itself; the
relationship's own insert hook refused, logged a warning (invisible here, because a bare
`World` has no logger installed) and removed the component.

## Common pitfalls

- **Editing the mirror.** You cannot, by design: target collections are private and
  relationship components are immutable. If you find yourself wanting `&mut ChildOf`,
  insert a new `ChildOf` instead.
- **Expecting changes before commands apply.** `commands.entity(a).insert(ChildOf(b))`
  updates `b`'s `Children` only when the command runs. Systems later in the same
  schedule see it after the next sync point.
- **Using `ChildOf` for everything.** It means ownership, carries a despawn cascade and
  allows one parent. Declare a custom relationship for associations.
- **Traversing a graph as if it were a tree.** `iter_ancestors`, `root_ancestor`,
  `iter_descendants`, `insert_recursive` and `remove_recursive` assume no cycles.
  Searches over edge entities, relationships declared with `allow_self_referential`,
  and any relationship whose links can form a loop need an explicit visited set.
- **Forgetting the orphans.** Without `linked_spawn`, despawning a target leaves sources
  that silently lack the relationship. Query for `Without<R>` to find them, as the grid
  does with unsupplied consumers.
- **Doing real work in hooks.** Hooks run inside every insert and despawn, including
  batched ones. Keep them short and deterministic; use observers or systems for
  anything that is application logic.

## Summary

- A relationship is a pair of components: the **source** (`Relationship`, e.g.
  `ChildOf`, `PoweredBy`) holds one `Entity` and is the truth; the **target**
  (`RelationshipTarget`, e.g. `Children`, `Powers`) holds the list of sources and is
  maintained by hooks.
- Change structure by inserting or removing the source component. Re-parenting is just
  an insert; empty target components are removed automatically.
- Spawn related entities declaratively with `children!`/`related!`, or imperatively with
  `with_children`/`with_related_entities`; connect existing ones with `add_related`,
  `insert_related`, `add_children`, `insert_children`.
- `linked_spawn` on the target makes despawn cascade (ownership); without it, sources are
  detached (association). `Children` is `linked_spawn`.
- Traversal helpers live on `Query`: `iter_ancestors`, `root_ancestor`,
  `iter_descendants(_depth_first)`, `iter_leaves`, `iter_siblings`. They assume trees.
- Model many-to-many graphs with edge entities that carry two relationships and their
  own data.
- Component hooks (`on_add`, `on_insert`, `on_discard`, `on_remove`, `on_despawn`)
  enforce invariants; combine them with immutable components so no change can bypass
  them.

## Exercises

1. **Connected load.** Write a system that prints, for each substation, the total load
   of all consumers it supplies, using `iter_leaves` on a `Query<&Powers>`.
   *Hint:* leaves are entities without a (non-empty) `Powers`; filter them with a
   `Query<&Consumer>`.
2. **Cascade or not.** Add `linked_spawn` to `Powers` and run the example again. What
   happens at the decommissioning step, and why does the registry shrink by more than
   one tag? *Hint:* follow the `on_despawn` hook down the supply tree.
3. **Islands.** Add a third substation connected to South by a second tie line, then
   write a breadth-first search over the edge entities that lists all substations
   reachable from a given one. *Hint:* keep an `EntityHashSet` of visited substations,
   because the tie-line graph may contain cycles.
4. **Ordered feeders.** Make `restore_via_tie_lines` insert the moved feeders at the
   *front* of the healthy substation's list. *Hint:* `insert_related::<PoweredBy>(0, &feeders)`.
5. **A mutable tag.** Remove `immutable` from `AssetTag`, change a tag through a
   `Query<&mut AssetTag>` and look the old tag up in the registry. Explain what you
   see. *Hint:* mutation through `&mut` does not run any hook.
