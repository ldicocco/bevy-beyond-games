# Chapter 12 · Performance: Data-Oriented Design and Parallelism

The epidemic of Chapter 11 had ten thousand agents, and every simulated day took a fraction of a millisecond. Scale the population to ten million, or replace the agents with the particles of a fluid, the points of a lidar scan or the parcels of a logistics network, and the same code suddenly decides whether a step takes ten milliseconds or a second. At that scale the details you could ignore before start to dominate: how the data is laid out in memory, how many cores do the work, and how much bookkeeping the engine performs on your behalf.

Bevy's ECS is designed around these details. This chapter opens the hood: you will see how components are stored, why that storage suits modern CPUs, which operations are cheap and which are surprisingly expensive, and how to use every core of the machine. Every claim is backed by a measurement you can rerun, because performance work without measurement is guesswork.

**In this chapter you will learn:**

- How archetype tables store components as a struct of arrays, and why caches love it
- When to use table or sparse-set storage, and what "archetype churn" costs
- How to spawn in bulk with `spawn_batch`
- How `par_iter_mut` splits work across threads, what `BatchingStrategy` controls, and how to parallelize your own data with `ComputeTaskPool::scope`
- How contiguous iteration (new in 0.19) and summary ticks (new in 0.20) remove per-entity overhead
- How to measure: careful timing, custom diagnostics, tracing spans and `trace_chrome`
- What the dev and release profiles mean for the numbers you see

## Measuring before optimizing

Two examples accompany this chapter. `code/examples/examples/ch12_particles_benchmark/` runs a series of micro-benchmarks on a million particles; `code/examples/examples/ch12_spatial_hash.rs` compares neighbor-search algorithms. Both print tables of timings. Run them in release mode:

```sh
cargo run --release --example ch12_particles_benchmark
cargo run --release --example ch12_spatial_hash
```

The numbers in this chapter come from release builds on an Apple M4 Pro (10 performance cores, 4 efficiency cores, 128-byte cache lines); the last section compares them with the dev profile. Your numbers will differ, sometimes by a factor of several; what should carry over are the *ratios* and the reasons behind them.

Measuring short operations reliably takes a little care. The benchmark harness does three things:

```rust
/// Measures one call of `f`. Whatever `f` returns is dropped *after* the
/// clock stops, so freeing memory is not part of the measurement.
pub fn time<T>(f: impl FnOnce() -> T) -> Duration {
    let start = Instant::now();
    let output = f();
    let elapsed = start.elapsed();
    drop(output);
    elapsed
}

/// Takes one warm-up sample (caches, lazily initialized query state, page
/// faults), then returns the median of `SAMPLES` samples in milliseconds.
/// The median ignores the occasional outlier caused by the OS.
pub fn median_ms(mut sample: impl FnMut() -> Duration) -> f64 {
    sample();
    let mut ms: Vec<f64> = (0..SAMPLES)
        .map(|_| sample().as_secs_f64() * 1000.0)
        .collect();
    ms.sort_by(f64::total_cmp);
    ms[SAMPLES / 2]
}

/// Convenience: register `system` in `world` and time one run of it.
pub fn median_system_ms<M>(
    world: &mut World,
    system: impl IntoSystem<(), (), M> + 'static,
) -> f64 {
    let id = world.register_system(system);
    median_ms(|| time(|| world.run_system(id).expect("benchmark system runs")))
}

pub fn row(label: &str, ms: f64) {
    println!("  {label:<46} {ms:>8.3} ms");
}
```

- **A warm-up run is discarded.** The first run of a system pays one-time costs: the query state is initialized lazily, memory pages are touched for the first time, caches and branch predictors are cold.
- **The median of many runs is reported.** The operating system occasionally interrupts a run, which produces outliers that inflate a mean; the median ignores them.
- **Freeing memory is not part of the measurement.** `time` drops whatever the closure returns *after* reading the clock, so a benchmark that builds a `World` measures building it, not destroying it.

The systems under test are ordinary systems registered with `World::register_system` and run with `World::run_system`, the one-shot systems of Chapter 6. That adds a microsecond or so per run, negligible for the workloads here.

> [!IMPORTANT]
> The course's `code/Cargo.toml` compiles your own code with `opt-level = 1` and all dependencies, Bevy included, with `opt-level = 3`. That keeps rebuilds quick, but it does **not** make your hot loops fully optimized: Bevy's query iteration is generic over *your* component types, so it is instantiated and compiled inside *your* crate, at your crate's optimization level. Always benchmark with `--release`; the section "Dev versus release" at the end shows how large the difference is.

## How a table stores your components

Chapter 2 showed how Bevy stores components: every distinct combination of component types is an archetype, each archetype keeps its table-stored components in a `Table`, and a table holds one *column* per component type, a contiguous array of `Position` values, another of `Velocity` values, all indexed by the same row number. Next to each column sit arrays with the change ticks of every value (Chapter 5). This is the *struct of arrays* (SoA) layout, the opposite of the *array of structs* (AoS) that object-oriented code produces naturally (`Vec<Particle>`, where each `Particle` holds all its fields together). Chapter 2 promised that this layout makes queries fast; this section measures how much, and explains why.

![An array of structs interleaves every field of every particle; an archetype table keeps one contiguous array per component, so an update that needs two components never loads the others.](../images/ch12-soa-layout.svg)

Why does it matter? A CPU never reads a single value from memory: it reads a whole *cache line* (64 bytes on most x86 processors, 128 bytes on Apple silicon) and keeps it in a small, fast cache, hoping that neighboring bytes will be needed soon. When a loop walks through an array in order, the hardware prefetcher sees the pattern and fetches lines ahead of time, and every byte of every line is used. When the loop needs only two fields of a 152-byte struct, most of every line it loads is wasted, and the memory bus, not the arithmetic, becomes the limit.

The first benchmark makes this concrete. It moves a million particles (`position += velocity * dt`), once with the data in a `Vec` of structs and once in ECS tables, with and without a 128-byte `Payload` that the update never reads:

```rust
/// Extra per-particle data that the update below never reads: think of a
/// label, a material, a history buffer, ... (128 bytes).
#[derive(Component, Clone, Copy)]
pub struct Payload {
    _data: [f32; 32],
}

/// The object-oriented layout: one struct per particle, all fields together.
#[derive(Clone, Copy)]
struct FatParticle {
    position: Vec3,
    velocity: Vec3,
    _payload: [f32; 32],
}

#[derive(Clone, Copy)]
struct LeanParticle {
    position: Vec3,
    velocity: Vec3,
}
```

```rust
/// Only reads `Velocity` and writes `Position`: the `Payload` column of the
/// same table is never touched, so it never enters the cache.
fn move_particles(mut particles: Query<(&mut Position, &Velocity)>) {
    for (mut position, velocity) in &mut particles {
        position.0 += velocity.0 * DT;
    }
}
```

```text
1000000 particles, release profile, compute pool: 12 threads, median of 21 runs

1. Memory layout: position += velocity * dt (no other field is read)
                                                  no payload   128-byte payload
  Vec<struct> (array of structs)                    0.549 ms           1.834 ms
  ECS table (struct of arrays)                      0.711 ms           0.704 ms
```

Read the table by columns. The array of structs gets more than three times slower when each particle carries 128 bytes it never reads: the loop now drags 152 bytes per particle through the caches instead of 24, and the memory system, not the arithmetic, sets the pace. The ECS table does not care: 0.71 ms with or without the payload, because the `Payload` column is never touched. The lean ECS version is somewhat slower than the lean vector (0.71 against 0.55 ms) because every `Mut<Position>` that is written also records a change tick (Chapter 5); the section on contiguous iteration below shows how to shrink that bookkeeping.

This is the core promise of data-oriented design, and the reason the ECS encourages small, focused components. A system pays only for the columns it queries. Adding a component to an entity does not slow down systems that do not use it. "Fat" objects with dozens of fields, the natural result of object-oriented modeling, are exactly what the ECS takes apart.

Three practical rules follow:

- **Split components by access pattern, not by concept.** If one system updates positions every frame and another reads the configuration once a minute, they should be separate components even if both "belong to" the same machine.
- **Keep hot components small and `Copy`.** A `Vec` or `String` inside a component is a pointer to somewhere else in memory; iterating over it means jumping around. Fixed-size data stays in the column.
- **Iterate; don't look up.** `query.get(entity)` finds the entity's table and row through an indirection and then jumps to that row. In a loop over thousands of entities in arbitrary order, every lookup can be a cache miss. The neighbor-search example at the end of this chapter measures this.

## Storage: tables, sparse sets and archetype churn

Iteration over tables is fast because the data does not move. Changing an entity's *set* of components is the opposite. As Chapter 2 showed, inserting or removing a table-stored component moves the entity's row to the table of its new archetype: every column value is copied, the hole in the old table is filled by a swap-remove, and the location records of both entities are updated. The cost is proportional to the size of the entity's table components, and it is paid on every insert and every remove. A sparse-set component (`#[component(storage = "SparseSet")]`) avoids the move: it lives in its own storage, archetypes that differ only in sparse-set components share a table, and the row stays where it is. The entity still changes archetype, which costs some bookkeeping, and iteration over a sparse-set component is slower than streaming down a column; a query that includes one also cannot use the contiguous iteration described later in this chapter.

When entities change archetype every frame, the pattern is called *archetype churn*. How expensive is it? The benchmark flags a different tenth of its million entities every frame, in three ways:

```rust
/// Which particles to flag: every tenth one, a different tenth each frame.
#[derive(Component)]
struct Id(u32);

/// Option A: the flag is *data* inside a component that is always present.
#[derive(Component, PartialEq)]
enum Phase {
    Moving,
    Resting,
}

/// Option B: the flag is the *presence* of a marker in table storage.
#[derive(Component, Default)]
struct RestingTable;

/// Option C: the same marker, stored in a sparse set.
#[derive(Component, Default)]
#[component(storage = "SparseSet")]
struct RestingSparse;
```

```rust
fn selected(id: &Id, frame: u32) -> bool {
    id.0 % 10 == frame % 10
}

fn toggle_enum(mut frame: Local<u32>, mut particles: Query<(&Id, &mut Phase)>) {
    *frame += 1;
    for (id, mut phase) in &mut particles {
        if selected(id, *frame) {
            *phase = if *phase == Phase::Moving {
                Phase::Resting
            } else {
                Phase::Moving
            };
        }
    }
}

/// Generic over the marker type, so one system serves both storages.
fn toggle_marker<M: Component + Default>(
    mut frame: Local<u32>,
    mut commands: Commands,
    particles: Query<(Entity, &Id, Has<M>)>,
) {
    *frame += 1;
    for (entity, id, resting) in &particles {
        if selected(id, *frame) {
            if resting {
                commands.entity(entity).remove::<M>();
            } else {
                commands.entity(entity).insert(M::default());
            }
        }
    }
}
```

```text
2. Structural changes (1000000 entities)
  spawn, one entity at a time                      33.535 ms
  spawn_batch                                      26.612 ms
  flag 10% per frame: enum field                    0.600 ms
    (particles in 1 archetype(s), 1 table(s))
  flag 10% per frame: table marker                 18.736 ms
    (particles in 2 archetype(s), 2 table(s))
  flag 10% per frame: sparse-set marker             8.526 ms
    (particles in 2 archetype(s), 1 table(s))
```

Flipping an enum field in a hundred thousand components costs 0.6 ms: it is one pass over two columns. Inserting and removing a table-stored marker on the same entities costs 18.7 ms, about thirty times more. Every insertion and removal moves a row between two tables (the line under the result confirms that the particles now live in two tables), and every one of them is a command that has to be queued and applied. The sparse-set marker costs less than half as much, 8.5 ms: the rows stay in their single table, but each entity still changes archetype and each change still goes through a command.

The guidance that follows from these numbers:

- **State that changes often belongs in data**: an enum or a flag inside a component that is always present. This is what Chapter 11 did with `HealthState`.
- **Markers are for state that changes rarely** and that you want to filter on cheaply: `With<Selected>` skips whole tables without looking at a single row.
- **When a marker must change often, make it a sparse set.** You keep the convenience of `With`/`Without` and `Added`/`RemovedComponents` at a fraction of the cost.
- **Count your archetypes.** `world.archetypes().len()` and `world.storages().tables.len()` tell you how fragmented the World is (both include Bevy's own entities, such as resources); the benchmark's `print_storage` function counts only the archetypes and tables that contain particles. Every combination of optional components multiplies the number of tables; many small tables iterate more slowly than a few large ones.

## Spawning in bulk

Spawning has a similar structure: a spawn allocates an entity id, finds (or creates) the archetype for the bundle, and appends a row. `spawn_batch` does this for a whole iterator of identical bundles: the archetype is looked up once, and when the iterator reports its length (as `(0..n).map(...)` does), all entity ids are allocated in one go and table space for all rows is reserved up front instead of growing the columns step by step. The particle benchmark creates a million particles both ways:

```rust
let one_by_one = median_ms(|| {
    let mut world = World::new();
    time(|| {
        for i in 0..PARTICLES {
            world.spawn(particle(i));
        }
        world // returned, so it is dropped after the clock stopped
    })
});
let batched = median_ms(|| {
    let mut world = World::new();
    time(|| {
        world.spawn_batch((0..PARTICLES).map(particle));
        world
    })
});
```

The first two rows of the "Structural changes" output above show the result: 26.6 ms instead of 33.5 ms for a million entities. That is a modest 20 % gain, because most of the work of spawning is writing the component values, which both versions have to do; what `spawn_batch` saves is the per-entity overhead around it. `Commands::spawn_batch`, which Chapter 11 used in `Startup`, queues the same operation for the next sync point. Use it whenever you create many entities of the same shape: loading a dataset, initializing a population, importing a mesh as points.

## Using all cores

Chapter 6 showed the first level of parallelism Bevy gives you for free: systems whose data access does not conflict run at the same time. That helps when you have many systems of similar cost. Simulations often have the opposite profile: one or two heavy systems that touch every entity. For those you need the second level, splitting a single system's loop across threads.

### `par_iter_mut` and batching

```rust
fn parallel(mut particles: Query<(&mut Position, &mut Velocity)>) {
    particles
        .par_iter_mut()
        .for_each(|(mut position, mut velocity)| {
            step(&mut position.0, &mut velocity.0)
        });
}

fn parallel_small_batches(mut particles: Query<(&mut Position, &mut Velocity)>) {
    particles
        .par_iter_mut()
        // Many small batches: better load balancing, more scheduling overhead.
        .batching_strategy(BatchingStrategy::fixed(1024))
        .for_each(|(mut position, mut velocity)| {
            step(&mut position.0, &mut velocity.0)
        });
}
```

`par_iter_mut` returns a parallel iterator whose `for_each` closure is called for every entity, from several threads at once. Under the hood, Bevy cuts each large matched table into *batches* of consecutive rows (small tables are grouped together into one batch) and spawns one task per batch on the `ComputeTaskPool`; the calling thread joins in and runs tasks too until all batches are done. The closure must be `Fn + Send + Sync + Clone`, which is how the compiler makes sure it does not mutate shared state: each call gets exclusive access to one entity's components, and anything else it touches must be read-only or thread-safe.

The batch size is controlled by a `BatchingStrategy`. By default it divides the largest matched table into one batch per thread. That minimizes scheduling overhead, but it assumes every entity costs the same and every thread is equally fast. Neither holds in general: a batch of particles that bounce takes longer than one where nothing happens, and on a processor with performance and efficiency cores (like the M4 Pro), a batch that lands on an efficiency core finishes last while the others wait. `BatchingStrategy::fixed(n)` sets the size directly; `BatchingStrategy::new().min_batch_size(n).batches_per_thread(k)` sets limits and lets Bevy compute it. More, smaller batches balance load better; fewer, larger batches waste less time on scheduling. Measure.

When the parallel closure needs to produce output (a list of events, a histogram, a sum), it cannot push into a shared `Vec`. Use `for_each_init` together with `bevy::utils::Parallel<T>`, which gives each thread its own local accumulator that you combine after the loop:

```rust
use bevy::utils::Parallel;

fn count_fast(particles: Query<&Velocity>) {
    let mut per_thread: Parallel<usize> = Parallel::default();
    particles.par_iter().for_each_init(
        || per_thread.borrow_local_mut(),
        |count, velocity| {
            if velocity.0.length() > 10.0 {
                **count += 1;
            }
        },
    );
    let total: usize = per_thread.iter_mut().map(|c| *c).sum();
    println!("{total} fast particles");
}
```

Remember Chapter 11: if the result must be reproducible, combine per-thread results with an order-independent operation (integer sums, min, max), or sort them before combining.

### How many threads?

`par_iter_mut` and the multithreaded executor run on the `ComputeTaskPool`, one of three global pools created by `TaskPoolPlugin` (Chapter 11 explained why they are process-wide). Its size is not "all cores": by default up to a quarter of the cores (at most four threads) go to the I/O pool, the same to the async compute pool, and the compute pool gets the rest. On a 14-core machine that leaves six compute threads. A headless number cruncher does no I/O and no async work worth reserving cores for, so the benchmark configures the pools before anything else:

```rust
/// A headless number cruncher does almost no I/O and no async work, so give
/// the compute pool (used by the scheduler and `par_iter`) all but two
/// threads. By default it only gets what is left after the I/O and async
/// compute pools took up to a quarter of the cores each.
fn init_task_pools() {
    let one_thread = || TaskPoolThreadAssignmentPolicy {
        min_threads: 1,
        max_threads: 1,
        percent: 0.0,
        on_thread_spawn: None,
        on_thread_destroy: None,
    };
    TaskPoolOptions {
        io: one_thread(),
        async_compute: one_thread(),
        ..default()
    }
    .create_default_pools();
}
```

In an `App`, the same options go into the plugin group: `MinimalPlugins.set(TaskPoolPlugin { task_pool_options: ... })`, or `DefaultPlugins.set(...)`.

### Parallelizing your own data: `ComputeTaskPool::scope`

Not all hot data lives in components. A solver may keep its state in plain vectors, a grid in a resource, a matrix in a buffer. For those, use the task pool directly:

```rust
/// The same data in two plain vectors: our "no ECS at all" baseline.
struct PlainVectors {
    positions: Vec<Vec3>,
    velocities: Vec<Vec3>,
}

fn scope_on_vectors(data: &mut PlainVectors) {
    let pool = ComputeTaskPool::get();
    let chunk = data.positions.len().div_ceil(pool.thread_num());
    // `scope` lets tasks borrow local data: it only returns once every task
    // spawned inside has finished, so the borrows cannot outlive `data`.
    pool.scope(|scope| {
        let chunks = data
            .positions
            .chunks_mut(chunk)
            .zip(data.velocities.chunks_mut(chunk));
        for (positions, velocities) in chunks {
            scope.spawn(async move {
                for (p, v) in positions.iter_mut().zip(velocities) {
                    step(p, v);
                }
            });
        }
    });
}
```

`scope` is Bevy's equivalent of `std::thread::scope` (or `rayon::scope`): tasks spawned inside it may borrow local data, because `scope` does not return until every one of them has finished. Here each task gets a disjoint pair of mutable chunks, so the borrow checker can verify that no two tasks touch the same particle. The tasks run on the compute pool's threads, and `scope` returns the tasks' results as a `Vec` in spawn order. `bevy::tasks` also offers `ParallelSlice` and `ParallelSliceMut` (`par_chunk_map`, `par_splat_map_mut`) as ready-made versions of this pattern.

## Contiguous iteration

Look at what a normal `for (mut p, mut v) in &mut query` does for each entity: it fetches the two components through `Mut<T>` smart pointers, and every mutable dereference writes the current tick into the component's change-tick array (Chapter 5). The loop body is tiny, so this per-entity bookkeeping is a large fraction of the work, and it makes it hard for the compiler to turn the loop into SIMD instructions.

*Contiguous iteration* hands you whole columns instead:

```rust
fn contiguous(mut particles: Query<(&mut Position, &mut Velocity)>) {
    // One item per table (or part of a table): whole columns as slices.
    // `expect`: the query is dense, because both components use table storage.
    for (mut positions, mut velocities) in
        particles.contiguous_iter_mut().expect("dense query")
    {
        // `iter_mut()` goes through `DerefMut`, which marks the whole chunk
        // as changed once, instead of once per entity.
        for (p, v) in positions.iter_mut().zip(velocities.iter_mut()) {
            step(&mut p.0, &mut v.0);
        }
    }
}

fn contiguous_no_ticks(mut particles: Query<(&mut Position, &mut Velocity)>) {
    for (mut positions, mut velocities) in
        particles.contiguous_iter_mut().expect("dense query")
    {
        // Plain `&mut [T]` slices: no change ticks are written at all.
        let positions = positions.bypass_change_detection();
        let velocities = velocities.bypass_change_detection();
        for (p, v) in positions.iter_mut().zip(velocities) {
            step(&mut p.0, &mut v.0);
        }
    }
}

fn contiguous_parallel(mut particles: Query<(&mut Position, &mut Velocity)>) {
    particles
        .contiguous_par_iter_mut()
        .expect("dense query")
        .for_each(|(mut positions, mut velocities)| {
            for (p, v) in positions.iter_mut().zip(velocities.iter_mut()) {
                step(&mut p.0, &mut v.0);
            }
        });
}
```

`contiguous_iter_mut` yields one item per table (or per part of a table): for `&mut T` a `ContiguousMut<T>`, which dereferences to `&mut [T]`; for `&T` a plain `&[T]`; for `Entity` a `&[Entity]`. All slices in one item have the same length and are aligned row by row. Change detection still works, at a coarser grain: a mutable dereference of a `ContiguousMut` marks *all* rows of that chunk as changed, in one tight loop, so dereference it once per chunk (as `iter_mut()` above does) rather than once per element. If no other system cares about changes to these components, `bypass_change_detection()` returns the raw slice and skips the ticks entirely. `contiguous_par_iter_mut` combines the two ideas: chunks of tables, processed on several threads.

> [!NOTE]
> **New in 0.19:** `contiguous_iter`, `contiguous_iter_mut` and their parallel versions, together with the `ContiguousMut` and `ContiguousRef` types (both in the prelude). Older code that wanted slices had to keep its own copies of the data outside the ECS.

There is one requirement: the query must be *dense*. All components it fetches must use table storage, and its filters must be decided per archetype (`With`, `Without`, `Or` of those), not per entity (`Added`, `Changed`). Otherwise there is no single column to hand out, and the method returns `Err(QueryNotDenseError)`. The requirement is mostly checked at run time; the trait bounds (`ContiguousQueryData`, `ArchetypeFilter`) catch per-entity filters at compile time.

Here are all the strategies side by side, together with two baselines that bypass the ECS entirely: a plain `for` loop over two `Vec<Vec3>`, and the same vectors processed with `ComputeTaskPool::scope`:

```text
3. Iterating: velocity and position update
  plain Vecs, for loop (baseline)                   0.734 ms
  Query::iter_mut                                   1.075 ms
  Query::contiguous_iter_mut                        0.815 ms
  contiguous_iter_mut + bypass_change_detection     0.756 ms
  Query::par_iter_mut (default batching)            0.219 ms
  par_iter_mut, BatchingStrategy::fixed(1024)       1.098 ms
  Query::contiguous_par_iter_mut                    0.182 ms
  plain Vecs, ComputeTaskPool::scope                0.160 ms
```

Several lessons are packed into this table:

- **Plain vectors set the bar**: 0.73 ms for a million particles on one core. `Query::iter_mut` is about 1.5 times slower, the cost of the per-entity `Mut` wrappers and change ticks. `contiguous_iter_mut` removes most of that (0.82 ms), and with `bypass_change_detection` the ECS comes within 3 % of the plain loop. The ECS's per-entity overhead is real, but small, and avoidable where it matters.
- **Parallelism pays for big loops**: `par_iter_mut` brings the update down to 0.22 ms, five times faster than the serial query. It does not scale with the 13 threads involved: this kernel is mostly memory traffic, which all cores share, and four of the cores are slower efficiency cores.
- **Batch size matters**: forcing batches of 1,024 particles creates almost a thousand tasks per run, and the scheduling overhead makes the parallel loop *slower* than the serial one. The default, one batch per thread, is right for uniform work like this; smaller batches only help when the cost per entity varies a lot.
- **Both together**: `contiguous_par_iter_mut` (0.18 ms) comes close to the hand-written `ComputeTaskPool::scope` over plain vectors (0.16 ms), the best result for this kernel on this machine.

## Summary ticks: skipping unchanged tables

Change detection answers "which entities changed since this system last ran?". `Changed<T>` answers it by comparing one tick per entity, which is cheap per entity but still touches every row of every matched table. When a million sensors sit idle and a thousand are active, that is a lot of rows checked for nothing.

A component can opt into a *summary tick*: one extra tick per table column that records the last time any value in the column changed.

> [!NOTE]
> **New in 0.20:** `#[component(summary_tick)]` and `ContiguousComponentTicksRef::summary_tick_is_changed`. The same release stores this tick per column for every component that asks for it; nothing changes for components that do not.

```rust
/// A sensor reading with a per-table "something changed" tick (new in 0.20).
#[derive(Component)]
#[component(summary_tick)]
struct Temperature(f32);

/// The same data without a summary tick, to measure the cost of keeping one.
#[derive(Component)]
struct PlainTemperature(f32);

/// Most sensors are idle...
#[derive(Component)]
struct Idle;

/// ...and a few are being heated, so their readings change every frame.
#[derive(Component)]
struct Heated;
```

Summary ticks are used through contiguous iteration over `Ref<T>`. Each chunk is a `ContiguousRef<T>`; `ContiguousRef::split` separates the values from their ticks, and the ticks offer `summary_tick_is_changed()`:

```rust
/// Checks the change tick of every single entity.
fn report_with_filter(
    changed: Query<&Temperature, Changed<Temperature>>,
    mut found: ResMut<Found>,
) {
    found.0 = changed.iter().count();
}

/// Looks at one summary tick per table chunk and only scans chunks in which
/// something changed since this system last ran.
fn report_with_summary_tick(
    sensors: Query<Ref<Temperature>>,
    mut found: ResMut<Found>,
) {
    found.0 = 0;
    for chunk in sensors.contiguous_iter().expect("dense query") {
        let (values, ticks) = ContiguousRef::split(chunk);
        if ticks.summary_tick_is_changed() == Some(false) {
            continue; // nothing in this whole chunk changed: skip it
        }
        found.0 += values
            .iter()
            .zip(ticks.is_changed_iter())
            .filter(|(_, changed)| *changed)
            .count();
    }
}
```

`summary_tick_is_changed()` returns `Some(false)` if nothing in the chunk's table column changed since the system last ran, `Some(true)` if something may have, and `None` if the component has no summary tick. In the benchmark, the idle sensors and the heated ones live in different tables (they have different marker components), so the report can skip the table of idle sensors with a single comparison:

```text
4. Change detection: find the 10000 changed sensors among 1000000
  Changed<Temperature> filter (10000 found)         0.258 ms
  contiguous_iter + summary tick (10000 found)      0.001 ms
  write all, no summary tick                        0.495 ms
  write all, with summary tick                      1.449 ms
  write all, with summary tick, contiguous          0.090 ms
```

Finding the 10,000 changed readings with `Changed<Temperature>` takes 0.26 ms, because it compares a million ticks. The summary-tick version skips the table of 990,000 idle sensors with a single comparison and scans only the table of heated ones: 0.001 ms, more than two orders of magnitude faster. Both find exactly 10,000 changes.

The last three rows show the price, and how to avoid it. When every entity is written through `Mut<Temperature>`, each write must also check the column's summary tick, and the write-everything loop became three times slower than the same loop on a component without one (1.45 ms against 0.50 ms). Written through contiguous iteration, the summary tick is updated once per chunk, and the loop takes 0.09 ms (much of that gain is simply contiguous iteration being faster). Summary ticks are a tool for a specific pattern: components that are written in bulk, or rarely, and read by systems that want to skip whatever did not change. That pattern is common in visualization, where an exporter or a renderer only wants to process what changed while large parts of a scene stay static.

Two caveats from the documentation are worth repeating. Summary ticks are only allowed on table components (the derive rejects `#[component(summary_tick, storage = "SparseSet")]`), and they are only reliable for *dense* queries, which is why the API lives on contiguous iteration. A plain `Changed<T>` filter does not consult them.

## Measuring inside a running app

Micro-benchmarks answer "which version is faster?". In a running application you want a different answer: "how long does each frame spend where, right now?". Bevy has two tools for that.

### Diagnostics

The `bevy::diagnostic` module keeps named time series of measurements in a resource, `DiagnosticsStore`. Bevy ships plugins that record frame time and frame rate (`FrameTimeDiagnosticsPlugin`), entity counts (`EntityCountDiagnosticsPlugin`) and, with the `sysinfo_plugin` feature, CPU and memory usage (`SystemInformationDiagnosticsPlugin`). Your own measurements use the same machinery. A diagnostic is identified by a `DiagnosticPath`:

```rust
/// Diagnostics are identified by a path; `/` separates name components.
const STEP_TIME: DiagnosticPath = DiagnosticPath::const_new("particles/step_time");
```

A system records measurements through the `Diagnostics` system parameter:

```rust
fn integrate(
    mut particles: Query<(&mut Position, &mut Velocity)>,
    mut diagnostics: Diagnostics,
) {
    // With the `trace` feature this span shows up in a profiler; without it,
    // it compiles to (almost) nothing.
    let _span = info_span!("integrate_particles").entered();
    let start = Instant::now();
    particles
        .par_iter_mut()
        .for_each(|(mut position, mut velocity)| {
            step(&mut position.0, &mut velocity.0)
        });
    // The closure only runs if the diagnostic is enabled. The measurement
    // is queued and lands in the `DiagnosticsStore` at the next sync point.
    diagnostics.add_measurement(&STEP_TIME, || start.elapsed().as_secs_f64() * 1000.0);
}
```

`add_measurement` takes a closure so that an expensive measurement is only computed when the diagnostic is enabled (the `is_enabled` field of `Diagnostic`). Measurements are *buffered*, like commands: they land in the `DiagnosticsStore` at the next sync point, and only the last measurement per path and system run is kept. The diagnostic itself must be registered on the app, which also creates the store if needed:

```rust
let mut app = App::new();
app.add_plugins((
    MinimalPlugins,
    FrameTimeDiagnosticsPlugin::new(60),
    EntityCountDiagnosticsPlugin::new(60),
))
.register_diagnostic(
    Diagnostic::new(STEP_TIME)
        .with_suffix(" ms")
        .with_max_history_length(60),
)
.add_systems(Startup, spawn_particles)
.add_systems(Update, integrate);

app.finish();
app.cleanup();
for _ in 0..120 {
    app.update();
}

let store = app.world().resource::<DiagnosticsStore>();
for (path, decimals) in [
    (&STEP_TIME, 3),
    (&FrameTimeDiagnosticsPlugin::FRAME_TIME, 3),
    (&EntityCountDiagnosticsPlugin::ENTITY_COUNT, 0),
] {
    let diagnostic = store.get(path).expect("diagnostic is registered");
    let unit = diagnostic.suffix.trim();
    println!(
        "  {:<22} average {:>9.*} {unit:<2}  latest {:>9.*} {unit:<2}  \
         ({} samples)",
        path.as_str(),
        decimals,
        diagnostic.average().unwrap_or(f64::NAN),
        decimals,
        diagnostic.value().unwrap_or(f64::NAN),
        diagnostic.history_len()
    );
}
```

Each `Diagnostic` keeps a bounded history (`with_max_history_length`) and offers the latest `value()`, a simple moving `average()` over the history, and an exponentially `smoothed()` value. In a long-running app, add `LogDiagnosticsPlugin::default()` to log all diagnostics once per second (it needs `LogPlugin`), or show them on screen with the `DiagnosticsOverlay` of Chapter 14. The benchmark reads the store directly after 120 frames:

```text
5. Diagnostics after 120 frames of an App (last 60 frames kept)
  particles/step_time    average     0.236 ms  latest     0.225 ms  (60 samples)
  frame_time             average     0.453 ms  latest     0.442 ms  (60 samples)
  entity_count           average   1000014     latest   1000014     (60 samples)
```

The particle step averaged 0.24 ms, close to the micro-benchmark, while a whole frame took 0.45 ms: the difference is the fixed cost of a frame in a minimal app (running the schedules, updating `Time`, collecting the diagnostics themselves). That is the kind of number a diagnostic is for: it tells you where the budget goes while the application runs. The entity count is 1,000,014, not 1,000,000. The 14 extra entities are the app's resources, which since 0.19 are stored on entities of their own (Chapter 5).

### Tracing spans and `trace_chrome`

Diagnostics tell you *how much*; a profiler tells you *where*. Bevy is instrumented with `tracing` spans: with the `trace` cargo feature, every system run, every schedule and many engine internals open a span. You can add your own, as `integrate` does with `info_span!("integrate_particles").entered()`; the span lasts until the guard is dropped. Without the `trace` feature, Bevy's own spans are compiled out, and yours cost close to nothing.

To see the spans you need a backend. The simplest is `trace_chrome`:

```sh
cargo run --release --example ch12_particles_benchmark --features bevy/trace_chrome
```

When the app exits, it writes a `trace-<timestamp>.json` file in the working directory (or wherever the `TRACE_CHROME` environment variable points), which you open at <https://ui.perfetto.dev>. You get a timeline with one row per thread, showing exactly which system ran where and for how long, including the batches of a `par_iter_mut` on the compute pool's threads. For live profiling, `trace_tracy` streams the same spans to the Tracy profiler. Both backends hook into `LogPlugin`, so the app must include it (`DefaultPlugins` does; with `MinimalPlugins` add `LogPlugin` yourself). Enabling a tracing feature recompiles a large part of Bevy, so keep it out of your everyday build and turn it on when you investigate.

## Putting it together: neighbor search

Micro-optimizations multiply your speed by small factors. The biggest wins in simulation code usually come from somewhere else: doing less work. Neighbor search is the classic example. Particle methods, collision detection, flocking, the contact step of an epidemic model: all need, for every point, the other points within some radius $r$. The obvious algorithm compares every pair, $O(N^2)$. The standard fix is a *uniform grid* (often called a spatial hash): cut space into cells of size $r$, put every point in its cell, and compare each point only with the points in its own and the eight surrounding cells. With roughly constant density, that is $O(N)$.

`ch12_spatial_hash` implements several versions of the search, each one or two ordinary systems (build the index, then search it) run by a `Schedule` on a plain `World`, exactly as in Chapter 3. The all-pairs search, serial and parallel:

```rust
/// O(N^2): compare every point with every other point.
fn all_pairs(
    mut points: Query<(Entity, &Position, &mut Neighbors)>,
    others: Query<(Entity, &Position)>,
) {
    for (entity, position, mut neighbors) in &mut points {
        neighbors.0 = others
            .iter()
            .filter(|&(other, p)| {
                other != entity && position.0.distance_squared(p.0) <= RADIUS * RADIUS
            })
            .count() as u32;
    }
}

/// The same O(N^2) work, spread over all cores.
fn all_pairs_parallel(
    mut points: Query<(Entity, &Position, &mut Neighbors)>,
    others: Query<(Entity, &Position)>,
) {
    points
        .par_iter_mut()
        .for_each(|(entity, position, mut neighbors)| {
            neighbors.0 = others
                .iter()
                .filter(|&(other, p)| {
                    other != entity
                        && position.0.distance_squared(p.0) <= RADIUS * RADIUS
                })
                .count() as u32;
        });
}
```

The grid that everybody writes first: a `HashMap` from cell coordinates to the entities in the cell, followed by `Query::get` to fetch each candidate's position:

```rust
/// The first grid everybody writes: cell coordinates -> entities in the cell.
#[derive(Resource, Default)]
struct HashGrid(HashMap<IVec2, Vec<Entity>>);

fn cell_of(p: Vec2) -> IVec2 {
    (p / RADIUS).floor().as_ivec2()
}

fn build_hash_grid(mut grid: ResMut<HashGrid>, points: Query<(Entity, &Position)>) {
    grid.0.clear();
    for (entity, position) in &points {
        grid.0.entry(cell_of(position.0)).or_default().push(entity);
    }
}

fn search_hash_grid(
    grid: Res<HashGrid>,
    mut points: Query<(Entity, &Position, &mut Neighbors)>,
    positions: Query<&Position>,
) {
    for (entity, position, mut neighbors) in &mut points {
        let cell = cell_of(position.0);
        let mut count = 0;
        // With cells as large as the radius, all neighbors are in the 3 x 3
        // block of cells around the point's own cell.
        for dy in -1..=1 {
            for dx in -1..=1 {
                let Some(candidates) = grid.0.get(&(cell + IVec2::new(dx, dy))) else {
                    continue;
                };
                for &other in candidates {
                    // Random access: jump to wherever `other` lives in its table.
                    let p = positions.get(other).expect("every point has a position");
                    if other != entity
                        && position.0.distance_squared(p.0) <= RADIUS * RADIUS
                    {
                        count += 1;
                    }
                }
            }
        }
        neighbors.0 = count;
    }
}
```

And a data-oriented grid: all points sorted by cell into flat vectors, with an offset table telling where each cell's points begin, the same trick as a compressed sparse row matrix. Crucially, the positions are *copied* into the grid, so a search reads them sequentially instead of jumping into the ECS tables:

```rust
/// A flat grid: all points sorted by cell, plus the index of the first point
/// of every cell. The positions are *copied* into the grid, next to each
/// other, so a search reads contiguous memory instead of chasing entities.
#[derive(Resource)]
struct SortedGrid {
    columns: i32,
    rows: i32,
    /// `cell_start[c]..cell_start[c + 1]` are the points of cell `c`.
    cell_start: Vec<usize>,
    entities: Vec<Entity>,
    positions: Vec<Vec2>,
    /// Scratch buffer reused every frame: (cell index, entity, position).
    scratch: Vec<(usize, Entity, Vec2)>,
}

impl SortedGrid {
    fn new(side: f32) -> Self {
        let cells_per_side = (side / RADIUS).ceil() as i32;
        Self {
            columns: cells_per_side,
            rows: cells_per_side,
            cell_start: Vec::new(),
            entities: Vec::new(),
            positions: Vec::new(),
            scratch: Vec::new(),
        }
    }

    fn cell_index(&self, cell: IVec2) -> Option<usize> {
        let inside =
            cell.x >= 0 && cell.y >= 0 && cell.x < self.columns && cell.y < self.rows;
        inside.then(|| (cell.y * self.columns + cell.x) as usize)
    }

    /// Number of points within `RADIUS` of `p`, including `p` itself if it
    /// is one of the indexed points.
    fn count_within(&self, p: Vec2) -> u32 {
        let cell = cell_of(p);
        let mut count = 0;
        for dy in -1..=1 {
            for dx in -1..=1 {
                if let Some(c) = self.cell_index(cell + IVec2::new(dx, dy)) {
                    let candidates =
                        &self.positions[self.cell_start[c]..self.cell_start[c + 1]];
                    count += candidates
                        .iter()
                        .filter(|q| p.distance_squared(**q) <= RADIUS * RADIUS)
                        .count() as u32;
                }
            }
        }
        count
    }
}

fn build_sorted_grid(mut grid: ResMut<SortedGrid>, points: Query<(Entity, &Position)>) {
    let grid = &mut *grid; // borrow the fields separately below
    let mut scratch = std::mem::take(&mut grid.scratch);
    scratch.clear();
    for (entity, position) in &points {
        let cell = grid
            .cell_index(cell_of(position.0))
            .expect("points are inside the domain");
        scratch.push((cell, entity, position.0));
    }
    scratch.sort_unstable_by_key(|&(cell, _, _)| cell);

    grid.entities.clear();
    grid.positions.clear();
    grid.cell_start.clear();
    for &(cell, entity, position) in &scratch {
        // Every cell up to and including this one starts at or before here.
        while grid.cell_start.len() <= cell {
            grid.cell_start.push(grid.entities.len());
        }
        grid.entities.push(entity);
        grid.positions.push(position);
    }
    let cells = (grid.columns * grid.rows) as usize;
    while grid.cell_start.len() <= cells {
        grid.cell_start.push(grid.entities.len());
    }
    grid.scratch = scratch;
}

fn search_sorted_grid(
    grid: Res<SortedGrid>,
    mut points: Query<(&Position, &mut Neighbors)>,
) {
    for (position, mut neighbors) in &mut points {
        // The point finds itself at distance 0: subtract it.
        neighbors.0 = grid.count_within(position.0) - 1;
    }
}

fn search_sorted_grid_parallel(
    grid: Res<SortedGrid>,
    mut points: Query<(&Position, &mut Neighbors)>,
) {
    // The grid is only read, so every thread can share it.
    points.par_iter_mut().for_each(|(position, mut neighbors)| {
        neighbors.0 = grid.count_within(position.0) - 1;
    });
}
```

Both grids live in resources and are rebuilt from scratch every time the schedule runs, because in a simulation the points move. The timings include the rebuild. The program also runs a variant that uses the sorted grid's entity list with `Query::get`, to separate the cost of hashing from the cost of random access:

```text
Neighbor search within radius 1, about 10 neighbors per point, 14 threads
Median of 5 runs in ms, index rebuild included:
  points                                        1000       10000      100000
  all pairs, iter_mut                          0.435      28.833           -
  all pairs, par_iter_mut                      0.105       4.772           -
  HashMap grid + Query::get                    0.107       3.470      39.902
  sorted grid + Query::get                     0.150       2.455      28.133
  sorted grid, positions copied                0.067       0.797      10.862
  sorted grid, positions copied, par_iter       0.064       0.369       3.718
  neighbor pairs found                          4904       49720      497973
  all methods agree: yes
```

The table tells three stories:

- **Complexity wins at scale.** From 1,000 to 10,000 points, the all-pairs search gets 66 times slower (it is quadratic); the sorted grid gets about 12 times slower, and roughly 14 times again from 10,000 to 100,000 points (it is linear, plus a sort, and larger data no longer fits the caches). At 10,000 points the sorted grid on one core is 36 times faster than the all-pairs search, and still six times faster than the all-pairs search on all cores. A better algorithm on one core beats a worse one on fourteen.
- **For small inputs, simple is fine.** At 1,000 points everything takes well under a millisecond, and the parallel brute-force search is as fast as the `HashMap` grid. Do not build an index you do not need.
- **The layout of the index matters as much as having one.** At 100,000 points the `HashMap` grid takes 40 ms, the sorted grid with copied positions 11 ms. The sorted grid with `Query::get` sits in between at 28 ms: of the 29 ms difference, roughly 12 ms are hashing and scattered bucket vectors, and 17 ms are random accesses into the ECS tables. With about three points per cell, every position is read by roughly thirty neighbors; copying its 8 bytes into the index once per frame is far cheaper than fetching it thirty times at random. The parallel search over the read-only grid then gains another factor of three.

The last line of the output is as important as the timings: all methods find exactly the same number of neighbor pairs. An optimization that changes the answer is a bug, and the cheapest way to catch it is to keep the slow, obviously correct version around and compare.

A physics engine maintains a spatial index of its own, kept up to date as bodies move, and answers neighbor queries from it. Volume 2, Chapter 10 compares this grid with the spatial queries of the Avian physics engine.

## Dev versus release

Every number so far came from release builds. `cargo run` without `--release` uses the dev profile, which the course configures with `opt-level = 1` for your code and `opt-level = 3` for all dependencies. Running both examples that way on the same machine gives (all times in milliseconds):

| Measurement | dev | release | dev / release |
|---|---|---|---|
| move, `Vec` of structs | 0.49 | 0.55 | 0.9 |
| move, ECS table | 1.71 | 0.71 | 2.4 |
| physics, `Query::iter_mut` | 2.23 | 1.08 | 2.1 |
| physics, `contiguous_iter_mut` | 0.93 | 0.82 | 1.1 |
| physics, `par_iter_mut` | 1.00 | 0.22 | 4.6 |
| flag 10 %, table marker | 21.8 | 18.7 | 1.2 |
| `Changed<Temperature>` filter | 0.38 | 0.26 | 1.5 |
| all pairs, 10,000 points | 67.6 | 28.8 | 2.3 |
| sorted grid, 100,000 points | 11.2 | 10.9 | 1.0 |

The pattern is instructive. Simple loops over slices, such as the array of structs or the sorted grid, run at nearly the same speed in both profiles: even `opt-level = 1` compiles a tight loop well, and the sort and hash-map code mostly comes from optimized dependencies. Code that goes through Bevy's per-entity query machinery is two to four times slower in the dev profile, and the parallel query suffers most; contiguous iteration, which does that work once per chunk, barely notices. Three things are different there:

- **Your crate's optimization level applies to Bevy's generic code.** `Query::iter_mut`, `par_iter_mut` and change detection are generic over your component types, so they are compiled as part of *your* crate, at `opt-level = 1`: less inlining, no auto-vectorization.
- **Debug assertions stay on.** The dev profile enables `debug-assertions` for every package, including the dependencies compiled at `opt-level = 3`. Bevy contains internal consistency checks that only exist in that mode (the benchmark itself uses `cfg!(debug_assertions)` to print which profile it runs in).
- **Integer overflow checks stay on** in the dev profile, in your code and in Bevy's.

None of this makes the dev profile wrong: it is the right trade-off for the edit-compile-run loop, and it keeps Bevy itself fast enough for interactive work.

Use the dev profile for the edit-compile-run loop and the release profile for every measurement you intend to act on. If you need symbols for a profiler in release builds, add `debug = true` to `[profile.release]` (or define a separate `profiling` profile that inherits from `release`): debug information does not slow the code down, it only makes the binary larger.

## Common pitfalls

- **Benchmarking the dev profile.** Your own code, including Bevy's generic iteration code instantiated for your components, is compiled at your crate's optimization level. Measure with `--release`.
- **Toggling marker components every frame.** Each insert or remove of a table component moves the entity's whole row. Use a field in an existing component, or `SparseSet` storage.
- **Fat components.** A component that bundles hot and cold data drags the cold data through the cache in every system that touches the hot part. Split by access pattern.
- **Random access in hot loops.** `query.get(entity)` per neighbor, per frame, per entity adds up. Copy what the loop needs into a contiguous buffer first.
- **Parallelizing tiny loops.** Spawning tasks costs microseconds. A `par_iter_mut` over a few hundred cheap items is slower than the serial loop; measure before you parallelize.
- **Expecting `contiguous_iter` to work everywhere.** It returns an error for queries with sparse-set components, and a query with a `Changed`/`Added` filter does not compile.
- **Reusing one `Schedule` for several Worlds.** A schedule initializes its systems for the World it first runs on; running it on another World panics with "Encountered a mismatched World". Benchmarks that compare worlds need one schedule per world, which is why `ch12_spatial_hash` stores schedule *constructors*.
- **Assuming the compute pool has all your cores.** By default it gets what the I/O and async pools leave. Configure `TaskPoolPlugin` if your application is compute-bound.

## Summary

- Archetype tables store each component in its own contiguous column, a struct of arrays: a system reads only the columns it queries, and sequential iteration uses every byte of every cache line.
- Changing an entity's component set moves its row between tables. Keep frequently changing state in data, or use sparse-set storage for markers that come and go.
- `spawn_batch` creates many identical entities with one archetype lookup and up-front allocation; it removes per-entity overhead (about 20 % here), not the cost of writing the components.
- `par_iter_mut` splits a query into batches on the `ComputeTaskPool`; tune with `BatchingStrategy`, collect results with `for_each_init` and `Parallel<T>`. `ComputeTaskPool::scope` parallelizes your own data with borrowed, disjoint chunks.
- `contiguous_iter_mut` and `contiguous_par_iter_mut` (0.19) expose whole columns as slices for dense queries, amortizing change detection per chunk and making SIMD-friendly loops possible; `bypass_change_detection` skips ticks entirely.
- `#[component(summary_tick)]` (0.20) adds a per-column change tick that lets contiguous `Ref<T>` iteration skip unchanged tables; it makes per-entity writes through `Mut<T>` more expensive, so pair it with contiguous writes.
- Measure with medians of repeated runs, record live measurements with custom diagnostics, find hot spots with tracing spans and `trace_chrome`, and believe only release-mode numbers.
- Algorithmic improvements (a spatial grid instead of all pairs) dwarf micro-optimizations, and data-oriented layouts make the improved algorithm fast too.

## Exercises

1. **Find the break-even point.** Change `PARTICLES` to 1,000, 10,000 and 100,000 and rerun the iteration benchmarks in release mode. Below which size is `par_iter_mut` slower than `iter_mut` on your machine?
   *Hint:* the parallel version has a fixed cost per batch; plot time per particle against particle count.

2. **Tune the batches.** Make the physics expensive for one particle in ten (for example, ten extra `sin` evaluations when `pos.y < 1.0`) and compare `BatchingStrategy::new()` with `BatchingStrategy::new().batches_per_thread(8)`.
   *Hint:* uneven work per item is exactly where more, smaller batches pay off.

3. **Archetype explosion.** Give each particle one of eight marker components `Color0` ... `Color7` (table storage) and rerun the iteration benchmarks. How many tables does the world have, and how do the timings change? Then make the markers sparse sets.
   *Hint:* print `world.storages().tables.len()`; each table is iterated (and batched) separately.

4. **A parallel grid build.** The sorted grid is rebuilt by one thread. Parallelize the step that computes each point's cell index with `ComputeTaskPool::scope` or `ParallelSliceMut::par_splat_map_mut`, and measure whether the rebuild gets faster for 100,000 points.
   *Hint:* sorting dominates for large inputs; consider a counting sort by cell instead of `sort_unstable_by_key`.

5. **Profile it.** Run the particle benchmark with `--features bevy/trace_chrome` (add `LogPlugin` to the diagnostics app) and open the trace in Perfetto. Find the `integrate_particles` span and the batches of its `par_iter_mut` on the compute threads.
   *Hint:* set `TRACE_CHROME=/tmp/particles.json` to choose where the file is written.
