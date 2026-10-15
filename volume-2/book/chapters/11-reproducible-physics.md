# Chapter 11 · Reproducible Physics

> [!NOTE]
> **Sketch, 15 October 2026.** Part II, fifth chapter. Builds on Volume 1, Chapters 11
> (headless simulation and random streams) and 14 (testing), and on Chapters 2, 3
> (saving scenarios), 7, 8 and 9. Crates: `avian3d` with the `enhanced-determinism`
> and `serialize` features; `bevy_rand` (Chapter 2); `moonshine-save` (Chapter 3).
> Bevy 0.20 status: `avian3d` 0.7.0 targets Bevy 0.19, with a release on PR #1070
> promised for 17–18 October; `bevy_rand` 0.16.0 supports Bevy 0.20 since 9 October,
> `moonshine-save` 0.8.0 since 11 October. Plan: Sections 7.1, 7.2 (physics state in
> scenarios), 9.4 (determinism, calibration), 9.5 (saved scenarios) and 9.6 (tests).

Volume 1's twin is reproducible bit for bit: the same seed gives the same result, and
a test proves it. Three choices made that possible: one random stream per station,
an explicit order wherever order matters, and a fixed timestep. The physical mode adds
a solver that performs thousands of floating-point operations per contact and step, a
search for touching bodies that finds them in some order, and possibly threads. Does
the guarantee survive?

It survives in levels. On one machine, with the same build and a fixed step, a physics
simulation can be as reproducible as the discrete twin, if you keep Volume 1's three
rules and add a few. Across operating systems and processors, it can be made
reproducible with Avian's `enhanced-determinism` feature, at a cost you should measure.
Across versions of Avian, Bevy or the compiler, it cannot: there, you compare
statistics instead of bits.

Reproducibility is not an academic nicety in a twin. A bug report you cannot replay,
a regression test that fails one run in twenty, a what-if study in which the
difference between two layouts is smaller than the noise between two runs: each
costs days. A saved scenario (Chapter 3) needs the same care: in the physical mode,
a resumed run is only as faithful as the physics state the scenario kept. The chapter
closes by putting the physics to work as a measuring instrument, calibrating the fast
discrete mode from the slow physical one.

**In this chapter you will learn:**
- the three levels of reproducibility, and what each costs
- where nondeterminism enters a physics simulation, and how to close each door
- what the `enhanced-determinism` feature is for, and when to turn it on
- how to draw physical variation (placement, mass, friction, noise) from `bevy_rand`
  streams without coupling unrelated parts of the model
- how to test a physics simulation: state hashes, frame-rate independence, invariants
  and statistical bounds
- what a saved scenario must store of the physics state, what Avian rebuilds, and how
  far a restored run drifts
- how to calibrate the twin's discrete mode from measurements in its physical mode

## Three levels of reproducibility

| Level | Same result when | What it takes | Use it for |
|---|---|---|---|
| One machine | the same binary runs twice | fixed step, fixed order, seeded streams | debugging, replaying a bug, local tests |
| Across platforms | the same source runs on another OS or CPU | all of the above, plus `enhanced-determinism` | CI on several platforms, shared scenarios, multi-user tools (Volume 3) |
| Across versions | Avian, Bevy or the compiler changes | not achievable | statistical comparison |

The third row is not a failure. Version 2 of the twin already accepts it: its random
streams come from `bevy_rand`, so it cannot match Volume 1's twin run for run, and the
two are compared over many seeds instead (Chapter 20). Physics adds one more reason to
work that way.

## Where nondeterminism comes from

A physics simulation is a long chain of floating-point operations, and contacts make
it sensitive: whether a part touches a guide in step 1,000 or step 1,001 can decide
whether it jams. A difference in the last bit of one number is enough to send two
runs apart. So every door through which a difference can enter must be closed:

- **Variable steps.** Physics in fixed time only (Chapter 7). Inputs that arrive
  with frames (an operator's command, a device value through Chapter 6's signal
  layer) take effect at the next step, and a replay (Chapter 17) applies them at the
  same step.
- **Order.** Volume 1, Chapter 11 showed that query order follows the archetype
  tables, which follow the history of spawns and despawns. An iterative solver's
  result depends on the order in which it visits contacts and joints (check how Avian
  orders them, and whether spawn order matters).
- **Threads.** Parallel reductions of floating-point values are not reproducible
  (Volume 1, Chapter 11). Check whether Avian's `parallel` feature changes results
  with the number of threads.
- **Platforms.** Fused multiply-add, vector widths and the math library's
  trigonometric functions differ between processors and systems in the last bit. This
  is what `enhanced-determinism` addresses (check exactly what it changes in 0.20).
- **Your own systems.** Ambiguous orders around the physics step (Volume 1, Chapter
  6), hash map iteration, randomness that does not come from a seeded stream.

## Randomness from streams

Plan:
- The physical mode has its own sources of variation: release intervals, placement and
  orientation of a part on the belt, mass and friction within tolerance, sensor noise
  (Chapter 6).
- Each source draws from its own `bevy_rand` stream (Chapter 2), keyed by a stable id
  from the configuration, never by `Entity` (Volume 1, Chapter 11's rule).
- The payoff: adding a sensor does not change where parts land, and adding a belt does
  not change the noise of an existing sensor. Without separate streams, every small
  change to the model is a new experiment.

## Testing a physics simulation

Volume 1, Chapter 14 tests at four levels, from plain functions to every legal system
order. Physics adds one rule: an exact comparison is only valid at the level of
reproducibility the test runs at. A test that compares positions bit for bit across
platforms without `enhanced-determinism` may pass for months and then fail on one
machine, which is worse than failing at once.

Plan:
- **Run twice.** Hash the positions and velocities of every body after N steps, in a
  stable order (by part serial, not by query order); same machine, same hash.
- **Frame-rate independence.** Run the same number of steps with
  `TimeUpdateStrategy::FixedTimesteps(n)` for n = 1, 4 and 60: the hash must not
  change. This catches systems that read the frame instead of the step.
- **Every legal order.** Volume 1, Chapter 14's schedule shuffling, applied to your
  systems around the step.
- **Golden hashes across platforms.** With `enhanced-determinism`, one hash per
  scenario in the repository, checked in CI on Linux, macOS and Windows, x86-64 and
  ARM (check which combinations the feature covers).
- **Invariants.** Parts are conserved, nothing falls below the floor, penetration and
  joint error stay within tolerances.
- **Statistics.** KPIs over many seeds within bounds; Little's law (Volume 1,
  Chapter 27) in both modes. Long scenarios are ignored by default and run in CI.

## Saving and restoring physics state

In the physical mode, the state of the physics simulation is part of the model:
bodies have positions and velocities, some are asleep, and a gripper's joint holds a
part. A scenario saved with Chapter 3's mechanism must carry that state, or a resumed
run starts from a different plant. Even then it will not match the uninterrupted run
bit for bit, and this chapter's tests can say by how much.

Plan:
- What must be stored (Section 7.2): positions and rotations, linear and angular
  velocities, which bodies sleep, joint state (a gripper's fixed joint exists only
  while it holds a part, Chapter 9), motor targets. In Avian 0.7 these are
  `Position`, `Rotation`, `LinearVelocity`, `AngularVelocity`, `Sleeping` and the
  joint components; check names and `serialize` support in the 0.20 release.
- What can be rebuilt: colliders (from the configuration, Chapter 1, or from the
  meshes they were computed from), mass properties, the broad phase, contact pairs.
- What is lost: contact and solver caches. A restored run is a valid continuation but
  may drift from the uninterrupted one; measure the drift with the state hashes above
  and say so.
- Joints are entities that reference two bodies: entity mapping again (Chapter 3).
  Save between physics steps, never inside one.

## Calibrating the discrete mode

The two modes of the twin check each other. The physical mode is slow but rich: belts
back up, parts slip, the robot cell's cycle depends on where the part lies. The
discrete mode is fast, but only as good as its parameters, and in Volume 1 those were
set by hand. Measure them in the physical mode instead, then let the discrete mode run
the long studies:

| Discrete parameter | Measured in the physical mode | With |
|---|---|---|
| `conveyor_transit_s` | time from entering a belt to its arrival barrier | collision events (Chapter 8) |
| `conveyor_capacity` | parts between the stop and the entry when the belt backs up | a shape query (Chapter 10) |
| a station's cycle time | the robot cell's pick-to-place time | the sequence's step times (Chapter 9) |

Plan:
- The workflow: headless physical runs over several seeds (Chapter 7), a fit (mean
  and spread), the result written to the configuration asset (Chapter 1); repeated
  when a belt's speed changes.
- Then compare KPIs from both modes. They must agree within known bounds, and the
  bound is a finding: it measures what the queue model leaves out (accumulation
  dynamics, slip, jams).

## The example

Plan:
- `ch11_twice` (headless): a belt scenario run twice and with three frame slicings;
  prints the state hashes. A cargo feature switches `enhanced-determinism` on, and the
  example prints the cost.
- `ch11_physics_snapshot` (headless): parts on a belt and a gripper holding one, saved
  in motion, restored, and compared step by step with an uninterrupted run.
- `ch11_calibrate` (headless): the physical line for several simulated hours over ten
  seeds; fits transit times and capacities, writes a configuration for the discrete
  mode, runs it, and prints the KPIs of both modes side by side.
- The chapter crate's `tests/`: hashes, frame-rate independence, invariants, bounds.

## The twin, version 2

Plan:
- `twin2-core` keeps Volume 1's determinism test for the discrete mode (plan Section
  9.6); the physical mode gets the run-twice, frame-rate and invariant tests.
- Saved scenarios in the physical mode (Section 9.5): `twin2-scenarios` (Chapter 3)
  also stores the physics state, with entity mapping for joints.
- A headless calibration binary in `twin2-app` that writes the discrete mode's
  parameters from physical runs.
- Whether the twin builds with `enhanced-determinism` is decided here, from its
  measured cost and the platforms that CI and shared scenarios must cover. Multi-user
  tools (Volume 3, Chapter 14) will build on that decision; it does not wait for them.

## When not to chase determinism

Plan:
- Interactive design work: a run that differs in the last bit harms no one.
- Batch studies on one machine: same-machine determinism is enough; skip the feature
  and its cost (measure it first).
- Several users with one authority (Volume 3, Chapter 14): clients that only display
  received transforms need not be deterministic at all.
- Across versions: never promise it; compare statistics.

> [!IMPORTANT]
> **Open questions.** On the 0.20 release, check what `enhanced-determinism` changes
> and costs, how the solver orders contacts and joints, whether `parallel` affects
> results, and which platforms the feature covers; settle the `bevy_rand` names with
> Chapter 2. For saving: Avian 0.20's serializable components, entity mapping for
> joints, and how far a restored run drifts. Decide whether golden hashes are worth
> their maintenance in CI. Risk: contact dynamics amplify tiny differences, so any
> test that assumes more reproducibility than its level provides will flicker.
> Fallback (plan Section 10): if Avian misses the cutoff, Part II and the physical mode
> move to the next edition, saved physics state with them, and the discrete mode keeps
> Volume 1's hand-set parameters.
