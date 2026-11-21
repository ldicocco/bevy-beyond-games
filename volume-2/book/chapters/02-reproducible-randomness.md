# Chapter 2 · Reproducible Randomness

Volume 1 built reproducible randomness by hand, twice. In Volume 1, Chapter 11, each of
the ten thousand agents of an epidemic model got a `ChaCha8Rng` with the experiment's
seed and its own index as the stream number, so the numbers an agent drew depended on
nothing but the seed, its index and its own history. In Volume 1, Chapter 27, the twin
did the same for its stations with a different derivation: each station's seed is the
master seed mixed with the station's index (`station_seed`), kept in a `StationRng`
component. Both work, and both are checked: the epidemic's parameter sweep runs every
experiment twice and compares, and the twin has a test.

What they do not do is take part in the rest of the application. `StationRng` does not
derive `Reflect`, so an inspector cannot show it and a saved scenario cannot contain it.
A part spawned in the middle of a run has no agreed way to get a stream of its own.
Reseeding every station for the next replication of a batch run means finding them all
by hand. And each station draws its cycle times, its failures, its repairs and its
quality checks from one stream, so a change to any one of them shifts the numbers of
all the others. `bevy_rand` turns generators into ordinary ECS data: components with
reflection and serialization, a global generator that is an entity, seeds that are
components, forking to derive new streams, and relationships that reseed a group of
generators at once.

The second half of the chapter deals with a consequence. Version 2 of the twin draws its
random numbers differently from Volume 1's, so the two will never agree run for run.
That does not make version 2 wrong. It means the comparison has to be statistical,
which is how stochastic models should be compared anyway.

**In this chapter you will learn:**

- what Volume 1's hand-built streams guarantee, and what they leave to you
- how `bevy_rand` represents generators and seeds as components, and the global
  generator as an entity
- how forking derives new streams, why the order of forks still matters, and how
  seeds keyed on names avoid it
- what a saved generator must contain, and why its seed is not enough
- how to choose a generator algorithm for simulation work
- why each source of randomness, simulated sensors included, deserves a stream of its
  own
- how to compare two stochastic models that cannot match run for run

## What Volume 1 built

Volume 1, Chapter 11 named three requirements for a stochastic simulation you can rerun
bit for bit: a seeded generator, an algorithm that does not change between library
versions, and a fixed assignment of random numbers to the parts of the model that
consume them. The first two are a matter of choosing `ChaCha8Rng` and seeding it
explicitly. The third is where parallel ECS code bites: a shared generator hands out
numbers in whatever order systems and query iterations happen to run. Per-entity
streams fix that, and both of Volume 1's derivations key the stream on a stable index
from the model, never on the `Entity`, whose value depends on the history of spawns and
despawns.

None of this changes in this volume. `bevy_rand` does not make randomness reproducible
by itself, and a careless program is as irreproducible with it as without it. What it
does is make the reproducible design convenient, visible and saveable. The code of this
chapter lives in `code/crates/ch02-randomness`: five programs in `examples/`, a small
library in `src/` that they share (seeds, a three-station line, statistics) and tests
in `tests/`.

## Generators as components

`bevy_rand` comes as two crates. `bevy_prng` provides the generators: newtypes around
the algorithms of the `rand` ecosystem (`ChaCha8Rng`, `WyRand`, the Xoshiro and PCG
families), each one a component that derives `Reflect` and implements serde's traits.
Each algorithm is a cargo feature, and the chapter's crate enables `chacha20`, `wyrand`,
`rand_xoshiro` and `rand_pcg`. `bevy_rand` provides the ECS side: a plugin per
algorithm, seeds as components, forking, and commands that reseed generators. Its
default features include `bevy_reflect` and `serialize`, which the reflection-based
tools of Volume 1, Chapters 15 and 17 and the saved scenarios of Chapter 3 rely on.
Volume 1's `chacha20::ChaCha8Rng` could not simply become a component: it belongs to
another crate and implements neither `Component` nor `Reflect`, which is why the
newtypes exist.

### The global generator is an entity

The first program, `ch02_generators`, is a tour of the crate. It starts like any
headless app:

```rust
let mut app = App::new();
app.add_plugins((
    MinimalPlugins,
    // Registers the algorithm and spawns the global generator, seeded
    // from run seed 42. Without `with_seed`, every run gets a random seed.
    EntropyPlugin::<ChaCha8Rng>::with_seed(global_seed(42)),
));
```

`EntropyPlugin` registers the algorithm's types for reflection and spawns one entity
with the `GlobalRng` marker, a seed component and the generator itself. `with_seed`
takes the algorithm's own seed type, 32 bytes for ChaCha8. A run seed is more
convenient as a `u64`, so the chapter's library expands one into 32 bytes, in
`src/seeds.rs`:

```rust
/// The 32-byte seed of a run's global generator, expanded from the run seed.
pub fn global_seed(run_seed: u64) -> [u8; 32] {
    ChaCha8Rng::seed_from_u64(run_seed).random()
}
```

Without `with_seed`, the plugin seeds the global generator from a thread-local
generator that is itself seeded by the operating system. That is the right default for
a game and the wrong one for an experiment, and it is the first thing to check in any
simulation that uses the crate.

Because the global generator is an entity, a system reaches it with a query:

```rust
/// The global generator is an entity: reach it with `Single` and a filter.
fn draw_from_global(mut global: Single<&mut ChaCha8Rng, With<GlobalRng>>) {
    let draws: Vec<String> = (0..3)
        .map(|_| format!("{:.4}", global.random::<f64>()))
        .collect();
    println!(
        "three numbers from the global generator: {}",
        draws.join(", ")
    );
}
```

The filter matters. As soon as other entities carry a `ChaCha8Rng`, a
`Single<&mut ChaCha8Rng>` without `With<GlobalRng>` matches several entities, and Bevy
skips the system, because a `Single` that does not match exactly one entity fails
validation. The methods are those of Volume 1: `rand` 0.10 splits a generator's traits
into `Rng`, the raw `next_u32`, `next_u64` and `fill_bytes` of `rand_core`, and
`RngExt`, with `random`, `random_range`, `random_bool` and `sample`. Import `RngExt` to
use the convenient ones. The whole tour runs with:

```sh
cargo run -p ch02-randomness --example ch02_generators
```

> [!NOTE]
> **Older `bevy_rand` code** looks different. Before 0.9 the global generator was a
> resource, `ResMut<GlobalEntropy<WyRand>>`; until 0.12 generators were wrapped in an
> `Entropy<R>` component (earlier `EntropyComponent<R>`); before 0.14 the ChaCha
> generators came from `rand_chacha` and the traits were `RngCore` and `Rng`. In 0.16,
> the release for Bevy 0.20, generators are components themselves and the global
> generator is an entity marked `GlobalRng`.

### Seeds are components too

The tour then spawns three stations, each with a seed drawn from the global generator:

```rust
/// Each station receives a seed drawn from the global generator. Inserting an
/// `RngSeed` makes its hook insert the generator itself.
fn spawn_stations(
    mut commands: Commands,
    mut global: Single<&mut ChaCha8Rng, With<GlobalRng>>,
) {
    for name in ["Saw", "Mill", "Drill"] {
        commands.spawn((Name::new(name), Station, global.fork_seed()));
    }
}
```

`fork_seed` fills a 32-byte seed from the global generator and wraps it in an
`RngSeed<ChaCha8Rng>`. Nothing in the spawn call mentions a generator, yet each station
has one afterwards: `RngSeed` has an `on_insert` hook (Volume 1, Chapter 7) that queues
a command inserting `ChaCha8Rng::from_seed(seed)` on the same entity. A second hook,
`on_remove`, takes the generator away with its seed. The program prints what each
station holds:

```rust
/// Seeds are data you can print and save; a generator's state is not shown.
fn show_stations(
    stations: Query<(&Name, &RngSeed<ChaCha8Rng>, &ChaCha8Rng), With<Station>>,
) {
    for (name, seed, rng) in &stations {
        println!("{name:<6} seed {}  {rng:?}", short(seed));
    }
}
```

```text
== the global generator ==
three numbers from the global generator: 0.5178, 0.8542, 0.8154

== stations with forked seeds ==
Saw    seed 729e9e9c26ea6ae1...  ChaCha8Rng(ChaCha8Rng { ... })
Mill   seed 0755cbfccf72b5d8...  ChaCha8Rng(ChaCha8Rng { ... })
Drill  seed 8c5b68adab83e0c3...  ChaCha8Rng(ChaCha8Rng { ... })
```

Note the asymmetry. The seed is ordinary data: `Debug`, reflection and the inspector
show it, and a log line can record it. The generator's `Debug` output hides its state,
by a deliberate decision of the `chacha20` crate. For a simulation that is the useful
split: you rarely need the internal state of a stream, but you often need to know where
it started.

## Forking, and why order still matters

Forking draws a seed from one generator and starts a new generator with it.
`fork_rng` returns the new generator, `fork_seed` an `RngSeed` that creates it, and
`fork_as::<T>` and `fork_as_seed::<T>` do the same for another algorithm `T`. Forking
is deterministic: the same parent state always gives the same child. But it consumes
the parent's output, so the seed a child receives depends on how many forks came
before it. Fork the stations in query order and Volume 1's original problem is back:
the assignment of streams depends on the archetype layout. Fork them in the order of
the line configuration and the result is stable, until some other part of the program
forks from the same parent first, or someone inserts a station in the middle of the
line and every station after it receives a different stream.

Volume 1's twin is only partly better. `station_seed(master, index)` consumes nothing,
so no other code can shift a station's seed by drawing first. But it keys on the index,
so an inserted station still renumbers every station after it. Key the seed on the
station's name from the line configuration of Chapter 1 instead, and inserting a
station leaves every other station's stream unchanged. That is what you want when you
compare the line with and without the new station.

### The chapter's line

To try both schemes, the chapter's library contains a small production line in
`src/line.rs`, a reduced version of Volume 1's twin: three stations in series, Saw,
Mill and Drill, with parameters of their own, log-normal cycle times, breakdowns,
repairs and a quality check.
The first station always has raw material and paces the line; the buffers between
stations have no capacity limit. Each station holds four generators, one for each
source of randomness (the section "A stream per source of randomness" below explains
why), and the scheme decides where they come from:

```rust
/// The four streams of one station under the chosen seeding scheme.
fn station_streams(
    seeding: Seeding,
    run_seed: u64,
    name: &str,
    global: &mut ChaCha8Rng,
) -> (CycleTimeRng, QualityRng, FailureRng, RepairRng) {
    match seeding {
        // Each fork draws a seed from the global generator: the streams a
        // station gets depend on how many forks happened before.
        Seeding::ForkInLineOrder => (
            CycleTimeRng(global.fork_rng()),
            QualityRng(global.fork_rng()),
            FailureRng(global.fork_rng()),
            RepairRng(global.fork_rng()),
        ),
        // Nothing is drawn from anywhere: the seed is a function of names.
        Seeding::KeyedOnNames => (
            CycleTimeRng(stream_rng(run_seed, name, "cycle_time")),
            QualityRng(stream_rng(run_seed, name, "quality")),
            FailureRng(stream_rng(run_seed, name, "failure")),
            RepairRng(stream_rng(run_seed, name, "repair")),
        ),
    }
}
```

The keyed scheme rests on one function:

```rust
/// The seed of one named stream: a function of the run seed, the owner's name
/// (a station, a sensor tag) and the purpose of the stream, and of nothing else.
pub fn stream_seed(run_seed: u64, owner: &str, purpose: &str) -> u64 {
    // The separator below keeps ("Mill/a", "b") and ("Mill", "a/b") apart
    // only if owners' names never contain it.
    debug_assert!(!owner.contains('/'), "a stream owner's name contains '/'");
    // FNV-1a, 64 bit: a fixed, documented hash. `std`'s `DefaultHasher` is
    // not guaranteed to produce the same values in the next Rust release.
    const OFFSET_BASIS: u64 = 0xcbf2_9ce4_8422_2325;
    const PRIME: u64 = 0x0000_0100_0000_01b3;
    run_seed
        .to_le_bytes()
        .into_iter()
        .chain(owner.bytes())
        .chain("/".bytes())
        .chain(purpose.bytes())
        .fold(OFFSET_BASIS, |hash, byte| {
            (hash ^ u64::from(byte)).wrapping_mul(PRIME)
        })
}

/// A generator for one named stream.
pub fn stream_rng(run_seed: u64, owner: &str, purpose: &str) -> ChaCha8Rng {
    ChaCha8Rng::seed_from_u64(stream_seed(run_seed, owner, purpose))
}
```

The seed of a stream is a hash of the run seed, the owner's name and the purpose. The
hash is FNV-1a, a few lines of fixed arithmetic. Rust's `DefaultHasher` would be
shorter to call, but its documentation does not promise the same values in the next
release, and a seed derivation that changes with the compiler is not reproducible. The
hash does not need to be strong: two different names only have to give two different
`u64` values, because `seed_from_u64` expands the value into a full 32-byte key, and
ChaCha turns any two different keys into unrelated streams. Names must be unique,
which a line configuration has to guarantee anyway, and an owner's name must not
contain the separator `/`: otherwise `("Mill/a", "b")` and `("Mill", "a/b")` would hash
the same bytes. The function checks that in debug builds.

Both schemes are spawned by the same startup system, in line order:

```rust
/// Spawns the stations in line order, each with its four streams.
fn spawn_line(
    mut commands: Commands,
    setup: Res<LineSetup>,
    mut global: Single<&mut ChaCha8Rng, With<GlobalRng>>,
) {
    let mut previous: Option<Entity> = None;
    for (index, spec) in setup.stations.iter().enumerate() {
        let streams =
            station_streams(setup.seeding, setup.run_seed, &spec.name, &mut global);
        let station = commands
            .spawn((
                Name::new(spec.name.clone()),
                Station { index },
                spec.params.clone(),
                streams,
            ))
            .id();
        if let Some(previous) = previous {
            commands.entity(previous).insert(Downstream(station));
            commands.entity(station).insert(Buffer::default());
        }
        previous = Some(station);
    }
}
```

The second part of `ch02_streams` builds the line twice under each scheme, once as it
is and once with a deburring station inserted between Saw and Mill, and prints the
first cycle time each station would draw:

```sh
cargo run -p ch02-randomness --example ch02_streams
```

```text
== inserting Deburr between Saw and Mill ==
first cycle time drawn by each station, in seconds
          forked in line order      keyed on names
station   3 stations  4 stations    3 stations  4 stations
Saw            55.79       55.79         50.56       50.56
Deburr             -       37.36             -       40.68
Mill           41.81     65.81 *         39.03       39.03
Drill          60.09     32.06 *         39.84       39.84
* a different stream than before the insertion
```

With forking, Deburr takes the draws that used to be Mill's, Mill takes Drill's, and
Drill gets new ones. A comparison between the two lines now mixes the effect of the
new station with the effect of new random inputs at every station downstream of it.
With keys, only the new station has a new stream.

![Forking in line order hands out the global generator's draws by position, so an inserted station shifts every station after it; a seed keyed on names depends on nothing that an insertion can change.](../images/ch02-seeding.svg)

Forking still has its place: entities that appear during a run and have no stable name,
a vehicle job or a batch of parts, can fork from the global generator or from the
entity that creates them. The order in which a deterministic simulation creates them is
itself deterministic, so their streams are too, provided that the forks from one parent
happen in a fixed order: in one system, or in a chain of ordered systems. Two unordered
systems that fork from the global generator take its draws in whatever order the
scheduler runs them, as a test in the section "The same run under any schedule" shows.

What about Volume 1's other derivation, one key and a stream number per agent? The
`bevy_prng` newtype does not expose `set_stream`, but it wraps the same
`chacha20::ChaCha8Rng` that Volume 1 used: build the inner generator, call
`set_stream`, and convert it with `ChaCha8Rng::from(inner)`. A test in
`tests/streams.rs` checks that both crates draw the same numbers from the same seed,
stream number or not. The stream survives cloning and serialization. It does not
survive `RngSeed`, though: a seed component holds the 32-byte key only, and a generator
it creates always starts on stream 0. In `bevy_rand`'s terms, a stream is a seed, which
is why this chapter puts the purpose into the seed rather than into a stream number.

## Seeds as data

`RngSeed` is an immutable component: there is no `&mut RngSeed`. To change a seed you
insert a new one, which runs the hook again and replaces the generator. Inserting a
component that an entity already has does not move the entity to another archetype, so
reseeding is cheap. `bevy_rand` wraps it in commands, reached through
`commands.rng::<ChaCha8Rng>(entity)` or, from a query, through the `RngEntity` query
data:

```rust
fn draw_from_mill(mut stations: Query<(&Name, &mut ChaCha8Rng), With<Station>>) {
    for (name, mut rng) in &mut stations {
        if name.as_str() == "Mill" {
            let draws: [u32; 3] = rng.random();
            println!("Mill draws {draws:?}");
        }
    }
}

/// Reinserting a seed restarts the generator from that seed.
fn reseed_mill(
    mut commands: Commands,
    stations: Query<(&Name, RngEntity<ChaCha8Rng>), With<Station>>,
) {
    for (name, entity) in &stations {
        if name.as_str() == "Mill" {
            commands.rng_entity(&entity).reseed(entity.clone_seed());
            println!("Mill reseeded with its own seed");
        }
    }
}
```

```text
== reseeding replays a stream ==
Mill draws [3079510662, 1545003500, 2935089049]
Mill reseeded with its own seed
Mill draws [3079510662, 1545003500, 2935089049]
```

Reseeding with the seed a generator started from replays its stream from the
beginning. That makes seeds worth logging: with the seeds of a run that misbehaved, you
can rebuild any one of its streams and look at the numbers it produced.

### Linked generators

For the next replication of a batch run, every station needs a new seed. `bevy_rand`
models "these generators take their seeds from that one" as a relationship (Volume 1,
Chapter 8): `RngSource` on each target, `RngLinks` on the source.

```rust
/// Makes the global generator the source of every station's seed, and pushes
/// a fresh seed to each station, in the order of the links.
fn link_stations(
    mut global: GlobalRngEntity<ChaCha8Rng>,
    stations: Query<Entity, With<Station>>,
) {
    let stations: Vec<Entity> = stations.iter().collect();
    global
        .rng_commands()
        .link_target_rngs(&stations)
        .reseed_linked();
    println!("after linking the stations to the global generator:");
}

/// A new run seed for the global generator. Its generator is reinserted, an
/// observer notices the links and reseeds every linked station.
fn next_replication(mut global: GlobalRngEntity<ChaCha8Rng>) {
    global.rng_commands().reseed(global_seed(43));
    println!("after reseeding the global generator with run seed 43:");
}
```

```text
== linked generators: one new run seed reseeds every station ==
after linking the stations to the global generator:
Saw    seed e8c17714a53fbbf7...  ChaCha8Rng(ChaCha8Rng { ... })
Mill   seed ae02264684932b68...  ChaCha8Rng(ChaCha8Rng { ... })
Drill  seed 9ecd2aaebcf188f0...  ChaCha8Rng(ChaCha8Rng { ... })
after reseeding the global generator with run seed 43:
Saw    seed 755dc957f13e7321...  ChaCha8Rng(ChaCha8Rng { ... })
Mill   seed 7194e4daa05976fb...  ChaCha8Rng(ChaCha8Rng { ... })
Drill  seed 9d6661d8398f89e7...  ChaCha8Rng(ChaCha8Rng { ... })
```

`GlobalRngEntity` is a system parameter for the global generator's entity and seed,
and its `rng_commands()` returns the same commands as `commands.rng(entity)`.
`link_target_rngs` adds the relationship, and `reseed_linked` triggers an event that
forks one seed per link. The second step does not mention the stations at all.
Reseeding the global generator inserts a new `RngSeed` on it, whose hook inserts a new
generator, and `EntropyPlugin` has added an observer for exactly that insertion: if
the entity has links, it reseeds all of them.

![Reseeding a source: the seed's hook replaces the generator, an observer on that insertion notices the links, and one forked seed per link replaces each target's seed and, through the same hook, its generator.](../images/ch02-seed-lifecycle.svg)

Two details are easy to miss. The seeds are forked in the order of the links, so
linked generators are forked generators, with the order dependence of the previous
section (the tour links the stations in query order, which is fine for a tour and no
more); links suit interchangeable entities, keys suit named ones. And links between
two different algorithms need `EntropyRelationsPlugin::<Source, Target>`, because
`EntropyPlugin` only adds the observers for its own algorithm. When you mix algorithms,
seed the weaker generators from the stronger, never the reverse: `rand_core`'s own
documentation recommends a master generator at least as good as the generators it
seeds, preferably a cryptographic one.

### Seeds, states and saving

A seed describes where a stream started, not where it is. A scenario saved after two
hours of simulated time (Chapter 3) must continue exactly as the original run would
have, so it has to contain each generator's state. `bevy_prng`'s generators implement
`Serialize` and `Deserialize`, and register them as reflection type data, so Bevy's
world serialization writes them like any other component. ChaCha8's state takes 49
bytes: the 32-byte key, the 64-bit stream number and the position in the stream. It is
written as one byte string, which `postcard` precedes with a byte for its length.

The test `tests/saving.rs` writes an entity to Bevy's RON world format, the format
`moonshine-save` uses, loads it into a fresh app and compares:

```rust
#[test]
fn generators_continue_where_they_were_saved() {
    let mut source = app();
    let station = source
        .world_mut()
        .spawn((
            RngSeed::<ChaCha8Rng>::from_seed([3; 32]),
            CycleTimeRng(stream_rng(1, "Mill", "cycle_time")),
        ))
        .id();
    source.world_mut().flush(); // the seed's hook inserts the ChaCha8Rng
    let mut entity = source.world_mut().entity_mut(station);
    for _ in 0..10 {
        entity.get_mut::<ChaCha8Rng>().unwrap().next_u64();
        entity.get_mut::<CycleTimeRng>().unwrap().next_u64();
    }
    let world = source.world();
    let generator = world.get::<ChaCha8Rng>(station).unwrap();
    let purpose_stream = world.get::<CycleTimeRng>(station).unwrap();

    // With its seed, the generator is rebuilt from the seed when it is loaded:
    // the stream starts over.
    let (loaded, copy) = round_trip(world, station, true);
    let restarted = ChaCha8Rng::from_seed([3; 32]);
    assert_eq!(loaded.world().get::<ChaCha8Rng>(copy), Some(&restarted));
    // A purpose stream has no seed component, and continues where it was.
    assert_eq!(
        loaded.world().get::<CycleTimeRng>(copy).unwrap().0,
        purpose_stream.0
    );

    // Without its seed, the generator continues where it was, too.
    let (loaded, copy) = round_trip(world, station, false);
    assert_eq!(loaded.world().get::<ChaCha8Rng>(copy), Some(generator));
}
```

The test passes, and its first assertion is the surprise. When the saved entity
carries both an `RngSeed` and its generator, loading inserts both, the seed's hook
queues a fresh generator built from the seed, and that command runs after the loaded
state was written: the stream starts over. Without the seed component, or with the
generator in a component of your own that has no hook, the stream continues where it
was saved. So save generators and leave their `RngSeed` out (`moonshine-save` can
exclude a component type from a save, Chapter 3), and keep streams that must survive a
save in components without seeds, as the twin does.

> [!WARNING]
> ChaCha's state is serialized as a byte string. RON and binary formats such as
> `postcard` read it back; `serde_json` writes it as an array of numbers and then
> refuses to read that array as bytes. A save format, or a Remote Protocol request that
> writes a generator (Volume 1, Chapter 17), must not rely on JSON for ChaCha state.

## Choosing an algorithm

The tour ends with a table. For each algorithm it measures the state with
`size_of`, the seed type, the bytes `postcard` writes, and whether a generator saved in
the middle of its stream comes back equal through RON and JSON:

```rust
/// Size of the state and of the seed, and whether the generator survives a
/// round trip through three serialization formats in the middle of a stream.
fn describe<R>(name: &str)
where
    R: EntropySource + serde::Serialize + serde::de::DeserializeOwned,
{
    let mut rng = R::seed_from_u64(1);
    let _: [u64; 5] = rng.random();
    let postcard = postcard::to_stdvec(&rng).expect("postcard");
    let ron_ok = ron::to_string(&rng)
        .ok()
        .and_then(|text| ron::from_str::<R>(&text).ok())
        .is_some_and(|back| back == rng);
    let json_ok = serde_json::to_string(&rng)
        .ok()
        .and_then(|text| serde_json::from_str::<R>(&text).ok())
        .is_some_and(|back| back == rng);
    let yes_no = |ok: bool| if ok { "yes" } else { "no" };
    println!(
        "{name:<20} {:>4} B {:>4} B {:>7} B  {:<4} {}",
        size_of::<R>(),
        size_of::<R::Seed>(),
        postcard.len(),
        yes_no(ron_ok),
        yes_no(json_ok),
    );
}
```

```text
== the algorithms ==
algorithm             state   seed  postcard  RON  JSON
ChaCha8Rng            320 B   32 B      50 B  yes  no
WyRand                  8 B    8 B       9 B  yes  yes
Xoshiro256PlusPlus     32 B   32 B      38 B  yes  yes
Pcg64                  32 B   32 B      36 B  no   yes
```

The 320 bytes of ChaCha8 are the same as in Volume 1, Chapter 11: the newtype adds
nothing to `chacha20`'s generator, which keeps a buffer of four blocks of output next
to its key and counter. `Pcg64` fails in RON because its state is two `u128` values,
which RON supports only with its `integer128` feature. Speed does not appear in the
table because a debug build would measure the wrong thing; in a release build on the
author's machine, a 64-bit number took about 2 ns with ChaCha8, 0.7 ns with
Xoshiro256++ and 0.2 ns with WyRand.

| | ChaCha8Rng | Xoshiro256++ | WyRand |
|---|---|---|---|
| State | 320 bytes | 32 bytes | 8 bytes |
| Speed | fast enough | faster | fastest |
| Streams | $2^{64}$ per key (`set_stream`); unrelated keys | `jump()` splits one sequence | none |
| Saved state | RON, postcard (not JSON) | RON, postcard, JSON | RON, postcard, JSON |
| Typical use | models, the twin | many agents | games, very many agents |

All three are fixed, documented algorithms that give the same numbers on every
platform. The `rand` crate's `StdRng` is not, as Volume 1, Chapter 11 explained, and
neither is its `SmallRng`, which is a different algorithm on 32-bit platforms. As with
ChaCha's `set_stream`, Xoshiro's `jump` is a method of the inner generator, which you
call before wrapping it. The choice for this volume's simulations, and for the twin, is
**`ChaCha8Rng`**:

- **Size and speed do not matter at the twin's scale.** Five stations with four streams
  each and a few dozen simulated sensors hold fewer than a hundred generators, a few
  tens of kilobytes. The stations draw about a thousand numbers per simulated hour, the
  sensors a few hundred thousand if each samples once a second: at 2 ns per number,
  under a millisecond per simulated hour, a small fraction of what simulating that hour
  costs the twin.
- **Any two keys give unrelated streams.** ChaCha is a cipher: its output for one key
  says nothing about its output for another. Seeds derived by hashing names are
  therefore safe without further thought. With an 8-byte generator such as WyRand,
  every seed is a starting point on one shared cycle of $2^{64}$ numbers; two streams
  overlapping is improbable, but it is a property you would have to argue for.
- **Continuity with Volume 1.** The same algorithm from the same crate, with the same
  stream numbers if you want them, and a test that proves the numbers agree.
- **It serializes completely**, stream number and position included, in the formats
  the volume uses for saving (RON) and for messages (`postcard`).

The other algorithms earn their place when generators number in the hundreds of
thousands: then 8 bytes instead of 320 matter, and so does a factor of ten in speed.
Seed such a population from a ChaCha generator, following the rule above. And whatever
you choose, record the algorithm next to the seed: changing the algorithm changes every
result, exactly like changing the seed.

> [!NOTE]
> A portable generator does not make every sample portable. Samplers such as the
> log-normal one compute `ln` and `exp`, and those come from the platform's math
> library, which may round the last bit differently on another operating system.
> `rand_distr` can use the portable `libm` instead, but only if no crate in the build
> enables the `std` feature of `num-traits`, and in a Bevy workspace one always does.
> Results are bit-for-bit reproducible on one platform with one `Cargo.lock`; across
> platforms, expect agreement in distribution, not in every digit.

## A stream per source of randomness

One stream per station is enough for reproducibility. It is not enough for a good
experiment. Volume 1's twin draws everything a station needs from its `StationRng`:
cycle times, failures, repairs and quality checks, in the order the events happen.
Suppose you raise the Mill's scrap rate. The first part that is scrapped under the new
rate and was good under the old one changes the timing: a scrapped part never waits for
room on the next conveyor, so the Mill may start its next cycle earlier, and the Drill
receives one part less. Breakdowns run on their own clock, so the numbers a station
draws for cycle times and for failures now come in a different interleaving: a number
that was a cycle time becomes a time to failure, and every draw after it shifts. From
then on, every cycle time, failure and repair at the Mill is different, and so is
everything downstream. The comparison between the two scrap rates is now polluted by
noise that has nothing to do with scrap. The samplers that replace Volume 1's in this
chapter make it worse: `rand_distr`'s normal and exponential samplers use the ziggurat
method, which occasionally rejects a
candidate and draws again, so even the number of draws per sample is not fixed.

Simulation practice calls the remedy **common random numbers**. Give each source of
randomness its own stream (cycle times, failures, repairs, quality checks, each
sensor's noise), so that two configurations see the same random inputs wherever they
do not differ. Differences in the results then come from the change, and fewer
replications are needed to see them. Later in the chapter, `ch02_replications`
measures how many fewer.

### In ECS terms

An entity holds at most one component of each type, so a station cannot hold four
`ChaCha8Rng` components. There are three ways around it: a child entity per stream,
one component with four generator fields, or one component type per purpose. The line
uses the third:

```rust
/// One generator per source of randomness. An entity holds at most one
/// component of each type, so every purpose gets a type of its own.
#[derive(Component, Reflect, Clone, Debug, Deref, DerefMut)]
#[reflect(Component)]
pub struct CycleTimeRng(pub ChaCha8Rng);

#[derive(Component, Reflect, Clone, Debug, Deref, DerefMut)]
#[reflect(Component)]
pub struct QualityRng(pub ChaCha8Rng);

#[derive(Component, Reflect, Clone, Debug, Deref, DerefMut)]
#[reflect(Component)]
pub struct FailureRng(pub ChaCha8Rng);

#[derive(Component, Reflect, Clone, Debug, Deref, DerefMut)]
#[reflect(Component)]
pub struct RepairRng(pub ChaCha8Rng);
```

`Deref` and `DerefMut` let a system call `rng.random_bool(p)` on a `Mut<QualityRng>`
directly. Each type derives `Reflect`, and its only field is a reflectable,
serializable generator, so a saved world contains all four with their states. Child
entities would have made every draw a lookup through a relationship. One component
with four fields would work, but every system that draws a number would borrow all
four streams. With a type per purpose, a system's parameters say which sources of
randomness it uses, and Bevy's scheduler can see it:

```rust
/// The line model. Requires `MinimalPlugins` and an
/// `EntropyPlugin::<ChaCha8Rng>` (the global generator).
pub struct LinePlugin(pub LineSetup);

impl Plugin for LinePlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(Time::<Fixed>::from_seconds(1.0))
            .insert_resource(self.0.clone())
            .init_resource::<LineOutput>()
            .add_systems(Startup, spawn_line)
            .configure_sets(
                FixedUpdate,
                (
                    LineSystems::Advance,
                    LineSystems::Outcome,
                    LineSystems::Measure,
                )
                    .chain(),
            )
            .add_systems(
                FixedUpdate,
                (
                    advance.in_set(LineSystems::Advance),
                    // No order between these two: they touch different
                    // components and different streams.
                    (inspect, wear).in_set(LineSystems::Outcome),
                    measure.in_set(LineSystems::Measure),
                ),
            );
    }
}
```

`inspect` decides whether a finished part is scrapped, with the `QualityRng`; `wear`
decides whether the cycle ended in a breakdown and how long the repair takes, with the
`FailureRng` and the `RepairRng`:

```rust
/// The quality check of every part that was finished in this tick.
fn inspect(
    mut stations: Query<(
        &StationParams,
        &Machine,
        &mut Quality,
        &mut QualityRng,
        Option<&Downstream>,
    )>,
    mut buffers: Query<&mut Buffer>,
    mut output: ResMut<LineOutput>,
) -> Result {
    for (params, machine, mut quality, mut rng, downstream) in &mut stations {
        if !machine.finished {
            continue;
        }
        if rng.random_bool(params.scrap_rate) {
            quality.scrapped += 1;
            continue;
        }
        quality.good += 1;
        match downstream {
            Some(next) => buffers.get_mut(next.0)?.waiting += 1,
            None => output.completed += 1,
        }
    }
    Ok(())
}

/// Wear: a cycle of mean length `c` ends in a breakdown with probability
/// `c / MTBF`, which gives one failure per MTBF of operating time on average.
fn wear(
    mut stations: Query<(
        &StationParams,
        &Machine,
        &mut Reliability,
        &mut FailureRng,
        &mut RepairRng,
    )>,
) {
    for (params, machine, mut reliability, mut failure_rng, mut repair_rng) in
        &mut stations
    {
        if !machine.finished {
            continue;
        }
        if failure_rng.random_bool(params.mean_cycle_s / params.mtbf_s) {
            let repair = Exp::new(1.0 / params.mttr_s).expect("positive MTTR");
            reliability.down = true;
            reliability.repair_left_s = repair.sample(&mut repair_rng.0);
            reliability.failures += 1;
        }
    }
}
```

The two systems touch different components and different streams, so they need no
order between them and may run on two threads at once. Within `advance`, each station
touches only its own components and its own `CycleTimeRng`, so the loop could be a
`par_iter_mut` with the same results, as in Volume 1, Chapter 11; for three stations,
a plain loop is faster. With one stream per station,
both would take `&mut StationRng`; the scheduler would run them one after the other in
an order of its choosing, and that order would decide which of the two gets which
number. `wear` turns the mean time between failures into a chance per cycle, the
cycle's share of the MTBF, which gives one failure per MTBF of operating time on
average. The cycle time itself comes from `rand_distr`'s log-normal distribution,
which takes the mean and the coefficient of variation directly and replaces the
hand-written Box-Muller sampler of Volume 1's twin:

```rust
/// A log-normal cycle time with the station's mean and coefficient of variation.
pub fn sample_cycle(rng: &mut ChaCha8Rng, params: &StationParams) -> f64 {
    LogNormal::from_mean_cv(params.mean_cycle_s, params.cycle_cv)
        .expect("valid cycle parameters")
        .sample(rng)
}
```

### The same run under any schedule

The first part of `ch02_streams` runs the line for a one-hour warm-up and an eight-hour
shift with Bevy's multithreaded executor, runs it again, and then runs it eight times
on one thread with the system order shuffled (`ScheduleBuildSettings::shuffle_seed`,
Volume 1, Chapter 6):

```rust
fn same_results_under_any_schedule() {
    let setup = LineSetup {
        run_seed: RUN_SEED,
        seeding: Seeding::KeyedOnNames,
        stations: demo_line(),
    };
    let multithreaded = RunOptions {
        multithreaded: true,
        ..default()
    };
    let reference = run_line(setup.clone(), &multithreaded);
    print_result(&reference);

    let again = run_line(setup.clone(), &multithreaded);
    println!(
        "multithreaded executor, second run: {}",
        same(&again, &reference)
    );

    let shuffled: Vec<RunResult> = (1..=8)
        .map(|shuffle_seed| {
            let options = RunOptions {
                shuffle_seed: Some(shuffle_seed),
                ..default()
            };
            run_line(setup.clone(), &options)
        })
        .collect();
    let identical = shuffled.iter().filter(|r| **r == reference).count();
    println!("one thread, shuffle seeds 1 to 8:    {identical} of 8 identical");
}
```

```text
== one stream per purpose, under different schedules ==
run seed 7, streams keyed on names, 8 h after a 1 h warm-up
station  cycles  scrapped  failures  busy  down
Saw         511         1         6   89%   11%
Mill        508         6         1   83%    4%
Drill       497         4         1   73%    1%
line: 493 good parts, 61.6 per hour, 8.09 parts in progress on average
multithreaded executor, second run: identical
one thread, shuffle seeds 1 to 8:    8 of 8 identical
```

The comparison is with `==` on the whole result, floating-point sums included. To make
sure the shuffle really reorders the two unordered systems, the test
`a_shared_generator_makes_results_depend_on_the_schedule` in `tests/streams.rs` adds two
more systems to the same set that both draw from the global generator; under sixteen
shuffle seeds they produce more than one outcome. With one generator per purpose, the
line does not care.

The library's `build_app` sets up each run with the kind of clock Volume 1's batch
runner uses, `TimeUpdateStrategy::FixedTimesteps`: with 3,600 one-second steps per
update (the batch runner takes 7,200 half-second ones), one `update` simulates an
hour. One detail of that clock is worth knowing before you count hours:

```rust
/// Updates the app until the fixed clock has reached `hours` of simulated
/// time. Count simulated time, not updates: the first update only starts
/// the clock (and runs `Startup`), it does not run a single fixed step.
pub fn run_until(app: &mut App, hours: u32) {
    let target = Duration::from_secs(u64::from(hours) * 3600);
    while app.world().resource::<Time<Fixed>>().elapsed() < target {
        app.update();
    }
}
```

The first update records the starting instant and advances nothing, so a loop of eight
updates simulates seven hours. Volume 1's batch runner and the twin's tests loop on the
simulated time for exactly this reason.

### Simulated sensors

Version 2 of the twin will have simulated sensors (Chapter 6): an ideal value from the
model, plus the imperfections of a real device, noise, quantization, delay, dropouts and
stuck values. Each imperfection is random, and each sensor is a source of randomness of
its own. `ch02_sensor_noise` makes the point with a wash bath, whose temperature drops
when cold parts arrive at random and recovers under the machine's own heater control,
and one temperature sensor, `TT-201`:

```rust
/// The imperfections of a temperature sensor.
#[derive(Clone, Copy, Debug)]
struct SensorModel {
    /// Time between samples, in seconds.
    period_s: f64,
    /// Standard deviation of the measurement noise, in kelvin.
    noise_sd: f64,
    /// Smallest step the sensor reports (quantization), in kelvin.
    resolution: f64,
    /// Probability that a sample is lost.
    dropout: f64,
}

impl SensorModel {
    const fn new(period_s: f64, noise_sd: f64, resolution: f64, dropout: f64) -> Self {
        Self {
            period_s,
            noise_sd,
            resolution,
            dropout,
        }
    }

    /// One sample: `None` if it was lost. Each sample draws the same amount of
    /// randomness whatever the settings.
    fn read(&self, true_value: f64, rng: &mut ChaCha8Rng) -> Option<f64> {
        let lost = rng.random_bool(self.dropout);
        let noise: f64 = rng.sample(StandardNormal);
        if lost {
            return None;
        }
        let measured = true_value + self.noise_sd * noise;
        Some((measured / self.resolution).round() * self.resolution)
    }
}

/// A simulated sensor: an entity of its own, with a stream of its own.
#[derive(Component)]
struct TemperatureSensor {
    model: SensorModel,
    until_sample_s: f64,
    samples: u32,
    lost: u32,
    max_error: f64,
}
```

A sensor has one source of randomness, so it holds a plain `ChaCha8Rng`, seeded from
the run seed and its tag (`stream_rng(RUN_SEED, "TT-201", "noise")`); the bath holds a
`PartsRng` seeded from `"Wash"` and `"parts"`. `read` draws a dropout decision and a
normal noise value on every call, whatever the settings, so a noisier sensor consumes
exactly the same numbers as a quiet one. To show what goes wrong otherwise, the
sampling system can take its numbers from the plant's stream instead:

```rust
fn sample_sensor(
    time: Res<Time>,
    source: Res<NoiseSource>,
    bath: Single<(&Bath, &mut PartsRng)>,
    mut sensors: Query<(&mut TemperatureSensor, &mut ChaCha8Rng)>,
) {
    let (bath, mut plant_rng) = bath.into_inner();
    for (mut sensor, mut own_rng) in &mut sensors {
        sensor.until_sample_s -= time.delta_secs_f64();
        if sensor.until_sample_s > 0.0 {
            continue;
        }
        sensor.until_sample_s += sensor.model.period_s;
        let rng: &mut ChaCha8Rng = match *source {
            NoiseSource::OwnStream => &mut own_rng,
            NoiseSource::PlantStream => &mut plant_rng,
        };
        sensor.samples += 1;
        match sensor.model.read(bath.temperature, rng) {
            None => sensor.lost += 1,
            Some(reading) => {
                let error = (reading - bath.temperature).abs();
                sensor.max_error = sensor.max_error.max(error);
            }
        }
    }
}
```

The program runs the bath for eight hours once per sensor, with three sensors: an
ideal one, a typical one, and a cheap transmitter that reports every five seconds. The
middle columns describe the plant (parts washed, mean and minimum temperature in °C),
the last ones the sensor (samples, samples lost, and the largest difference between a
reading and the true temperature, in kelvin):

```text
Wash bath, 8 h, run seed 7, temperature sensor TT-201

the sensor draws from its own stream
sensor   every noise  step lost | parts mean T min T | samples lost error
ideal      1 s   0.0  0.01   0% |   737  59.59 56.56 |   28800    0  0.00
typical    1 s   0.2  0.10   1% |   737  59.59 56.56 |   28800  273  0.91
cheap      5 s   0.5  0.50   5% |   737  59.59 56.56 |    5761  294  1.95
the plant did exactly the same in every row: yes

the sensor draws from the plant's stream
sensor   every noise  step lost | parts mean T min T | samples lost error
ideal      1 s   0.0  0.01   0% |   692  59.62 56.86 |   28800    0  0.00
typical    1 s   0.2  0.10   1% |   692  59.62 56.86 |   28800  317  0.87
cheap      5 s   0.5  0.50   5% |   722  59.60 56.91 |    5761  312  2.01
the plant did exactly the same in every row: no
```

With its own stream, the sensor cannot change the plant: 737 parts in every row, to
the last bit of the mean temperature. With the plant's stream, look at the first two
rows: the plant agrees with itself, although the sensor got noisier, because both
sensors sample every second and draw the same numbers. Only the cheap transmitter,
which samples five times less often, consumes fewer numbers, and the bath sees 722
parts instead of 692. A test that compared only the first two sensors would have
passed. Sharing a stream is not always visible; it is always a risk.

The heater here acts on the true temperature, because it is part of the plant. When a
controller reads the simulated sensor (Chapter 19), sensor noise reaches the plant
through the controller, and that is a real effect you want to measure. Separate
streams make sure it is the only one.

## Version 2 against Volume 1

Volume 1's twin has a test that runs the same seed twice and expects identical results.
Version 2 keeps that test for itself. Between the two versions no such test can exist:
different seed derivations and separate streams per purpose mean that seed 42 names a
different run in each. The question becomes whether the two models describe the same
line, that is, whether the means of their throughput, lead times and work in progress
agree within a margin. (Volume 1's line OEE is throughput times a constant, the
bottleneck's ideal cycle time, so it needs no test of its own.)

Within one version, the exact tests stay: same seed, same result, also under a
shuffled schedule, as `tests/streams.rs` checks for the chapter's line; and
distribution tests for the samplers, such as the test in the same file that draws
200,000 cycle times and checks their mean and coefficient of variation.

The method is the standard one for stochastic simulations, and it has five steps.

1. **Fix the question before running anything.** For each key figure, choose an
   *equivalence margin*: the largest difference that would not change any decision
   you make with the model. Two percent of throughput is a statement an engineer can
   defend; "no significant difference" is not, because a small enough experiment
   never finds one. Fix the significance level too: the usual 5 % per one-sided test.
2. **Run independent replications.** Each replication is a separate run with its own
   seed, a warm-up that is discarded (the line starts empty, or with the twin's
   initial parts, which is not its usual state), and a measured period, here an
   eight-hour shift. One replication yields one value per key figure; replications
   are independent because their seeds differ, and ChaCha turns different seeds into
   unrelated streams.
3. **Size the experiment from a pilot.** A few replications estimate the spread of each
   key figure, and the spread decides how many replications the margin needs.
4. **Estimate each model's mean with a confidence interval**, and the difference of the
   means with Welch's interval, which does not assume that both models vary equally.
5. **Test equivalence.** The two models are equivalent within the margin if the 90 %
   interval of the difference lies entirely inside plus or minus the margin. This is
   the *two one-sided tests* procedure (TOST): each end of the interval is a test at
   5 %.

The difference between step 5 and the usual significance test is the direction of the
burden of proof. A significance test asks whether the data contradict "no
difference", and too few replications make it answer "no" by default. The
equivalence test asks whether the data support "a difference smaller than the margin",
and too few replications make it answer "not shown". Ignorance cannot pass for
agreement.

The statistics fit in a page of Rust in `src/stats.rs`, with textbook approximations
for the quantiles of the normal and Student's t distributions:

```rust
/// The mean of `n` independent replications and its sample standard deviation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Estimate {
    pub n: usize,
    pub mean: f64,
    pub sd: f64,
}

impl Estimate {
    pub fn of(samples: &[f64]) -> Self {
        let n = samples.len();
        assert!(n >= 2, "an estimate needs at least two replications");
        let mean = samples.iter().sum::<f64>() / n as f64;
        let squares = samples.iter().map(|x| (x - mean).powi(2)).sum::<f64>();
        Self {
            n,
            mean,
            sd: (squares / (n - 1) as f64).sqrt(),
        }
    }

    /// Standard error of the mean.
    pub fn se(&self) -> f64 {
        self.sd / (self.n as f64).sqrt()
    }

    /// Half-width of the two-sided confidence interval of the mean.
    pub fn half_width(&self, confidence: f64) -> f64 {
        t_quantile(0.5 + confidence / 2.0, (self.n - 1) as f64) * self.se()
    }
}
```

```rust
/// The difference `b - a` of two means from independent samples.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Difference {
    pub mean: f64,
    pub se: f64,
    /// Welch-Satterthwaite degrees of freedom.
    pub df: f64,
}

impl Difference {
    /// Welch's method: no assumption that both models have the same variance.
    pub fn welch(a: &Estimate, b: &Estimate) -> Self {
        let (va, vb) = (a.se().powi(2), b.se().powi(2));
        let df = (va + vb).powi(2)
            / (va.powi(2) / (a.n - 1) as f64 + vb.powi(2) / (b.n - 1) as f64);
        Self {
            mean: b.mean - a.mean,
            se: (va + vb).sqrt(),
            df,
        }
    }

    /// Paired samples (the same seeds, common random numbers): the mean of
    /// the differences of corresponding replications.
    pub fn paired(differences: &Estimate) -> Self {
        Self {
            mean: differences.mean,
            se: differences.se(),
            df: (differences.n - 1) as f64,
        }
    }

    /// Two-sided confidence interval of the difference.
    pub fn interval(&self, confidence: f64) -> (f64, f64) {
        let half = t_quantile(0.5 + confidence / 2.0, self.df) * self.se;
        (self.mean - half, self.mean + half)
    }

    /// Equivalence test (two one-sided tests at level `alpha`): the models are
    /// declared equivalent if the `1 - 2 alpha` interval lies inside
    /// `[-margin, margin]`.
    pub fn equivalent(&self, margin: f64, alpha: f64) -> bool {
        let (low, high) = self.interval(1.0 - 2.0 * alpha);
        -margin < low && high < margin
    }
}
```

The number of replications comes from the normal approximation for an equivalence test
whose true difference is zero:

```rust
/// Replications per model for an equivalence test with the given margin,
/// level `alpha` and power, when the true difference is zero and each model's
/// results have standard deviation `sd` (normal approximation).
pub fn replications_needed(sd: f64, margin: f64, alpha: f64, power: f64) -> usize {
    let z = normal_quantile(1.0 - alpha) + normal_quantile(0.5 + power / 2.0);
    (2.0 * (z * sd / margin).powi(2)).ceil() as usize
}
```

In formulas, with standard deviation $s$, margin $\delta$, level $\alpha$ and power
$1 - \beta$, each model needs

$$n = 2 \left( \frac{(z_{1-\alpha} + z_{1-\beta/2})\, s}{\delta} \right)^2$$

replications. The margin enters squared: halving it quadruples the experiment.

Three remarks complete the method. **Pairing is not available.** Within one model,
common random numbers let you compare two configurations seed by seed; between two
models whose streams differ, seed 1 means unrelated inputs in each, so the samples are
independent and only Welch's interval applies. **Several key figures need no
correction**: if equivalence is claimed only when every figure passes its own test, the
overall chance of a false claim stays at the level of one test (the intersection-union
principle). **Little's law** (Volume 1, Chapter 27) checks each model on its own: the
average work in progress must equal throughput times lead time in both, whatever the
comparison says.

## Putting it together: two versions of one line

`ch02_replications` applies the method to two versions of the chapter's line that
differ only in their seeding scheme: version A forks its streams in line order, version
B keys them on names. They are the same model, so they ought to be equivalent, and they
can never agree run for run, the situation of the twin's two versions in miniature.
The plan comes first, in constants:

```rust
/// Decided before any run: two versions within 2 % of throughput lead to the
/// same decisions about this line.
const MARGIN: f64 = 0.02;
/// Level of each one-sided test: the equivalence test uses a 90 % interval.
const ALPHA: f64 = 0.05;
/// Chance of declaring equivalence when the versions really are equivalent.
const POWER: f64 = 0.8;
const PILOT: u64 = 20;
```

The pilot runs twenty replications of each version, on seeds the main experiment does
not use, and sizes the experiment from the larger spread:

```rust
let a = |seeds| replicate(Seeding::ForkInLineOrder, demo_line(), seeds, &options);
let b = |seeds| replicate(Seeding::KeyedOnNames, demo_line(), seeds, &options);
let (pilot_a, pilot_b) = (a(1001..=1000 + PILOT), b(1001..=1000 + PILOT));
let sd = pilot_a.sd.max(pilot_b.sd);
let margin = MARGIN * pilot_a.mean;
let n = replications_needed(sd, margin, ALPHA, POWER) as u64;
println!(
    "pilot, {PILOT} replications each: sd {:.2} (A), {:.2} (B) parts/h",
    pilot_a.sd, pilot_b.sd
);
println!(
    "replications needed for {:.0} % power: {n} per version\n",
    POWER * 100.0
);
```

Then come the replications themselves and the verdict:

```rust
let version_a = a(1..=n);
let version_b = b(1..=n);
println!("version                  runs  throughput, 95 % CI");
print_estimate("A  forked in line order", &version_a);
print_estimate("B  keyed on names", &version_b);
report(&Difference::welch(&version_a, &version_b), version_a.mean);
```

```rust
fn report(difference: &Difference, reference: f64) {
    let margin = MARGIN * reference;
    let (low, high) = difference.interval(1.0 - 2.0 * ALPHA);
    println!(
        "difference {:+.2}, 90 % CI ({low:+.2}, {high:+.2}), margin +/- {margin:.2}",
        difference.mean
    );
    let verdict = if difference.equivalent(margin, ALPHA) {
        "yes"
    } else {
        "no"
    };
    println!("equivalent within {:.0} %: {verdict}", MARGIN * 100.0);
}
```

Hundreds of eight-hour runs are cheap when each runs in an app of its own on a worker
thread, exactly as in the parameter sweep of Volume 1, Chapter 11:

```rust
/// Runs one line per setup on worker threads and returns the results in the
/// order of `setups`. Every run is an app of its own (Volume 1, Chapter 11).
pub fn run_replications(setups: &[LineSetup], options: &RunOptions) -> Vec<RunResult> {
    let workers = std::thread::available_parallelism().map_or(4, |n| n.get());
    let next = AtomicUsize::new(0);
    let mut results: Vec<Option<RunResult>> = vec![None; setups.len()];
    std::thread::scope(|scope| {
        let handles: Vec<_> = (0..workers)
            .map(|_| {
                scope.spawn(|| {
                    let mut done = Vec::new();
                    loop {
                        let job = next.fetch_add(1, Ordering::Relaxed);
                        let Some(setup) = setups.get(job) else { break };
                        done.push((job, run_line(setup.clone(), options)));
                    }
                    done
                })
            })
            .collect();
        for handle in handles {
            for (job, result) in handle.join().expect("a worker panicked") {
                results[job] = Some(result);
            }
        }
    });
    results.into_iter().map(Option::unwrap).collect()
}
```

Each app also switches all five fixed-step schedules, not only `FixedUpdate`, to the
single-threaded executor (`build_app` in `src/line.rs`): four of them hold none of the
line's systems, only one small system of Bevy's own in `FixedPostUpdate`, run 3,600
times per update, and coordinating threads for so little made a run about five times
slower. The whole program takes about ten seconds on the author's machine:

```sh
cargo run -p ch02-randomness --example ch02_replications
```

```text
Throughput of 8 h shifts after a 1 h warm-up; margin fixed in advance: +/- 2 %

pilot, 20 replications each: sd 4.77 (A), 4.43 (B) parts/h
replications needed for 80 % power: 257 per version

version                  runs  throughput, 95 % CI
A  forked in line order   257  61.87 +/- 0.46
B  keyed on names         257  61.64 +/- 0.49
difference -0.22, 90 % CI (-0.78, +0.34), margin +/- 1.24
equivalent within 2 %: yes

B  saw cycle 50 -> 55 s  257  56.39 +/- 0.44
difference -5.48, 90 % CI (-6.01, -4.95), margin +/- 1.24
equivalent within 2 %: no

What if saw repairs took 6 min instead of 10? (257 runs each)
                   gain, 95 % CI    standard error
same seeds         +2.48 +/- 0.21   0.106
independent seeds  +3.00 +/- 0.58   0.296
```

Read it from the top. An eight-hour shift is a noisy measurement: in the pilot, the
standard deviation of throughput between shifts is 4.4 to 4.8 parts per hour, 7 to 8 %
of the mean, largely because of the Saw's breakdowns, which come in a handful per shift
and last ten minutes on average. A margin of 2 % therefore needs 257 shifts per
version, sized from the larger of the two. Thirty
shifts, a number that sounds generous, would only support a margin of about 6 %.

The two versions differ by 0.22 parts per hour, and the 90 % interval of the difference
lies well inside the margin of 1.24: equivalent within 2 %. A line whose saw blade has
worn, ten percent slower per cycle, is tested against the same reference with the same
number of replications, and the test does what it should: its interval lies entirely
outside the margin.

The last block measures common random numbers. The question is what faster repairs at
the Saw would gain. With the same seeds, the n-th cycle time, the n-th quality check and
the n-th failure decision of every station are the same in both configurations, and each
of the Saw's repairs is 0.6 times as long, since the exponential sampler scales one
draw by the mean. Each pair of runs differs only by the change, so the differences
vary little, and the gain is known to within 0.21 parts per hour. With independent
seeds the same number of runs gives an interval almost three times as wide; matching
the paired precision would take about eight times as many runs. This is the payoff of
common random numbers, and one stream per purpose is what guarantees them. A single
stream per station happens to survive this particular change at the Saw, because
shorter repairs do not change how many numbers the Saw draws per cycle. Downstream it
does not quite: parts arrive at other times, and a station that waits for its next
part draws that part's cycle time after the quality check instead of before it. A
change in how often the Saw fails breaks the Saw's own stream too: every failure adds
a repair to draw, and every number after it moves to another purpose. Exercise 1
measures what that costs.

## The twin, version 2

In this chapter's piece of the twin, `bevy_rand` replaces Volume 1's `StationRng`, and
the line gets one stream per source of randomness. The new code is in
`code/crates/twin2-core/src/random.rs`; `config.rs`, `sim.rs` and `lib.rs` of the same
crate change to use it. The seed function is the one of this chapter's library,
`stream_seed`, and a test pins the same value in both crates, so a seed computed in
one is the seed computed in the other. Each station gets the four purpose components
of the chapter's line, collected in a bundle; the first station also gets a fifth
stream, `OrdersRng`, for the due dates that Chapter 4 gives the parts it releases. The
`type_path` attribute is Chapter 3's: it gives every saved type a short name that does
not change when the code moves, `twin::CycleTimeRng` in a scenario file.

```rust
/// A station's processing times.
#[derive(Component, Reflect, Clone, Debug, PartialEq, Deref, DerefMut)]
#[reflect(Component)]
#[type_path = "twin"]
pub struct CycleTimeRng(pub ChaCha8Rng);

/// A station's quality check: scrapped or good.
#[derive(Component, Reflect, Clone, Debug, PartialEq, Deref, DerefMut)]
#[reflect(Component)]
#[type_path = "twin"]
pub struct QualityRng(pub ChaCha8Rng);

/// A station's operating time between failures.
#[derive(Component, Reflect, Clone, Debug, PartialEq, Deref, DerefMut)]
#[reflect(Component)]
#[type_path = "twin"]
pub struct FailureRng(pub ChaCha8Rng);

/// A station's repair times.
#[derive(Component, Reflect, Clone, Debug, PartialEq, Deref, DerefMut)]
#[reflect(Component)]
#[type_path = "twin"]
pub struct RepairRng(pub ChaCha8Rng);

/// The due dates of the parts the first station releases (Volume 2,
/// Chapter 4). Drawn only when the line gives parts due dates, so a line
/// without them draws exactly the numbers it drew before.
#[derive(Component, Reflect, Clone, Debug, PartialEq, Deref, DerefMut)]
#[reflect(Component)]
#[type_path = "twin"]
pub struct OrdersRng(pub ChaCha8Rng);

/// The four streams of a station, keyed on the run seed and its name.
#[derive(Bundle, Clone, Debug)]
pub struct StationStreams {
    pub cycle_time: CycleTimeRng,
    pub quality: QualityRng,
    pub failure: FailureRng,
    pub repair: RepairRng,
}

impl StationStreams {
    /// The streams of the station named `station` in the run `run_seed`.
    pub fn new(run_seed: u64, station: &str) -> Self {
        let stream = |purpose| stream_rng(run_seed, station, purpose);
        Self {
            cycle_time: CycleTimeRng(stream(purpose::CYCLE_TIME)),
            quality: QualityRng(stream(purpose::QUALITY)),
            failure: FailureRng(stream(purpose::FAILURE)),
            repair: RepairRng(stream(purpose::REPAIR)),
        }
    }
}
```

`spawn_line`, the exclusive system that builds the line when the twin becomes ready and
whenever the line is rebuilt (Chapter 1), keys each station's streams on the run seed of
the line configuration and the station's name:

```rust
for (index, station) in config.stations.iter().enumerate() {
    // Four streams keyed on the run seed and the station's name: adding a
    // station leaves the streams of every other station unchanged.
    let mut streams = StationStreams::new(config.seed, &station.name);
    let first_failure = sample_life(&mut streams.failure.0, &station.params);
    let entity = world
        .spawn((
            Name::new(station.name.clone()),
            Station { index },
            station.params.clone(),
            Reliability {
                until_failure_s: first_failure,
                ..default()
            },
            streams,
            Placement {
                floor: Vec3::new(station.position.x, 0.0, station.position.y),
                size,
            },
            StationOf(line),
        ))
        .id();
```

The first time to failure comes from the failure stream, like every later one.
`sample_life` is Chapter 4's: for a station without wear, it draws the exponential
life of Volume 1's model, with this chapter's `sample_exponential`; a station that
wears gets a Weibull life with the same mean. The rule of Chapter 1 for configuration
changes decides the rest. A new cycle time or MTBF is patched into the running line,
and the streams go on. A new seed, or a station added or removed, is a structural
change: the line is rebuilt as a new run, and every station's streams start again from
their seeds, so a rebuilt line with an extra station sees the same random inputs at
every station it had before. The plant file's `seed` is the run seed;
`twin2-headless --seed` replaces it.

The model's plugin (`TwinModelPlugin`, which `TwinCorePlugin` includes since Chapter 3)
also adds `EntropyPlugin::<ChaCha8Rng>`, unless the application added it already. The
plugin registers the generator for reflection and serialization, and its global
generator is reseeded from the run seed whenever `spawn_line` builds a line:

```rust
/// Every run starts the global generator from the run seed. Entities that
/// appear during a run without a name of their own fork their streams from
/// it, in the order the simulation creates them.
fn reseed_global_generator(world: &mut World, run_seed: u64) {
    let mut global = world.query_filtered::<Entity, With<GlobalRng>>();
    let Ok(global) = global.single(world) else {
        return;
    };
    // The seed's hook inserts the new generator with a command: apply it.
    world
        .entity_mut(global)
        .insert(RngSeed::<ChaCha8Rng>::from_seed(global_seed(run_seed)));
    world.flush();
}
```

Nothing in the twin forks from the global generator yet. It is there for the entities
that later chapters create during a run without a name of their own, so that their
streams, too, depend only on the run seed and the order of events, as long as the
systems that fork from it are ordered with each other.

In `sim.rs`, each system takes the streams it uses: `fail_and_repair` a `FailureRng` and
a `RepairRng`, `advance_work` a `QualityRng`, and the transfer step a `CycleTimeRng`
when a station picks up its next part (and the first station's `OrdersRng` when the line
gives its parts due dates). The samplers keep Volume 1's names and signatures, and
`rand_distr` now does the work:

```rust
/// Exponentially distributed duration with the given mean (memoryless:
/// the classic model for time between failures).
pub fn sample_exponential(rng: &mut impl Rng, mean: f32) -> f32 {
    Exp::new(1.0 / mean).expect("a positive mean").sample(rng)
}

/// Log-normally distributed duration with the given mean and coefficient
/// of variation: always positive and right-skewed, like real cycle times.
pub fn sample_lognormal(rng: &mut impl Rng, mean: f32, cv: f32) -> f32 {
    if cv <= 0.0 {
        return mean;
    }
    LogNormal::from_mean_cv(mean, cv)
        .expect("a positive mean")
        .sample(rng)
}
```

Refactoring 11 asks for random state that a saved scenario restores. The stream
components derive `Reflect` and carry no `RngSeed`, so they are written and read like
any other component, and Chapter 3's list of saved components names them; the test
`streams_continue_after_a_round_trip_through_a_saved_world` in
`code/crates/twin2-core/tests/streams.rs` writes every station's streams to RON in the
middle of a run and checks that they come back equal. The global generator's entity
does carry an `RngSeed`; a scenario leaves it out. Chapter 3's branches of a saved
scenario use the naming scheme once more: a branch replaces every station's streams
with `StationStreams::new(branch_seed, name)`, so each branch draws new random inputs
from the saved state, and two branches with the same seed draw the same ones. The same
file tests that the streams are keyed on names (inserting a station keeps the others'
streams), that every run reseeds the global generator, and that shuffled schedules
give identical results. The test that matters most for experiments checks common
random numbers in the twin itself:

```rust
#[test]
fn a_new_scrap_rate_leaves_the_repair_times_alone() {
    let (low, completed_low) = repairs_with_scrap_rate(0.01);
    let (high, completed_high) = repairs_with_scrap_rate(0.05);
    // The two runs really differ...
    assert_ne!(completed_low, completed_high);
    // ...but the Mill's n-th repair takes exactly as long in both, because
    // repairs have a stream of their own.
    let common = low.len().min(high.len());
    assert!(common >= 10, "expected many failures, got {common}");
    assert_eq!(low[..common], high[..common]);
}
```

With Volume 1's single stream per station, the Mill's repairs would shift as soon as
the first scrapped part changed its timing. Now they cannot: the twin's 48-hour run
records the Mill's repair times through the `StationFailed` observer, and the common
part of both lists is identical. The earlier tests of `twin2-core` still pass, with one
change: `throughput_is_limited_by_the_bottleneck` bounds 24 hours of seed 42 from below,
and the new streams gave 48.6 parts per hour, just under the bound of 49.1. Volume 1's
own twin ranged from 46.5 to 58.8 over 24 seeds, so the bound had held by luck; the test
now measures 72 hours.

The headless twin runs as before, with different numbers (`--report` prints the plain
report; in a terminal, the binary otherwise shows Chapter 15's dashboard):

```sh
cargo run -p twin2-app --bin twin2-headless -- --hours 8 --seed 42 --report
```

```text
Plant line1: Line 1 - pump housings, 5 stations, loaded in 0.01 s
Simulated 8 h (seed 42) in 2.20 s of wall time: 13067x real time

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

Volume 1, Chapter 27 printed 478 good parts and 59.8 parts per hour for the same seed.
This shift was a bad one for the Mill: seven failures and 13.4 % downtime. Whether
version 2 is worse than Volume 1, or seed 42 simply names an unlucky shift in it, one
run cannot tell.

### The comparison

`ch02_compare_twins` answers with the method of this chapter. Volume 1's twin stays in
Volume 1's workspace; a script builds its `twin-headless` there, runs it once per seed
for nine simulated hours, and collects the hourly rows of every run into one table:

```sh
sh crates/ch02-randomness/scripts/volume1_runs.sh 9 1001-1020 1-300 \
  > crates/ch02-randomness/assets/volume1_twin_runs.csv
```

The file in the crate was made with exactly this command: 320 runs, 2,880 rows, 52 KB,
a few minutes with Volume 1's debug build. The program runs version 2 in-process, from
`LineConfig::default()` with each seed, which is the same demo line. The plan, again, is
fixed first:

```rust
/// Each replication: a warm-up that is discarded, then one shift.
const WARMUP_HOURS: usize = 1;
const HOURS: usize = 8;
/// Seeds of the pilot; the main experiment uses seeds 1, 2, 3, ...
const PILOT: RangeInclusive<u64> = 1001..=1020;
const ALPHA: f64 = 0.05;
const POWER: f64 = 0.8;

/// The key figures and their margins, fixed before any run.
const FIGURES: [(&str, f64); 3] = [
    ("throughput, parts/h", 0.02),
    ("lead time, min", 0.05),
    ("WIP, parts", 0.05),
];
```

Both twins are measured by one function, from the same hourly rows; version 2's rows
are even rounded to the two decimals of Volume 1's CSV file before they are measured:

```rust
/// The key figures of one replication, measured over the hours after the
/// warm-up: throughput, the average lead time of the parts completed in
/// those hours, and the average of the hourly WIP snapshots.
fn measure(rows: &[HourRow]) -> [f64; 3] {
    let (start, end) = (WARMUP_HOURS, WARMUP_HOURS + HOURS);
    let window = &rows[start..end];
    let completed = |hours: usize| rows[..hours].iter().map(|r| r.good).sum::<u64>();
    // The history holds the average lead time since the start of the run;
    // the average times the number of parts gives the sum of lead times.
    let lead_time_sum = |hours: usize| match hours {
        0 => 0.0,
        _ => rows[hours - 1].avg_lead_time_min * completed(hours) as f64,
    };
    let parts = (completed(end) - completed(start)) as f64;
    [
        parts / HOURS as f64,
        (lead_time_sum(end) - lead_time_sum(start)) / parts,
        window.iter().map(|r| r.wip).sum::<f64>() / HOURS as f64,
    ]
}
```

The work in progress is the average of the hourly snapshots, the only WIP figure the
CSV file holds; Volume 1's line OEE is throughput times a constant and needs no test of
its own. The rest of the program is `ch02_replications` again: a pilot of twenty
replications per model sizes the experiment, then Welch's interval and the equivalence
test decide, figure by figure.

```sh
cargo run -p ch02-randomness --example ch02_compare_twins
```

```text
Version 2 of the twin against Volume 1's twin, demo line
each replication: 8 h after a 1 h warm-up
margins fixed in advance: throughput 2 %, lead time 5 %, WIP 5 %

pilot, 20 replications each; replications needed for 80 % power:
  throughput 269, lead time 40, WIP 34 -> 269 per model

throughput, parts/h   Volume 1 54.55 +/- 0.45   version 2 54.88 +/- 0.49
  difference +0.34, 90 % CI (-0.22, +0.89), margin +/- 1.09: equivalent
lead time, min        Volume 1 9.50 +/- 0.08   version 2 9.45 +/- 0.07
  difference -0.05, 90 % CI (-0.14, +0.04), margin +/- 0.48: equivalent
WIP, parts            Volume 1 8.87 +/- 0.08   version 2 8.94 +/- 0.09
  difference +0.07, 90 % CI (-0.03, +0.17), margin +/- 0.44: equivalent

269 replications each; equivalent on every figure: yes
```

Version 2 describes the same line as Volume 1's twin: on all three figures, the 90 %
interval of the difference lies inside the margin fixed before the first run, so by the
intersection-union principle the joint claim holds at the 5 % level. Throughput decides
the size of the experiment, as it did for the chapter's line. A typical shift delivers
about 55 parts per hour in both versions, well below the 59.8 of Volume 1's seed 42:
that number, too, was a good shift rather than a typical one. Version 2 in this
comparison is the `twin2-core` of Part I: `TwinCorePlugin` now also runs the
signal layer of Chapter 6, and the plant asks the controllers of Chapter 4 at its
decision points. With no controller installed, the plant keeps Volume 1's behavior, and
the result has not changed since this chapter's piece of the twin. The program takes
about fifteen seconds on the author's machine, because the 269 replications of version 2
run on worker threads. Chapter 20 repeats the comparison for the complete twin.

## When not to use bevy_rand

- **A sequential batch program with one source of randomness.** A Monte Carlo
  integration or a bootstrap in a plain loop needs a seeded `ChaCha8Rng` in a local
  variable, not an ECS. Nothing is gained by making the generator a component.
- **Millions of agents, or the GPU.** A generator per entity costs its state, 320 bytes
  for ChaCha8, and the draws of one agent must happen in order. Counter-based
  randomness, a hash of seed, entity index, step and purpose (the tip in Volume 1,
  Chapter 11), keeps no state at all, and any draw can be recomputed without replaying
  the ones before it. It is also the usual way to get random numbers in a compute
  shader, such as those of Volume 1, Chapter 25.
- **Randomness that does not affect results.** The jitter of a particle effect or the
  color of a debug marker can use `rand::rng()`. Keep it out of anything you measure,
  so that it cannot shift a stream.
- **Named entities that never change.** If a model's sources of randomness are fixed
  and named, `RngSeed`, forking and links add little to a function that derives a
  generator from a name. The twin uses `bevy_prng`'s generators and the plugin's
  registration and global generator, and leaves the seed relationships to entities
  that come and go.

## Common pitfalls

- **Default seeds are random.** `EntropyPlugin::default()`, `RngSeed::default()` and
  the generators' `Default` all seed from entropy. A simulation must call `with_seed`
  or derive every seed itself.
- **An unfiltered query matches the global generator.** `Query<&mut ChaCha8Rng>` also
  returns the `GlobalRng` entity, and a system with an unfiltered `Single` is skipped
  once there are two generators. Filter with `With<GlobalRng>` or with a marker of
  your own.
- **Forking in query order.** Forks consume the parent's output; fork in a fixed order,
  or derive seeds from names.
- **Saving a seed next to its generator.** On load, the seed's hook rebuilds the
  generator from the seed and the stream starts over. Save the generator, not the
  `RngSeed`.
- **JSON for ChaCha state.** It serializes, but it does not deserialize. Use RON or a
  binary format.
- **`DefaultHasher` for seeds.** Its output may change with the Rust release; use a
  hash with a fixed definition.
- **Counting updates instead of simulated time.** With `TimeUpdateStrategy`, the first
  update advances the clock by nothing.
- **Concluding "the same" from a test that found no difference.** Fix a margin and test
  equivalence.

## Summary

- `bevy_prng`'s generators are components with reflection and serde support;
  `EntropyPlugin` registers an algorithm and spawns the global generator as an entity
  marked `GlobalRng`.
- `RngSeed` is an immutable component whose hook creates the generator; inserting a new
  seed reseeds it, and the same seed replays the stream.
- Forking is deterministic but order-dependent. Fork entities that appear during a run;
  key the seeds of named entities on their names, so that inserting one does not
  shift the others.
- Links (`RngSource`, `RngLinks`) let one reseed of a source reseed every target, in
  link order.
- A saved generator needs its state, not its seed; do not save `RngSeed` next to its
  generator, and do not store ChaCha state as JSON.
- ChaCha8 is the volume's generator: 320 bytes, fast enough, unrelated streams for any
  two keys, identical to Volume 1's numbers, and completely serializable.
- One stream per source of randomness gives common random numbers: configurations
  differ only where they really differ, and comparisons need far fewer replications.
- Two models that cannot match run for run are compared statistically: independent
  replications after a warm-up, Welch's interval for the difference, and an equivalence
  test against a margin fixed in advance.

## Exercises

1. **One stream per station.** Give the line's stations a single generator again, used
   by `advance`, `inspect` and `wear`, and repeat the common-random-numbers comparison
   of `ch02_replications` twice: for faster repairs, and for fewer failures (the Saw's
   MTBF from 1.5 to 2 hours). Which what-if loses precision, and why?
   *Hint:* `inspect` and `wear` then conflict, so chain them. A change that only
   rescales a draw keeps the streams aligned; a change in the number of draws does not.
   In the author's runs, the paired standard error grew by about 40 % for the MTBF
   change, and not at all for the repair times.
2. **Streams by number.** Build a variant of `Seeding::KeyedOnNames` that uses one key
   per station and Volume 1's stream numbers for the purposes (0 to 3). Check that
   inserting a station still leaves the other stations' streams unchanged.
   *Hint:* derive the key from the name with `stream_seed`, build a
   `chacha20::ChaCha8Rng`, call `set_stream`, and convert it with `ChaCha8Rng::from`.
3. **A stuck sensor.** Add stuck values to `SensorModel`: with a small probability per
   sample, the sensor freezes for an exponentially distributed time. Make sure that a
   change of the stuck probability leaves the noise of every other sample unchanged.
   *Hint:* draw the stuck decision and the duration on every sample, even when the
   sensor is not getting stuck, or give stuck values a stream of their own.
4. **A second key figure.** Extend `ch02_replications` to test the average work in
   progress as well, with a margin of 10 %. How many replications does it need, and
   does the claim "equivalent on both" hold?
   *Hint:* WIP spreads far more than throughput between shifts; compute
   `replications_needed` for each figure and run the larger number.
5. **Seeds in the log.** Make the line log each station's four stream seeds at startup,
   so that a run can be reproduced from its log alone.
   *Hint:* with keyed seeds, `stream_seed(run_seed, name, purpose)` is the record;
   with forked streams, you would have to fork `RngSeed`s instead of generators to
   have something to print.
