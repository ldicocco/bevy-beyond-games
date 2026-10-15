# Vehicles and Routing

> [!NOTE]
> **Sketch, 15 October 2026.** Part IV, last chapter. Builds on Volume 1, Chapters 9
> (time and the fixed timestep) and 12 (performance), plus Chapter 8 (graphs) for the
> fallback, and on Chapters 13, 15 and 16. Crates: `avian3d`, `avian2d` for 2D floor
> plans, and `vleue_navigator` or `bevy_landmass`. Bevy 0.20 status: Avian's release
> on PR #1070 is promised for 17–18 October; Avian's `character_controller` is on main
> (check that it is in the release). `vleue_navigator` 0.16.0 targets Bevy 0.19, with
> only a Dependabot bump on GitHub; `bevy_landmass` 0.12.1 targets Bevy 0.19, with a
> `bevy-0.20` branch on the release candidate since 20 September. Plan: Sections 5.2,
> 7.1, 9.5 and 10.

Finished pump housings leave Volume 1's twin by disappearing: the last station writes
a `PartCompleted` message and despawns the part. In a plant, something has to take
them away. More and more often that something is a vehicle: an automated guided
vehicle (AGV) that carries a full tote from the end of the line to the warehouse and
brings an empty one back, around the clock, sharing the aisles with forklifts and
pallets left where they should not be.

Vehicles in plants come in two kinds. Classic AGVs follow fixed tracks: a magnetic
tape or a wire in the floor, or markers they read as they pass. Routing one is a
search on a network of track segments, and traffic is managed by reserving segments.
Autonomous mobile robots (AMRs) move freely across the floor, plan their paths around
whatever is in the way, and see the hall through laser scanners. This chapter models
both: the first with a graph of edge entities from Volume 1, Chapter 8, the second
with a navigation mesh from `vleue_navigator` or `bevy_landmass`.

Vehicles also bring together what Part IV has built: a body that moves at the fixed
step (Chapter 13), a load held by a joint (Chapter 15), and a fan of ray casts as a
scanner (Chapter 16). And because a hall floor is flat, the chapter asks whether a 2D
physics world is the better model.

**In this chapter you will learn:**
- the difference between track-guided AGVs and free-navigating mobile robots, and how
  each is routed
- how to move a vehicle as an Avian body, and why a vehicle is usually kinematic
- how to route on a graph of track segments, and reserve segments so vehicles do not
  block each other
- how a navigation mesh is built from a floor plan, and how a crate plans paths on it
- how a simulated laser scanner slows and stops a vehicle in front of an obstacle
- when `avian2d` is the better model of a hall floor

## Two kinds of vehicle

| | Track-guided AGV | Autonomous mobile robot |
|---|---|---|
| Follows | a fixed network: tape, wire, floor markers | any free path across the floor |
| Routing | shortest path on a graph | path planning on a navigation mesh |
| An obstacle ahead | stops and waits | slows, waits, or plans around it |
| In this chapter | edge entities (Volume 1, Chapter 8) | `vleue_navigator` or `bevy_landmass` |

The two are not old and new versions of one idea. Track-guided vehicles are
predictable, which is why many plants keep them for heavy loads on fixed routes: their
paths are known in advance and their traffic can be planned. Mobile robots are
flexible, at the price of behavior that depends on what they meet. A twin that serves
a plant models the kind the plant has.

## The vehicle as a body

A vehicle must collide with things, be seen by sensors and carry a load, so it is a
body. But its motion is not the result of forces the way a part's is. A real vehicle's
drive controller follows a speed command closely, within its limits of acceleration
and turn rate. The honest model is therefore a kinematic body that your system moves
along its path at the commanded speed, with those limits applied, and that checks
ahead before it moves. A dynamic body pushed by forces is the right choice only when
the study is about the collision itself.

Plan:
- A differential drive: forward speed and turn rate, integrated at the fixed step
  (Volume 1, Chapter 9), with acceleration limits from the data sheet.
- Moving a kinematic body and stopping at obstacles: a shape cast ahead (Chapter 16),
  or Avian's character controller if it is in the 0.20 release (check what it does).
- Motion locked to the floor plane (check how 0.20 locks axes).
- The load: a tote held by a fixed joint while carried (Chapter 15), or made a child
  of the vehicle when no forces on it matter.

## Routing on a graph

Plan:
- The track network as edge entities between node entities (Volume 1, Chapter 8):
  pickup docks at the line, drop docks in the warehouse, junctions in between.
- Shortest paths with a `petgraph` cache rebuilt when the network changes, as
  Volume 1, Chapter 8 suggests for heavy graph algorithms.
- Following a path: segment by segment, a setpoint per fixed step.
- Traffic: a vehicle reserves the next segments and junctions before it enters them
  and releases them behind it. Reservations prevent collisions, and a simple rule
  (reserve the whole way to the next waiting point) prevents most deadlocks. Real
  fleet managers are built around the same idea.
- This half of the chapter needs neither navigation crate, and it is the fallback if
  neither reaches 0.20.

## Navigation meshes

Plan:
- A navigation mesh is the walkable floor as polygons; a path is found across the
  polygons, then straightened through the edges it crosses.
- The floor plan comes from the layout configuration (Chapter 7): walls, machines,
  racks and the line itself as obstacles, inflated by the vehicle's radius.
- An obstacle that appears (a pallet in an aisle) updates the mesh and triggers a
  replan.
- `vleue_navigator` and `bevy_landmass` divide the work differently: how each builds
  its mesh, whether it reads obstacles from Avian colliders, and whether it steers
  agents or only returns paths (check both on their 0.20 ports). Pick one after a
  trial; the chapter shows one, the other in a short comparison.

## Seeing obstacles

A mobile robot does not trust its map. A laser scanner at its front sweeps a plane a
few centimeters above the floor, and two fields are configured in it: a warning field,
in which the vehicle slows down, and a protective field, in which it stops. Both grow
with speed, because a faster vehicle needs more room to stop. In the twin, the scanner
is the fan of ray casts from Chapter 16, swept in the floor plane: the nearest hit
inside each field decides the vehicle's speed limit for the next step.

The scanner is a sensor in Chapter 26's sense, with readings, a timestamp and the
imperfections of the real device. As in Chapter 16, the simulated protective field
helps you design and test the behavior around it; the safety function of a real
vehicle stays in its certified scanner and controller.

Plan:
- Field sizes as a function of speed; the hits drawn with gizmos.
- A track-guided AGV uses the same scanner but only stops; a mobile robot replans.

## Flat floors: `avian2d`

A hall floor is almost always flat, vehicles move in its plane, and the questions a
fleet study asks (routes, congestion, waiting times, how many vehicles) are
two-dimensional. `avian2d` offers the same concepts with 2D shapes, at a lower cost
per body, and pairs naturally with a 2D floor plan or the schematic view of Chapters
19 and 20. The 3D twin keeps `avian3d`, where vehicles share the world with belts and
robots.

Plan:
- When 3D is needed: ramps and lifts, loads near overhead conveyors, a 3D view.
- Whether `avian2d` and `avian3d` can share one app (check); until then, a separate
  floor-plan example.

## The example

Plan:
- `ch18_track_agvs` (window): three AGVs on a graph of segments between the end of the
  line and a warehouse with four docks; reserved segments are highlighted, and a panel
  shows deliveries per hour and waiting time per vehicle. Needs no navigation crate.
- `ch18_mobile_robots` (window): two AMRs on a navigation mesh built from a floor
  plan, with scanner fans; a pallet dropped into an aisle forces a replan.
- `ch18_fleet_2d` (headless): the same hall in `avian2d` with ten vehicles for a
  simulated shift; prints deliveries, congestion per segment and vehicle utilization.

## The twin, version 2

Plan:
- AGVs carry finished parts to a warehouse (plan Section 9.5): the last station fills
  a tote at a pickup dock, and a vehicle takes it away when it is full.
- Which vehicle takes which job is control logic, and a natural candidate for
  user-defined dispatch rules (Chapter 12).
- Scanners and drive commands in the signal layer (Chapter 26); vehicles only in the
  physical mode. In the discrete mode, delivery is a transport delay behind the same
  seam as a conveyor (Chapter 14).

## When not to use vehicles as bodies

Plan:
- Fleet sizing (how many vehicles for this throughput?): a discrete model with travel
  times from the graph; physics adds nothing.
- Track-guided vehicles in an aisle no one else uses: the graph and plain transforms.
- A real fleet with its own fleet manager: connect the twin to it (Chapter 27) instead
  of simulating its decisions.

> [!IMPORTANT]
> **Open questions.** Try both navigation crates on their 0.20 work and pick one;
> check whether either reads Avian colliders as obstacles and whether it steers
> agents. Check that Avian's character controller is in the 0.20 release and what it
> does, how to lock motion to a plane, and whether `avian2d` and `avian3d` can coexist.
> Decide whether to mention VDA 5050, the MQTT-based interface between fleet managers
> and vehicles, in Chapter 27 or here. Risks: two crates without a 0.20 port, on top of
> Avian. Fallback (plan Section 10): Avian bodies following paths on a graph (Volume 1,
> Chapter 8), which is this chapter's first half; if Avian itself misses the cutoff,
> the chapter moves to the next edition with the rest of Part IV.
