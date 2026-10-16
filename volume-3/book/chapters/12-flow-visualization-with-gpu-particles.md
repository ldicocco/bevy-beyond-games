# Chapter 12 · Flow Visualization with GPU Particles

> [!NOTE]
> **Sketch, 15 October 2026.** Part II, sixth chapter. Builds on Volume 1, Chapters
> 19 (the 3D vector field) and 25 (shaders and GPU compute). Crates: `bevy_hanabi`.
> Bevy 0.20 status: `bevy_hanabi` is on 0.19 (0.19.0); PR #576 ports it to 0.20, and
> one user reports it tested on Vulkan. Plan: Sections 5.2, 9.5 and 10.

Flows are invisible. Filtered air falls from the ceiling of a clean room and bends
around a machine; coolant runs through the channels of a spindle; compressed air
leaks from a fitting; exhaust is drawn off a wash station. Engineers reason about
these flows all the time and rarely see them. Volume 1, Chapter 19 drew one kind of
field, a magnetic dipole, as a lattice of arrows and a few field lines. Arrows show
the field at fixed points. They do not show what the field *does*: where something
released at the inlet ends up, where it lingers, where it speeds up.

Particles show exactly that. Release many small markers into a flow, move each one
with the local velocity, and the eye reads direction, speed and recirculation from
the moving cloud at once. With thousands of particles this is cheap on a CPU; with
hundreds of thousands it belongs on the GPU, where Volume 1, Chapter 25 already ran a
simulation in a compute shader. `bevy_hanabi` is a ready-made version of that idea: a
particle system whose spawning, updating and drawing all run in GPU passes, described
by an effect asset that you build from modifiers and expressions.

One property shapes the whole chapter: the particles never come back to the CPU.
They are a picture of a flow, computed by the GPU for the screen, not data your
systems can query. The flow itself comes from somewhere else, an analytical formula,
a model in your systems, or a precomputed CFD result, and Hanabi makes it visible.

**In this chapter you will learn:**
- what particles show about a flow that arrows and field lines do not
- how Hanabi runs a particle system on the GPU, and why particles stay there
- how an effect is built from a spawner, modifiers and expressions
- how to drive an effect from model data such as flow rates and temperatures
- how to keep a particle view honest: seeding, lifetime, color and legend
- when arrows, streamlines or color maps are the better choice

## Arrows, lines and particles

Plan:
- Three classical pictures of a flow: arrows (the field at points), streamlines
  (curves tangent to the field at one instant) and pathlines or streaklines (where
  released particles go, or the trace of everything released from one point). In a
  steady flow the three kinds of line coincide.
- Volume 1, Chapter 19 drew arrows and field lines with gizmos; particles add time,
  and with it a sense of speed and of where material accumulates.
- A side-by-side figure: the same flow as arrows and as particles.

## Particles on the GPU

Volume 1, Chapter 25 described a GPU program as a batch job: the same small function
runs on many elements in parallel, with the data already in GPU memory. A particle
system fits that shape perfectly. Every frame, new particles are spawned into a buffer
of fixed capacity, an update pass moves every live particle and ages it, dead
particles free their slots, and a render pass draws what is left. Hanabi runs these
stages in compute and render passes; your code describes them once, as an asset.

Keeping everything on the GPU is what makes hundreds of thousands of particles cheap.
It also means that a system in your app cannot ask where particle 4,711 is. If a
question needs an answer, such as how much material reached the outlet, compute it in
the model, not in the picture.

## Building an effect

Plan:
- An `EffectAsset` with a capacity, a spawner (for example `SpawnerSettings::rate`)
  and a `Module` that holds the effect's expressions (from the README; check 0.20).
- Init modifiers: start positions over a shape (sphere, circle, cone, plane, mesh)
  and start velocities.
- Update modifiers: acceleration, force fields, linear drag, collision with simple
  shapes; a depth-buffer collision option is listed (check its state).
- Render modifiers: color and size over lifetime, orientation along the velocity,
  ribbons for streaklines.
- Spawning: an entity with `ParticleEffect` and a `Transform`; 2D and 3D cameras
  through the `2d` and `3d` features.

## Driving particles from the model

Plan:
- Model values become effect parameters: spawn rate from a flow rate, start speed
  from an inlet velocity, color from a temperature. Check how Hanabi exposes
  parameters set from the CPU each frame (effect properties).
- An analytical field written as an expression in an update modifier, such as
  potential flow around a cylinder (check what the expression API can evaluate).
- A field sampled from a texture, so that a CFD result or a GPU simulation as in
  Volume 1, Chapter 25 can drive the particles (check whether supported).
- One effect per inlet, enabled and disabled with the state of the equipment.

## An honest picture

A particle view looks convincing whether or not it is right. Turbulent swirls drawn
by a noise function look exactly like turbulence computed by a solver. A view meant
for engineers must therefore say what it shows: particles seeded evenly, not where
they look best; lifetimes long enough to cross the region of interest; color mapped
to a quantity, with a legend and units; and a clear label when the motion is
illustrative rather than computed.

## The example

Plan:
- `ch12_cylinder_flow` (window): potential flow past a pipe in a cross flow, as
  particles colored by speed, next to a lattice of arrows drawn as in Volume 1,
  Chapter 19, with a slider for the free-stream speed.
- `ch12_cleanroom` (window): fan filter units in the ceiling of a clean room, a
  downward flow that bends around a machine and leaves through floor returns; flow
  rates from a small model, units in a legend.

## The twin, version 2

Plan:
- Optional piece of the capstone (Chapter 15; plan, Section 9.5): flows as particles
  in `twin2-viz`, such as the coolant at Mill and the spray in the wash station,
  active only while the station is busy, driven by its state or by its actuator
  signals (Volume 2, Chapter 6).
- Visual only: the headless twin and the discrete mode lose nothing without them.

## When not to use GPU particles

Plan:
- Quantitative fields: arrows, streamlines or a color map (Volume 1, Chapters 19, 20
  and 25), which a reader can measure.
- Things with identity, such as parts on a conveyor: entities, never particles; they
  are counted, picked and traced.
- Headless runs and servers without a GPU.
- The web on WebGL2 only: the README names WebGPU as the only way to compute shaders
  on wasm.

> [!IMPORTANT]
> **Open questions.** PR #576 ports Hanabi to 0.20; wait for the release and check
> the effect API against it. Check: how effect properties are set from systems,
> whether expressions can evaluate an analytical field, whether a velocity texture can
> drive the update, and the state of depth-buffer collision. Measure particle counts
> on a mid-range laptop GPU before quoting numbers. Fallback (plan, Section 10): the
> chapter moves to the next edition.
