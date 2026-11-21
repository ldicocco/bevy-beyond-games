# Chapter 5 · Resources, Commands and Change Detection

So far, all your data has lived in components attached to entities: many
machines, many parts, many sensors, each a row in a table. Real applications
also have data that is not "one of many". A simulation has *one* clock, *one*
configuration loaded at startup, *one* set of plant-wide KPIs, *one* random
number generator. You could invent a dummy entity to carry those values, but
Bevy gives this kind of data a first-class name: a **resource**.

The second gap is change. The systems of Chapter 3 read and mutated values that
already existed, but a simulation constantly creates and destroys things:
purchase orders are placed, parts enter the line, alarms come and go. Doing that
while dozens of systems run in parallel against the same `World` is a genuine
concurrency problem, and **commands** are Bevy's answer to it.

Finally, tools and visualizations rarely want to recompute everything every
frame. A dashboard should redraw a gauge when its value changes, a report
should print when stock moves, an index should update when a component appears.
Bevy tracks changes to every component and resource for you, cheaply and
automatically. This chapter explains how that **change detection** works, how
to use it, and how to avoid the one trap almost everyone falls into.

The running example is a small warehouse that feeds a stamping press on a
production line: stock is consumed in batches, purchase orders are placed when
a bin runs low, suppliers deliver after a lead time, and reports print only
when something actually changed.

**In this chapter you will learn:**

- How to model singleton state with resources, including derived resources
  built with `FromWorld`, and what changed when resources became entities in
  Bevy 0.19.
- Why structural changes go through `Commands`, and exactly when queued
  commands take effect (sync points).
- How to write custom commands, delay commands in time, spawn in batches and
  despawn in bulk.
- When an exclusive system with `&mut World` is the right tool, and what it
  costs.
- How change detection works internally (ticks), and how to use `Added`,
  `Changed`, `Ref`, `RemovedComponents` and `set_if_neq`.
- Why merely writing through a `ResMut` can make every downstream "has it
  changed?" check fire, and two ways to fix it.
- How `Local<T>` gives a system private memory.

## Resources: data that is not one of many

If you think of the `World` as an in-memory database (Chapter 2), components are
columns of tables with many rows. Most databases also have a small table with
exactly one row: the settings table, the sequence counter, the "current state"
record. A resource is that one-row table. In object-oriented terms it plays the
role of a service or singleton, with one important difference: every system
that touches a resource says so in its signature, and whether it reads or
writes. The scheduler uses that information to run systems in parallel safely,
exactly as it does for queries.

### Defining and inserting resources

A resource is any `Send + Sync + 'static` type that derives `Resource`. The
full warehouse program is in `code/examples/examples/ch05_warehouse.rs`; here
are its resources:

```rust
/// Static plant parameters, indexed by `Material`. Inserted by `main`.
#[derive(Resource)]
struct PlantConfig {
    materials: [MaterialSpec; 3],
}

/// Reorder points per material, derived from the plant configuration.
#[derive(Resource)]
struct ReorderPolicy {
    reorder_point: [u32; 3],
}

impl FromWorld for ReorderPolicy {
    /// Called by `init_resource`: it can read anything already in the World.
    fn from_world(world: &mut World) -> Self {
        let config = world.resource::<PlantConfig>();
        let reorder_point = config.materials.each_ref().map(|spec| {
            // Enough stock to keep producing while an order is on its way,
            // plus one batch of safety stock.
            let lead_time = u64::from(spec.lead_time_hours);
            let batches_during_lead_time = lead_time.div_ceil(BATCH_EVERY_HOURS) as u32;
            spec.usage_per_batch * (batches_during_lead_time + 1)
        });
        Self { reorder_point }
    }
}

/// Production counters. `Default` gives us `init_resource` for free.
#[derive(Resource, Default)]
struct ProductionStats {
    batches: u32,
    starved: u32,
}

/// Exists only while the press is down for maintenance.
#[derive(Resource)]
struct Maintenance;
```

There are two ways to put a resource into an `App`:

- `app.insert_resource(value)` stores the value you give it, overwriting any
  existing resource of the same type.
- `app.init_resource::<T>()` builds the value itself, using the `FromWorld`
  trait, and does nothing if the resource already exists. Every type that
  implements `Default` gets a `FromWorld` implementation for free, which is why
  `ProductionStats` only needs `#[derive(Default)]`.

The same operations exist on `World` (`world.insert_resource`,
`world.init_resource`, `world.remove_resource`, `world.resource::<T>()`,
`world.resource_mut::<T>()`, `world.get_resource::<T>()`), and on `Commands`
for use inside systems (`commands.insert_resource`, `commands.init_resource`,
`commands.remove_resource`), which you will meet below.

### Derived resources with `FromWorld`

`ReorderPolicy` is more interesting. Its values are not constants: the reorder
point of each material depends on how much the press consumes per batch and how
long the supplier takes to deliver. Those numbers live in `PlantConfig`. A
custom `FromWorld` implementation receives `&mut World` and can read anything
already stored there, so it can compute the policy from the configuration.

This also means that **the order of `insert_resource` and `init_resource`
calls matters**. `init_resource` runs `from_world` immediately, while the app is
being built, not later when systems start:

```rust
fn main() {
    App::new()
        .add_plugins(MinimalPlugins)
        // Advance the clock by exactly one simulated hour per update.
        .insert_resource(TimeUpdateStrategy::ManualDuration(HOUR))
        .insert_resource(PlantConfig {
            // initial stock, usage per batch, lead time (h), order size
            materials: [
                spec(30, 40, 6, 160),   // steel
                spec(900, 150, 3, 600), // bolts
                spec(60, 10, 14, 30),   // paint
            ],
        })
        // Order matters: `ReorderPolicy::from_world` reads `PlantConfig`.
        .init_resource::<ReorderPolicy>()
        .init_resource::<ProductionStats>()
        .init_resource::<LowStock>()
        .init_resource::<NaiveLowStock>()
        .init_resource::<PanelRefreshes>()
        // Resources are entities since Bevy 0.19, so their lifecycle can be
        // observed like any component's (observers: Chapter 7).
        .add_observer(|_: On<Add<Maintenance>>, time: Res<Time>| {
            println!("[h{:02}] maintenance starts, press locked", hour_of(&time));
        })
        .add_observer(|_: On<Remove<Maintenance>>, time: Res<Time>| {
            println!("[h{:02}] maintenance done, press released", hour_of(&time));
        })
        .add_systems(Startup, (setup_bins, plan_maintenance))
        .add_systems(
            Update,
            (
                run_press,
                place_orders,
                log_orders,
                report_stock,
                flag_low_stock,
                (naive_panel, set_if_neq_panel, local_compare_panel),
            )
                .chain(),
        )
        .add_systems(PostUpdate, close_shift)
        .add_systems(Last, (log_archived_orders, stop_after_two_shifts).chain())
        .run();
}

fn spec(initial: u32, usage: u32, lead: u32, qty: u32) -> MaterialSpec {
    MaterialSpec {
        initial_stock: initial,
        usage_per_batch: usage,
        lead_time_hours: lead,
        order_quantity: qty,
    }
}
```

If you swapped the `insert_resource(PlantConfig { .. })` and
`init_resource::<ReorderPolicy>()` lines, `from_world` would call
`world.resource::<PlantConfig>()` before the configuration exists, and the
program would panic at startup. When a resource needs data that only exists
after `Startup` systems have run, compute it in a system instead and insert it
with `commands.insert_resource`.

### Reading and writing resources in systems

Systems access resources through two parameters you have already seen in
passing: `Res<T>` for shared, read-only access and `ResMut<T>` for exclusive,
mutable access. Both dereference to `T`. Two systems that only read `PlantConfig`
can run in parallel; a system holding `ResMut<ProductionStats>` cannot overlap
with any other system that accesses `ProductionStats`.

What happens if the resource does not exist? A plain `Res<T>` or `ResMut<T>`
fails parameter validation, and with the default error handler that is a panic
with a message naming the parameter and "Resource does not exist". When a
resource is legitimately optional, say so in the type:

- `Option<Res<T>>` (or `Option<ResMut<T>>`) runs the system and gives you
  `None` when the resource is missing.
- `If<Res<T>>` skips the whole system silently while the resource is missing.

The warehouse uses the first form for a resource that exists only during a
maintenance window. The press simply checks whether it is there:

```rust
/// Runs one batch every `BATCH_EVERY_HOURS`, if material and press allow.
fn run_press(
    time: Res<Time>,
    config: Res<PlantConfig>,
    maintenance: Option<Res<Maintenance>>,
    mut stats: ResMut<ProductionStats>,
    mut bins: Query<(&Bin, &mut StockLevel)>,
) {
    let hour = hour_of(&time);
    if hour == 0 || !hour.is_multiple_of(BATCH_EVERY_HOURS) || maintenance.is_some() {
        return;
    }
    // Check first, then mutate: reading through `&mut StockLevel` with
    // `iter()` does not mark anything as changed.
    let usage = |bin: &Bin| config.materials[bin.material as usize].usage_per_batch;
    let enough = bins.iter().all(|(bin, level)| level.0 >= usage(bin));
    if !enough {
        stats.starved += 1;
        println!("[h{hour:02}] press starved: not enough material");
        return;
    }
    for (bin, mut level) in &mut bins {
        level.0 -= usage(bin);
    }
    stats.batches += 1;
}
```

A resource whose *presence* carries the information, like `Maintenance`, is a
common and useful pattern: it is a global flag with change detection, lifecycle
events and run conditions (Chapter 6) for free.

### Under the hood: resources are entities

> [!NOTE]
> **Changed in 0.19:** resources are stored as components on singleton
> entities. Older tutorials describe a separate resource storage; the
> user-facing API (`Res`, `ResMut`, `insert_resource`, ...) did not change.

Since Bevy 0.19, the `Resource` trait is defined as `pub trait Resource:
Component {}`. Deriving `Resource` implements `Component` for your type (with
sparse-set storage) and adds a *required component* (Chapter 2), the marker
`IsResource`. When you insert a resource, Bevy spawns an entity that holds
your value plus `IsResource`, and remembers which entity belongs to which
resource type; `world.resource_entity::<T>()` returns it.

That sounds like an implementation detail, and mostly it is, but it has
consequences you can use and a few you must know about:

- **Everything that works for components works for resources.** You can add a
  lifecycle observer to a resource type (observers are the topic of
  Chapter 7). The warehouse uses this to announce the maintenance window,
  without any system polling for it:

  ```rust
  // Resources are entities since Bevy 0.19, so their lifecycle can be
  // observed like any component's (observers: Chapter 7).
  .add_observer(|_: On<Add<Maintenance>>, time: Res<Time>| {
      println!("[h{:02}] maintenance starts, press locked", hour_of(&time));
  })
  .add_observer(|_: On<Remove<Maintenance>>, time: Res<Time>| {
      println!("[h{:02}] maintenance done, press released", hour_of(&time));
  })
  ```

  Likewise, `#[derive(Resource)]` accepts the `#[component(...)]` attributes
  of components (except `storage`), so resources can have hooks
  (`#[component(on_insert = ...)]`) or be immutable
  (`#[component(immutable)]`), and `#[require(...)]` works too.
- **Removing a resource keeps its entity.** `remove_resource` removes the
  value component; a later `insert_resource` reuses the same entity. Never
  despawn a resource entity yourself; Bevy logs a warning if you do.
- **Resource entities show up in broad queries.** A `Query<(Entity, &T)>`
  where `T` is a resource finds the resource entity, and a query with no
  component filter at all, such as `Query<Entity>` or `Query<EntityRef>`, also
  iterates over every resource entity. If you count "all entities", filter
  with `Without<IsResource>` (the marker lives in `bevy::ecs::resource`).
- **Broad mutable queries conflict with resources.** A system with both
  `Query<EntityMut>` and `Res<T>` would alias the resource, so Bevy rejects it
  when the system is initialized. Add `Without<IsResource>` to the query to
  make the two parameters disjoint.

One kind of global data is *not* a resource: values that are not `Send`, such
as handles that must stay on the main thread. Those are stored with
`insert_non_send` and accessed with `NonSend<T>`/`NonSendMut<T>`; you will
rarely need them outside of platform integration code.

## Commands: deferring structural changes

A system that holds `Query<&mut StockLevel>` is, under the hood, holding a
pointer into the column of a table. Several systems hold such pointers at the
same time, on different threads. Now imagine one of them spawns an entity, or
inserts a component into an existing one. As Chapter 2 showed, that can move
an entity to a different archetype and reallocate table storage, invalidating
every pointer the other systems are using. Bevy could lock the whole world for
every structural change, but then systems would spend their time waiting.

Instead, ordinary systems are not allowed to change the *structure* of the
world at all. They can only *ask* for structural changes, and the requests are
recorded and executed later, at a moment when no other system is running. That
is what `Commands` is: a recorder of requests. If you know databases, it is a
small write-ahead log; if you know GUI toolkits, it is like posting work to the
UI thread; if you know actors, it is a mailbox the world processes between
steps.

### The command queue

Each system that has a `Commands` parameter owns a private `CommandQueue`,
stored in the system's state. Because the queue is private, systems running in
parallel never contend for it. The queue itself is a compact byte buffer:
commands of different types are written back to back, each preceded by a
function pointer that knows how to apply and drop it, so queuing a command
costs about as much as pushing a value onto a `Vec`.

`Commands` also has read access to the world's entity allocator. That is why
`commands.spawn(...)` can return an `EntityCommands` whose `.id()` is a valid,
reserved `Entity` *immediately*, even though the entity's components will only
exist later. You can store that id, put it into other components, or pass it to
other commands, which is exactly what the warehouse does when it places an
order. Bins and purchase orders are entities with these components:

```rust
/// A storage bin that holds one material.
#[derive(Component)]
struct Bin {
    material: Material,
}

/// Units currently in a bin.
#[derive(Component, PartialEq)]
struct StockLevel(u32);

/// An open purchase order. Lives as its own entity.
#[derive(Component, Clone)]
struct PurchaseOrder {
    number: u32,
    material: Material,
    quantity: u32,
}

/// Marks a purchase order whose goods have arrived.
#[derive(Component)]
struct Delivered;
```

and `place_orders` creates a `PurchaseOrder` entity whenever a bin runs low:

```rust
/// Places a purchase order when a bin drops below its reorder point.
fn place_orders(
    mut commands: Commands,
    mut next_order_number: Local<u32>,
    config: Res<PlantConfig>,
    policy: Res<ReorderPolicy>,
    changed_bins: Query<(&Bin, &StockLevel), Changed<StockLevel>>,
    open_orders: Query<&PurchaseOrder, Without<Delivered>>,
) {
    for (bin, level) in &changed_bins {
        let material = bin.material;
        let already_ordered =
            open_orders.iter().any(|order| order.material == material);
        if level.0 >= policy.reorder_point[material as usize] || already_ordered {
            continue;
        }
        *next_order_number += 1;
        let spec = &config.materials[material as usize];
        // The entity id is reserved immediately; the components arrive at
        // the next sync point.
        let order = commands
            .spawn(PurchaseOrder {
                number: *next_order_number,
                material,
                quantity: spec.order_quantity,
            })
            .id();
        // Goods arrive after the supplier's lead time.
        commands
            .delayed()
            .duration(HOUR * spec.lead_time_hours)
            .queue(ReceiveDelivery { order });
    }
}
```

The `PurchaseOrder` entity does not exist yet when `.id()` returns, but the
delivery command that will refer to it in a few hours can already be queued.

### When commands are applied: sync points

Queued commands are applied at a **sync point**, which is an instance of the
special `ApplyDeferred` system in a schedule. When the executor reaches it, it
waits until no other system is running, takes exclusive access to the `World`,
and applies the queues of all the systems that have run since the last sync
point, one queue after another in schedule order. Commands in one queue run in
the order they were written.

![Commands are recorded into a per-system queue and applied at the next sync point, after which ordered systems see the result.](../images/ch05-command-queue.svg)

You rarely add `ApplyDeferred` by hand, because Bevy inserts sync points for
you:

- **Automatic sync points.** When a system B is ordered after a system A (with
  `.after`, `.chain()` or set ordering, all covered in Chapter 6), and A has a
  `Commands` parameter, the schedule builder inserts an `ApplyDeferred`
  between them. B is then guaranteed to see A's changes. Bevy shares sync
  points where it can: if ten command-producing systems are all ordered
  before one consumer, a single sync point serves all of them.
- **The end of the schedule.** Whatever is left in any queue is applied when
  the schedule finishes. Commands written in `Update` are therefore visible to
  everything in `PostUpdate` at the latest.

The warehouse chains its `Update` systems (look at `.chain()` in `main` above),
so `log_orders`, which runs after `place_orders`, sees the new order in the
same simulated hour. Without the ordering, the two systems could run in either
order or in parallel, and the log line could appear one hour late, or on time,
depending on luck. If you do not want the automatic sync point (each one is a
moment when nothing runs in parallel), use `after_ignore_deferred` or
`chain_ignore_deferred`, or turn the feature off for a whole schedule with
`ScheduleBuildSettings::auto_insert_apply_deferred`.

### `EntityCommands`

`commands.spawn(bundle)` and `commands.entity(id)` return an `EntityCommands`,
a builder for commands about one entity. The methods mirror the direct `World`
API of Chapter 2: `insert`, `remove::<T>()`, `despawn()`, `insert_if_new`,
`entry::<T>().or_insert(...)`, `clear()`, `retain::<B>()`, and more. Every one
of them is applied later, so errors can only be detected later too. If the
entity was despawned by the time the command runs, `insert` fails and its
error goes to the fallback error handler, which panics by default (Chapter 14
covers error handling), while `remove` and `despawn` only log a warning. The
`try_` variants (`try_insert`, `try_remove`, `try_despawn`) silently do
nothing instead. `commands.get_entity(id)` returns a `Result`
when you want to check that an id is valid *now*.

### Batches: `spawn_batch` and `despawn_all`

When you create many entities with the same bundle type, `spawn_batch` queues
a single command that reserves space once and writes all the rows in one go:

```rust
/// Spawns one bin per material in a single batch.
fn setup_bins(
    mut commands: Commands,
    config: Res<PlantConfig>,
    policy: Res<ReorderPolicy>,
) {
    let bins = MATERIALS.map(|material| {
        let initial = config.materials[material as usize].initial_stock;
        (Bin { material }, StockLevel(initial))
    });
    commands.spawn_batch(bins);
    let [steel, bolts, paint] = policy.reorder_point;
    println!("reorder points: steel {steel}, bolts {bolts}, paint {paint}");
}
```

The batch can be any `IntoIterator` of bundles that is `Send + Sync +
'static`, such as a `Vec` or an array. (Bundles with side effects, such as
`children![...]`, are not allowed in a batch.) `insert_batch` does the same for
adding components to existing entities, given `(Entity, Bundle)` pairs.

The opposite operation is bulk despawning. `commands.despawn_all::<F>()`
despawns every entity matching the query filter `F`, and
`commands.despawn_all_where::<D, F>(predicate)` additionally lets you inspect
query data `D` to decide. Both exist on `World` as well, and both are cheaper
than iterating a query and despawning entities one by one, because they
allocate one command (or none, on `World`) instead of one per entity. The
warehouse uses the `World` version at the end of each shift, below.

### Custom commands

Built-in commands cover the common operations. When a change needs several
steps that must happen together, or must carry data from the moment of the
decision to the moment of execution, write your own. The simplest custom
command is a closure:

```rust
commands.queue(|world: &mut World| {
    world.resource_mut::<ProductionStats>().batches = 0;
});
```

For anything you want to name, document and reuse, implement the `Command`
trait. Its `apply` method receives `&mut World`, so inside it you have the full
direct API, with no deferral:

```rust
/// A custom command: books a delivery into its bin and marks the order.
struct ReceiveDelivery {
    order: Entity,
}

impl Command for ReceiveDelivery {
    type Out = Result;

    fn apply(self, world: &mut World) -> Result {
        let order = world
            .get::<PurchaseOrder>(self.order)
            .ok_or("purchase order no longer exists")?
            .clone();
        let mut bins = world.query::<(&Bin, &mut StockLevel)>();
        for (bin, mut level) in bins.iter_mut(world) {
            if bin.material == order.material {
                level.0 += order.quantity;
            }
        }
        world.entity_mut(self.order).insert(Delivered);
        Ok(())
    }
}
```

`type Out = Result` lets the command fail with `?`. A failed command is passed
to the fallback error handler, just like a failed system. If a failure is
expected and harmless, queue the command with
`commands.queue_handled(cmd, bevy::ecs::error::warn)` to log it, or with
`commands.queue_silenced(cmd)` to ignore it.

There is also a per-entity flavor, `EntityCommand`, whose `apply` receives an
`EntityWorldMut` for the target entity. Closures with the signature
`FnOnce(EntityWorldMut)` implement it, so
`commands.entity(id).queue(|mut entity: EntityWorldMut| { ... })` works for
quick one-offs.

### Delayed commands

Production lines are full of delays: a supplier's lead time, a cooling period,
a timeout. Bevy's time plugin adds an extension to `Commands` that queues
commands to be applied *later in simulated time*:

```rust
/// Schedules a maintenance window from hour 20 to hour 28.
fn plan_maintenance(mut commands: Commands) {
    let mut delayed = commands.delayed();
    delayed.duration(HOUR * 20).insert_resource(Maintenance);
    delayed.duration(HOUR * 28).remove_resource::<Maintenance>();
}
```

`commands.delayed()` returns a `DelayedCommands` value (the extension trait
`DelayedCommandsExt` is in the prelude). Its `duration(..)` and `secs(..)`
methods each return an ordinary `Commands` that writes into a separate queue
for that delay. When the `DelayedCommands` value is dropped, each queue is
spawned as an entity with a `DelayedCommandQueue` component holding the
absolute time at which it is due. A system in `PreUpdate`,
`check_delayed_command_queues`, compares those times with the default `Time`
clock every frame and appends the due queues to its own commands. The
consequences follow directly from this design:

- Entity ids are reserved immediately, so you can spawn an entity with a
  delayed command and refer to it in another delayed command.
- Delays run on the default clock, which in `Update` is *virtual* time: pause
  or slow down `Time<Virtual>` (Chapter 9) and delayed commands pause or slow
  down with it.
- Resolution is one frame. A command is applied in the first frame whose
  `PreUpdate` sees that its time has come.
- `secs(f32)` converts through `f32`, which cannot represent most decimal
  fractions exactly; `secs(0.6)` is a few nanoseconds more than 600 ms and can
  slip by a frame. The warehouse uses `duration(HOUR * n)` with an exact
  `Duration` for that reason.
- There is no built-in cancellation. Design the command to check whether it
  still applies when it finally runs, as `ReceiveDelivery` checks that its
  order still exists. (You can also despawn a pending `DelayedCommandQueue`
  entity, but dropping a queue with unapplied commands logs a warning unless
  you first call `silence_drop_warning()` on it.)

> [!NOTE]
> **New in 0.19:** delayed commands (`commands.delayed()`). Older code
> usually implements delays by hand with a `Timer` component and a system that
> polls it.

### Exclusive systems

Sometimes deferral is the wrong tool: you want to make many structural changes
and see their effects immediately, run a schedule by hand, or take a consistent
snapshot of everything. For that, a system can ask for the whole world with a
`&mut World` parameter. Such an **exclusive system** never runs in parallel
with anything: the executor waits until every running system has finished,
runs it alone, and only then continues.

```rust
/// End-of-shift bookkeeping. An exclusive system: it has the whole World.
/// Since Bevy 0.20, `&mut World` may appear anywhere in the parameter list.
fn close_shift(mut shift: Local<u32>, world: &mut World) {
    let hour = hour_of(world.resource::<Time>());
    if hour == 0 || !hour.is_multiple_of(SHIFT_HOURS) {
        return;
    }
    *shift += 1;
    let delivered = world
        .query_filtered::<(), With<Delivered>>()
        .iter(world)
        .count();
    let stats = world.resource::<ProductionStats>();
    println!(
        "[h{hour:02}] shift {} closed: {} batches, {} starved, \
         archived orders: {delivered}",
        *shift, stats.batches, stats.starved
    );
    // Archive (despawn) every delivered order in one call.
    world.despawn_all::<With<Delivered>>();
}
```

Inside, everything is direct: `world.query_filtered` runs a query on the spot,
and `world.despawn_all::<With<Delivered>>()` despawns every delivered order
immediately, with no sync point needed.

> [!NOTE]
> **Changed in 0.20:** `&mut World` is an ordinary system parameter and may
> appear anywhere in the parameter list (here after a `Local`). In earlier
> versions it had to be the first parameter, and exclusive systems used a
> separate `ExclusiveSystemParam` trait.

Other parameters can sit next to `&mut World` only if they do not access world
data themselves: `Local<T>`, `&mut QueryState<..>` and `&mut SystemState<..>`
work; `Res<T>` or `Query<..>` would conflict and are rejected.

The cost of an exclusive system is the parallelism you give up while it runs,
plus the time the executor spends draining the running systems before it can
start. One per frame for bookkeeping is nothing to worry about. Dozens of them,
interleaved with ordinary systems, turn a multithreaded schedule into a
sequence of small ones. Prefer ordinary systems with `Commands` for routine
work, and keep exclusive systems for the moments that really need the whole
world.

## Change detection

Change detection answers one question: "has this value changed since *I* last
looked?" Bevy answers it for every component and resource, for every system,
without you storing any previous values.

### Ticks: how Bevy knows

The `World` has a 32-bit counter, the **change tick**. Each time a system runs,
it gets a fresh tick from the counter (`this_run`) and remembers the tick of
its previous run (`last_run`). Every component value and every resource stores
two ticks of its own: when it was **added**, and when it was last
**changed**.

When you dereference a `Mut<T>` (what `&mut T` in a query yields) or a
`ResMut<T>` mutably, its `DerefMut` implementation writes the current
`this_run` into the value's `changed` tick. Later, another system asks
"changed since my `last_run`?" by comparing two integers.

![Change detection compares the tick stored with the value against the tick of the observing system's previous run.](../images/ch05-change-ticks.svg)

A few properties follow from this design:

- **Change detection is per system.** Two systems can disagree about whether a
  value "is changed", because each compares against its own `last_run`. A
  system that runs only every tenth frame sees all changes made during the
  nine frames it skipped.
- **On a system's first run, everything counts as added and changed**, because
  the system has no earlier run to compare against.
- **It detects writes, not differences.** Writing the same value back still
  updates the tick. This is the root of the pitfall discussed below.
- **It is cheap but not free.** Each mutable dereference writes one integer,
  and a `Changed<T>` filter still visits every entity that matches the rest of
  the query and compares ticks. It is a filter, not an index.
- **Ticks wrap around.** Bevy periodically clamps very old ticks so the
  comparison stays correct; the practical effect is that a change older than
  roughly three billion system runs is no longer reported.

### `Added<T>` and `Changed<T>`

The query filters `Added<T>` and `Changed<T>` (introduced briefly in Chapter 3)
keep only the entities whose `T` was added, or added-or-changed, since the
system last ran. The warehouse uses `Changed<StockLevel>` in `place_orders`
(shown above) so that a bin is only re-evaluated when its stock moved, and
`Added<...>` to log new orders and deliveries:

```rust
/// `Added<T>` matches entities whose `T` was added since this system last ran.
fn log_orders(
    time: Res<Time>,
    placed: Query<&PurchaseOrder, Added<PurchaseOrder>>,
    delivered: Query<&PurchaseOrder, Added<Delivered>>,
) {
    let placed = placed.iter().map(|order| ("placed", order));
    let delivered = delivered.iter().map(|order| ("delivered", order));
    for (what, order) in placed.chain(delivered) {
        println!(
            "[h{:02}] order #{} {what}: {} x {:?}",
            hour_of(&time),
            order.number,
            order.quantity,
            order.material
        );
    }
}

/// Prints all stock levels, but only in hours where at least one changed.
/// `Ref<T>` gives read-only access plus change-detection information.
fn report_stock(time: Res<Time>, bins: Query<(&Bin, Ref<StockLevel>)>) {
    if !bins.iter().any(|(_, level)| level.is_changed()) {
        return;
    }
    let mut line = format!("[h{:02}] stock", hour_of(&time));
    for (bin, level) in &bins {
        let mark = if level.is_changed() { "*" } else { " " };
        line += &format!("  {:?} {:>4}{mark}", bin.material, level.0);
    }
    println!("{line}");
}
```

The second query shows a useful trick: `Added<Delivered>` filters on one
component while the query returns another. The custom `ReceiveDelivery`
command inserts the `Delivered` marker, so "newly delivered" is just "marker
newly added".

### `Ref<T>` and the `DetectChanges` traits

Filters answer the question for whole entities. When you want to iterate over
everything and *also* know what changed, use `Ref<T>` in the query instead of
`&T`. It dereferences to `T` like a normal reference and implements the
`DetectChanges` trait, with `is_added()`, `is_changed()`, `last_changed()` and
`added()`. `report_stock` above uses it to print every bin, marking the ones
that changed this hour with `*`.

Resources implement the same trait: `Res<T>` and `ResMut<T>` have
`is_changed()` and `is_added()` too. On the mutable side, `Mut<T>` and
`ResMut<T>` implement `DetectChangesMut`, which lets you control what counts as
a change:

| Method | What it does |
|---|---|
| `set_changed()` | Marks the value as changed without writing it (for interior mutability). |
| `set_if_neq(value)` | Writes and marks only if `value != current`; returns whether it did. |
| `replace_if_neq(value)` | Like `set_if_neq`, but returns the previous value. |
| `bypass_change_detection()` | Returns `&mut T` that does not touch the tick. |
| `map_unchanged(f)` | Narrows a `Mut<T>` to a field without marking anything. |

Reading through a `Mut<T>` with plain `Deref` does not mark anything, and
neither does iterating with `query.iter()` on a query that requests `&mut T`.
Only a mutable dereference does. That is why `run_press` first checks all bins
with `iter()` and only then decrements them with `&mut bins`: when the press is
starved, no `StockLevel` is marked as changed.

### Detecting removals: `RemovedComponents<T>`

`Changed` cannot tell you that a component disappeared: once it is gone, there
is no tick left to compare. For removals, the world keeps a separate log. Every
time a component of type `T` is removed from an entity, or an entity holding
one is despawned, the entity id is written to a per-type buffer, and the
`RemovedComponents<T>` system parameter reads that buffer much like a message
reader (Chapter 7):

```rust
/// `RemovedComponents` reports entities that lost a component (or were
/// despawned). The data itself is already gone.
fn log_archived_orders(mut removed: RemovedComponents<PurchaseOrder>) {
    let count = removed.read().count();
    if count > 0 {
        println!("      RemovedComponents<PurchaseOrder> reports {count} removal(s)");
    }
}
```

Two caveats. First, you get only the entity id; the component's data is
already gone (an observer on `Remove<T>`, Chapter 7, runs *before* removal and
can still see it). Second, the buffer is double-buffered and cleared as part of
`App::update`, so a reader must run at least once every frame or two, or it
will miss removals. If you use `bevy_ecs` without an `App`, nothing clears the
buffer until you call `world.clear_trackers()`.

### Summary ticks

> [!NOTE]
> **New in 0.20:** components declared with `#[component(summary_tick)]` keep
> an extra tick per table column recording the last time *any* value in that
> column changed. Contiguous iteration (Chapter 12) uses it to skip entire
> tables that have not changed, at the price of slightly slower writes. It
> only applies to table-stored components.

## `Local<T>`: private memory for a system

Some state belongs to one system and nobody else: a counter, a cache, the value
seen last time. Putting it in a resource would expose it to every other system
and make it part of the global data-access picture. `Local<T>` is the
alternative: a value of type `T` stored inside the system itself, created with
`FromWorld` (so `Default` works) before the first run and kept between runs.

`place_orders` numbers its purchase orders with a `Local<u32>`, and
`close_shift` counts shifts with one. A `Local` is private to one system
*instance*: if you add the same function to a schedule twice, each copy has its
own. It never conflicts with anything, so it never limits parallelism. Use a
resource instead as soon as another system, a test or a debugging tool needs to
see the value.

`MessageReader` and `RemovedComponents` are built on `Local` internally: the
"how far have I read?" cursor of each reader is a `Local`, which is why every
system gets its own view of the same buffer.

## The false-change pitfall

Here is a bug that shows up in almost every Bevy tool sooner or later. A system
recomputes some derived value every frame and stores it in a resource:

```rust
fn update_low_stock(/* ... */ mut low: ResMut<LowStock>) {
    let below = compute_materials_below_reorder_point();
    low.0 = below; // mutable dereference: marks LowStock as changed
}
```

Downstream, a dashboard panel redraws "only when the data changes":

```rust
fn low_stock_panel(low: Res<LowStock>) {
    if low.is_changed() {
        redraw(&low.0);
    }
}
```

The panel redraws every frame. `low.0 = below` goes through `DerefMut`, which
updates the change tick whether or not `below` differs from the old value.
Nothing is wrong with each piece taken alone; the combination silently turns
"react to changes" into "do everything every frame". In a UI this costs CPU
and battery; in a pipeline where the panel itself writes something, it can
cascade through several systems. The same applies to components: `for mut x in
&mut query { x.value = recompute(); }` marks every entity as changed.

The warehouse reproduces the situation with two resources holding the same
list, plus a counter for each of three "dashboard panels":

```rust
/// Materials currently below their reorder point, updated with `set_if_neq`.
#[derive(Resource, Default, PartialEq)]
struct LowStock(Vec<Material>);

/// The same data, but assigned naively every hour (the pitfall).
#[derive(Resource, Default)]
struct NaiveLowStock(Vec<Material>);

/// How often each "dashboard panel" decided it had to refresh.
#[derive(Resource, Default)]
struct PanelRefreshes {
    naive: u32,
    set_if_neq: u32,
    local_compare: u32,
}
```

There are two fixes, depending on which side of the problem you control.

**On the writer's side, compare before writing.** `set_if_neq` does exactly
that (the type must implement `PartialEq`):

```rust
/// Recomputes the low-stock list every hour, and stores it twice.
fn flag_low_stock(
    policy: Res<ReorderPolicy>,
    bins: Query<(&Bin, &StockLevel)>,
    mut low: ResMut<LowStock>,
    mut naive: ResMut<NaiveLowStock>,
) {
    let mut below: Vec<Material> = bins
        .iter()
        .filter(|(bin, level)| level.0 < policy.reorder_point[bin.material as usize])
        .map(|(bin, _)| bin.material)
        .collect();
    below.sort();

    // Pitfall: assigning through `ResMut` marks the resource as changed,
    // even when the new value equals the old one.
    naive.0 = below.clone();

    // Fix: only write (and mark as changed) when the value differs.
    low.set_if_neq(LowStock(below));
}
```

**On the reader's side, remember what you saw.** If you cannot change the
writer (it is in a third-party plugin, say), keep a copy of the last value in a
`Local` and compare contents instead of ticks:

```rust
fn naive_panel(low: Res<NaiveLowStock>, mut refreshes: ResMut<PanelRefreshes>) {
    if low.is_changed() {
        refreshes.naive += 1; // fires every single hour
    }
}

fn set_if_neq_panel(
    time: Res<Time>,
    low: Res<LowStock>,
    mut refreshes: ResMut<PanelRefreshes>,
) {
    if low.is_changed() {
        refreshes.set_if_neq += 1;
        println!("[h{:02}] low-stock panel: {:?}", hour_of(&time), low.0);
    }
}

/// Alternative fix when you cannot change the writer: remember what you saw.
fn local_compare_panel(
    low: Res<NaiveLowStock>,
    mut last_seen: Local<Option<Vec<Material>>>,
    mut refreshes: ResMut<PanelRefreshes>,
) {
    if last_seen.as_ref() != Some(&low.0) {
        *last_seen = Some(low.0.clone());
        refreshes.local_compare += 1;
    }
}
```

The warehouse runs all three panels side by side and prints how often each one
decided to refresh. You will see the numbers in the walkthrough below.
`Commands` and `EntityCommands` have matching helpers,
`commands.insert_resource_if_neq(value)` and
`commands.entity(e).insert_if_neq(component)`, for values written through
commands.

## Putting it together: the warehouse

The complete program is in `code/examples/examples/ch05_warehouse.rs`. Its
moving parts:

- **Clock.** `TimeUpdateStrategy::ManualDuration(HOUR)` makes every
  `app.update()` advance Bevy's virtual clock by exactly 100 ms, which the
  program interprets as one simulated hour (`hour_of`). Chapter 9 explains
  this resource; here it just makes the run deterministic and fast.
- **Startup.** `setup_bins` spawns three bins with `spawn_batch`, and
  `plan_maintenance` uses delayed commands to insert the `Maintenance` resource
  at hour 20 and remove it at hour 28.
- **Every hour, in order** (the `Update` systems are chained):
  `run_press` consumes a batch every four hours unless material is short or
  maintenance is on; `place_orders` places a purchase order for every bin whose
  stock changed and fell below its reorder point, and queues the delivery
  with a delay equal to the supplier's lead time; `log_orders` reports new
  and delivered orders; `report_stock` prints the stock line in
  hours where a level changed; `flag_low_stock` updates the two low-stock
  resources; and the three panels count refreshes.
- **Deliveries** arrive as `ReceiveDelivery` commands, applied in `PreUpdate`
  of the hour they are due, which add stock and mark the order `Delivered`.
- **End of shift** (`PostUpdate`, every 16 hours): the exclusive system
  `close_shift` prints a summary and despawns the delivered orders;
  `log_archived_orders` in `Last` sees the removals.

Run it:

```sh
cargo run --example ch05_warehouse
```

```text
reorder points: steel 120, bolts 300, paint 50
[h00] order #1 placed: 160 x Steel
[h00] stock  Steel   30*  Bolts  900*  Paint   60*
[h00] low-stock panel: [Steel]
[h04] press starved: not enough material
[h06] order #1 delivered: 160 x Steel
[h06] stock  Steel  190*  Bolts  900   Paint   60
[h06] low-stock panel: []
[h08] stock  Steel  150*  Bolts  750*  Paint   50*
[h12] order #2 placed: 160 x Steel
[h12] order #3 placed: 30 x Paint
[h12] stock  Steel  110*  Bolts  600*  Paint   40*
[h12] low-stock panel: [Steel, Paint]
[h16] stock  Steel   70*  Bolts  450*  Paint   30*
[h16] shift 1 closed: 3 batches, 1 starved, archived orders: 1
      RemovedComponents<PurchaseOrder> reports 1 removal(s)
[h18] order #2 delivered: 160 x Steel
[h18] stock  Steel  230*  Bolts  450   Paint   30
[h18] low-stock panel: [Paint]
[h20] maintenance starts, press locked
[h26] order #3 delivered: 30 x Paint
[h26] stock  Steel  230   Bolts  450   Paint   60*
[h26] low-stock panel: []
[h28] maintenance done, press released
[h28] stock  Steel  190*  Bolts  300*  Paint   50*
[h32] order #4 placed: 600 x Bolts
[h32] order #5 placed: 30 x Paint
[h32] stock  Steel  150*  Bolts  150*  Paint   40*
[h32] low-stock panel: [Bolts, Paint]
[h32] shift 2 closed: 5 batches, 1 starved, archived orders: 2
      RemovedComponents<PurchaseOrder> reports 2 removal(s)
panel refreshes over 32 h: naive=33, set_if_neq=6, Local compare=6
```

Read the output with the mechanisms of this chapter in mind:

- **`reorder points`** is printed by `setup_bins` at startup and shows what
  `ReorderPolicy::from_world` computed from `PlantConfig`. Steel, for example,
  needs two batches of 40 during its six-hour lead time plus one batch of
  safety stock: 120.
- **Hour 0** marks every bin with `*`, and an order for steel is placed
  immediately. Nothing was consumed yet; this is first-run semantics. On their
  first run, `report_stock` and `place_orders` have no earlier tick to compare
  with, so every existing `StockLevel` counts as changed. Steel starts at 30,
  below its reorder point, so it gets ordered. The order is logged in the same
  hour because `log_orders` is chained after `place_orders`, with an
  automatic sync point in between.
- **Hour 4** has a "press starved" line and *no* stock line. The press checked
  the bins with `iter()` and gave up without a mutable dereference, so no
  `StockLevel` changed, and `report_stock` stayed silent.
- **Hour 6**: the delayed `ReceiveDelivery` command for order #1 came due (six
  hours after hour 0) and was applied in `PreUpdate`. Only the steel bin
  carries a `*`: `Ref<StockLevel>` lets the report tell which bins changed.
- **Hour 16**: the exclusive `close_shift` system ran in `PostUpdate`, printed
  the shift summary and despawned the one delivered order with
  `despawn_all`. In `Last`, `RemovedComponents<PurchaseOrder>` reports the
  removal in the same frame.
- **Hours 20 to 28**: the `Maintenance` resource was inserted and removed by
  the two delayed commands queued at startup, and the observers on
  `Add<Maintenance>` and `Remove<Maintenance>` printed the two maintenance
  lines. The press skipped its batches at hours 20 and 24 (its
  `Option<Res<Maintenance>>` was `Some`), so no stock changed and nothing else
  was printed except the paint delivery at hour 26. At hour 28 the resource
  is removed in `PreUpdate`, before the press runs, so production resumes in
  the same hour.
- **Hour 32**: two more orders are placed and are still open when the program
  stops; the second shift archives the two orders delivered during it.
- **The last line** is the point of the pitfall section. The low-stock list
  changed six times, and the `set_if_neq` panel and the `Local` panel each
  refreshed exactly six times (count the `low-stock panel` lines). The naive
  panel refreshed in all 33 hours, because `naive.0 = below.clone()` marked
  `NaiveLowStock` as changed in every update.

## Common pitfalls

- **Expecting a spawned entity to exist immediately.** After
  `commands.spawn(..)`, the id is valid but the entity has no components until
  the next sync point. A query in the same system, or in a system that is not
  ordered after it, will not see it.
- **`init_resource` before its dependencies.** `FromWorld` runs when you call
  `init_resource`, not when systems start. Insert what it reads first.
- **Required resources that might be missing.** `Res<T>` panics (through the
  default error handler) when `T` is absent. Use `Option<Res<T>>` or
  `If<Res<T>>` for optional data.
- **Writing a value back marks it changed.** Use `set_if_neq`, guard the write
  with an `if`, or compare against a `Local` copy on the reading side.
- **Reading `RemovedComponents` too rarely.** Removal records live for about
  two frames. A system behind a slow run condition can miss them; use an
  observer (Chapter 7) when you must not miss a removal.
- **Counting "all entities" with `Query<Entity>`.** Resource entities,
  observers, registered one-shot systems and pending delayed-command queues
  are entities too. Count with a filter that describes what you mean.
- **Exclusive systems as a habit.** They are convenient, but each one is a
  point where all parallelism stops. Reach for them deliberately.

## Summary

- A resource is a singleton value in the `World`, declared with
  `#[derive(Resource)]` and accessed with `Res<T>`/`ResMut<T>`. Use
  `insert_resource` for values you construct and `init_resource` with
  `Default` or `FromWorld` for values Bevy should construct, in dependency
  order. Use `Option<Res<T>>` or `If<Res<T>>` when a resource may be absent.
- Since 0.19, a resource is a component on its own entity, marked with
  `IsResource`. Hooks, observers, required components and immutability work
  for resources; broad queries see resource entities.
- Structural changes go through `Commands`. Each system records commands into
  a private queue; queues are applied at sync points, which Bevy inserts
  between ordered systems and at the end of each schedule. Spawned entity ids
  are reserved immediately.
- `spawn_batch`, `insert_batch`, `despawn_all` and `despawn_all_where` handle
  many entities in one command. Custom commands are closures or `Command`
  implementations with full `&mut World` access and optional `Result` output.
  `commands.delayed()` schedules commands in virtual time.
- An exclusive system takes `&mut World` (anywhere in its parameters since
  0.20) and runs alone. Use it when you need immediate structural changes or a
  consistent view of everything.
- Change detection compares per-value `added`/`changed` ticks with each
  system's `last_run` tick. Use `Added<T>`, `Changed<T>`, `Ref<T>`,
  `is_changed()`, and `RemovedComponents<T>` for removals.
- Any mutable dereference counts as a change. Use `set_if_neq` on the writing
  side, or a `Local<T>` copy on the reading side, to react only to real
  changes. `Local<T>` is private, persistent, per-system state.

## Exercises

1. **A second production line.** Add a second press that shares the same bins
   but runs every three hours. Watch how the reorder points computed by
   `FromWorld` become too small, and change `ReorderPolicy::from_world` to
   account for both consumers.
   *Hint:* store a list of presses (or a total consumption rate) in
   `PlantConfig`, and compute consumption per hour rather than per batch.

2. **Canceled orders.** At hour 30, a supplier cancels its open order: despawn
   the `PurchaseOrder` entity. Make sure the pending `ReceiveDelivery` does
   not crash the program, and log a warning instead.
   *Hint:* `ReceiveDelivery` already returns an error when the order is gone;
   queue it with `queue_handled(..., bevy::ecs::error::warn)` instead of
   `queue`, and add a `LogPlugin` to see the warning.

3. **How stale is that number?** Extend `report_stock` to print, for each bin,
   how many system runs ago its level last changed.
   *Hint:* `Ref::last_changed()` returns a `Tick`; the `SystemChangeTick`
   parameter gives you `this_run()`. `Tick::get()` returns the raw `u32`;
   subtract with `wrapping_sub`.

4. **Observe instead of poll.** Replace the delivery half of `log_orders` with
   an observer that fires when `Delivered` is added to an entity, and compare
   the output.
   *Hint:* `app.add_observer(|event: On<Add<Delivered>>, orders:
   Query<&PurchaseOrder>| { ... })`; the entity is `event.entity`. Chapter 7
   explains the details.

5. **Measure the sync points.** Remove `.chain()` from the `Update` systems and
   run the example several times. Which log lines move to a different hour,
   and why?
   *Hint:* without ordering, there is no automatic sync point between
   `place_orders` and `log_orders`; the order only becomes visible after
   the end-of-schedule flush.
