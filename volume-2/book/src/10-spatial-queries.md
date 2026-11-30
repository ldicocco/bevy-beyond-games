# Spatial Queries

A light barrier is a line. A laser distance sensor measures along a line, a measuring
light curtain is a row of parallel lines, and the scanner over a belt that measures the
profile of every part is a fan of lines. Chapter 8 approximated a barrier with a thin
sensor collider, a box that Avian reports contacts with; the exact model of a beam is a
ray. Asking geometric questions of the world (what does this line hit first, is this
spot free, what lies just ahead of this part, which parts are within a meter of this
one) is what spatial queries are for.

Volume 1 asked such questions twice, by hand. Volume 1, Chapter 12 built a uniform grid
for neighbor search and measured how its memory layout decides its speed; Volume 1,
Chapter 22 cast rays against meshes with `MeshRayCast`, for picking and for a light
barrier across a conveyor. Avian answers the same questions against colliders, from
acceleration structures it keeps up to date as bodies move anyway, and it needs no
window, camera or mesh.

This chapter uses spatial queries in four roles: as sensors (barriers, distance
sensors, a light curtain, a profile scanner), as diagnostics (a free spot, a jam), as an
index (neighbor search) and as an input device (collider picking). Each role replaces
something that Volume 1 or the twin did another way, and for each the chapter measures
where the other way is still better. The programs are in `code/crates/ch10-spatial-queries`;
the sensors they share with the twin are a new module of `twin2-physics`, `sensing`, and
the twin's piece is another, `watch`.

**In this chapter you will learn:**

- which questions ray casts, shape casts and intersection tests answer, and from which
  positions they answer them
- how a beam barrier differs from Chapter 8's sensor collider, measured on one part
- how to build a light curtain, a laser distance sensor and a profile scanner from rays,
  and feed them into the signal layer of Chapter 6
- how to ask whether a spot is free and what holds a part, and why a query must often
  ask with a slimmer shape than the part's own
- how a real controller notices a jam, and how the model can explain one
- when Avian's queries replace a hand-built spatial index, and when they do not
- how collider picking works, what it costs against mesh picking, and how the two
  coexist

> [!NOTE]
> **No feature to enable.** Spatial queries need no cargo feature of their own in
> Avian 0.8: `SpatialQueryPlugin` is always part of `PhysicsPlugins`, and the
> queries need a collider backend (`parry-f32`, a default feature). Collider picking
> needs the `bevy_picking` feature, also a default one.

## Four questions

| Query | Question it answers | Real device or use |
|---|---|---|
| Ray cast | What does this line hit first, and how far away? | Light barrier, laser distance sensor |
| A fan or a row of ray casts | What does a set of lines hit? | Light curtain, profile scanner, 2D lidar |
| Shape cast | If this shape moved along a line, what would it hit first? | What holds a part, a pusher's path, a vehicle's look-ahead (Chapter 12) |
| Intersection test | What is inside this region now? | A free spot on a belt, zone occupancy, neighbor search |

A query is read-only: it asks about the world and changes nothing. Avian offers each in
two forms. The `SpatialQuery` system parameter answers on demand: `cast_ray`,
`ray_hits`, `cast_shape`, `shape_hits`, `project_point`, `point_intersections`,
`aabb_intersections_with_aabb` and `shape_intersections`, most with a `_callback`
variant that hands each hit to a closure and stops when the closure returns `false`.
The components `RayCaster` and `ShapeCaster` cast on behalf of the entity they are on,
after every physics step, and leave the results in `RayHits` and `ShapeHits`. The first
form suits a system that asks when it needs to; the second, a sensor that is always on.

### Where the answers come from

A query does not test every collider. Avian keeps four bounding volume hierarchies
(BVHs) in a resource, `ColliderTrees`: one each for the colliders of dynamic, kinematic
and static bodies, and one for colliders without a body. A BVH is a tree of boxes, each
enclosing its children, with the colliders' bounding boxes as leaves. A ray first
descends the tree through the boxes it crosses, and only the colliders at the leaves it
reaches get an exact test against their shapes. The broad phase of Chapter 7 uses the
same trees to find pairs of colliders that may touch.

When are the trees updated? The tree of a moving body's collider holds a box slightly
larger than the collider, so that small motions need no update: a margin of 0.05 length
units, or an eighth of the collider's bounding radius if that is less, 5 mm at most for
the twin's length unit of 0.1. Static colliders get only the contact tolerance as their
margin, and those that were moved are refitted at the start of the next step's broad
phase. The colliders of dynamic and kinematic bodies are refitted at the end of every
step, after the solver has moved them. The exact tests use the bodies' current `Position` and `Rotation`. So a
query made after a physics step sees the positions that step left, and a query made in
`FixedUpdate` before the next step sees the same: the end of the last step.

![When each kind of sensor sees the parts. Contacts are found before the solver moves the bodies, so Chapter 8's barriers describe the start of the step; Avian refits its trees after the solver, so rays cast after the step, by a RayCaster or on demand, see its end.](../images/ch10-query-timing.svg)

That is a step later than Chapter 8's contacts, which describe the start of the step.
The first experiment of this chapter measures what the difference means for a barrier.

### What a query may see

Every query takes a `SpatialQueryFilter`: a `LayerMask` of the collision layers it may
see, and a set of entities to exclude. Note the asymmetry with contacts. Two colliders
touch only if each one's memberships meet the other's filters (Chapter 8); a query
tests only the collider's memberships against its mask. A barrier of Chapter 8, which
belongs to `FlowLayer::Barrier` and filters `Part`, is invisible to a query that masks
`Part`, but a query with the default filter, which sees every layer, hits it. This
chapter adds two things to `FlowLayer`: a variant, `Station`, for the twin's stations
as bodies (the last section), and a filter that sensors use:

```rust
{{#include ../../code/crates/twin2-physics/src/sensing.rs:sees_parts}}
```

## A beam is not a box

The sensors of this chapter are in `twin2-physics/src/sensing.rs`, and like Chapter 8's
belts and barriers they know nothing about the twin. The simplest is a light barrier
modeled as what it is, a beam from the sender to the receiver:

```rust
{{#include ../../code/crates/twin2-physics/src/sensing.rs:ray_barrier}}
```

The beam is a `RayCaster` with a maximum distance of the beam's length, so anything
beyond the receiver does not count, and one hit at most, which is all a barrier needs.
The barrier entity has no transform, so the caster's origin and direction are in world
coordinates; on an entity with a `Position` and `Rotation`, or a parent that has them,
they would be local, and the beam would move with its machine. After Avian has cast the
rays, the barrier reads them:

```rust
{{#include ../../code/crates/twin2-physics/src/sensing.rs:read_ray_barriers}}
```

It runs in `SensingSystems`, a set that `SensingPlugin` places after
`PhysicsSystems::Writeback` and after Avian's `SpatialQuerySystems`:

```rust
{{#include ../../code/crates/twin2-physics/src/sensing.rs:plugin}}
```

### One part, two barriers

The chapter's first program, `ch10_ray_lab`, runs six small experiments without a
window. The first puts both kinds of barrier at the same place, a beam at `x = 0.8 m`
through the middle of a sensor box 1 cm thick, and lets one housing ride through them at
0.3 m/s:

```rust
{{#include ../../code/crates/ch10-spatial-queries/examples/ch10_ray_lab.rs:beam_race}}
```

```sh
cargo run -p ch10-spatial-queries --example ch10_ray_lab
```

```text
-- one part at 0.3 m/s through a beam at x = 0.800 m (64 Hz)
step  time [s]   front    back    ray  collider
 116    1.8125  0.7958  0.6758    no        no
 117    1.8281  0.8005  0.6805   yes       yes
 118    1.8438  0.8052  0.6852   yes       yes
 142    2.2188  0.9177  0.7977   yes       yes
 143    2.2344  0.9224  0.8024    no       yes
 144    2.2500  0.9270  0.8070    no       yes
 145    2.2656  0.9317  0.8117    no        no
 146    2.2812  0.9364  0.8164    no        no
the front reached the beam at 1.8265 s, the back left it at 2.2265 s
  ray      stamped 1.8281 s ( +1.6 ms) and 2.2344 s ( +7.8 ms)
  collider stamped 1.8125 s (-14.0 ms) and 2.2500 s (+23.5 ms)
...
```

The columns are the part's front and back after each step. The ray switched in the
first step whose positions put the part across the beam, both ways: on in step 117, when
the front had passed 0.800, off in step 143, when the back had. It stamps the end of
that step, so it is late by less than one step, 1.6 and 7.8 milliseconds here, and on
average by half a step: the sampling error of any sensor read 64 times a second.

The sensor collider switched on in the same step 117, by coincidence of phases: at the
start of that step, the front had already entered the box, which reaches 5 mm upstream
of the beam's line, with 2 mm of contact tolerance. It stamped the time its contacts
belong to, the start of the step, 14 ms before the part reached the beam. It switched
off two steps after the ray, for the box's other half, the tolerance and contact
recycling (Chapter 8), and stamped a time 23.5 ms late. Neither error matters for a
station that waits for a part; both matter for a measurement, such as a part's length
from the time a barrier is blocked, and the ray's error is smaller and unbiased by
the box.

### What a ray sees

The second experiment lines things up on a belt at rest and casts one ray along it at
the parts' mid-height, with `ray_hits`, which returns every hit up to a maximum:

```rust
{{#include ../../code/crates/ch10-spatial-queries/examples/ch10_ray_lab.rs:what_a_ray_sees}}
```

```text
-- a ray along the belt at mid-height, `ray_hits` (10 at most)
  in the order returned: 0.64, 1.24, 1.54, 2.30, 0.40
  all layers: barrier (a sensor) 0.395; part, body disabled 0.640; part 1.240; part, held 1.540; stop 2.300
  parts only: part, body disabled 0.640; part 1.240
  from inside the part at x = 1.2, solid: true  -> hit at 0.000 m
  from inside the part at x = 1.2, solid: false -> hit at 0.060 m
```

Four things to keep:

- **Sensors are hit.** A sensor collider takes no part in the solver, but it is in the
  trees, and a ray with the default filter hits it. Chapter 8's barriers would block
  every laser of this chapter without a mask.
- **A disabled body is hit; a disabled collider is not.** `RigidBodyDisabled` takes a
  body out of the solver and leaves its collider in the trees, so queries see it, mask or
  no mask. `ColliderDisabled` removes the collider from the trees. The twin's stations
  disable both on the parts they hold (Chapter 8), and rays pass through them.
- **The order is not by distance.** `ray_hits` walks the dynamic tree, then the
  kinematic and the static one: the three parts came first, the stop and the barrier
  (static bodies) after them. Sort the hits if order matters, or use `cast_ray` for the
  first hit only. A `RayCaster` has the same behavior, and `RayHits::iter_sorted` sorts.
- **Solid or hollow.** A ray that starts inside a collider hits at distance zero if the
  query is `solid`, and at the far face if not. A distance sensor mounted inside its own
  housing collider would read zero forever; `RayCaster` excludes its own entity's
  collider unless told otherwise (`ignore_self`).

### Two forms, one answer

The fifth experiment casts the same random rays twice in a field of 400 moving parts and
40 pillars: once by a `RayCaster` on an entity of its own per ray, and once by a system
in `SensingSystems` that casts them on demand. It counts the rays whose first hit differs
and measures the cost of each form:

```text
-- rays per step among 400 moving parts and 40 pillars
   rays  RayCaster [us/ray]  on demand [us/ray]  disagree  tick [ms]
      0                   -                   -         -      0.390
    100               0.373               0.376         0      0.477
   1000               0.340               0.321         0      1.084
  10000               0.309               0.304         0      6.611
```

No ray disagrees, although every part moves half a meter per second: the casters run
after the step, as the diagram says, and the system after them sees the same positions.
The cost is a third of a microsecond per ray in either form, measured on an Apple M4 Pro
in the default `dev` profile, where Avian is compiled with optimizations. The
component's time comes from Avian's own `SpatialQueryDiagnostics`. A sensor of a few
beams costs nothing worth counting; ten thousand rays per step, a 2D lidar's worth on
twenty vehicles, take 6.2 ms of a tick, which at 64 ticks per second is most of what a
physical twin can spend in real time.

So the choice between the forms is about convenience, not speed. A `RayCaster` follows
its entity: on a vehicle's body it moves with the vehicle, using the body's `Position`
and `Rotation`, not its `GlobalTransform`, which Bevy propagates only in `PostUpdate`
and which is therefore a frame old inside the fixed loop. A system that casts on demand
asks only when it has a question, and can cast many rays in one place, such as a curtain.

## A measuring gate

Light barriers say whether something is there. Measuring sensors say what it is. The
chapter's first window, `ch10_light_curtain`, sends a mixed stream along a belt through
a measuring gate: covers 3 cm tall, housings 8 cm tall, pump bodies 14 cm tall, and now
and then a housing lying on its side. The gate has three sensors made of rays, and a
program that names each part from their readings. The scene is in
`code/crates/ch10-spatial-queries/src/gauge.rs`; its parts are boxes with these sizes:

```rust
{{#include ../../code/crates/ch10-spatial-queries/src/lib.rs:part_kinds}}
```

### A light curtain

A measuring light curtain is two posts with a row of senders on one and receivers on the
other, each pair a beam. Which beams a part blocks tells its height, and how long they
stay blocked, at a known belt speed, its length. Real curtains have beams 5 to 30 mm
apart and report the highest blocked beam, or the pattern of all of them, every few
milliseconds. In `sensing.rs` a curtain is one component:

```rust
{{#include ../../code/crates/twin2-physics/src/sensing.rs:light_curtain}}
```

A curtain casts its beams on demand, all of them after every step, and keeps a bit per
beam:

```rust
{{#include ../../code/crates/twin2-physics/src/sensing.rs:read_curtains}}
```

### A laser distance sensor

A laser distance sensor looks along its beam and reports the distance to the first thing
it meets. Mounted above a belt, looking down, it measures the height of whatever passes
under it; mounted at a belt's entry, looking along it, the free length in front of the
entry (the twin's lasers, later in this chapter). Its reading has a case that a barrier
does not: nothing in range. A real sensor reports that as such, not as zero, and so
does this one:

```rust
{{#include ../../code/crates/twin2-physics/src/sensing.rs:distance_sensor}}
```

### A profile scanner

A scanner sweeps a laser beam over a fan with a rotating mirror and measures a distance
at each angle. Lying in a horizontal plane on a vehicle, it is the 2D lidar of Chapter
12; standing in a vertical plane across a belt, it measures the cross-section of every
part that passes, which is what profile sensors on inspection lines do. The component
takes the fan's axis, its zero direction and its angles:

```rust
{{#include ../../code/crates/twin2-physics/src/sensing.rs:scanner}}
```

A real scanner does not measure its whole fan at once. Its mirror turns, a beam at a
time, and a full sweep takes 20 to 40 ms. `per_step` mimics that: with a fan of 541
beams and `per_step` at 135, a sweep takes four steps, as a scanner turning at 16 Hz.
A scanner moving past an object, or an object moving past it, then sees the object
skewed, because each sector was measured at a different moment; real scanners do the
same, and the data of a fast one is corrected for its own motion. The gauge's profiler
measures its whole fan in every step, which is what a laser line profiler, sampling at
kilohertz rates, comes close to:

```rust
{{#include ../../code/crates/twin2-physics/src/sensing.rs:sweep_scanners}}
```

The scanner computes each beam's direction from the entity's `Position` and `Rotation`
if it has them, like a `RayCaster`, so a scanner on a vehicle needs nothing else.

### The gate

The gauge builds its gate from the three: the curtain with 18 beams 10 mm apart, the
laser 40 cm above the belt, and the profiler 35 cm above it, with 41 beams over 60
degrees across the belt:

```rust
{{#include ../../code/crates/ch10-spatial-queries/src/gauge.rs:gate}}
```

```rust
{{#include ../../code/crates/ch10-spatial-queries/src/gauge.rs:spawn_gate}}
```

The filters differ on purpose. The curtain's beams run between the guides and see parts
only. The laser and the profiler look down onto the belt, and a real one would see the
belt and the guides too: their filter has both layers, and the laser reads 400 mm when
no part is under it.

As in Chapter 6, the plant does not produce readings. It writes what perfect sensors
would report, the curtain's highest blocked beam, the laser's distance and the width of
the profile:

```rust
{{#include ../../code/crates/ch10-spatial-queries/src/gauge.rs:measure_gate}}
```

The width is what a profile sensor computes inside itself: the points of the profile
that stand above the belt, inside a region of interest that leaves out the guides,
which are in the profile too. The signal layer then adds what real sensors add:

```rust
{{#include ../../code/crates/ch10-spatial-queries/src/gauge.rs:signals}}
```

### Naming the parts

The gauge's program reads readings only. A part starts when the curtain is blocked and
ends when it clears; in between, it keeps the highest beam, the laser's shortest
distance and the widest profile, and the device times of the curtain's two changes give
the length:

```rust
{{#include ../../code/crates/ch10-spatial-queries/src/gauge.rs:gauge_program}}
```

```sh
cargo run -p ch10-spatial-queries --example ch10_light_curtain
```

```text
  #  beam  length [mm]  laser [mm]  width [mm]  verdict
  1    10        121.1       100.4        79.0  housing on its side
  2     8        121.1        81.1        99.0  housing
  3     3        140.6        30.6        84.0  cover
  4     8        121.1        80.9        99.0  housing
  5    14         97.7       140.7        89.0  pump body
  6     8        121.1        80.4        99.0  housing
...
```

![The measuring gate after 16 seconds. A housing (orange) is in the gate: the curtain's lower beams are red, the laser (pink, from the yellow bridge) and the profile scanner's fan (violet) end on its top. A pump body (green) has just left the gate (right); another pump body and a housing come along the belt. The panel lists the three signals and the parts measured so far; the trace at the bottom plots the laser's height reading over the curtain's highest blocked beam.](../images/screens/ch10_light_curtain.png)

Every part is named right, and the numbers show what each sensor's resolution does:

- **The curtain's height is a band.** Beam 8 is 75 mm above the belt and beam 9 is
  85 mm, so beam 8 says "at least 75, less than 85". Ten millimeters are enough to
  separate these parts, and a housing on its side, 100 mm tall, blocks two beams more.
- **The length is quantized by the step.** At 0.25 m/s a part moves 3.9 mm per step, and
  the curtain changes only at the end of a step: the 120 mm housing measures 121.1 mm
  each time, the 100 mm pump body 97.7.
- **The minimum of noisy samples is biased.** The laser's noise is 0.3 mm, and the
  program keeps the shortest of about thirty readings over a part's top. The smallest of
  thirty noisy samples lies about two standard deviations below their mean: every
  height reads 0.4 to 0.9 mm high. A real gauge averages the readings over the part's
  flat top instead (the first exercise).
- **A fan's beams are apart.** At a cover's top, 32 cm below the profiler, its beams are
  8 mm apart, and the width of a 100 mm cover is measured between the outermost beams
  that land on it: 84 mm. The housings are 5 cm closer to the profiler, and come out
  right to within a millimeter. A profile is only as fine as its beams are dense where
  the part is.

A test in `tests/gauge.rs` runs the gate for two simulated minutes without a window and
checks that every part was named right and that every kind came along:

```rust
{{#include ../../code/crates/ch10-spatial-queries/tests/gauge.rs:gauge_test}}
```

> [!WARNING]
> A safety light curtain or a safety laser scanner is wired to a safety relay or a
> safety controller, which stops the machine whatever any software says. A simulated one
> shows where its protective field lies and lets you test the logic around it; it never
> replaces the device, and no safety function may depend on a signal from the twin
> (Chapter 6).

## Shapes as sensors

Rays ask about lines. Many questions are about volumes: is this spot free, what lies
just ahead of this part. Two small functions in `sensing.rs` answer them.

### Is the spot free?

A feeder, a station handing a part on, a gripper about to set a part down: each must
know that the spot is free. Chapter 8's twin asks its entry barrier, and its feeder
learned the hard way that a barrier sees a part it has just placed only later, so it
needed a cycle of its own. An intersection test asks the world directly:

```rust
{{#include ../../code/crates/twin2-physics/src/sensing.rs:spot_is_free}}
```

The third experiment sets a part down at a belt's entry, under a sensor collider like
the twin's entry barrier, and asks both, in the next system of the same tick:

```rust
{{#include ../../code/crates/ch10-spatial-queries/examples/ch10_ray_lab.rs:look_at_entry}}
```

```text
-- a part set down at a belt's entry: when is the spot taken?
  spot_is_free (a shape query): in the same tick
  the entry barrier (a sensor collider): in the next tick
```

Avian adds a collider to its trees when the collider is inserted, with the position its
`Transform` gave it, so the query sees the part as soon as the command that spawned it
has been applied. The barrier needs a physics step to find the contact. The gauge's
feeder uses the query, and needs no cycle beyond the machine's own:

```rust
{{#include ../../code/crates/ch10-spatial-queries/src/gauge.rs:feed}}
```

### What lies ahead?

A shape cast moves a shape along a line and reports the first collider it would meet.
Cast a part's own box a centimeter forward, and you learn what is right in front of it:
the part ahead in a queue, the stop at the end of the belt, or something that should not
be there. The fourth experiment does exactly that, for a part resting in the middle of a
belt at rest and for a part resting against a stop:

```text
-- what lies within 2 cm ahead of a part at rest, a cast of its shape
  its own shape  against a stop     stop at 0.0000 m
  its own shape  on a belt at rest  belt at 0.0000 m
  4 mm slimmer   against a stop     stop at 0.0000 m
  4 mm slimmer   on a belt at rest  nothing
```

The part in the middle of the belt has nothing in front of it, and its own shape says
"the belt, at distance zero". A body at rest touches what it rests on, within the
contact tolerance or slightly overlapping it, and a cast that starts touching something
hits it at once, in any direction. The cast has to ask the question you mean, so the
function uses a copy of the part a few millimeters smaller in every dimension, which
clears the belt below and the guides beside it, and moves it the extra half of the
difference further:

```rust
{{#include ../../code/crates/twin2-physics/src/sensing.rs:ahead}}
```

The same function answers the question before a pusher extends (Chapter 9): cast the
pusher's head along its stroke, and a hit means that something stands in its path.

## Two ways to notice a jam

A jam is a part that stops where it should move: two parts wedged at a transfer, a part
turned across a belt, a part caught on a guide, something lying across the guides. The
chapter's second window, `ch10_jam_watch`, makes one. Housings ride a lane 24 cm wide
into a funnel that centers them into a lane 12 cm wide; every sixth part is a housing of
the next size up, 15 cm wide, which wedges between the funnel's plates. The parts behind
it queue up. The scene is in `src/jams.rs`. Two things notice the jam, and they notice
different things.

### What a controller sees

A real line has no cameras that understand jams. It has barriers, and it detects jams
from timing: a barrier that stays blocked longer than a part needs to pass it. The
funnel has a beam barrier across its throat, where every part passes in half a second
and where a part that wedges sits. Its level is a signal of Chapter 6's layer, and the
control logic watches it:

```rust
{{#include ../../code/crates/ch10-spatial-queries/src/jams.rs:watch_eye}}
```

The first version of this function timed the blockage with the reading's own time stamp,
`eye.at_s - since`, and never raised an alarm. A barrier's signal reports changes only:
while it stays blocked, no new sample arrives, and the reading keeps the time of the
change. A PLC's timer runs on the controller's clock, and so must this one:
`SignalClock::now_s`. The alarm itself is an entity event on the funnel, observed by the
alarm list (Volume 1, Chapter 7):

```rust
{{#include ../../code/crates/ch10-spatial-queries/src/jams.rs:jam_events}}
```

The controller knows that something blocks its barrier, not which part, not why.

### What the model can tell

A simulation knows more. It can look at every part that rests on a running belt and ask
what lies right ahead of it. Another part: it queues, which is normal. Anything else, or
nothing at all: it is stuck, and the cast says by what. That is not a sensor any real
line has, so the scene reports it as a diagnosis of the model, next to the alarm a
controller would raise:

![The watch's decision for each part at rest, at each look. A part ahead, or the stop, explains a rest; anything else, for a second, is a jam.](../images/ch10-jam-watch.svg)

```rust
{{#include ../../code/crates/ch10-spatial-queries/src/jams.rs:watch_parts}}
```

`AtRest` holds the time since which a part's rest has gone unexplained. A part that
queues restarts it with every look, so a part whose front neighbor has just been taken
away gets a full second to start moving before anyone suspects it. The first version of
the twin's watch, later in this chapter, renewed it only once a second, and raised false
alarms whenever a station took the front part of a queue at the wrong moment.

```sh
cargo run -p ch10-spatial-queries --example ch10_jam_watch
```

```text
  17.73 s  part 6 (Oversized) stuck at x = -0.20 m, by funnel plate (left)
  18.66 s  funnel eye blocked for more than 2 s
```

![The funnel 21 seconds into the run. The oversized housing (red) is wedged between the funnel's plates; the watch outlined it in red and selected it, and the next housing queues behind it. The panel lists both alarms, newest first: the model's diagnosis came a second before the barrier's timer. It also shows what the selected part touches, from Avian's contact graph.](../images/screens/ch10_jam_watch.png)

The model named the part and the plate a second after the part came to rest; the
barrier's timer fired at two seconds of blockage, as configured. A test checks both, and
that the housings queued behind the jam are not reported:

```rust
{{#include ../../code/crates/ch10-spatial-queries/tests/jams.rs:jams_test}}
```

## Neighbor search without a hand-built hash

Volume 1, Chapter 12 found every point's neighbors within a radius with a sorted grid,
and the layout of that index mattered as much as having one. Avian keeps an index of its
colliders anyway; if the points of a simulation are bodies already, the trees are free.
`ch10_neighbors` repeats Volume 1's benchmark with Avian's queries next to its two grid
versions. The points are Volume 1's, from the same generator and seed, each now also a
collider, a sphere a micrometer across that interacts with nothing:

```rust
{{#include ../../code/crates/ch10-spatial-queries/examples/ch10_neighbors.rs:points}}
```

Avian can answer in two ways. `shape_intersections_callback` with a sphere of the search
radius finds the colliders that meet it, with an exact test of each candidate's shape.
`aabb_intersections_with_aabb_callback` uses the trees as a broad phase only: every
collider whose box meets the search square. Both need the exact distance check, because
a collider a micrometer across that meets a sphere of radius 1 can lie up to a
micrometer outside it:

```rust
{{#include ../../code/crates/ch10-spatial-queries/examples/ch10_neighbors.rs:avian_search}}
```

```sh
cargo run --release -p ch10-spatial-queries --example ch10_neighbors
```

```text
Neighbor search within radius 1, about 10 neighbors per point, 14 threads
Median of 5 runs in ms:
  points                                       1000      10000     100000
  all pairs, par_iter_mut                     0.102      4.345          -
  sorted grid (Volume 1)                      0.034      0.703      9.727
  sorted grid, par_iter                       0.044      0.284      2.606
  Avian: sphere intersections                 0.438      7.914    144.596
  Avian: box intersections                    0.263      5.620     81.738
  Avian: box intersections, par_iter          0.133      0.866     12.014
  Avian: a step with every point moving       0.615      2.771     15.970
  neighbor pairs found                         4904      49720     497973
  all methods agree: yes
```

The last two lines first: every method found the same pairs, and the same number as
Volume 1's table, 497,973 for 100,000 points. Then the timings:

- **The grid wins.** At 100,000 points, the sorted grid rebuilds and searches in 10 ms
  on one core; Avian's box search needs 82 ms, the exact sphere test 145 (between 141
  and 169 in three runs of the program). A BVH answers any shape against any collider,
  and pays for that generality per query: a descent through the tree, a lookup of each
  candidate's collider, a shape test. A grid sized for one radius and points without
  extent does none of that.
- **In parallel, the gap narrows.** Queries only read the trees, so `par_iter_mut` can
  run them on all cores: 12 ms against the parallel grid's 2.6.
- **The index is not free if the points move.** One physics step with every point moving,
  which integrates the bodies and refits the dynamic tree, takes 16 ms at 100,000 points:
  more than the grid's whole rebuild and search. If the points are bodies anyway, that
  cost is already paid; if they are not, colliders are an expensive index.
- **Below a few thousand points, it does not matter.** Everything takes well under a
  millisecond.

So Volume 1's grid is not obsolete. Use Avian's queries for neighbors of things that are
colliders already, and of very different sizes, a part next to a rack next to a vehicle,
where a uniform grid's cell size fits none of them. Use a flat grid for many points of
one kind that need their neighbors every step. `bevy_spatial`, a crate that kept a k-d
tree as a resource, is still on Bevy 0.16.

## Collider picking

Volume 1, Chapter 22 explained Bevy's picking pipeline: backends turn each pointer into
a ray and report what it hits as `PointerHits`, the hover map merges the backends'
reports by depth, and events such as `PointerClick` are triggered on the entities hit,
bubbling up the hierarchy. The mesh backend tests the ray against triangles. Avian's
backend, `PhysicsPickingPlugin`, tests it against colliders: in `PreUpdate`, in
`PickingSystems::Backend`, one `cast_ray_predicate` per pointer and camera, through the
same trees as every other query. Add it yourself; `PhysicsPlugins` does not:

```rust
{{#include ../../code/crates/ch10-spatial-queries/examples/ch10_jam_watch.rs:app}}
```

Every collider is pickable unless its entity has `Pickable::IGNORE`; a camera with a
`PhysicsPickingFilter` limits its rays to some layers, and
`PhysicsPickingSettings::require_markers` makes picking opt-in, for cameras and entities
with `PhysicsPickable`. In 3D the backend reports only the closest hit. Sensors are
colliders too, and a pointer over a barrier's box picks the barrier: give it
`Pickable::IGNORE`, as the twin's view does for its fixtures. The click itself is an
ordinary pointer event:

```rust
{{#include ../../code/crates/ch10-spatial-queries/examples/ch10_jam_watch.rs:select_on_click}}
```

The jam window's panel then shows the selected part, its speed, how long it has rested,
what holds it, and what it touches, from `Collisions`, the system parameter over Avian's
contact graph. The light barrier, the alarms and the feeder come bundled in a system
parameter of the file's own, `JamState`:

```rust
{{#include ../../code/crates/ch10-spatial-queries/examples/ch10_jam_watch.rs:show_panel}}
```

### Triangles or colliders

What does a collider save? The sixth experiment times one pointer's ray against a part
as a CAD export would give it, a ball of 81,920 triangles, both ways:

```rust
{{#include ../../code/crates/ch10-spatial-queries/examples/ch10_ray_lab.rs:pointer_ray}}
```

```text
-- a pointer's ray against a part of 81920 triangles
  its triangles (MeshRayCast):   162.21 us
  its collider (SpatialQuery):     0.08 us
```

Mesh ray casting culls by bounding box and then tests every triangle of each candidate
mesh: 160 microseconds for this one part, per pointer, per frame. The collider, a sphere,
answers in 80 nanoseconds. For the twin's stations, boxes of 12 triangles, the difference
is nothing; for a hall of machines loaded from CAD files (Volume 3), it decides whether
picking fits into a frame. Bevy's mesh backend has its own remedy, a `SimplifiedMesh`
component with a coarser mesh for ray casts.

Two differences matter beyond speed. A collider is not the visible surface: a click on a
machine whose collider is a box picks the box, and a point picked on it is a point on the
box, not on the part. Measuring on a CAD model needs mesh picking. And the collider is
where the physics put the body at the end of the last step, while the mesh is drawn
where interpolation puts it in this frame (Chapter 7); for a part moving at 0.3 m/s, the
two are less than 5 mm apart.

Both backends can run in one app, and both report their hits; the hover map orders them
by depth. Give each entity one way to be picked: `Pickable::IGNORE` on a mesh whose
collider stands for it, or `MeshPickingSettings::require_markers`, with
`MeshPickingCamera` on the camera and `Pickable` on the meshes that should be picked by
their triangles.

## The twin, version 2

The twin's physical mode gets a new plugin, `LineWatchPlugin` in
`twin2-physics/src/watch.rs`, which both binaries add with `--physical`. It does three
things.

### Stations as bodies

So far the twin's stations were boxes in the view and nothing in the physics. A part
that left a belt never met one, rays passed through them, and Chapter 12's vehicles
would drive through them. Now every station gets a body of its footprint:

```rust
{{#include ../../code/crates/twin2-physics/src/watch.rs:station_body}}
```

It belongs to the new layer `FlowLayer::Station` and filters none, so it never touches
anything: the physics of the belts is exactly what it was. But queries with that layer
in their mask see it, and so does the pointer. The view of the physical mode adds the
collider picking backend, and lets the stations' bodies select their stations:

```rust
{{#include ../../code/crates/twin2-viz/src/physics.rs:pick_station_bodies}}
```

The station's own mesh gets `Pickable::IGNORE`, so that a click is reported once, by the
collider. The gizmo box around the selected station is the one of Volume 1's twin;
Volume 3 replaces it with outlines.

### A laser at every entry

Every belt gets a laser distance sensor at its start, at the parts' mid-height, looking
along the belt. It sees parts and the belt's stop: the distance it reads is the free
length in front of the entry, from a part on its way or from the end of a queue, and the
belt's whole length when the belt is empty. Its reading is a signal of the twin,
`<station>.infeed_distance`, fed by the twin's simulation with the noise of a
time-of-flight laser:

```rust
{{#include ../../code/crates/twin2-physics/src/watch.rs:build_lasers}}
```

Like the robot cell's signals (Chapter 9), these are not in the twin's tag map and have
no protocol addresses yet. Chapter 11 has a use for them: the physical capacity of a
belt, which the discrete mode's `capacity` should be calibrated against.

### The jam watch

The jam watch is the model's diagnosis of the chapter's funnel, applied to every belt of
the line, four times a second. Its queries come in two system parameters of the same
file: `Watched`, the conveyors, belts and parts it looks at, and `Lookout`, the spatial
query with what it may see ahead of a part and the names to report it by:

```rust
{{#include ../../code/crates/twin2-physics/src/watch.rs:watch_belts}}
```

The rules are the funnel's, with one addition: a part resting against its belt's stop is
explained too, although the arrival barrier normally marks it arrived first. A jam is an
alarm at the station the belt feeds, and `TransportStats::jams` counts them.

The twin's parts never jam on their own: they are all the same size, and the belts are
straight. So the watch comes with a fault to drill it: an obstacle across a belt's
guides, a board lying on their tops, low enough that a housing's upper half runs into it:

```rust
{{#include ../../code/crates/twin2-physics/src/watch.rs:drop_obstacle}}
```

Three tests in `tests/watch.rs` say that the pieces work. The stations are bodies that a
ray from above hits and no part has ever touched:

```rust
{{#include ../../code/crates/twin2-physics/tests/watch.rs:bodies_test}}
```

An obstacle on the belt into Mill jams the next part, the alarm says by what, and Mill
starves:

```rust
{{#include ../../code/crates/twin2-physics/tests/watch.rs:jam_test}}
```

And an hour without obstacles raises no jam, while the lasers stay between the entry and
the stop:

```rust
{{#include ../../code/crates/twin2-physics/tests/watch.rs:quiet_test}}
```

### In the binaries

The headless binary takes `--obstacle-at MIN`, which lays the obstacle across the first
belt after that many simulated minutes, and then lists what the watch found:

```sh
cargo run -p twin2-app --bin twin2-headless -- --hours 1 --seed 42 --report --physical --obstacle-at 20
```

```text
Plant line1: Line 1 - pump housings, 5 stations, loaded in 0.01 s
Physical mode: conveyors as belts in Avian, 64 steps/s
Simulated 1 h (seed 42) in 21.53 s of wall time: 167x real time

Line KPIs after 1.0 h
  output        27 good, 1 scrapped, 1 failures
  throughput    27.0 parts/h
  lead time     5.8 min (average)
  WIP           5 now, 5.92 average
  line OEE      37.1 %
  Little's law  L = 5.92, lambda * W = 2.64

station   avail   perf   qual    OEE   util starved blocked fails
Saw       90.0%  27.8% 100.0%  25.0%  25.9%    0.0%   64.1%     1
Mill     100.0%  30.2% 100.0%  30.2%  33.9%   66.1%    0.0%     0
...

The line's watch:
   20.1 min  Mill: part 29 jammed on the infeed belt, 1.71 m before the stop, held by obstacle
```

The obstacle lay 1.6 m before the stop; the housing's center, 6 cm behind its face, rests
1.71 m before it. From the twentieth minute on, nothing reached Mill: the line made 27
good parts instead of 63, Saw spent most of the hour blocked by the full belt, and every
station after Mill starved. Little's law no longer balances, because the parts on the
blocked belt never leave the line: the law holds for a line in a steady state, and a
jammed line is not in one.

Without the obstacle, the hour makes the same 63 good parts and 1 scrapped, with the same
lead time of 7.3 minutes, as in Chapters 8 and 9: the station bodies touch nothing, and
the lasers and the watch only look. In the window, `J` lays the obstacle and clears it
again, and `--obstacle-at` works there too:

```sh
cargo run -p twin2-app --bin twin2-app -- --physical --seed 42 --obstacle-at 15.25
```

![The twin's first belt 16 minutes into a run with seed 42, an obstacle (amber) lying across its guides since 15:15. The next housing ran into it and stopped; the watch outlined it in red, and the alarm list (bottom left) says where and by what. The belt's entry laser (red line, from the left) ends on the jammed part. Mill (right) is starved.](../images/screens/ch10_twin_jam.png)

## When not to use spatial queries

- **A barrier that only switches.** A sensor collider with collision events (Chapter 8)
  reports instead of being asked, and its timing, a step and a few millimeters, is
  enough for a station that waits for a part. Use a ray where the timing or the
  position is the measurement.
- **Many points that need their neighbors every step.** A flat grid built for one
  radius beat Avian's trees by eight times on one core, and the trees cost a physics
  step to keep up to date for points that have no other reason to be bodies.
- **A point on a visible surface.** Measuring on a CAD model, or placing a label where
  the user clicked, needs the triangles: mesh picking.
- **Anything about what a camera sees.** Color, texture, a printed label, a code to read:
  a render target (Volume 1, Chapter 24), not a ray.
- **A jam the real line cannot see.** The model's diagnosis is for engineers looking at
  the twin. Control logic that will run on a PLC (Chapter 19) may use only what the real
  sensors give it, and the twin's own logic should keep to the same rule.

## Common pitfalls

- **Sensors in the way.** Rays hit sensor colliders: give every query a mask, or every
  barrier of Chapter 8 blocks every laser.
- **A disabled body that is still hit.** `RigidBodyDisabled` leaves the collider in the
  trees; `ColliderDisabled` takes it out.
- **Hits taken in order.** `ray_hits` and `RayHits` are in the order of the trees, not of
  distance. Sort them, or ask `cast_ray` for the first.
- **A shape that starts touching.** A part at rest touches the belt it rests on; a cast
  of its own shape hits the belt at distance zero. Cast a slightly slimmer copy.
- **A timer on a signal that reports changes.** The reading's time stamp is the time of
  the last change; a blockage is timed on the controller's clock.
- **A diagnosis that forgets why a part rested.** Count the time a rest has gone
  unexplained, and restart it whenever a look explains it.
- **`GlobalTransform` in the fixed loop.** It is propagated in `PostUpdate`, a frame late
  for a sensor in `FixedPostUpdate`; use `Position` and `Rotation`, as `RayCaster` does.
- **Two picking backends on one entity.** Both report it; give each entity one.

## Summary

- Avian answers ray casts, shape casts, point projections and intersection tests from
  four BVHs of collider boxes. Dynamic and kinematic colliders are refitted after the
  solver, so queries see the positions at the end of the last step, a step later than
  contacts.
- `SpatialQuery` answers on demand; `RayCaster` and `ShapeCaster` cast after every step
  for their entity, following its `Position` and `Rotation`. Both cost a third of a
  microsecond per ray, and agree.
- A beam barrier switches when the part crosses the beam, late by less than a step; a
  sensor collider is a box wider than the beam, stamped with the start of the step.
  Rays hit sensors and disabled bodies: mask them.
- A light curtain, a laser distance sensor and a profile scanner are rows and fans of
  rays. Through Chapter 6's signal layer they name every part of a mixed stream; their
  resolution (beam pitch, step, noise, beam spacing) shows in every reading.
- `spot_is_free` sees a part in the tick it was placed; `ahead` says what holds a part,
  with a slimmer copy of its shape.
- A controller detects a jam from a barrier blocked too long; the model can name the part
  and what holds it. The twin's watch does that on every belt, and its lasers measure
  the free length at every entry.
- For points that need neighbors every step, Volume 1's grid stays faster. For picking
  detailed meshes, colliders are three orders of magnitude cheaper, but they pick the
  collider, not the surface.

## Exercises

1. **A better height.** The gauge keeps the laser's shortest distance, biased by its
   noise. Average the readings over the middle half of the part's passage instead, and
   compare the error over a hundred parts.
   *Hint:* record the readings between the curtain's two changes in `Passing`, and use
   the length to find the middle half.
2. **A pusher that looks first.** Give Chapter 9's sorter a clearance check: before the
   pusher extends, cast its head's box along its stroke, and wait while something other
   than the part to push is in the way.
   *Hint:* `ahead` with the head's size and the slider axis as the direction, excluding
   the part the barrier sees.
3. **A scanner that sweeps.** Put a `Scanner` of 541 beams over 270 degrees on a
   kinematic body moving at 1 m/s past a row of boxes, once with `per_step` at 541 and
   once at 34 (a sweep in 16 steps). Plot both point clouds. How skewed is a box, and
   how would you correct it?
   *Hint:* each beam's point belongs to the body's position at the step it was cast;
   store the step with the range.
4. **Capacity from the lasers.** Run the physical twin for an hour with the first belt's
   capacity raised to 40, and find the smallest free length its entry laser read. How
   many housings did the belt hold at that moment?
   *Hint:* a housing is 12 cm long; read the signal's `History` or record the signals
   (Chapter 17).
5. **Jams the controller sees.** Add the controller's view to the twin: an alarm when a
   belt's `infeed_count` stays above zero while `infeed_arrived` stays false for more
   than twice the belt's transit time. Compare when it fires with the watch's alarm.
   *Hint:* a program in `SignalSystems::Control`, timed on `SignalClock::now_s`.
