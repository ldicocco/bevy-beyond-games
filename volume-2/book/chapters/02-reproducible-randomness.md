# Chapter 2 · Reproducible Randomness

> [!NOTE]
> **Sketch, 15 October 2026.** Part I, second chapter. Builds on Volume 1, Chapters
> 11 (a hand-built `ChaCha8Rng` per agent), 14 (testing) and 27 (the twin's
> per-station streams), and on Chapter 1. Crates: `bevy_rand` 0.16 with `bevy_prng`
> 0.16. Bevy 0.20 status: both released for 0.20 (9 October); can be written now.
> Plan: Sections 5.1, 8.8, 9.2 and 9.6.

Volume 1 built reproducible randomness by hand, twice. In Volume 1, Chapter 11, the
epidemic model gave each of its ten thousand agents a `ChaCha8Rng` with the
experiment's seed and the agent's index as the stream number, so the numbers an agent
drew depended on nothing but the seed, its index and its own history. In Volume 1,
Chapter 27, the twin did the same for stations with a different derivation: each
station's seed is the master seed mixed with the station's index (`station_seed`),
kept in a `StationRng` component. Both work, and both have tests that prove it.

What they do not do is take part in the rest of the application. `StationRng` does
not derive `Reflect`, so an inspector cannot show it and a saved scenario does not
contain it (Chapter 3). A part spawned in the middle of a run has no agreed way to get
a stream of its own. Reseeding every station for the next replication of a batch run
means finding them all by hand. `bevy_rand` turns generators into ordinary ECS data:
components with reflection and serialization, a global generator that is an entity,
seeds that are components, forking to derive new streams, and relationships that
reseed a group of generators at once.

The second half of the chapter deals with a consequence. Version 2 of the twin draws
its random numbers differently from Volume 1's, so the two will never agree run for
run. That does not make version 2 wrong. It means the comparison has to be
statistical, which is how stochastic models should be compared anyway.

**In this chapter you will learn:**
- what Volume 1's hand-built streams guarantee, and what they leave to you
- how `bevy_rand` represents generators as components and the global generator as an
  entity
- how forking derives new streams, and why the order of forks still matters
- how seeds become data that you can see, save and reseed
- how to choose a generator algorithm for simulation work
- why each source of randomness, simulated sensors included, deserves its own stream
- how to compare two stochastic models that cannot match run for run

## What Volume 1 built

Volume 1, Chapter 11 named three requirements: a seeded generator, an algorithm that
does not change between library versions, and a fixed assignment of random numbers to
the parts of the model that consume them. The first two are a matter of choosing
`ChaCha8Rng` from the `chacha20` crate and seeding it explicitly. The third is where
parallel ECS code bites: a shared generator hands out numbers in whatever order
systems and query iterations happen to run. Per-entity streams fix that, and both of
Volume 1's derivations key the stream on a stable index from the model, never on the
`Entity`, whose value depends on the history of spawns and despawns.

None of this changes in Volume 2. `bevy_rand` does not make randomness reproducible
by itself; it makes the reproducible design convenient, visible and saveable.

## Generators as components

Plan:
- `EntropyPlugin::<ChaCha8Rng>::with_seed(..)` registers an algorithm and creates the
  global generator, an entity with the `GlobalRng` marker, reached with
  `Single<&mut ChaCha8Rng, With<GlobalRng>>`.
- The generators are `bevy_prng` newtypes (`ChaCha8Rng`, `WyRand` and others), enabled
  by cargo features; the raw `chacha20` types of Volume 1 lack Bevy's reflection.
- A generator on an entity is a component, queried like any other; `par_iter_mut`
  stays deterministic, as in Volume 1.
- `rand_core` 0.10 traits with `rand` 0.10's `RngExt`, as in Volume 1 (check); the
  `bevy_reflect` and `serialize` features, on by default, serve the reflection-based
  tools of Volume 1 (Chapters 15 and 17) and saving (Chapter 3).

## Forking, and why order still matters

Forking draws a seed from one generator and starts a new generator with it. It is
deterministic: the same parent state always gives the same child. But it consumes the
parent's output, so the seed a child receives depends on how many forks came before
it. Fork the stations in query order and Volume 1's original problem is back: the
assignment of streams depends on the archetype layout. Fork them in the order of the
line configuration and the result is stable, until some other part of the program
forks from the same parent first, or someone inserts a station in the middle of the
line and every station after it receives a different stream.

Volume 1's twin is only partly better. `station_seed(master, index)` consumes
nothing, so no other code can shift a station's seed by drawing first. But it keys on
the index, so an inserted station still renumbers every station after it. Key the
seed on the station's name from the configuration (Chapter 1) instead, and inserting
a station leaves every other station's stream unchanged. That is what you want when
you compare the line with and without the new station.

Plan:
- Both schemes in `bevy_rand` terms: forking from the global generator in
  configuration order (`fork_seed`, `fork_rng`), or a seed computed per station and
  inserted as an `RngSeed`.
- For the twin: seeds derived from the run seed and the station's name; forking for
  entities that appear during a run.

## Seeds as data

Plan:
- `RngSeed<R>` is an immutable component: inserting it creates the generator,
  inserting a new one reseeds it. Seeds show up in the twin's panels and in logs,
  which a generator's internal state, by design, does not.
- `GlobalRngEntity` with `rng_commands().reseed(..)`; seed relationships (`RngSource`,
  `RngLinks`) with `link_target_rngs` and `reseed_linked`, so one new run seed reseeds
  every station for the next replication.
- Mixed algorithms (`EntropyRelationsPlugin`): seed weaker generators from stronger
  ones, never the reverse.

## Choosing an algorithm

| Algorithm | State | Quality and speed | Notes |
|---|---|---|---|
| `ChaCha8Rng` | 320 bytes (Volume 1, Chapter 11) | very high quality, fast | Volume 1's choice |
| `WyRand` | a few bytes (check) | good enough for simulation, fastest | `bevy_rand`'s default advice |
| Xoshiro, PCG | tens of bytes (check) | good, fast | through `bevy_prng` features |

For the twin's tens of stations, size and speed do not matter, and ChaCha8 keeps
continuity with Volume 1. Whatever you choose, the algorithm is part of the
experiment: record it next to the seed, because changing it changes every result.

## A stream per source of randomness

One stream per station is enough for reproducibility. It is not enough for a good
experiment. Suppose a station draws its cycle times and its failures from the same
stream. You change the scrap rate, the quality check now consumes one more number per
part than before, and every failure after the first part happens at a different time.
The comparison between the two scrap rates is now polluted by noise that has nothing
to do with scrap.

Simulation practice calls the remedy common random numbers. Give each source of
randomness its own stream (cycle times, failures, repairs, quality checks, each
sensor's noise), so that two configurations see the same random inputs wherever they
do not differ. Differences in the results then come from the change, and fewer
replications are needed to see them.

Plan:
- In ECS terms: an entity holds one component per type, so several generators per
  station need child entities, marker-typed generators, or a derivation per purpose
  (check what `bevy_rand` supports).
- Simulated sensors (Section 8.8, Chapter 6): noise, quantization, delay, dropouts
  and stuck values, each sensor on its own stream, so that a noisier sensor never
  changes what the plant does.
- A normal sampler by hand, as Volume 1 wrote its exponential and log-normal ones, or
  `rand_distr` (check it with `rand` 0.10).

## Version 2 against Volume 1

Volume 1's twin has a test that runs the same seed twice and expects identical
results. Version 2 keeps that test for itself. Between the two versions, no such test
exists: different seed derivations and separate streams per purpose mean that seed 42
names a different run in each. The question becomes whether the two models describe
the same line, that is, whether their throughput, lead times and utilizations come
from the same distributions.

The method is the standard one for stochastic simulations. Run each model for many
replications, for example thirty eight-hour shifts after a warm-up, each with its own
seed. For each KPI, compute a mean and a confidence interval per model, and an
interval for the difference. Then ask the right question. "Is there a significant
difference?" is answered "no" too easily by a small sample. "Is the difference
smaller than a tolerance we fixed in advance?" is an equivalence test, and a tolerance
such as one percent of throughput is a statement an engineer can defend.

Plan:
- KPIs: throughput, lead time, work in progress, utilization, OEE; Little's law as a
  cross-check (Volume 1, Chapter 27); replications from the variance and tolerance.
- The tests that stay exact within version 2: same seed, same result; the same result
  with a shuffled schedule (`ScheduleBuildSettings::shuffle_seed`, Volume 1,
  Chapter 6); distribution tests for the samplers.
- The capstone (Chapter 20) reports the comparison for the full twin.

## The example

Plan:
- `ch02_streams` (headless): a three-station line with `bevy_rand`, run twice and
  once with a shuffled schedule, with identical output; then a station inserted in the
  middle under both seeding schemes, showing which streams change.
- `ch02_sensor_noise` (headless): a temperature sensor with noise, quantization and
  dropouts on its own stream; the plant's results do not change with the noise.
- `ch02_compare_twins` (headless): thirty replications of `twin2-core` against thirty
  runs of Volume 1's `twin-headless`, read from its CSV output (`--seed`, `--hours`,
  `--warmup-hours`, `--csv`), so nothing links Volume 1's crates; a table of means,
  intervals, differences and the equivalence verdict per KPI.

## The twin, version 2

Plan:
- `bevy_rand` streams seeded from the line configuration replace `StationRng`
  (Section 9.2): seeds keyed on station names, one stream per source of randomness,
  streams for the signal layer's sensors (Chapter 6) and seeds for physics
  (Chapter 11).
- The statistical method of the comparison with Volume 1's twin; Chapter 20 applies it
  to the whole twin (decision 24).

## When not to use bevy_rand

Plan:
- A sequential batch program with one source of randomness: a seeded `ChaCha8Rng` in a
  local variable.
- Counter-based randomness, a hash of seed, entity id, step and purpose (Volume 1,
  Chapter 11): no state per entity, and any draw can be recomputed without replaying.
  Better for millions of agents and GPU simulations (Volume 1, Chapter 25).
- Randomness that does not affect results: `rand::rng()` is fine.

> [!IMPORTANT]
> **Open questions.** Check whether `bevy_prng`'s `ChaCha8Rng` exposes stream
> selection, which would port Volume 1's `set_stream` scheme directly. Decide how a
> station holds several streams, and whether seeds key on names or indices. Check
> that generators round-trip through serialization (Chapter 3), the state sizes in the
> table, and `rand_distr` with `rand` 0.10. Choose the generator (decision 25), and fix the comparison's tolerances
> before running it. Risk: low; `bevy_rand` has had a release for every Bevy version since 0.10.
> Fallback: none needed; Volume 1's hand-built streams remain valid.
