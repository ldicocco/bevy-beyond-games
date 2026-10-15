# Chapter 3 · Systems and Queries

In Chapter 2 you drove the World by hand. Every function that needed data took
`&mut World` and helped itself. That works, and it is the right tool for setup code
and tests, but it does not scale. A function that takes the whole World could read
or write anything, so you cannot tell from its signature what it touches, two such
functions can never run at the same time, and every piece of logic has to find its
own data.

**Systems** fix this by turning the relationship around. A system is an ordinary
function that *declares* what it needs in its parameter list: "the `Position` and
`Velocity` of every vehicle", "the one charging dock", "the simulation time,
read-only". Bevy reads those declarations, fetches the data, and calls the function.
Because every system states its access up front, Bevy can check that the access is
sound before running anything, and it can run systems whose accesses do not overlap
in parallel. If you have used dependency injection, or written stored procedures that
name the tables they lock, the idea will feel familiar.

This chapter teaches systems and their most important parameter, the `Query`. To
make sure nothing is hidden, we still do not use an `App`: we run systems ourselves,
once with `run_system_once` and repeatedly with a `Schedule` inside a plain `for`
loop. The running example is a fleet of automated guided vehicles (AGVs) moving
parts around a factory hall.

**In this chapter you will learn:**

- how to write systems as plain functions and run them with `run_system_once` and a
  `Schedule`;
- how Bevy injects system parameters, and what happens once versus on every run;
- the query language: `&T`, `&mut T`, `Option`, `Has`, `Entity`, tuples, and the
  filters `With`, `Without` and `Or`;
- how to reach specific entities with `get`, `get_many`, `single` and `Single`;
- how to visit every pair of entities with `iter_combinations`;
- the borrowing rule behind conflicting queries, and how `Without` and `ParamSet`
  resolve conflicts;
- how systems return errors with `Result`.

## From functions to systems

Here is a complete system from this chapter's example,
`code/examples/examples/ch03_fleet_telemetry.rs`. It advances every moving entity by
one explicit Euler step:

```rust
/// Explicit Euler integration. The dock has no `Velocity`, so it is not matched.
fn integrate_motion(mut movers: Query<(&mut Position, &Velocity)>) {
    for (mut position, velocity) in &mut movers {
        position.0 += velocity.0 * DT;
    }
}
```

The function has one parameter, `Query<(&mut Position, &Velocity)>`, which means: "all
entities that have both a `Position` and a `Velocity`; I will write the position and
read the velocity". Iterating over `&mut movers` yields a tuple per entity. The
charging dock has a `Position` but no `Velocity`, so it never shows up.

There is nothing Bevy-specific about the body. There is no `self`, no registration,
no base class. What makes the function a system is that **every parameter
implements the `SystemParam` trait**. Bevy's `IntoSystem` trait is implemented for
all such functions (with up to 16 parameters, or more if you nest them in tuples) and
for closures with the same shape, and converts them into a `System` object that knows
how to fetch its parameters from a World.

The simplest way to run a system is `run_system_once`, from the `RunSystemOnce` trait:

```rust
/// A system run with `run_system_once` can return a value to the caller.
fn census(
    vehicles: Query<(), With<Vehicle>>,
    typed: Query<&Name, Or<(With<Forklift>, With<Tugger>)>>,
) -> usize {
    let names: Vec<&str> = typed.iter().map(Name::as_str).collect();
    println!("Forklifts and tuggers: {}", names.join(", "));
    vehicles.count()
}
```

```rust
// Run single systems right now, without building a schedule.
world.run_system_once(rebase_to_dock).unwrap();
let count = world.run_system_once(census).unwrap();
println!("{count} vehicles ready");
```

```text
Re-based 5 positions: the dock at [50, 30] is the new origin
Forklifts and tuggers: FL-1, FL-2, TG-1, TG-2
4 vehicles ready
```

The first line comes from another one-shot system, `rebase_to_dock`, which we will
look at in the section on the aliasing rule. `world.run_system_once(census)` converts
the function into a system, initializes it
against the World, runs it once, applies any deferred changes, and hands back the
function's return value wrapped in a `Result` (it fails if the system's parameters
cannot be fetched). Systems run this way may return anything; systems placed in a
schedule must return `()` or a `Result`, as you will see.

`run_system_once` is wonderful for tests, tools and one-off tasks. It is not meant
for code that runs every tick, because it rebuilds the system, including its cached
query state, on every call. For that, you put systems into a schedule.

## How parameters are injected

It helps to know what Bevy does with a system's parameters, because it explains
both the performance model and the errors you will meet. Each `SystemParam` type
implements three steps:

![What happens to a system function. Initialization builds each parameter's state and records its access once; every run then fetches the parameters, calls the function and handles its output.](../images/ch03-system-lifecycle.svg)

1. **`init_state`**, once: build whatever the parameter needs to keep between runs.
   For a `Query`, that is a `QueryState`, the same object `world.query()` returned
   in Chapter 2, with its cached list of matching archetypes.
2. **`init_access`**, once: record which data the parameter reads and writes. Bevy
   checks the new access against everything the system's other parameters already
   declared and panics if two of them conflict (more on this below). The combined
   access of the system is what the scheduler later uses to decide which systems may
   run in parallel.
3. **`get_param`**, on every run: fetch the actual data, for example a `Query` that
   borrows the World for the duration of the call, and validate it. Some parameters
   can refuse to run: a `Single` with no matching entity tells Bevy to skip the
   system this time.

Only after all parameters were fetched does Bevy call your function. Then it deals
with the return value and applies deferred work such as `Commands` (Chapter 5).

Two consequences follow directly. First, **a parameter only lives for one call**. A
`Query<'w, 's, ...>` borrows the World (`'w`) and its cached state (`'s`), so you
cannot store it in a struct and use it later; you store `Entity` values instead and
look them up again on the next run. Second, **the signature is the contract**: if a
system needs a component, it must say so in a parameter, and Bevy will refuse to
create a system whose parameters contradict each other.

These are the system parameters you will use most, with the chapter that covers each:

| Parameter | Gives access to | Chapter |
|---|---|---|
| `Query<D, F>` | components of all matching entities | 3 |
| `Single<D, F>`, `Populated<D, F>` | exactly one / at least one matching entity | 3 |
| `Res<T>`, `ResMut<T>` | a resource, read-only / mutable | 5 |
| `Commands` | deferred structural changes (spawn, insert, despawn) | 5 |
| `Local<T>` | private state of this system, kept between runs | 5 |
| `MessageReader<M>`, `MessageWriter<M>` | buffered messages | 7 |
| `&World`, `&mut World` | the whole World (exclusive when mutable) | 5 |
| `In<T>` | an input value passed by the caller (first parameter) | 3, 6 |

The fleet example uses a resource for the simulation clock, so you will see
`time: Res<SimTime>` in several systems. It is the system-parameter version of
`world.resource::<SimTime>()` from Chapter 2: read-only access to one value.

## The query language

`Query<D, F>` takes two type parameters: the **query data** `D`, which says what to
fetch for each entity, and an optional **query filter** `F`, which narrows down
which entities match without fetching anything. Both can be tuples, and both are
checked by the compiler.

### Query data

| `D` | Matches entities that... | Yields |
|---|---|---|
| `&T` | have `T` | `&T` |
| `&mut T` | have `T` | `Mut<T>` (records changes) |
| `Option<&T>` | (all, as far as `T` is concerned) | `Option<&T>` |
| `Has<T>` | (all) | `bool` |
| `Entity` | (all) | the entity's ID |
| `(A, B, ...)` | match every element | a tuple |
| `()` | (all) | `()`: useful for counting |
| `EntityRef` | (all) | read access to every component |

Every element of a tuple must match, so `(&Position, &mut Velocity)` matches
entities with both components. `Option<&T>` and `Has<T>` never restrict the match;
they only tell you whether the component is there. `Entity` is not a component, so it
is written without a reference.

Reading and writing are different iteration methods. `query.iter()` (or
`for item in &query`) yields read-only items even for `&mut T` data; `query.iter_mut()`
(or `for item in &mut query`) yields mutable items and requires the parameter to be
declared `mut query`. This mirrors Rust's own `iter`/`iter_mut` and keeps the borrow
checker in charge.

The battery system uses `Has<T>` to treat forklifts differently without a second
query:

```rust
/// Batteries drain with speed; forklifts (heavier) drain 50% faster.
fn drain_batteries(mut vehicles: Query<(&Velocity, &mut Battery, Has<Forklift>)>) {
    for (velocity, mut battery, is_forklift) in &mut vehicles {
        let load = if is_forklift { 1.5 } else { 1.0 };
        let drain = (0.2 + 0.6 * velocity.0.length()) * load; // percent per second
        battery.percent = (battery.percent - drain * DT).max(0.0);
    }
}
```

### Query filters

| `F` | Keeps entities that... |
|---|---|
| `With<T>` | have `T` (not fetched) |
| `Without<T>` | do not have `T` |
| `Or<(F1, F2, ...)>` | satisfy at least one inner filter |
| `(F1, F2, ...)` | satisfy all inner filters |
| `Added<T>`, `Changed<T>` | had `T` added / changed since the system last ran (Chapter 5) |

Filters cost nothing per entity when they only depend on which components an entity
has (`With`, `Without`, `Or` of those): Bevy decides once per archetype, so a
non-matching archetype is skipped entirely. `Added` and `Changed` must look at each
entity's change ticks, which Chapter 5 explains.

The `census` system shown earlier uses both kinds: `Query<(), With<Vehicle>>` fetches
nothing and exists only to be counted, and `Or<(With<Forklift>, With<Tugger>)>`
selects entities that are one or the other. Markers plus filters are how an ECS
expresses "kinds" of entities; there is no type hierarchy to consult.

## Reaching specific entities

Iteration handles "all of them". Often you also need "this one".

### `get` and `get_mut`

`query.get(entity)` returns the query item for one entity, or an error. There are two
reasons it can fail, and the error type, `QueryEntityError`, distinguishes them: the
entity may not exist (it was despawned, or the ID is stale), or it may exist but not
match the query (it lacks a component, or a filter excludes it). `get_mut` does the
same with mutable access. Both run in constant time: Bevy looks up the entity's
location (archetype and row) and checks whether the archetype is one of the query's
matches.

### `get_many` and `get_many_mut`

Sometimes you need two entities at once, for example to move parts from one
forklift to another. With mutable access, that is exactly the situation the borrow
checker forbids for ordinary references: if both IDs were the same entity, you would
hold two `&mut` to one value. `get_many_mut` takes an array of entities, checks that
they are pairwise different, and returns an array of items:

```rust
/// Moves all parts from one forklift to another. The two entities arrive as the
/// system's input. `get_many_mut` borrows both at once and returns an error if
/// an entity is missing, does not match, or is requested twice.
fn transfer_payload(
    In((from, to)): In<(Entity, Entity)>,
    mut loads: Query<(&Name, &mut Payload)>,
) -> Result {
    let [(from_name, mut from_load), (to_name, mut to_load)] =
        loads.get_many_mut([from, to])?;
    to_load.0 += from_load.0;
    from_load.0 = 0;
    println!(
        "  moved parts from {from_name} to {to_name}: {to_name} now carries {}",
        to_load.0
    );
    Ok(())
}
```

This system also shows two new things. Its first parameter, `In<(Entity, Entity)>`,
receives an input value from the caller, here the two forklifts. And it returns
`Result`, so the `?` operator can pass the query error up. The main loop calls it
three times with `run_system_once_with`, which passes the input:

```text
[t=25.0s] transfer requests:
  moved parts from FL-2 to FL-1: FL-1 now carries 20
  refused: The entity with ID 3v0 was requested mutably more than once
  refused: The query does not match entity 5v0
```

The first request succeeds. The second asks for the same forklift twice and is
refused by the aliasing check. The third names a tugger, which has no `Payload`, so
it does not match the query. In both failure cases the error is a normal Rust value
that the caller can inspect; nothing panicked.

`get_many([a, b])` is the read-only version (duplicates are fine there, since shared
references may alias). For an arbitrary list of entities, use
`iter_many(list)` / `iter_many_mut(list)`.

> [!NOTE]
> **Changed in 0.20:** `iter_many` and friends now yield a `Result` per entity, so
> that missing or non-matching entities are reported instead of silently skipped.
> Call `.matched()` on the iterator to get the old behavior of skipping them.

## Exactly one: `single()` and `Single`

Many simulations have singletons that are entities rather than resources: the one
charging dock, the camera, the selected machine. A query has a method for that:

```rust
/// Sets each vehicle's velocity from its status. Returns a `Result`: if there is
/// not exactly one dock, `single()` fails and `?` hands the error to Bevy.
fn steer(
    docks: Query<&Position, With<ChargingDock>>,
    mut vehicles: Query<(&Position, &mut Velocity, &mut Cruise, &Status)>,
) -> Result {
    let dock = docks.single()?.0;
    for (position, mut velocity, mut cruise, status) in &mut vehicles {
        velocity.0 = match status {
            Status::Working => {
                // Bounce off the walls of the hall.
                let p = position.0;
                if p.x.abs() > HALL_HALF_SIZE.x {
                    cruise.0.x = -p.x.signum() * cruise.0.x.abs();
                }
                if p.y.abs() > HALL_HALF_SIZE.y {
                    cruise.0.y = -p.y.signum() * cruise.0.y.abs();
                }
                cruise.0
            }
            Status::Returning => (dock - position.0).normalize_or_zero() * RETURN_SPEED,
            Status::Charging => Vec2::ZERO,
        };
    }
    Ok(())
}
```

`docks.single()` returns `Ok(item)` if exactly one entity matches, and an error
(`QuerySingleError::NoEntities` or `MultipleEntities`) otherwise. Here the `?`
operator turns a missing or duplicated dock into an error returned by the system.

The alternative is to make "exactly one" part of the system's signature, with the
`Single` system parameter:

```rust
/// Parks returning vehicles that reach the dock and charges parked ones.
/// `Without<ChargingDock>` proves to Bevy that the `&mut Position` below can
/// never point at the dock's `Position`, which `dock` reads.
fn dock_and_charge(
    dock: Single<&Position, With<ChargingDock>>,
    mut vehicles: Query<
        (&mut Position, &mut Battery, &mut Status),
        Without<ChargingDock>,
    >,
) {
    for (mut position, mut battery, mut status) in &mut vehicles {
        match *status {
            Status::Returning if position.0.distance(dock.0) < DOCK_RADIUS => {
                position.0 = dock.0; // park exactly on the dock
                *status = Status::Charging;
            }
            Status::Charging => {
                battery.percent = (battery.percent + CHARGE_RATE * DT).min(100.0);
            }
            _ => {}
        }
    }
}
```

`Single<D, F>` behaves like the item itself (it dereferences to `&Position` here). If
there is not exactly one match, parameter validation fails and **the system is
skipped** for this run, silently. Use `Option<Single<D, F>>` when zero or one entity
is acceptable, and `Populated<D, F>` (a `Query` that skips the system when empty) when
the system only makes sense if there is at least one match. Which to choose is a
design decision: `Single` says "if there is no dock, there is nothing for this system
to do"; `single()?` says "a missing dock is a bug that must be reported".

> [!NOTE]
> **Changed in 0.16:** `Query::single()` used to panic and `get_single()` returned a
> `Result`. Now `single()` and `single_mut()` return a `Result`, and `get_single` is
> gone. Older code also used `Option<Single<...>>` less, because before 0.15 there
> was no `Single` at all.

## Pairs and combinations

Proximity checks, collisions, forces between particles, distances in a graph: many
computations need *pairs* of entities. `iter_combinations::<K>()` yields every
unordered combination of `K` distinct query items as an array, each combination
exactly once. The fleet report uses it to find the closest pair of vehicles:

```rust
/// A read-only snapshot of the fleet, run on demand from the main loop.
fn report(
    time: Res<SimTime>,
    vehicles: Query<(&Name, &Position, &Battery, &Status, Option<&Payload>)>,
    positions: Query<(&Name, &Position), With<Vehicle>>,
) {
    println!("--- fleet report at t={:.1}s", time.0);
    // Query order is an implementation detail: sort when order matters.
    let mut rows: Vec<_> = vehicles.iter().collect();
    rows.sort_by_key(|(name, ..)| name.as_str());
    for (name, position, battery, status, payload) in rows {
        let parts = payload.map_or("-".to_string(), |p| p.0.to_string());
        let status = format!("{status:?}");
        let (x, y, charge) = (position.0.x, position.0.y, battery.percent);
        println!(
            "  {name}  pos ({x:>5.1}, {y:>4.1})  battery {charge:>3.0}%  \
             {status:<9}  parts {parts}"
        );
    }
    // `iter_combinations` yields every unordered pair as an array.
    let closest = positions
        .iter_combinations()
        .map(|[(a, pa), (b, pb)]| (a, b, pa.0.distance(pb.0)))
        .min_by(|x, y| x.2.total_cmp(&y.2));
    if let Some((a, b, distance)) = closest {
        println!("  closest pair: {a} and {b}, {distance:.1} m apart");
    }
}
```

Mutable combinations are harder. A normal `Iterator` lets you keep earlier items
while asking for the next one, so `iter_combinations_mut` could hand you `[A, B]`
and then `[A, C]` while you still hold `&mut A` from the first pair: two mutable
borrows of `A`. So the mutable version is a *lending* iterator, with a `fetch_next`
method whose result must be dropped before the next call:

```rust
/// When two working vehicles approach each other closer than `NEAR_MISS`, both
/// reverse. `iter_combinations_mut` visits every unordered pair exactly once.
fn avoid_near_misses(
    time: Res<SimTime>,
    mut vehicles: Query<(&Name, &Position, &mut Cruise, &Status)>,
) {
    let mut pairs = vehicles.iter_combinations_mut();
    while let Some([a, b]) = pairs.fetch_next() {
        let (name_a, pos_a, mut cruise_a, status_a) = a;
        let (name_b, pos_b, mut cruise_b, status_b) = b;
        if *status_a != Status::Working || *status_b != Status::Working {
            continue;
        }
        let offset = pos_b.0 - pos_a.0;
        let closing = (cruise_b.0 - cruise_a.0).dot(offset) < 0.0;
        if offset.length() < NEAR_MISS && closing {
            cruise_a.0 = -cruise_a.0;
            cruise_b.0 = -cruise_b.0;
            let distance = offset.length();
            println!(
                "[t={:>4.1}s] near miss: {name_a} and {name_b} at {distance:.1} m, \
                 both reverse",
                time.0
            );
        }
    }
}
```

Here two working vehicles that get closer than 1.5 m while approaching each other
both reverse their patrol direction. Keep the cost in mind: $n$ items give
$n(n-1)/2$ pairs. That is 6 pairs for 4 vehicles and about 50 million for 10,000
particles. For large numbers you need a spatial index, which Chapter 12 builds.

## Running systems with a `Schedule`

A `Schedule` is a collection of systems plus rules about their order. It lives in
`bevy_ecs`, not in the `App`, so you can use it directly:

```rust
let mut schedule = Schedule::default();
schedule.add_systems(
    (
        update_status,
        avoid_near_misses,
        steer,
        integrate_motion,
        drain_batteries,
        dock_and_charge,
    )
        .chain(), // run in exactly this order (Chapter 6 has the details)
);
```

```rust
for tick in 1..=TICKS {
    // Code outside systems can still touch the World directly.
    world.resource_mut::<SimTime>().0 = tick as f32 * DT;
    schedule.run(&mut world);

    if tick == TRANSFER_TICK {
        let (fl_1, fl_2, tg_1) = (fleet[0], fleet[1], fleet[2]);
        println!("[t={:>4.1}s] transfer requests:", tick as f32 * DT);
        for (from, to) in [(fl_2, fl_1), (fl_1, fl_1), (fl_1, tg_1)] {
            let outcome = world.run_system_once_with(transfer_payload, (from, to));
            if let Ok(Err(error)) = outcome {
                println!("  refused: {}", error.to_string().trim_end());
            }
        }
    }
    if tick % REPORT_EVERY == 0 {
        world.run_system_once(report).unwrap();
    }
}
```

`schedule.add_systems(...)` accepts a single system or a tuple of them. `.chain()`
orders the tuple: each system runs after the previous one finishes. The loop then
calls `schedule.run(&mut world)` once per tick. The first call initializes the
systems (their query states and access sets), builds the dependency graph and
prepares the executor; later calls reuse all of that and just run.

Between runs, ordinary code still has full access to the World: the loop sets the
simulation clock with `world.resource_mut`, runs one-off systems with
`run_system_once_with`, and prints a report every 40 ticks. This is the most basic
"main loop" there is, and Chapter 4 shows how the `App` packages the same idea.

Why `.chain()`? By default, a schedule runs on a **multithreaded executor**: systems
whose accesses do not conflict may run at the same time on different threads, and
systems that do conflict run one after the other *in an order Bevy is free to pick*.
For a simulation, "free to pick" is rarely acceptable: integrating positions before
or after steering gives different results. Chaining makes the order explicit.
Chapter 6 covers ordering in depth, including how to order only what needs ordering
so the rest still runs in parallel.

## The aliasing rule

Now to the rule that every Bevy user meets sooner or later. Rust allows either one
mutable reference to a value or any number of shared ones, never both. Bevy extends
that rule to system parameters: **within one system, no two parameters may have
access to the same component of the same entity if at least one of them writes it.**

The trouble is that Bevy must decide this when the system is *initialized*, from the
parameter types alone, not from the entities that happen to exist. Consider a first
draft of `dock_and_charge` without the `Without` filter:

```rust
fn dock_and_charge(
    dock: Single<&Position, With<ChargingDock>>,
    mut vehicles: Query<(&mut Position, &mut Battery, &mut Status)>,
) {
    // ...
}
```

In our data, the dock has no `Battery` and no `Status`, so the two parameters never
touch the same entity. But nothing prevents an entity from having `ChargingDock`,
`Position`, `Battery` and `Status` at once, and for such an entity `dock` would hold
`&Position` while `vehicles` holds `&mut Position` to the same value. Bevy cannot prove
the accesses disjoint, so it refuses to build the system. With this version, the
example gets as far as the one-shot systems, then panics as soon as the schedule
initializes its systems, before the first tick:

```text
Re-based 5 positions: the dock at [50, 30] is the new origin
Forklifts and tuggers: FL-1, FL-2, TG-1, TG-2
4 vehicles ready

thread 'main' (9369001) panicked at .../bevy_ecs-0.20.0/src/query/state.rs:216:13:
error[B0001]: Query<(&mut Position, &mut Battery, &mut Status)> in system ch03_fleet_telemetry::dock_and_charge accesses component(s) Position in a way that conflicts with a previous system parameter. Consider using `Without<T>` to create disjoint Queries or merging conflicting Queries into a `ParamSet`. See: https://bevy.org/learn/errors/b0001
```

![Why the first draft conflicts: from their types, both parameters could reach an entity that has ChargingDock, Position, Battery and Status. Adding Without<ChargingDock> to the second parameter rules that archetype out.](../images/ch03-disjoint-access.svg)

The error code B0001 links to a page on bevy.org with more details. The message
also suggests both cures.

**Cure 1: make the queries provably disjoint with `Without`.** Adding
`Without<ChargingDock>` to `vehicles` tells Bevy that no entity can match both
parameters: one requires `ChargingDock`, the other forbids it. That is the version in
the example. This is the right fix whenever the two sets are disjoint *by meaning*: a
vehicle is never a dock.

**Cure 2: take turns with a `ParamSet`.** Sometimes the overlap is real. When the
example starts, positions come in plant survey coordinates, and we want to re-express
them relative to the dock, *including the dock's own position*. We need to read the
dock's position, then write every position, the dock's among them. No filter can
separate those sets. `ParamSet` holds conflicting parameters and lends them out one at
a time:

```rust
/// Re-expresses every position relative to the charging dock, which becomes the
/// origin. The dock's position is read and then written along with all the
/// others: two overlapping accesses, which a `ParamSet` hands out one at a time.
fn rebase_to_dock(
    mut positions: ParamSet<(
        Single<&Position, With<ChargingDock>>,
        Query<&mut Position>,
    )>,
) {
    let origin = positions.p0().0;
    let mut moved = 0;
    for mut position in &mut positions.p1() {
        position.0 -= origin;
        moved += 1;
    }
    println!("Re-based {moved} positions: the dock at {origin} is the new origin");
}
```

`positions.p0()` borrows the first parameter, `positions.p1()` the second; the borrow
checker ensures you never hold both. (A `ParamSet` can hold up to 8 parameters,
`p0()` to `p7()`.)

**Cure 3: merge the queries.** Often the cleanest fix is a single query that
fetches what both needed, for example `Query<(&mut Position, Has<ChargingDock>)>`,
iterated twice: once to find the dock, once to update the others.

Broad parameters make conflicts more likely. `Query<EntityRef>` can read *every*
component of the entities it matches, so it conflicts with any `&mut T` in another
parameter of the same system unless filters separate the two; `Option<&mut T>` matches
far more entities than `&mut T`. Ask for exactly what you need.

Two more remarks complete the picture. First, the rule is about parameters *of the
same system*. Two different systems that conflict are perfectly legal: the scheduler
simply never runs them at the same time. Second, the same check applies to all
parameters, not only queries. `Res<T>` and `ResMut<T>` of the same resource in one
system fail with error B0002, and `&mut World` conflicts with every other parameter
that touches World data, because it can access everything. (It can still be combined
with parameters such as `Local<T>`, which only hold the system's own state.)

## Systems that return `Result`

Systems in a schedule may return `()` or `Result`. In Bevy's prelude, `Result` is an
alias for `Result<(), BevyError>`, and `BevyError` can be created from any error type
with `?`, much like `anyhow::Error`. That is what `steer` uses to report a missing
dock:

```rust
fn steer(docks: Query<&Position, With<ChargingDock>>, /* ... */) -> Result {
    let dock = docks.single()?.0;
    // ...
    Ok(())
}
```

What happens to an `Err`? When you call a system with `run_system_once`, you get it
back as a value, as the payload transfers showed. Inside a schedule, there is no
caller to return it to, so Bevy hands it to an **error handler**. The default handler
looks at the error's severity, and errors are created with severity "panic" unless you
say otherwise. In other words, by default an error returned from a scheduled system
stops the program with a clear message, which is what you want during development.
Chapter 14 shows how to install a different handler (log and continue, for a
long-running service), how to give errors a lower severity, and how to add context
to them.

## A preview of parallel iteration

The executor runs *different* systems in parallel. A single system can also spread
*its own* work over several threads, with `par_iter` and `par_iter_mut`:

```rust
fn integrate_motion(mut movers: Query<(&mut Position, &Velocity)>) {
    movers.par_iter_mut().for_each(|(mut position, velocity)| {
        position.0 += velocity.0 * DT;
    });
}
```

Bevy splits the matching entities into batches and processes them on the compute
task pool. For four vehicles it would only add overhead; for a hundred thousand
particles it pays off. Chapter 12 measures when.

One practical detail for programs without an `App`: the compute task pool is a
global that someone has to create. In an `App`, `TaskPoolPlugin` does it. Without
one, the multithreaded executor creates it the first time a `Schedule` runs, but a
system that calls `par_iter_mut` through `run_system_once` *before* any schedule
has run panics with "The ComputeTaskPool has not been initialized yet". Calling
`ComputeTaskPool::get_or_init(TaskPool::default)` (from `bevy::tasks`) at startup
avoids that.

## Putting it together: fleet telemetry

The complete example simulates one minute of a small AGV fleet: two forklifts and
two tuggers patrol a hall, drain their batteries, return to the charging dock when
they run low, charge, and go back to work. The pieces are the ones introduced
above. Let us go through them in order.

**Data.** The components are plain types. `Vehicle` requires `Velocity`, `Battery`
and `Status`, so every vehicle gets them; `Forklift` and `Tugger` are markers;
`Payload` exists only on forklifts. `SimTime` is a resource that the loop advances.

```rust
/// Every vehicle automatically gets a velocity, a battery and a status.
#[derive(Component)]
#[require(Velocity, Battery, Status)]
struct Vehicle;

#[derive(Component)]
struct Forklift;

#[derive(Component)]
struct Tugger;

#[derive(Component, Debug, Clone, Copy)]
struct Position(Vec2);

#[derive(Component, Default)]
struct Velocity(Vec2);

/// The velocity a vehicle patrols with while it is working.
#[derive(Component)]
struct Cruise(Vec2);

#[derive(Component)]
struct Battery {
    percent: f32,
}

impl Default for Battery {
    fn default() -> Self {
        Self { percent: 100.0 }
    }
}

#[derive(Component, Debug, Default, Clone, Copy, PartialEq, Eq)]
enum Status {
    #[default]
    Working,
    Returning,
    Charging,
}

/// Parts on board. Only forklifts carry parts.
#[derive(Component)]
struct Payload(u32);

#[derive(Component)]
struct ChargingDock;

/// Simulated time in seconds, advanced by the loop in `main`.
#[derive(Resource)]
struct SimTime(f32);
```

**Setup** uses the World API from Chapter 2, then two one-shot systems: the
`ParamSet` re-basing and the census.

```rust
/// Builds the fleet with the plain `World` API from Chapter 2. Coordinates come
/// from the plant survey, in meters.
fn spawn_fleet(world: &mut World) -> Vec<Entity> {
    world.spawn((
        Name::new("Dock"),
        ChargingDock,
        Position(Vec2::new(50.0, 30.0)),
    ));
    let fleet = [
        // name, forklift?, position, cruise velocity, battery %
        ("FL-1", true, [44.0, 28.0], [1.2, 0.4], 85.0),
        ("FL-2", true, [58.0, 33.0], [-1.0, -0.3], 48.0),
        ("TG-1", false, [40.0, 26.0], [0.8, 0.2], 62.0),
        ("TG-2", false, [57.0, 26.0], [-0.9, 0.5], 40.0),
    ];
    fleet
        .into_iter()
        .map(|(name, is_forklift, position, cruise, percent)| {
            let mut vehicle = world.spawn((
                Vehicle,
                Name::new(name),
                Position(Vec2::from_array(position)),
                Cruise(Vec2::from_array(cruise)),
                Battery { percent },
            ));
            if is_forklift {
                vehicle.insert((Forklift, Payload(10)));
            } else {
                vehicle.insert(Tugger);
            }
            vehicle.id()
        })
        .collect()
}
```

**The tick** is a chain of six systems. `update_status` switches between working,
returning and charging, and prints every transition:

```rust
/// Switches vehicles between working, returning to the dock and charging.
fn update_status(
    time: Res<SimTime>,
    mut vehicles: Query<(&Name, &Battery, &mut Status)>,
) {
    for (name, battery, mut status) in &mut vehicles {
        let next = match *status {
            Status::Working if battery.percent < LOW_BATTERY => Status::Returning,
            Status::Charging if battery.percent >= FULL_BATTERY => Status::Working,
            current => current,
        };
        if next != *status {
            println!(
                "[t={:>4.1}s] {name}: {:?} -> {next:?} (battery {:.0}%)",
                time.0, *status, battery.percent
            );
            *status = next;
        }
    }
}
```

Note that it only writes `*status` when the value actually changes. With `Mut<T>`,
every mutable dereference counts as a change for change detection (Chapter 5), so
writing an identical value is not free of side effects. `avoid_near_misses` reverses
vehicles on collision course, `steer` turns the status into a velocity (patrolling,
heading to the dock, or standing still), `integrate_motion` moves everything,
`drain_batteries` drains, and `dock_and_charge` parks returning vehicles and charges
parked ones.

**The run** prints status changes as they happen and a report every 20 simulated
seconds:

```text
Re-based 5 positions: the dock at [50, 30] is the new origin
Forklifts and tuggers: FL-1, FL-2, TG-1, TG-2
4 vehicles ready
[t= 6.5s] near miss: TG-2 and FL-1 at 1.5 m, both reverse
[t= 9.5s] near miss: TG-1 and FL-1 at 1.5 m, both reverse
[t=10.0s] near miss: FL-1 and FL-2 at 0.8 m, both reverse
[t=12.0s] near miss: TG-1 and FL-1 at 1.4 m, both reverse
[t=13.0s] TG-2: Working -> Returning (battery 30%)
[t=15.5s] FL-2: Working -> Returning (battery 29%)
--- fleet report at t=20.0s
  FL-1  pos (  6.0,  2.0)  battery  56%  Working    parts 10
  FL-2  pos (  0.0,  0.0)  battery  48%  Charging   parts 10
  TG-1  pos (  2.0, -1.0)  battery  48%  Working    parts -
  TG-2  pos (  0.0,  0.0)  battery  51%  Charging   parts -
  closest pair: FL-2 and TG-2, 0.0 m apart
[t=25.0s] transfer requests:
  moved parts from FL-2 to FL-1: FL-1 now carries 20
  refused: The entity with ID 3v0 was requested mutably more than once
  refused: The query does not match entity 5v0
[t=25.5s] TG-2: Charging -> Working (battery 90%)
[t=26.0s] FL-2: Charging -> Working (battery 91%)
[t=36.0s] near miss: TG-1 and FL-2 at 1.0 m, both reverse
[t=39.0s] FL-1: Working -> Returning (battery 30%)
--- fleet report at t=40.0s
  FL-1  pos ( -1.8,  1.3)  battery  26%  Returning  parts 20
  FL-2  pos (  5.5,  1.6)  battery  73%  Working    parts 0
  TG-1  pos ( 10.8,  1.2)  battery  34%  Working    parts -
  TG-2  pos ( 10.8, -5.0)  battery  78%  Working    parts -
  closest pair: FL-2 and TG-1, 5.3 m apart
[t=47.0s] TG-1: Working -> Returning (battery 30%)
[t=50.5s] FL-1: Charging -> Working (battery 94%)
[t=58.5s] TG-1: Charging -> Working (battery 92%)
[t=59.5s] near miss: FL-1 and FL-2 at 0.8 m, both reverse
--- fleet report at t=60.0s
  FL-1  pos ( -9.6, -3.2)  battery  79%  Working    parts 20
  FL-2  pos (-12.5, -3.8)  battery  48%  Working    parts 0
  TG-1  pos ( -1.6, -0.4)  battery  90%  Working    parts -
  TG-2  pos ( -7.2,  5.0)  battery  62%  Working    parts -
  closest pair: FL-1 and FL-2, 3.0 m apart
```

Follow one vehicle through it. TG-2 starts with 40% and drops below the 30% threshold
first, at t = 13 s; it returns, docks (silently: `dock_and_charge` does not print),
charges at 8% per second and is back at work at t = 25.5 s. FL-2 starts with more
charge but drains 50% faster because it is a forklift, so it follows shortly after.
In the first report both are parked on the dock at the origin, which is why the
"closest pair" is 0.0 m apart. The near-miss lines come from `avoid_near_misses`, the
transfer lines from the one-shot system called at t = 25 s, and the later reports
show the parts that moved from FL-2 to FL-1.

Everything in this program is deterministic: no randomness, a fixed time step, and a
fixed system order thanks to `.chain()`. Run it twice and you get the same output,
which is a property worth protecting in any simulation. (Chapter 11 discusses
determinism, including seeded randomness.)

## Common pitfalls

- **`iter()` where you meant `iter_mut()`.** `iter()` always yields read-only items.
  If the compiler complains that it cannot assign through a `&` reference, switch to
  `iter_mut()` or `&mut query`, and declare the parameter `mut`.
- **Conflicting parameters.** The B0001/B0002 panics happen when the system is first
  initialized, not when the conflicting data appears. Fix them with `Without`,
  `ParamSet` or a merged query.
- **A `Single` that never runs.** If a system with a `Single` parameter seems to do
  nothing, check that exactly one entity matches. Use `query.single()?` when absence
  is a bug.
- **Relying on unspecified order.** Systems in a schedule without ordering
  constraints may run in any order. If one depends on another's output, chain or
  order them.
- **`run_system_once` in a hot loop.** It rebuilds the system each time. Put
  per-tick systems in a `Schedule`.
- **Quadratic pair loops.** `iter_combinations` is $O(n^2)$. Fine for dozens of
  entities, not for tens of thousands.
- **Storing a `Query`.** Parameters only live for one call. Store `Entity` values and
  look them up again.

## Summary

- A **system** is a function whose parameters all implement `SystemParam`. Bevy
  initializes each parameter once (state and declared access) and fetches it on
  every run.
- **`run_system_once`** runs a system immediately and returns its output; a
  **`Schedule`** holds systems for repeated runs, `schedule.run(&mut world)` executes
  them, and `.chain()` fixes their order.
- **`Query<D, F>`** fetches data `D` from all entities matching `D` and filter `F`.
  Data: `&T`, `&mut T`, `Option<&T>`, `Has<T>`, `Entity`, tuples. Filters: `With`,
  `Without`, `Or`, tuples, plus `Added`/`Changed`.
- **`get`/`get_mut`** reach one entity; **`get_many`/`get_many_mut`** several at once
  with an aliasing check; **`single()`** returns a `Result`; the **`Single`** parameter
  skips the system unless exactly one entity matches.
- **`iter_combinations`** visits all unordered pairs (or K-tuples); the mutable
  version is a lending iterator driven by `fetch_next`.
- **The aliasing rule:** parameters of one system must not be able to reach the same
  component mutably and another way at once. Bevy checks this from the types and
  panics at initialization; `Without` filters, `ParamSet` or a merged query fix it.
- Systems may return **`Result`**; errors from scheduled systems go to an error
  handler that panics by default (Chapter 14).

## Exercises

1. **Fleet statistics.** Write a one-shot system that returns the average battery
   level of the forklifts as an `f32`, and print it before and after the simulation.
   *Hint:* `Query<&Battery, With<Forklift>>`, and `run_system_once` returns the
   value.
2. **Speed limit near the dock.** Add a system that halves the velocity of any
   working vehicle within 3 m of the dock. Where in the chain must it go?
   *Hint:* it must run after `steer` and before `integrate_motion`, and it reads the
   dock's position like `dock_and_charge` does.
3. **Provoke the panic.** Remove `Without<ChargingDock>` from `dock_and_charge` and
   run the example. Then fix it with a `ParamSet` instead of `Without`.
   *Hint:* read the dock position from `p0()` into a local variable first.
4. **Second dock.** After the one-shot systems have run, spawn a second charging
   dock. What happens to `steer` and to `dock_and_charge`, and why do they behave
   differently? (Why must the new dock be spawned *after* `rebase_to_dock`?)
   *Hint:* compare `single()?` with the `Single` parameter, and look at what
   `run_system_once` returns when a parameter fails validation.
5. **Closest neighbor per vehicle.** Extend the report to print, for each vehicle, the
   name of its nearest other vehicle.
   *Hint:* `iter_combinations` gives each pair once; update a small map for both
   members of the pair.
