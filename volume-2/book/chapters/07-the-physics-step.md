# Chapter 7 · The Physics Step

> [!NOTE]
> **Sketch, 15 October 2026.** Part II, first chapter. Builds on Volume 1, Chapters 6
> (ordering and system sets), 9 (time and the fixed timestep), 11 (headless
> simulation) and 19 (gizmos), and on Chapter 6. Crates: `avian3d`; `bevy_rapier3d`
> only in the closing section. Bevy 0.20 status: `avian3d` 0.7.0 targets Bevy 0.19;
> the port is PR #1070, on the 0.20 release candidate, and a release is promised for
> 17–18 October. `bevy_rapier3d` 0.37.0 supports Bevy 0.20 since 10 October. Plan:
> Sections 2.1 (decision 2), 7, 8.8 and 9.4.

Volume 1's twin moves parts with arithmetic. A conveyor is a queue with a capacity
and a transit time; a part arrives when its time on the belt is over, and the 3D view
slides it along so that the arithmetic looks like motion. For throughput, lead time
and bottlenecks that is the right model, and it runs an eight-hour shift in about a
second. It cannot answer questions about geometry: whether two parts collide where
belts merge, how far a pusher must travel, whether a robot reaches the second line.
Those need bodies with shape and mass that touch, push and hold each other: a physics
engine.

Avian is the engine this volume uses. It is written for Bevy's ECS: bodies, colliders
and joints are components, and the solver runs as systems in a schedule you can
inspect and order your own systems against. That makes Volume 1 directly useful. A
physics step is a fixed-step simulation like the oven controller of Volume 1,
Chapter 9, with a rigid-body solver as the model. It is ordered with the system sets
of Volume 1, Chapter 6, runs headless like the experiments of Volume 1, Chapter 11,
and draws its debug view with the gizmos of Volume 1, Chapter 19.

This chapter is about the step itself, before any conveyor or robot: what Avian
simulates, when it advances, how it relates to the fixed timestep you know, and how to
watch it and run it without a window. It ends with a problem the twin must solve first:
its simulation ticks every half second, and physics needs steps of about a sixtieth.

**In this chapter you will learn:**
- what bodies, colliders and mass properties are, and when a body should be dynamic,
  kinematic or static
- where Avian's step runs in Bevy's schedules, and how to order your systems around it
- how the physics clock follows `Time<Fixed>`, and what substeps buy you
- why rendered motion needs interpolation, and why sensors must not read it
- how to see colliders, contacts and joints with debug gizmos, and read diagnostics
- how to run physics headless and faster than real time
- how a 0.5 s simulation tick and a 64 Hz physics step share one twin

## Bodies, colliders and mass

A rigid body is something that moves as a whole: it has a position, an orientation, a
velocity and a mass. A collider is the shape it touches the world with. Most entities
in this part have both, but they are separate ideas: a pallet carrying a fixture is
one body with several colliders, and a light barrier (Chapter 8) is a collider that
belongs to no moving body at all. Avian distinguishes three kinds of body, and
choosing the right one is most of the modeling:

| Kind | Moved by | Effect on others | On a production line |
|---|---|---|---|
| Dynamic | forces, contacts and joints | pushes, and is pushed back | parts, totes, a pallet on a belt |
| Kinematic | your systems, by velocity or position | pushes, but is never pushed | a belt surface, a lift, a robot on a programmed path |
| Static | nothing | blocks | frames, guards, the floor, a fixed stop |

Plan:
- Shapes: the simplest that gives the right contacts. Primitives first; convex hulls
  and meshes built in code (Volume 1, Chapter 20) through `collider-from-mesh` where
  the shape matters. Colliders for CAD geometry are Volume 3, Chapter 7.
- Mass from shape and density, or from the part's data sheet; friction and
  restitution per material (check how 0.20 sets them).
- SI units. Avian's tolerances assume a length unit; check how 0.20 scales them.

## Where the step runs

Plan:
- Avian adds a physics schedule with its own system sets and runs it in fixed time
  (check from which fixed schedule). The BRP method `schedule.graph` (Volume 1,
  Chapter 17) lists its systems and their ordering; Volume 3, Chapter 6 draws it with
  `bevy_mod_debugdump`.
- One frame as a diagram: `RunFixedMainLoop` runs `FixedMain` zero, one or many times
  (Volume 1, Chapter 9); each run holds your `FixedUpdate` systems and the step.
- Your systems around the step: actuator commands (belt speeds, motor targets) before
  it, sensor readings and collision events after it, as named system sets (Volume 1,
  Chapter 6) that match Chapter 6's I/O boundary. New bodies join after the next
  sync point (check when Avian sees them).

## The physics clock and substeps

Volume 1, Chapter 9 chose the oven model's step from the physics of the oven: short
enough for explicit Euler to stay stable and accurate. A rigid-body solver has the
same problem, made harder by contacts and joints, which are very stiff. With too long
a step, a part resting on a belt sinks into it and is pushed out again, a chain of
joints sags, and a small, fast part passes a thin guard between two steps without
ever touching it.

Shortening the fixed step cures this, but it also makes everything else in the fixed
schedule run more often: control logic, KPI accounting, every system of the twin.
Substeps split only the solver's work. Each step is divided into several smaller ones
in which contacts and joints are solved and positions integrated, while the search
for bodies that might touch runs once per step (check what runs per substep in 0.20).
The fixed step decides how often the world is observed and controlled; the substep
count decides how stiff and stable the mechanics are.

Plan:
- Avian's physics clock follows `Time<Fixed>`; pausing and speed reach it through
  `Time<Virtual>` (check the clock's name). The 0.20 `max_delta` change of Volume 1,
  Chapter 9 caps a fast-forward at about 15x unless raised.
- A tuning order: the step from what must be observed, substeps from the stiffest
  mechanism, then continuous collision detection for small, fast parts (check).

## Interpolation: smooth motion from a stepped world

At Bevy's default of 64 fixed steps per second and a display at 60 or 144 frames,
some frames see no physics step and some see two. Draw bodies where the last step left
them and the motion stutters. Volume 1's twin met the same problem at a coarser scale
and solved it in the view, placing parts from the fixed clock's elapsed time plus its
overstep (Volume 1, Chapter 27). Avian's `interpolation` feature does the same for
the bodies that ask for it, blending the rendered transform between the last two
physics states (check whether it is opt-in per body, and whether it can extrapolate).

One rule follows. Interpolation changes what you see, not what the model computed.
Sensors, control logic and recordings read the state of the last physics step; a value
taken from an interpolated transform lies between two steps and depends on the frame
rate, so it differs from run to run.

## Seeing what the engine sees

Plan:
- Debug rendering (`debug-plugin`, on by default) draws colliders, contacts and joints
  with gizmos, as a layer one key toggles (Volume 1, Chapter 19; check its group). It
  shows at once the most common bug: a collider that does not match the visible mesh.
- Diagnostics (`bevy_diagnostic`, with a UI behind `diagnostic_ui`): time per step,
  body and contact counts (check), next to Bevy's `DiagnosticsOverlay` (Volume 1,
  Chapter 14).

## Physics without a window

Nothing in a physics model needs a renderer. A headless app with `MinimalPlugins`,
Avian's plugins and the few Bevy plugins they rely on (check which) steps the same
world a window would show. Everything Volume 1 taught about headless runs carries over:
`TimeUpdateStrategy::FixedTimesteps(n)` advances exactly `n` fixed steps per update,
`max_delta` must be raised to match (Volume 1, Chapters 9 and 27), and an experiment
is one `App` per run, read back from its `World` (Volume 1, Chapter 11).

Plan:
- No debug rendering or interpolation headless (check that Avian's plugins allow it).
- Batch runs share Bevy's process-wide task pools, and with `parallel` the solver
  competes for the same threads: compare one run per core with threads inside a run.

## Two time scales in one twin

Volume 1's twin ticks every 0.5 s of simulated time; physics needs steps of about a
sixtieth of a second. The answer is one clock, not two: the twin keeps owning
`Time<Fixed>`, and in the physical mode its step becomes the physics step. The station
systems already read `dt` from `Time` instead of assuming half a second, so a tick
and a physics step stay the same thing. The price is the number of ticks:

| | Discrete mode | Physical mode |
|---|---|---|
| Step | 0.5 s | 64 Hz, Bevy's default (decision 18), with substeps |
| Ticks per simulated hour | 7,200 | about 230,000 at 64 Hz |
| Typical speed | a shift in about a second, headless | real time or a few times faster |

The mode is chosen at startup, and each does what it is good at: the discrete one
answers questions about flow, the physical one about mechanisms, collisions and jams.

Plan:
- Check the tick at small steps: the twin's countdowns are `f32` and are now
  decremented 32 times as often; its accumulators are already `f64`.
- Cap `SimSpeed` in the physical mode. Measure both modes with Volume 1's
  single-threaded `FixedUpdate` and with Avian's `parallel` feature.

## The example

Plan:
- `ch07_chute` (window): an inclined chute carries parts from an upper belt to a
  lower one, as gravity chutes do between levels of a line. Keys change the step,
  substeps, interpolation and debug rendering; a panel shows step time and penetration.
- `ch07_clock_lab` (headless): Volume 1, Chapter 9's clock laboratory with physics
  added; per frame, the fixed steps run, the physics clock and the overstep.
- `ch07_chute_batch` (headless): a simulated hour at three steps and three substep
  counts; cost and penetration per setting, each run twice to show equal results.

## The twin, version 2

Plan:
- `twin2-physics` starts here: a plugin added only in the physical mode (chosen in the
  configuration, Chapter 1), on top of the model plugin split out of `twin2-core`.
- Belts and parts arrive in Chapter 8; debug rendering becomes a layer of the twin's
  view, toggled by a key.

## When not to use Avian

Plan:
- Questions about flow, not geometry: the discrete mode. Kinematics only (where is the
  tool for these joint angles?): transforms and hierarchies (Volume 1, Chapter 8).
- Deformable material, fluids, granular flow: neither Avian nor Rapier; a dedicated
  solver, or a process model as in Chapter 6.
- Rapier (`bevy_rapier3d`, `bevy_rapier2d`): a mature standalone engine with a Bevy
  integration, already released for 0.20. Prefer it when the same engine must run
  outside Bevy, or a team already knows it (check its determinism options). Volume 2
  uses Avian because its ECS-native design lets schedules, observers, saving and
  recording treat physics like any other Bevy code.

> [!IMPORTANT]
> **Open questions.** Write after Avian's 0.20 release and check every name against
> it: the physics schedule, its sets and the fixed schedule it runs in; the physics
> clock; what runs per substep; how interpolation is enabled and where it writes; what
> debug rendering draws; when sleeping bodies wake; the plugins needed headless; length
> units. Measure the twin's tick at 64 Hz and both executors before promising speeds.
> Risks: Avian is pre-1.0 and changes between releases, and five chapters build on this
> one. Fallback (plan Section 10): if the release misses the cutoff, Part II and the
> twin's physical mode move to the next edition together.
