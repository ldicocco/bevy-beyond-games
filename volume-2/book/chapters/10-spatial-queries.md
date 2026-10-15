# Chapter 10 · Spatial Queries

> [!NOTE]
> **Sketch, 15 October 2026.** Part II, fourth chapter. Builds on Volume 1, Chapters
> 12 (performance and the spatial hash) and 22 (picking and ray casts), and on
> Chapters 6, 7 and 8. Crates: `avian3d` with the `spatial_query` feature and its
> collider picking backend (`bevy_picking` feature, default). Bevy 0.20 status:
> `avian3d` 0.7.0 targets Bevy 0.19; a release on PR #1070 is promised for 17–18
> October. Plan: Sections 7.1, 7.2 (Volume 3, Chapter 10), 8.8, 9.2 and 9.5.

A light barrier is a line. A laser distance sensor measures along a line, a measuring
light curtain is a row of parallel lines, and the laser scanner on a vehicle sweeps a
fan of lines across the floor. Chapter 8 approximated a barrier with a thin sensor
collider; the exact model is a ray. Asking geometric questions of the world (what does
this line hit first, what lies inside this box, which parts are within two meters of
this one) is what spatial queries are for.

Volume 1 asked such questions twice, by hand. Volume 1, Chapter 12 built a uniform
grid for neighbor search and measured how its memory layout decides its speed;
Volume 1, Chapter 22 cast rays against meshes with `MeshRayCast` and used one as a
light barrier across a conveyor. Avian answers the same questions against colliders,
from an acceleration structure it keeps up to date as they move, and it needs no
window, camera or mesh.

This chapter uses spatial queries in four roles: as sensors (barriers, curtains,
distance sensors, a scanner), as diagnostics (jam detection), as an index (neighbor
search) and as an input device (collider picking). Each role replaces something the
twin or Volume 1 did another way, and each has a place where the other way is still
better.

**In this chapter you will learn:**
- which questions ray casts, shape casts and intersection queries answer
- how to model a light barrier, a measuring light curtain, a laser distance sensor and
  a 2D lidar, and feed them into the signal model
- how to detect a jam with shape queries, and check clearance before a pusher moves
- when Avian's queries replace a hand-built spatial hash, and when they do not
- how collider picking differs from mesh picking, and when it is the cheaper choice
- how to filter a query so that a sensor sees only what its real counterpart would

## Four questions

| Query | Question it answers | Real device or use |
|---|---|---|
| Ray cast | what does this line hit first, and how far away? | light barrier, laser distance sensor |
| A fan of ray casts | what does a sweep of lines hit? | light curtain, 2D lidar, laser scanner |
| Shape cast | if this shape moved along a path, what would it hit first? | clearance for a pusher, a vehicle's look-ahead (Chapter 12) |
| Point and shape intersection | what is inside this region now? | jam detection, zone occupancy, a free spot on a belt |

A query is read-only: it asks about the world and changes nothing. It answers from the
colliders' positions after the last physics step, so a sensor built on queries runs
after the step, in the same set as the collision events of Chapter 8. Avian offers
queries both on demand, from a system that asks, and as components that cast every
step on behalf of the entity they belong to (check both forms and their names in
0.20). The first suits occasional questions, the second a sensor that is always on.

## Rays as sensors

Plan:
- A light barrier as one ray: an exact beam with no thickness, read each step instead
  of reported by collision events; compare with Chapter 8's sensor collider.
- A laser distance sensor: the hit distance, with the device's range, resolution and
  noise from Chapter 6; no hit is a reading of its own, not zero.
- A measuring light curtain: a row of parallel beams; which ones are interrupted gives
  a part's height or profile as it passes, a common inline measurement.
- A 2D lidar: a fan of rays in one plane; a full scan per step, or a sector per step
  to mimic the rotating mirror.
- Filters: what a ray may hit (layers, excluded entities such as the sensor's own
  housing; check names). Cost: rays per step, measured.

> [!WARNING]
> A real safety light curtain or safety laser scanner is wired to a safety relay or a
> safety controller. A simulated one shows where the protective field lies and lets
> you test the logic around it; it never replaces the device, and no safety function
> may depend on its signal (Chapter 6).

## Shapes as sensors: jams and clearance

A jam is a part that stops where it should move: two parts wedged at a transfer, a
part turned across the belt, a part caught on a guide. Real lines detect jams
indirectly, mostly from timing: a barrier stays interrupted longer than a part should
take to pass. The twin can do the same with Chapter 8's barriers, and it can also
look: an intersection query over the transfer zone counts the parts inside it and
reads their speeds. Two parts where one should be, or a part at rest while the belt
runs, is a jam. The second method is not a real sensor, so the twin reports it as a
diagnosis of the model, next to the barrier-based detection a real controller would
use.

Plan:
- The jam becomes an entity event on the transfer, observed by the alarm list
  (Volume 1, Chapter 7); the example provokes one with an oversized part.
- A shape cast ahead of a pusher (Chapter 9): is the path clear before it extends?
- A free spot on a belt before a station sets a part down (Chapter 8).

## Neighbor search without a hand-built hash

Volume 1, Chapter 12 found every point's neighbors with a sorted grid and copied
positions, and the layout of that index mattered as much as having one. If the
entities already have colliders, Avian keeps an acceleration structure for them
anyway (check its kind and when it is updated in 0.20), and an intersection query with
a sphere around each entity returns its neighbors. Nothing has to be rebuilt by hand,
and colliders of very different sizes, from a part to a rack, are handled alike.

That does not make Volume 1's grid obsolete. For points without colliders, for
millions of them, or when every point needs its neighbors every step, a flat index
built for exactly that question will be hard to beat. Which one wins in between is a
measurement, not an opinion.

Plan:
- Repeat Volume 1, Chapter 12's benchmark with Avian's intersection queries next to
  the sorted grid, at the same sizes, and keep its last line: all methods must agree.
- `bevy_spatial`, the crate that did this as a resource, is stuck on Bevy 0.16 (plan
  Section 5.4).

## Collider picking

Plan:
- Avian provides a picking backend for `bevy_picking`: the pointer's ray is tested
  against colliders instead of triangles (Volume 1, Chapter 22's pipeline).
- Cheaper on detailed meshes, such as CAD models, where a box or a convex hull stands
  for hundreds of thousands of triangles; but it needs colliders, and it picks the
  collider, not the visible surface.
- Mixing backends: colliders for machines, meshes for the rest (check how both
  coexist and how `Pickable` applies).
- Highlighting the picked machine by tinting its material, as Volume 1, Chapter 22
  did on hover.

## The example

Plan:
- `ch10_light_curtain` (window): a belt carries parts of different heights through a
  measuring light curtain and past a laser distance sensor. Beams are drawn with
  gizmos, interrupted ones highlighted, and each part's measured height is plotted.
- `ch10_jam_watch` (window): Chapter 8's transfer with a jam zone; an oversized part
  jams, the observer raises an alarm, and clicking a part (collider picking) shows its
  speed and contacts.
- `ch10_neighbors` (headless): Volume 1, Chapter 12's benchmark with Avian's queries
  added; prints the timing table and checks that all methods agree.

## The twin, version 2

Plan:
- Light curtains and distance sensors as ray casts; jam detection with shape queries
  at every transfer (plan Section 9.5), feeding the alarm list.
- Collider picking in `twin2-viz` replaces mesh picking on the stations (plan Section
  9.2); the picked station keeps the gizmo box of Volume 1's twin (Volume 1, Chapter
  27). Volume 3, Chapter 10 adds outlines.
- Every ray-based sensor is a sensor entity in the signal layer (Chapter 6), with the
  imperfections of its real counterpart.

## When not to use spatial queries

Plan:
- A barrier that only switches: a sensor collider with collision events (Chapter 8)
  is simpler, and it reports instead of being asked.
- Points without colliders, or every point's neighbors every step: Volume 1, Chapter
  12's grid.
- Picking a point on a visible surface (measuring on a CAD part): mesh picking, which
  hits the triangles you see.
- Anything that depends on what a camera sees (color, texture, a printed label): a
  render target (Volume 1, Chapter 24; Chapter 6).

> [!IMPORTANT]
> **Open questions.** On the 0.20 release, check the names and the two forms of the
> query API (on demand and per component), query filters, what structure the queries
> use and when it is updated, the collider picking backend and how it coexists with
> mesh picking. Measure the cost of a few hundred rays per step and design the
> neighbor benchmark so that it is fair to both sides. Risk: if collider picking
> misbehaves, the twin keeps mesh picking. Fallback (plan Section 10): Part II moves to
> the next edition if Avian misses the cutoff.
