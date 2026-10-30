# Vehicles and Routing

Finished pump housings leave the twin's line through the robot cell of Chapter 9: the
arm sets each one on a short packing belt, and at its end the packers take it, and it
is gone. In a plant, the packers fill a tote, and something has to take the full tote
away. More and more often that something is a vehicle: an automated guided vehicle (AGV)
that carries a full tote from the end of the line to the warehouse and brings an empty
one back, around the clock, sharing the aisles with forklifts and pallets left where they
should not be.

Vehicles in plants come in two kinds. Classic AGVs follow fixed tracks: a magnetic tape
or a wire in the floor, or markers they read as they pass. Routing one is a search on a
network of track segments, and traffic is managed by reserving segments. Autonomous
mobile robots (AMRs) move freely across the floor, plan their paths around whatever is
in the way, and see the hall through laser scanners. This chapter models the first kind
in full, with a graph of edge entities from Volume 1, Chapter 8, and then the second, on
a navigation mesh that Recast builds from the hall's colliders and `bevy_landmass` plans
and steers on.

Vehicles also bring together what Part II has built: a body that moves at the fixed step
(Chapter 7), the scanner of Chapter 10 on something that moves, and the calibration of
Chapter 11. And because a hall floor is flat, the chapter asks whether a 2D physics world
is the better model of it. The programs are in `code/crates/ch12-vehicles`; the vehicles
themselves, which the twin uses too, are a new module of `twin2-physics`, `vehicles`, and
the twin's piece is another, `delivery`.

**In this chapter you will learn:**

- the difference between track-guided AGVs and free-navigating mobile robots, and how
  each is routed
- how to move a vehicle as a kinematic Avian body, and what Avian does and does not do
  for it
- how to route on a graph of track segments, with a `petgraph` cache of the ECS's graph
- how reservations keep vehicles apart, how they can deadlock, and the rule that
  avoids it
- how a simulated safety scanner slows and stops a vehicle in front of an obstacle
- when `avian2d` is the better model of a hall floor, and how many vehicles a hall needs
- how to build a navigation mesh from Avian's colliders with Recast, rebuild it when a
  pallet lands in an aisle, and drive a differential-drive robot on it with landmass

## Two kinds of vehicle

| | Track-guided AGV | Autonomous mobile robot |
|---|---|---|
| Follows | a fixed network: tape, wire, floor markers | any free path across the floor |
| Routing | shortest path on a graph | path planning on a navigation mesh |
| An obstacle ahead | stops and waits | slows, waits, or plans around it |
| In this chapter | edge entities (Volume 1, Chapter 8) | Recast and `bevy_landmass` |

The two are not old and new versions of one idea. Track-guided vehicles are
predictable, which is why many plants keep them for heavy loads on fixed routes: their
paths are known in advance and their traffic can be planned. Mobile robots are
flexible, at the price of behavior that depends on what they meet. A twin that serves a
plant models the kind the plant has.

## The vehicle as a body

A vehicle must collide with things, be seen by sensors and carry a load, so it is a
body. But its motion is not the result of forces the way a part's is. A real vehicle's
drive controller follows a speed command closely, within its limits of acceleration and
turn rate. The honest model is therefore a *kinematic* body that your systems move at
the speed the drive reached, and that checks ahead before it moves. A dynamic body pushed
by forces is the right choice only when the study is about the collision itself.

Avian's documentation of `RigidBody::Kinematic` says what that means: the engine does not
change a kinematic body's components, so you have full control of them; Avian integrates
its velocities into its position, and the body affects dynamic bodies it meets, but not
other kinematic ones. The first experiment of `examples/ch12_drive.rs` takes that at its
word, and adds a static wall. A vehicle without its scanner drives eight meters, with a
pallet in its way at four meters and a wall across the track at six and a half, and its
collision layers set to meet everything:

```rust
{{#include ../../code/crates/ch12-vehicles/examples/ch12_drive.rs:meet_obstacles}}
```

```sh
cargo run -p ch12-vehicles --example ch12_drive
```

```text
-- 1. a kinematic body meets a pallet and a wall
  blind: front edge at x = 8.50 m, past the wall at 6.50 m; the pallet pushed from x = 4.00 to 8.90 m
  with its scanner: stopped 0.229 m before the pallet (speed 0.00 m/s), protective field occupied, braked for 14.4 s
```

The blind vehicle shoved the 25 kg pallet five meters along and drove through the wall
as if it were not there. Nothing in the engine stops a kinematic body: your systems
must. With its scanner, the vehicle stopped 23 cm short of the pallet and waited. How it
does that is the subject of "Seeing obstacles" below.

### A differential drive

Tote carriers usually have two driven wheels and casters: they drive along their heading
and turn about their center, on the spot if they must. The drive is described by a few
numbers from the data sheet:

```rust
{{#include ../../code/crates/twin2-physics/src/vehicles/drive.rs:limits}}
```

The controller that follows a route sets a speed and a turn rate it wants; the drive
approaches them as fast as its limits allow, one fixed step at a time:

```rust
{{#include ../../code/crates/twin2-physics/src/vehicles/drive.rs:drive}}
```

The split matters. The command is what the controller wants, the speed is what the
motors do, and the body moves at the speed. A controller that sets the body's velocity
directly drives a vehicle that can stop dead from a meter per second, which no tote on
it would survive.

### Moving the body

A vehicle's body is a box on the floor plan, a plane in meters that knows nothing of the
3D world:

```rust
{{#include ../../code/crates/twin2-physics/src/vehicles/mod.rs:vehicle}}
```

`FloorPose` is where the vehicle is on the plan. The 3D adapter in
`twin2-physics/src/vehicles/body.rs` maps the plan's `x` and `y` to the world's `x` and
`-z`. Seen from above, with `-z` up the screen as Bevy's cameras look down, the plan then
appears as drawn, and a heading counterclockwise on the plan is a rotation about the
world's `y`:

```rust
{{#include ../../code/crates/twin2-physics/src/vehicles/body.rs:pose}}
```

The body itself is kinematic, a little above the floor so that it never touches it, and
in a collision layer of its own that pushes loose parts and nothing else:

```rust
{{#include ../../code/crates/twin2-physics/src/vehicles/body.rs:body}}
```

Two systems connect body and vehicle. Before the vehicles plan, `read_pose` reads where
the body is after the last physics step; after they have planned, `apply_drive` hands
the drive's speed and turn rate to Avian as velocities:

```rust
{{#include ../../code/crates/twin2-physics/src/vehicles/body.rs:read_pose}}
```

```rust
{{#include ../../code/crates/twin2-physics/src/vehicles/body.rs:apply_drive}}
```

Everything between those two systems works on the floor plan. The vehicles' systems run
in three sets in `FixedUpdate`, and Avian's step and the scanners follow in
`FixedPostUpdate`:

```rust
{{#include ../../code/crates/twin2-physics/src/vehicles/mod.rs:sets}}
```

![A vehicle's fixed step: the body reports its pose and the scanner's fields, the jobs and the vehicles plan, the drive's velocities go to the body; Avian's step moves it, and the scanners sweep from where it is now.](../images/ch12-vehicle-step.svg)

Three things are missing on purpose. A kinematic body needs no `LockedAxes`: that
component keeps a *dynamic* body from tipping or sliding along an axis, and no force
ever acts on a kinematic one. Avian 0.8's `character_controller` module and its
`MoveAndSlide` system parameter are for a different kind of mover. `move_and_slide`
sweeps a shape along a velocity and, where it meets something, slides along it: the
right behavior for a person walking along a wall, the wrong one for a vehicle, which must
stop. Its building block, `cast_move`, a shape cast that reports how far the shape can
go, would serve as a bumper; the scanner does that job here, and earlier. And the load
is a mesh on the vehicle's deck, a child entity without a body: as long as no study asks
how a tote slides when the vehicle brakes, its forces do not matter. When one does, the
tote becomes a dynamic body held by a fixed joint, as Chapter 9 held parts.

### Following a line

A vehicle that follows tape on the floor is a line follower: it measures how far it is
off the line and how far its heading is off the line's, and steers to bring both to
zero. Where the track turns, a differential drive stops and turns on the spot. Its speed
is the lowest of three: the segment's speed limit, what its scanner fields allow, and
the speed from which it can still stop where it must, at the next corner, at the end of
the track it has reserved, or at the end of its route:

```rust
{{#include ../../code/crates/twin2-physics/src/vehicles/follow.rs:follow}}
```

The second experiment drives eight meters east, turns north and drives four more, and
prints what the drive does:

```text
-- 2. a route with a corner: S to E, a quarter turn, E to N
   0.02 s  drives off         at (0.000, 0.000), heading   0.0 deg
   2.00 s  reaches 1.0 m/s    at (0.992, 0.000), heading   0.0 deg
   7.77 s  brakes             at (6.758, 0.000), heading   0.0 deg
  10.22 s  stops              at (8.000, 0.000), heading   0.0 deg
  10.23 s  turns on the spot  at (8.000, 0.000), heading   0.0 deg
  12.02 s  drives off         at (8.000, 0.000), heading  89.6 deg
  14.00 s  reaches 1.0 m/s    at (7.999, 0.992), heading  90.0 deg
  15.77 s  brakes             at (8.000, 2.758), heading  90.0 deg
  18.22 s  stops              at (8.000, 4.000), heading  90.0 deg
  arrived after 18.23 s; at the speed limits the route takes 12.00 s
```

It stops on the corner to the millimeter, turns in 1.8 s and drives off 0.4° short of
its new heading, which the line following takes out within the next meter. It
starts braking 1.24 m before each stop, not 1.0 m, because the controller plans with
80% of the service brake (`PLAN_BRAKE_SHARE`). The first version planned with all of it,
and the vehicle overshot the corner by a few millimeters every time: near a stop the
braking curve $v = \sqrt{2ad}$ falls faster than a drive limited to $a$ per step can
follow, so the vehicle reached the corner still rolling at 0.1 m/s, and the controller,
seeing it past the end of the leg, took it for a vehicle driving through. A plan the
drive cannot follow is no plan. The route takes six seconds longer than its length at
the speed limit: two accelerations, two stops and a turn.

## Routing on a graph

### The network as entities

A track network is a graph whose structure changes at runtime (an aisle closes, a dock
is added) and whose edges have data (a speed limit, a direction): Volume 1, Chapter 8's
case for edge entities. Nodes are docks, junctions and places to wait; each segment is
one direction of travel between two nodes, an entity related to both:

```rust
{{#include ../../code/crates/twin2-physics/src/vehicles/track.rs:network}}
```

A lane that vehicles drive both ways, such as the spur into a dock, has a segment each
way. Networks are written down as a `TrackPlan`, named nodes and lanes, which spawns
them. The chapter's hall, in `src/hall.rs`, is a one-way loop around a rectangle of 20 by
12 meters, with spurs to two line ends (P1, P2), four drop docks at the warehouse (D1 to
D4) and five parking places (K1 to K5), and a cross aisle north through its middle:

```rust
{{#include ../../code/crates/ch12-vehicles/src/hall.rs:plan}}
```

Every junction has a waiting point before it, a node where a vehicle can stop without
blocking the junction; why that matters is the subject of the next section.

### A cache for routing

Volume 1, Chapter 8 suggested keeping a dedicated graph structure in a resource for heavy
algorithms, rebuilt when the topology changes, with the ECS as the source of truth. That
is what `TrackGraph` is: a `petgraph` directed graph whose nodes carry the node
entities and positions, and whose edges carry the segment entities and their travel
times:

```rust
{{#include ../../code/crates/twin2-physics/src/vehicles/track.rs:graph}}
```

A system rebuilds it whenever a node or a segment was added, changed or removed, and
otherwise returns at once. It adds nodes in entity order, so the same network gives the
same graph and the same routes in every run:

```rust
{{#include ../../code/crates/twin2-physics/src/vehicles/track.rs:rebuild}}
```

Routing is `petgraph`'s A* on travel times. Its heuristic, the straight-line distance at
the network's top speed, never overestimates a travel time, so A* finds the fastest
route:

```rust
{{#include ../../code/crates/twin2-physics/src/vehicles/track.rs:route}}
```

The first part of `examples/ch12_routes.rs` asks the hall for three routes:

```sh
cargo run -p ch12-vehicles --example ch12_routes
```

```text
-- 1. routes through the hall, at the speed limits
  network: 42 nodes, 54 segments
  K1 to P1: 42.0 m, 47.0 s at the limits, 13 segments
    K1 JK1 WK2 JK2 WK3 JK3 WX JXB WXN JXT C4 WP1 JP1 P1
  K1 to D3: 30.5 m, 35.5 s at the limits, 19 segments
    K1 JK1 WK2 JK2 WK3 JK3 WX JXB WK4 JK4 WK5 JK5 C2 WD1 JD1 WD2 JD2 WD3 JD3 D3
  D3 to P2: 36.5 m, 41.5 s at the limits, 12 segments
    D3 JD3 WD4 JD4 C3 WT JXT C4 WP1 JP1 WP2 JP2 P2
```

From the parking places to the line ends, the cross aisle (JXB to JXT) saves the way
around the warehouse. The third part closes it, by despawning its segment:

```rust
{{#include ../../code/crates/ch12-vehicles/examples/ch12_routes.rs:close_aisle}}
```

```text
-- 3. the cross aisle closes
  cache rebuilt 1 time(s); 53 segments
  P1 to K1: 16.0 m, 21.0 s at the limits, 7 segments
    P1 JP1 WP2 JP2 C1 WK1 JK1 K1
  K1 to P1: 58.0 m, 63.0 s at the limits, 27 segments
    K1 JK1 WK2 JK2 WK3 JK3 WX JXB WK4 JK4 WK5 JK5 C2 WD1 JD1 WD2 JD2 WD3 JD3 WD4 JD4 C3 WT JXT C4 WP1 JP1 P1
```

The cache noticed the removal through `RemovedComponents<TrackSegment>`, rebuilt once,
and the route from K1 now goes around the loop.

### Driving a route

A route is the list of legs still to drive, the first one the leg the vehicle is on, and
how many of them it has reserved:

```rust
{{#include ../../code/crates/twin2-physics/src/vehicles/follow.rs:route}}
```

The odometer, the distance driven along routes, is the position in which reservations
are measured. The second part of `ch12_routes` sends AGV1 along the first route:

```text
-- 2. AGV1 drives from K1 to P1
  arrived after 67.9 s, of which 9.0 s turning on the spot
```

The 47 s at the speed limits became 68: five corners, each a stop, a turn of about 1.8
s and a start. Travel times at the speed limits are the right cost for A*, which only
compares routes, and the wrong one for a schedule: a fleet study must drive the
vehicles, or at least count their turns. Exercise 1 makes A* count them.

## Traffic: reserving the track

Two vehicles must never meet on a lane or at a junction. Real fleet managers keep them
apart the way railways keep trains apart: the floor is divided into zones, and a vehicle
enters a zone only when it holds it. Here a zone is a node, with the floor around it, or
a lane, the floor between two nodes whichever way a vehicle drives it:

```rust
{{#include ../../code/crates/twin2-physics/src/vehicles/traffic.rs:zone}}
```

A vehicle holds a zone until its whole body has left it: until its center is a body
length and a margin past the zone's far end. `release` checks that every step:

```rust
{{#include ../../code/crates/twin2-physics/src/vehicles/traffic.rs:release}}
```

How far ahead should a vehicle reserve? The obvious answer is the next segment and the
node at its end, one at a time. The other is the railway's: a *block*, every zone up to
the next node where the vehicle may wait, all at once or none:

```rust
{{#include ../../code/crates/twin2-physics/src/vehicles/traffic.rs:policy}}
```

`reserve` asks for the next block when the end of the vehicle's reserved track comes
within its stopping distance at top speed plus a meter, so that a vehicle with a clear
way ahead never slows down for a reservation, and never holds more than it needs. It
serves the vehicles in the order of their names, so that two asking for the same zone
in the same step always resolve the same way:

```rust
{{#include ../../code/crates/twin2-physics/src/vehicles/traffic.rs:reserve}}
```

### A deadlock, and the rule that avoids it

The fourth part of `ch12_routes` sends two vehicles through a corridor from opposite
ends. V1 starts at L1 and drives to R1, V2 starts at R2 and drives to L2; the corridor
from A through M to B is driven both ways, and only the four ends are places to wait:

```rust
{{#include ../../code/crates/ch12-vehicles/src/corridor.rs:corridor}}
```

![The corridor: V1 drives from L1 to R1, V2 from R2 to L2. Only the four ends (green) are places to wait; A, M and B are not.](../images/ch12-corridor.svg)

Every vehicle that cannot reserve records the zone it needs and who holds it. Those
records are a wait-for graph, with an edge from each waiting vehicle to the holder, and
a cycle in it is a deadlock. Since each vehicle waits for at most one other, following
the pointers finds every cycle:

```rust
{{#include ../../code/crates/twin2-physics/src/vehicles/traffic.rs:deadlock}}
```

```text
-- 4. head-on in a corridor
  reserving one segment at a time:
    deadlock after 8.1 s: V2 and V1 wait for each other
      V2, past B, needs node M, held by V1
      V1, past A, needs node B, held by V2
  reserving to the next waiting point:
    both arrived after 37.6 s
      V1 waited 0.0 s for track
      V2 waited 17.2 s for track
```

One segment at a time, both vehicles entered the corridor: V1 took A to M, V2 took B,
and each now needs what the other holds. Neither can back out: AGVs on a track drive
forward. With blocks, V1 reserved everything from L1 to R1 at once, V2 found B taken and
waited at R2, where it blocks nobody, and drove through after V1 had passed.

Blocks prevent deadlocks between waiting points. They do not prevent every deadlock: two
vehicles standing at the two ends of one block, each wanting the other's place, still
wait forever. Layouts avoid that with one-way loops and spurs, as the hall does, and
fleet managers watch the wait-for graph and send one vehicle elsewhere when a cycle
appears. The hall and the twin's track are laid out that way (Exercise 4 tries the
other).

## Seeing obstacles

A vehicle does not trust its map. A safety laser scanner at its front sweeps a plane a
few centimeters above the floor, and fields are configured in it: a warning field, in
which the vehicle slows down, and a protective field, in which it brakes as hard as it
can. Both grow with speed, because a faster vehicle needs more room to stop.

Chapter 10's `Scanner` was written for this: a fan of beams, swept a sector per step as
a rotating mirror sweeps it, whose origin moves with its body. Each vehicle body gets one
over 270° when it is spawned, from an observer that knows the body's entity and keeps it
out of its own beams:

```rust
{{#include ../../code/crates/twin2-physics/src/vehicles/body.rs:scanner}}
```

The scan plane is 100 mm above the floor. An empty euro pallet is 144 mm high: at 150
mm, the scanner would look straight over it (Exercise 2).

A field is an area in front of the vehicle. The protective field covers the distance
driven during the scanner's and controller's response time, the emergency stop and a
margin; the warning field adds a stop at the service brake, so that the vehicle can slow
down before anything enters the protective field:

```rust
{{#include ../../code/crates/twin2-physics/src/vehicles/fields.rs:field_set}}
```

The third part of `ch12_drive` prints them:

```text
-- 3. the fields, from the front edge
  at 0.0 m/s: protective 0.20 m, warning 1.20 m, stopping distance 0.00 m
  at 0.3 m/s: protective 0.27 m, warning 1.27 m, stopping distance 0.09 m
  at 0.5 m/s: protective 0.34 m, warning 1.34 m, stopping distance 0.25 m
  at 1.0 m/s: protective 0.65 m, warning 1.77 m, stopping distance 1.00 m
```

Real scanners switch between a few configured field sets as the speed changes. The
state the fields report has two details of the real thing. A stopped vehicle judges its
fields at its creep speed, not at zero: otherwise an object 0.25 m ahead would be
outside the standing vehicle's protective field, it would start, find the object inside
the moving vehicle's field, stop, and inch toward it in hops. And after a protective
stop the vehicle drives on by itself a second after the field clears, as an AGV in
automatic mode does:

```rust
{{#include ../../code/crates/twin2-physics/src/vehicles/fields.rs:field_state}}
```

`read_fields` turns the beams' latest ranges into points in the vehicle's frame and
hands them to the field state, which sets the drive's emergency brake:

```rust
{{#include ../../code/crates/twin2-physics/src/vehicles/body.rs:read_fields}}
```

That is the vehicle that stopped 23 cm before the pallet in the first experiment: its
warning field slowed it to 0.3 m/s, its protective field at that speed reached 0.27 m,
and the emergency brake stopped it within the margin.

The scanner is a sensor in Chapter 6's sense, with the imperfections of a real device:
a sector per step, not the whole fan at once. As in Chapter 10, the simulated fields help
you design and test the behavior around them; the safety function of a real vehicle
stays in its certified scanner and controller.

## Flat floors: `avian2d`

A hall floor is almost always flat, vehicles move in its plane, and the questions a
fleet study asks (routes, congestion, waiting times, how many vehicles) are
two-dimensional. Everything in `twin2-physics::vehicles` but the body works on the floor
plan already, so the chapter's `src/floor2d.rs` puts the same vehicles on `avian2d`
bodies with an adapter of the same three systems:

```rust
{{#include ../../code/crates/ch12-vehicles/src/floor2d.rs:body2d}}
```

Its scanner is a fan of 2D rays, and its pose needs no conversion. The crate depends on
both Avian crates:

```toml
{{#include ../../code/crates/ch12-vehicles/Cargo.toml:crates}}
```

Can the two share one app? Not as they come: each `PhysicsPlugins` adds the plugins of
`bevy_transform_interpolation`, a crate both use, and the second app of them panics with
"plugin was already added in application". Leave the interpolation plugin out of one of
them, and both step their own bodies, each on its own clock, side by side; a test in
`tests/vehicles.rs` checks both claims:

```rust,ignore
avian2d::prelude::PhysicsPlugins::default(),
avian3d::prelude::PhysicsPlugins::default()
    .build()
    .disable::<avian3d::prelude::PhysicsInterpolationPlugin>(),
```

The fleet study, `examples/ch12_fleet.rs`, runs the hall on the 2D floor plan for an hour
with two to five tote carriers. Full totes appear at P1 every 90 s and at P2 every 112.5
s, 72 an hour; the dispatcher (below) hands each to the idle vehicle that can reach it
first. Then the hour with four vehicles runs again in 3D:

```sh
cargo run -p ch12-vehicles --example ch12_fleet
```

```text
-- an hour on the 2D floor plan, 72 totes an hour
  vehicles  delivered  tote waits: mean   worst   moving  waiting for track
         2         46            673.7 s 1317.0 s   80.0%               0.3%
         3         68            104.3 s 164.1 s   79.6%               0.1%
         4         69             53.4 s 142.2 s   74.3%               4.6%
         5         70             46.2 s  81.0 s   58.7%               2.3%
-- the hour with four vehicles, in 2D and in 3D
  avian2d: 69 delivered, mean wait 53.4 s, moving 74.27%; 21.5 s for the hour, 93 µs per step
  avian3d: 69 delivered, mean wait 53.4 s, moving 74.29%; 23.2 s for the hour, 101 µs per step
```

Two vehicles cannot keep up: totes pile up and wait over ten minutes. Three deliver
nearly all that is made, but a tote waits more than a minute and a half for one. A fourth halves that
wait, and its price shows in the last column: with more vehicles in the same aisles, they
wait for each other's blocks. A fifth adds little. That is the answer a fleet study is
for, and it comes from driving the vehicles: travel times at the speed limits would have
missed the turns, the waits for track and the trips to park.

The 2D and 3D runs deliver the same totes with the same waits; the vehicles' time in
motion differs in the fourth digit, from rounding in a quaternion that a 2D angle does
not have. And 2D is not much cheaper. A kinematic body costs little in either world; the
step's cost is the scanners' rays, the vehicles' own systems and Bevy's schedules. The
headless apps run every schedule on the single-threaded executor, as the twin runs its
fixed ones, for the reason Chapter 7 measured: with the default multithreaded executor
an empty hall's step cost about 220 µs, with the single-threaded one 50 to 65.

When does 3D pay? When something leaves the floor: ramps and lifts, loads near overhead
conveyors, a vehicle under a robot arm, and a 3D view a planner looks at. The twin's
vehicles share the world with its belts and robot cell, so they stay in 3D.

## Putting it together: `ch12_track_agvs`

The hall's work is tote jobs. The `jobs` module of `twin2-physics::vehicles` has them,
independent of where totes come from: a program puts a `Job` in `Jobs::waiting` when a
full tote is ready, and the vehicles do the rest.

```rust
{{#include ../../code/crates/twin2-physics/src/vehicles/jobs.rs:task}}
```

The dispatcher hands the oldest waiting tote to the idle vehicle that can reach it
first. An idle vehicle on its way to park counts too: it keeps the track it has reserved,
which it may already be on, and goes on from the end of it. Otherwise a vehicle that has
just delivered a tote drives all the way to a parking place before it can take the next,
and all the way back.

```rust
{{#include ../../code/crates/twin2-physics/src/vehicles/jobs.rs:dispatch}}
```

`examples/ch12_track_agvs.rs` shows three vehicles at work in the hall, at four times real
time. The track is drawn on the floor, with an arrow on every one-way lane and a circle
at every waiting point; the zones each vehicle holds are drawn in its color, and in front
of each vehicle its two fields, bright while something is in them. A panel shows the
totes made and delivered, how long they waited, and what each vehicle is doing, or what
it waits for and who holds it.

```sh
cargo run -p ch12-vehicles --example ch12_track_agvs -- --pallet
```

With `--pallet`, a pallet lies in the top aisle from the start, and `P` drops one there
or clears it. The first vehicle sent to a line end meets it, stops at its protective
field, and waits; and since it holds the block it stands in, the vehicles behind it wait
too, each for the zone ahead, the panel naming the vehicle they wait for. One pallet
stops the fleet. A track-guided fleet has no way around it; that is what free navigation
is for.

![The hall at 1:40 with a pallet in the top aisle. AGV3 (violet) stands at the pallet with its protective field occupied, holding the lane to the corner beyond it; AGV2 (green) waits at the end of the cross aisle for that lane; AGV1 (blue) leaves its parking place for P1. Pickup docks are orange, drop docks blue, parking places white, waiting points green circles.](../images/screens/ch12_track_agvs.png)

## Mobile robots on a navigation mesh

A mobile robot has no track. It knows the floor as a map, plans a path across it to
wherever it is sent, and plans again when the map changes. In games and in robotics
alike, the usual form of that map is a *navigation mesh*: the floor a robot can stand
on, as convex polygons. A path is found in two steps. A search over the polygons (A*,
with polygons as nodes) finds which ones the path crosses; then the path is pulled tight
through the edges between them, so that it runs straight from corner to corner. And
since a robot's center must stay its radius away from every obstacle, the mesh is not
the free floor but the free floor shrunk by that radius: a path on the mesh is a path
the robot fits along.

The plan for this section named two crates, `vleue_navigator` and `bevy_landmass`, and
waited for one of them to reach Bevy 0.20. `bevy_landmass` did in the night of 27
October 2026, nineteen days after Bevy, together with the crates it works with. All
four were ported and published by one person, `landmass`'s author, who also publishes
the Recast crates:

| Crate | Version | What it does |
|---|---|---|
| `bevy_rerecast` | 0.6.0 | builds navigation meshes with `rerecast`, a Rust port of Recast |
| `avian_rerecast` | 0.7.0 | hands Recast the colliders of Avian's static bodies |
| `bevy_landmass` | 0.13.0 | plans paths on a mesh and steers agents along them |
| `landmass_rerecast` | 0.4.0 | turns Recast's mesh into one landmass can use |

Recast is the mesh builder that, as its port's documentation puts it, Unreal, Unity and
Godot use. It takes triangles, turns them into columns of voxels, finds the tops an
agent can stand on with enough headroom above, shrinks them by the agent's radius, and
traces their outlines back into polygons. `avian_rerecast` makes the triangles from the
colliders of every static body in the world, so the mesh follows the same geometry as
the scanners' rays. `landmass` searches the mesh with A*, pulls the path tight through a
funnel, and each step gives every agent a *desired velocity*: toward the next corner of
its path, bent away from other agents it would meet within half a second. Only this
chapter's crate uses them:

```toml
{{#include ../../code/crates/ch12-vehicles/Cargo.toml:navigation_crates}}
```

### The hall as Recast sees it

Inside the loop, the hall of the AGVs is empty: the track-guided vehicles never leave
their lanes, and nothing else needed to stand there. A robot that plans its own path
must know what stands there, so the robots' hall has two blocks of shelving, with the
cross aisle between them (`src/hall.rs`):

```rust
{{#include ../../code/crates/ch12-vehicles/src/hall.rs:blocks}}
```

`hall_amr` in `src/lib.rs` spawns the walls and blocks as static bodies, a floor for
Recast to stand on (the AGVs' hall has none), and the robots. A robot is a tote carrier
like the AGVs: the same `Vehicle`, body, drive and scanner, with an `Amr` component that
holds its stops in place of a route, and a landmass agent. The new code is in
`src/amr.rs`, and most of the trial's time went into its settings:

```rust
{{#include ../../code/crates/ch12-vehicles/src/amr.rs:settings}}
```

Recast's defaults are made for people, and three of these settings correct them. The
radius is 0.7 m, the circle a tote carrier sweeps when it turns on the spot plus a
margin, where Recast assumes 0.3 m. The climb: a person steps up 0.9 m by Recast's
default, so a pallet, 144 mm high, is a step. With the default, a mesh built with the
pallet in the aisle is the same 39 polygons as one without it. A tote carrier climbs
nothing. And the blocks: Recast rasterizes surfaces, not solids, so a closed box is to
it a room with a floor and a roof. Without the volumes, the mesh has 49 polygons: five
on the floor inside the blocks, with two meters of headroom, and five on their tops.
Neither can be reached from the aisles, but both are polygons in the mesh and lines on
the screen. An area volume over each block marks it as no floor, at any height. A pallet needs none: there is no
headroom for a robot under it, and its top is narrower than a robot. The cells, last,
are a tenth of a meter across, where Recast's default of a third of the radius would be
23 cm, coarse for aisles three meters wide.

### Building the mesh, and building it again

`bevy_rerecast` builds on a thread of Bevy's async compute pool. `generate` returns a
handle at once and fills it when the build is done; `regenerate` rebuilds into the same
handle; and each finished build triggers `NavmeshReady`. landmass calls a piece of mesh
an *island*: the program spawns one for the hall's floor with the first request, holding
`landmass_rerecast`'s handle, which converts every new build of Recast's mesh into
landmass's. landmass then drops the paths that crossed the changed island and plans
them again.

```rust
{{#include ../../code/crates/ch12-vehicles/src/amr.rs:request}}
```

What may come and go carries an `Obstacle` component, and two observers mark the mesh
stale when one is added or removed. `request_navmesh` runs in `Update`; Recast's plugin
takes the request in `PostUpdate` of the same frame, runs the backend there, and hands
the build to a thread. A pallet is an obstacle like any other static body:

```rust
{{#include ../../code/crates/ch12-vehicles/src/amr.rs:pallet}}
```

Two things surprised the trial. `landmass_rerecast` removes Recast's mesh from
`Assets<Navmesh>` once it has converted it, so a program that wants to count or draw
Recast's polygons must do so when `NavmeshReady` fires; `HallNavmesh` keeps the counts
for that reason. And a headless run outpaces the build. A build takes about 10 ms on
the M4 Pro, less than a step at 64 Hz, but a headless loop runs a step in about a tenth
of a millisecond, so the robots drove a hundred steps, a second and a half of simulated
time, on the old mesh. The headless programs and tests wait:

```rust
{{#include ../../code/crates/ch12-vehicles/src/amr.rs:finish_builds}}
```

### Steering a differential drive

landmass plans for agents in an *archipelago*, which holds its islands. Each robot is
an agent with the robot's radius and speed and a target, its next stop:

```rust
{{#include ../../code/crates/ch12-vehicles/src/amr.rs:archipelago}}
```

A character in a game moves at its desired velocity. A tote carrier cannot move
sideways, and it brakes and accelerates within its data sheet. `steer` stands between
the two: it turns a desired velocity into the commands of the AGVs' drive.

```rust
{{#include ../../code/crates/ch12-vehicles/src/amr.rs:steer}}
```

Everything after the commands is the AGVs': the drive's limits, the braking plan with
80% of the service brake, the scanner's fields. landmass runs in `FixedPreUpdate` by
default, before the vehicles' `Sense`, `Plan` and `Act`; `steer` runs in `Plan` after
the line follower, which zeroes the commands of a vehicle without a route, and before
the drives step. A last system reports each robot's actual velocity back to landmass,
which needs it to avoid the other robots. A robot that reaches its stop stands there for
the 15 s an AGV takes to move a tote, then heads for the next.

### A pallet in the robots' way

`examples/ch12_navmesh.rs` builds the mesh with and without a pallet, drives AMR1 from
P1 to D4 and back three times, and runs two robots for an hour:

```sh
cargo run -p ch12-vehicles --example ch12_navmesh
```

```text
The hall's navigation mesh:
  clear floor               39 polygons,  73 vertices, built in 12.0 ms
  pallet in the top aisle   44 polygons,  79 vertices, built in 10.4 ms

AMR1 from P1 to D4 and back (15 s at each dock):
                            out   back driven  slowed  stopped  builds
  clear floor            28.2 s 30.9 s  51.7 m   2.9 s    0.0 s       1
  pallet from the start  28.4 s 31.2 s  52.2 m   3.0 s    0.0 s       1
  pallet dropped at x 7  28.6 s 31.2 s  52.3 m   3.0 s    0.0 s       2

Two robots for an hour: AMR1 between P1 and D4, AMR2 between P2 and D1:
  AMR1: 79 stops, 30.6 s a leg on average, 2043 m driven, moving 67.2%
  AMR2: 78 stops, 31.3 s a leg on average, 2084 m driven, moving 67.7%
  a step takes 116 µs
```

The pallet lies across the top aisle, in the path AMR1 takes from P1 to the warehouse.
On a clear floor the robot drives there in 28.2 s, round the corner of the shelving and
along the aisle; back takes 2.7 s more, most of it the half turn on the spot at D4. With
the pallet there from the start, it drives round it both ways, half a meter further in
all, 0.2 s later out and 0.3 s back. Dropped while the robot drives toward it, the
pallet costs 0.4 s: the mesh is rebuilt, landmass plans again, and the robot bends its
path before the pallet comes into its fields. No field slowed it for the pallet: the
3 s slowed are the last meters back to P1, where the line end's conveyor comes into the
warning field, on a clear floor too. A pallet in the AGVs' aisle stopped their
fleet for good.

Two robots keep their rounds for the hour, a leg every 31 s and 15 s at each dock. A
step costs 110 to 140 µs over several runs, about what four AGVs cost in the fleet
study; an idle Recast and two landmass agents add little.

`examples/ch12_mobile_robots.rs` shows the two robots at four times real time, with the
mesh, their paths and their fields; `--pallet` drops the pallet eight seconds after the
start, a few meters in front of AMR1, and `P` drops one or clears it:

```sh
cargo run -p ch12-vehicles --example ch12_mobile_robots -- --pallet
```

![The robots' hall at 1:40, seen from above. The navigation mesh is drawn in blue: its outline keeps 0.7 m from the walls, the conveyors at the line ends on the left and the two blocks of shelving, and fainter lines are the edges between its polygons. In the top aisle the outline steps round the pallet (orange) dropped there; AMR1 (green), carrying a tote to D4, follows its path (white) up and round it. AMR2 (violet) drives along the bottom aisle to D1. Yellow balls are the robots' targets; pickup docks are orange squares, drop docks blue.](../images/screens/ch12_mobile_robots.png)

The mesh knows only what it is told, though. Here the twin put the pallet there, so it
can rebuild the mesh from its own colliders; a robot in a plant knows only what its
sensors report, and its planner keeps a map its scanner updates. Leave out the
`Obstacle` component and the mesh keeps the aisle clear: the robot's scanner stops it
0.24 m before the pallet, and landmass, still reporting `Moving`, steers it into the
pallet for ever. A test in `tests/mobile_robots.rs` documents that; feeding the
scanner's hits into the mesh is Exercise 6.

### vleue_navigator, read from its source

`vleue_navigator` 0.17.0, for Bevy 0.20 and Avian 0.8, came out late on 27 October,
after this section was written: 0.16.0's source, ported, with one fix (a mesh that
rebuilds on every change now also rebuilds when it moves). It cannot join this
chapter's crate, nor any crate of its workspace. Its search crate, `polyanya` 0.18,
requires `geo` 0.33 and landmass 0.9 requires `geo` 0.31, and each `geo` pins a minor
version of `i_overlay`, 4.5 and 4.0; Cargo allows one version of a crate per major
version (per minor version before 1.0) in a lock file, so the two cannot be resolved
together. Read from its source, it divides the work differently. It builds a mesh in a plane by triangulating the floor's
outline with the outlines of the obstacles, where they cut a plane slightly above the
floor (Avian colliders among them, with its `avian3d` feature), offset by the agent's
radius; it rebuilds on every change, at most every so often, or on demand. Its search is
Polyanya, which finds the truly shortest path across the mesh in one step instead of A*
followed by pulling the path tight. And it moves nothing: `NavMesh::path` returns a
path, and agents, their speed and keeping them apart are left to you (steering is on its
list of things to implement). For these robots that would mean writing landmass's
half. For a planner that needs paths and distances rather than agents, such as the
travel times of a fleet study, it is the lighter choice.

The twin's tote carriers stay on their track, as the plant's do. A twin of a plant with
mobile robots would take this section's module as it took the AGVs': the drive, body
and scanner are already shared, and only `steer` and the mesh are new.

## The twin, version 2

Plan, Section 9.5, gives the twin's vehicles one job: carry finished parts to a
warehouse. They do it in both modes, from a new table in the line file:

```toml
{{#include ../../code/crates/twin2-app/assets/plant/line1-agv.line.toml:vehicles}}
```

The plant `line1-agv` is Chapter 11's calibrated fast line with this table. Its packers
now fill totes at a dock after the packing belt, and stop when there is no room. The dock
is a component of the line's last station, in `twin2-core`, because both modes have it:

```rust
{{#include ../../code/crates/twin2-core/src/delivery.rs:tote_dock}}
```

### In the physical mode

The robot cell's packers ask the dock before they pack:

```rust
{{#include ../../code/crates/twin2-physics/src/robot_cell.rs:pack_parts}}
```

A part they cannot pack stays on the packing belt. The arm waits until its place spot is
clear (Chapter 9), the exit belt fills, and `gate_exit` blocks the last station: a full
dock backs up the line through the cell, as a real one does.

The new plugin, `DeliveryPlugin` in `twin2-physics/src/delivery.rs`, which both binaries
add with `--physical`, lays a track from the packing belt's end when the robot cell has
been built. Like the cell, the track is computed from the line's layout, not read from a
file: a one-way loop `distance_m` long, with the dock on a spur from its near side, two
drop docks at the far side and three parking places along the way:

```rust
{{#include ../../code/crates/twin2-physics/src/delivery.rs:track_plan}}
```

Nodes and vehicles are parts of the robot cell (`CellPartOf`), so they go with the line
when it is rebuilt. Then the plugin connects the dock to the jobs: a job for every tote
that fills, and the dock learns when a vehicle took a tote and when it delivered it,
measuring the trips as it goes:

```rust
{{#include ../../code/crates/twin2-physics/src/delivery.rs:post_jobs}}
```

```sh
cargo run -p twin2-app --bin twin2-headless -- --plant line1-agv --physical --hours 1
```

```text
Simulated 1 h (seed 42) in 36.59 s of wall time: 98x real time

Line KPIs after 1.0 h
  output        757 good, 35 scrapped, 1 failures
...
Inspect  100.0%  48.4%  97.7%  47.3%  54.2%    9.3%   36.5%     0

Totes: 31 filled, 30 taken, 30 delivered; a full tote waited 76.8 s for a vehicle (average)
Trips measured: pickup_s = 76.8, round_trip_s = 151.4 (averages of 30)
```

The same line without vehicles (`--plant line1-fast-calibrated`) made 756 good parts in
the same hour, with Inspect blocked 36.6% of the time: two vehicles cost it nothing. With
`fleet = 1` it made 623, Inspect was blocked 46.2% of the time, and a full tote waited
204 s: one vehicle is too few, and the twin says by how much.

### In the discrete mode

The discrete mode has no track and no bodies. It models each vehicle as a server: a
vehicle sent for a tote takes it from the dock `pickup_s` later, and is free again
`round_trip_s` after it was sent, the two times the physical mode measured:

```rust
{{#include ../../code/crates/twin2-core/src/delivery.rs:run_discrete_delivery}}
```

With a discrete cell (Chapter 11), the cell packs into the dock and holds its part while
there is no room; without one, completed parts go straight into the tote, and the last
station is blocked while the tote is full. The same hour in the discrete mode:

```text
Simulated 1 h (seed 42) in 4.25 s of wall time: 848x real time
  output        758 good, 35 scrapped, 1 failures
Inspect  100.0%  48.5%  97.7%  47.4%  54.2%    9.2%   36.6%     0
Totes: 31 filled, 30 taken, 29 delivered; a full tote waited 76.8 s for a vehicle (average)
```

758 good parts against the physical mode's 757, Inspect blocked 36.6% against 36.5%,
more than eight times faster. The trip times hold for the fleet they were measured with, though.
With one vehicle, the physical mode measured shorter trips (72.3 and 143.7 s: a lone
vehicle is more often near the dock), and the discrete mode with the two-vehicle times
made 580 parts where the physical made 623. As with the cell in Chapter 11: measure again
when the plant changes.

Which vehicle takes which tote is control logic, the kind of decision Chapter 4 made
scriptable. The dispatcher here is fixed (oldest tote, nearest vehicle); a dispatch rule
in a script is Exercise 3. The vehicles are not yet in the signal layer: their drive
commands and scanner fields would be signals of Chapter 6, and their fleet manager would
speak VDA 5050, the MQTT-based interface between fleet managers and vehicles, in
Chapter 13's terms. The capstone (Chapter 20) decides how much of that the twin needs.

## When not to use vehicles as bodies

- **Fleet sizing alone.** How many vehicles for this throughput? A discrete model with
  measured trip times answers in seconds, as the twin's discrete mode does. But measure
  the trips by driving: the fleet study's table depends on turns, waits for track and
  trips to park, which travel times at the speed limits leave out.
- **Track-guided vehicles in an aisle no one else uses.** The graph and plain transforms
  are enough: nothing needs to collide, and no scanner sees anything.
- **A real fleet with its own fleet manager.** Connect the twin to it (Chapter 13)
  instead of simulating its decisions: its routing and traffic rules are the plant's,
  and a copy of them in the twin drifts.
- **Every crate moves with Bevy.** The track-guided vehicles add `petgraph`, which does
  not depend on Bevy, and nothing else. The mobile robots add four crates that must
  follow each Bevy release (for 0.20 they took nineteen days) and 22 packages behind
  them, among them two older versions of `glam` that `landmass` and its avoidance crate
  keep for themselves.

## Common pitfalls

- **A kinematic body drives through walls.** Avian moves it as told and stops for
  nothing static or kinematic. Look ahead before you move, with a scanner or a shape
  cast.
- **Planning with the whole brake.** Near a stop, $\sqrt{2ad}$ falls faster than a drive
  limited to $a$ per step can follow; the vehicle overshoots. Plan with less than the
  drive can do.
- **A scan plane above the obstacle.** An empty euro pallet is 144 mm high. Put the
  plane below what must be seen.
- **`MoveAndSlide` for a vehicle.** It slides along what it meets. A guided vehicle must
  stop.
- **Reserving too little, or too much.** One segment at a time deadlocks in a corridor;
  a whole route at a time lets one vehicle hold half the hall. Reserve blocks, just in
  time.
- **Releasing a zone too early.** A vehicle occupies a zone until its rear has left it;
  release by the body's length past the zone's end, not by its center.
- **Standing vehicles that turn.** A line follower's corrections of rounding errors
  rotate a vehicle that stands still. Only a turn on the spot should rotate it.
- **Two Avian crates, two interpolation plugins.** Disable `PhysicsInterpolationPlugin`
  in one of them.
- **The default executors in a headless study.** With a few small systems, Bevy's
  multithreaded executor costs more than the systems; with the single-threaded one, an
  empty hall's step ran about four times faster.
- **Trip times measured for another fleet.** The discrete mode's `pickup_s` and
  `round_trip_s` depend on how many vehicles share the work. Measure them again when the
  fleet changes.
- **Recast's defaults are for people.** They climb 0.9 m and keep 0.3 m from walls. Set
  the climb and the radius for the vehicle, or a pallet becomes a step.
- **Closed boxes are rooms to Recast.** It sees surfaces, not solids, and finds floor
  inside a box and on top of it. Mark solid blocks as no floor.
- **A mesh nobody tells.** Rebuild it when an obstacle comes or goes. A robot that meets
  an obstacle its mesh lacks stops at its protective field and waits, as an AGV does.
- **Recast's mesh after landmass took it.** `landmass_rerecast` removes it from
  `Assets<Navmesh>` once converted. Count or draw it when `NavmeshReady` fires.
- **A headless run that outpaces the build.** Wait for each build, or the robots drive a
  hundred steps on the old mesh.

## Summary

- Track-guided vehicles follow a network; mobile robots plan across the floor. This
  chapter models both: the first on a graph of edge entities, the second on a
  navigation mesh.
- A vehicle is a kinematic body moved at the speed its drive reached, within the limits
  of its data sheet. Avian integrates its velocities and stops it for nothing.
- A track network is a graph of edge entities; a `petgraph` graph in a resource is a
  cache for routing, rebuilt when the network changes.
- A vehicle reserves zones before it enters them and releases them when its body has
  left. Reserving one segment at a time deadlocks; reserving blocks up to the next
  waiting point does not, between waiting points.
- A safety scanner's warning field slows a vehicle, its protective field stops it; both
  grow with speed. Chapter 10's scanner serves, on the vehicle's body.
- On a flat floor the same vehicles run on `avian2d` with the same results, at about the
  same cost: the dimension is not where the time goes. The two Avian crates share an app
  with one interpolation plugin between them.
- Recast builds a navigation mesh from Avian's static colliders, once its defaults for
  people are set for a vehicle, and `bevy_landmass` plans and steers on it; a
  differential drive needs a controller of its own between landmass's desired velocity
  and its motors. Rebuilt when a pallet lands, the mesh sends a robot round it in well
  under a second, where the pallet stops a track-guided fleet.
- The twin's tote carriers take full totes from the dock after the packing belt; a full
  dock backs up the line. The discrete mode models a trip by two times measured in the
  physical mode, and agrees with it for the fleet it was measured with.

## Exercises

1. **Turns cost time.** A* on travel times ignores the turns on the spot, which made a
   47 s route take 68 s. Route on a graph whose nodes are (node, arriving segment)
   pairs, with a turn's time on the edges between them, and compare the routes it finds
   in the hall.
   *Hint:* `petgraph::algo::astar` does not care what a node is; build the graph from
   pairs of consecutive segments, and give an edge the time of the angle between them.
2. **A scanner too high.** Raise `SCAN_HEIGHT_M` to 0.15 m and run the first part of
   `ch12_drive` again. What does the vehicle do with the pallet, and what does that say
   about where scanners are mounted?
   *Hint:* a ray at 150 mm passes over a box 144 mm high.
3. **A dispatch rule.** Replace the dispatcher's choice (oldest tote, nearest vehicle)
   with a script, as Chapter 4 made the line's rules scriptable, and try "the line end
   with more totes waiting first" in the fleet study.
   *Hint:* the rule needs the waiting jobs and the idle vehicles' travel times; pass
   both, and let the script return a pair of indices.
4. **Back off.** In the corridor, with segments reserved one at a time, let a deadlocked
   vehicle with the lower name give way: drive back to its waiting point and let the
   other pass. When is that safe?
   *Hint:* backing up needs the zones behind it; a vehicle that has just left a waiting
   point still holds them.
5. **Calibrate for one vehicle.** Measure `pickup_s` and `round_trip_s` with `fleet = 1`,
   write them to a copy of `line1-agv`, and compare the discrete mode's hour with the
   physical one's 623 parts.
   *Hint:* `twin2-headless --physical` prints the trips; a line file names its plant
   in `plants/`.
6. **A robot that sees.** Leave out the pallet's `Obstacle` component, so that the mesh
   is not rebuilt for it, and let AMR1's scanner report what it sees instead: when the
   protective field has stopped the robot for a few seconds, add an obstacle where the
   hits are and rebuild. How long does the robot stand before it drives round, and what
   should remove the obstacle again?
   *Hint:* `Scanner::ranges` and `Scanner::direction` give the hits in the vehicle's
   frame, as `read_fields` uses them; a static box with `Obstacle` at their center is
   enough for Recast.
