# Chapter 12 · Vehicles and Routing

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
fn meet_obstacles(scanner: bool) {
    let (mut app, vehicle) = setup();
    let world = app.world_mut();
    let pallet = world
        .spawn((
            Name::new("pallet"),
            RigidBody::Dynamic,
            Collider::cuboid(PALLET.x, PALLET.y, PALLET.z),
            Mass(25.0),
            Friction::new(0.4),
            FlowLayer::part(),
            Transform::from_xyz(PALLET_AT_X, PALLET.y / 2.0, 0.0),
        ))
        .id();
    world.spawn((
        Name::new("wall"),
        RigidBody::Static,
        Collider::cuboid(0.2, 1.5, 3.0),
        Transform::from_xyz(WALL_AT_X, 0.75, 0.0),
    ));
    if !scanner {
        // Blind, and colliding with everything, walls included.
        world
            .entity_mut(vehicle)
            .remove::<Scanner>()
            .insert(CollisionLayers::new(FlowLayer::Vehicle, LayerMask::ALL));
    }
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
/// The limits of a differential drive: two driven wheels, so the vehicle
/// moves along its heading and turns about its center, on the spot if it
/// must.
#[derive(Clone, Copy, Debug, PartialEq, Reflect)]
pub struct DriveLimits {
    /// Top speed, m/s.
    pub speed: f32,
    /// Acceleration, m/s².
    pub accel: f32,
    /// Service braking, m/s²: what the controller plans with.
    pub brake: f32,
    /// Emergency braking, m/s²: what a protective field triggers.
    pub emergency_brake: f32,
    /// Top turn rate, rad/s, and its acceleration, rad/s².
    pub turn_rate: f32,
    pub turn_accel: f32,
}

impl DriveLimits {
    /// A tote carrier of the kind that serves an assembly line: 1 m/s,
    /// gentle acceleration so that a tote does not slide, a turn on the spot
    /// in about two seconds.
    pub const TOTE_CARRIER: Self = Self {
        speed: 1.0,
        accel: 0.5,
        brake: 0.5,
        emergency_brake: 1.5,
        turn_rate: 1.2,
        turn_accel: 2.0,
    };

    /// The distance the service brake needs to stop from `speed`.
    pub fn stopping_distance(&self, speed: f32) -> f32 {
        speed * speed / (2.0 * self.brake)
    }

    /// The highest speed from which the service brake still stops within
    /// `distance`: the inverse of `stopping_distance`.
    pub fn speed_to_stop_within(&self, distance: f32) -> f32 {
        (2.0 * self.brake * distance.max(0.0)).sqrt()
    }
}
```

The controller that follows a route sets a speed and a turn rate it wants; the drive
approaches them as fast as its limits allow, one fixed step at a time:

```rust
/// What the motors do now. The vehicle's controller sets `command_speed`
/// and `command_turn`; `step` moves `speed` and `turn_rate` toward them.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Reflect)]
#[reflect(Component)]
pub struct Drive {
    /// Forward speed, m/s, and turn rate, rad/s (counterclockwise seen from
    /// above).
    pub speed: f32,
    pub turn_rate: f32,
    pub command_speed: f32,
    pub command_turn: f32,
    /// Brake as hard as the drive can: set by a protective field.
    pub emergency: bool,
}

impl Drive {
    /// One fixed step of the drive controller: approach the commands as fast
    /// as the limits allow. The vehicle drives forward only.
    pub fn step(&mut self, limits: &DriveLimits, dt: f32) {
        let target = if self.emergency {
            0.0
        } else {
            self.command_speed.clamp(0.0, limits.speed)
        };
        let change = if target >= self.speed {
            limits.accel
        } else if self.emergency {
            limits.emergency_brake
        } else {
            limits.brake
        } * dt;
        self.speed += (target - self.speed).clamp(-change, change);

        let turn = self.command_turn.clamp(-limits.turn_rate, limits.turn_rate);
        let change = limits.turn_accel * dt;
        self.turn_rate += (turn - self.turn_rate).clamp(-change, change);
    }
}
```

The split matters. The command is what the controller wants, the speed is what the
motors do, and the body moves at the speed. A controller that sets the body's velocity
directly drives a vehicle that can stop dead from a meter per second, which no tote on
it would survive.

### Moving the body

A vehicle's body is a box on the floor plan, a plane in meters that knows nothing of the
3D world:

```rust
/// A vehicle: its drive's limits and its footprint. The rest of its state
/// comes with it.
#[derive(Component, Clone, Copy, Debug, PartialEq, Reflect)]
#[reflect(Component)]
#[require(FloorPose, Drive, Route, Holds, WaitingFor, FieldState, VehicleStats)]
pub struct Vehicle {
    pub limits: DriveLimits,
    /// Length along its heading and width, m.
    pub length_m: f32,
    pub width_m: f32,
}

impl Vehicle {
    /// A tote carrier: 1.0 m by 0.6 m, `DriveLimits::TOTE_CARRIER`.
    pub const TOTE_CARRIER: Self = Self {
        limits: DriveLimits::TOTE_CARRIER,
        length_m: 1.0,
        width_m: 0.6,
    };
}

/// Where a vehicle is on the floor plan, and its heading, counterclockwise
/// from the floor's `x`, in radians. Read from its body before the
/// vehicle's systems run.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Reflect)]
#[reflect(Component)]
pub struct FloorPose {
    pub at: Vec2,
    pub heading: f32,
}
```

`FloorPose` is where the vehicle is on the plan. The 3D adapter in
`twin2-physics/src/vehicles/body.rs` maps the plan's `x` and `y` to the world's `x` and
`-z`. Seen from above, with `-z` up the screen as Bevy's cameras look down, the plan then
appears as drawn, and a heading counterclockwise on the plan is a rotation about the
world's `y`:

```rust
/// The body's rotation for a heading on the floor plan.
pub fn rotation_for(heading: f32) -> Quat {
    Quat::from_rotation_y(heading)
}

/// The world position of a point on the floor plan, at `height`.
pub fn world_at(at: Vec2, height: f32) -> Vec3 {
    Vec3::new(at.x, height, -at.y)
}

/// The world position of the body's center for a point on the floor plan.
pub fn center_at(at: Vec2) -> Vec3 {
    world_at(at, GROUND_CLEARANCE_M + BODY_HEIGHT_M / 2.0)
}
```

The body itself is kinematic, a little above the floor so that it never touches it, and
in a collision layer of its own that pushes loose parts and nothing else:

```rust
/// A vehicle's body at `at`, heading `heading`: kinematic, so nothing it
/// meets moves it, and it pushes loose parts it drives into. Its scanner
/// is added when the body is, by an observer that knows the body's entity
/// and keeps it out of its own beams.
pub fn vehicle_body(vehicle: &Vehicle, at: Vec2, heading: f32) -> impl Bundle + use<> {
    (
        VehicleBody,
        FloorPose { at, heading },
        RigidBody::Kinematic,
        Collider::cuboid(vehicle.length_m, BODY_HEIGHT_M, vehicle.width_m),
        CollisionLayers::new(FlowLayer::Vehicle, FlowLayer::Part),
        Position(center_at(at)),
        Rotation(rotation_for(heading)),
        Transform::from_translation(center_at(at)).with_rotation(rotation_for(heading)),
    )
}

/// Marks a vehicle that has an Avian 3D body.
#[derive(Component, Debug, Default)]
pub struct VehicleBody;
```

Two systems connect body and vehicle. Before the vehicles plan, `read_pose` reads where
the body is after the last physics step; after they have planned, `apply_drive` hands
the drive's speed and turn rate to Avian as velocities:

```rust
/// Where every vehicle is, from its body after the last step.
fn read_pose(
    mut vehicles: Query<(&Position, &Rotation, &mut FloorPose), With<VehicleBody>>,
) {
    for (position, rotation, mut pose) in &mut vehicles {
        // `0.0 - z`, not `-z`: on the plan's axis, -0.0 would print as such.
        let forward = rotation.0 * Vec3::X;
        pose.at = Vec2::new(position.x, 0.0 - position.z);
        pose.heading = (0.0 - forward.z).atan2(forward.x);
    }
}
```

```rust
/// Moves every body at the speed and turn rate its drive reached: Avian
/// integrates a kinematic body's velocities in the step that follows.
fn apply_drive(
    mut vehicles: Query<
        (
            &Drive,
            &FloorPose,
            &mut LinearVelocity,
            &mut AngularVelocity,
        ),
        With<VehicleBody>,
    >,
) {
    for (drive, pose, mut linear, mut angular) in &mut vehicles {
        let (sin, cos) = pose.heading.sin_cos();
        linear.0 = Vec3::new(cos, 0.0, -sin) * drive.speed;
        angular.0 = Vec3::new(0.0, drive.turn_rate, 0.0);
    }
}
```

Everything between those two systems works on the floor plan. The vehicles' systems run
in three sets in `FixedUpdate`, and Avian's step and the scanners follow in
`FixedPostUpdate`:

```rust
/// The vehicles' systems, in `FixedUpdate`: the body reports where the
/// vehicle is and what its scanner sees (`Sense`), the vehicles reserve
/// track and decide their drive commands (`Plan`), and the body is moved
/// (`Act`). The physics step follows in `FixedPostUpdate`.
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum VehicleSystems {
    Sense,
    Plan,
    Act,
}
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
/// Sets every vehicle's drive commands from its route and its fields.
pub fn follow(
    mut vehicles: Query<(
        &Vehicle,
        &FloorPose,
        &mut Route,
        &mut Drive,
        &FieldState,
        Option<&mut AtNode>,
    )>,
) {
    for (vehicle, pose, mut route, mut drive, fields, mut at_node) in &mut vehicles {
        // A leg is done when the vehicle has stopped at its end, if it must
        // stop there, or has passed its end, if it drives on.
        while let Some(leg) = route.legs.front().copied() {
            route.along_m = (pose.at - leg.start).dot(leg.direction());
            let done = if route.reserved == 0 {
                false
            } else if stops_after(&route, 0) {
                route.along_m >= leg.length() - ARRIVE_M && drive.speed == 0.0
            } else {
                route.along_m >= leg.length()
            };
            if done {
                route.driven_m += leg.length();
                route.along_m = 0.0;
                route.legs.pop_front();
                route.reserved -= 1;
                if let Some(at_node) = at_node.as_mut() {
                    at_node.0 = leg.to;
                }
            } else {
                break;
            }
        }
        let Some(leg) = route.legs.front().copied() else {
            (drive.command_speed, drive.command_turn) = (0.0, 0.0);
            continue;
        };
        route.along_m = (pose.at - leg.start).dot(leg.direction());

        let limits = &vehicle.limits;
        let heading_error = wrap(leg.heading() - pose.heading);
        let at_start = route.along_m < 0.05;
        if at_start && heading_error.abs() > TURN_DONE_RAD && drive.speed == 0.0 {
            // A corner: turn on the spot, braking so as to stop at the new
            // heading.
            let rate = (2.0 * limits.turn_accel * heading_error.abs()).sqrt();
            drive.command_speed = 0.0;
            drive.command_turn = heading_error.signum() * rate.min(limits.turn_rate);
            continue;
        }

        // Follow the line: the offset is positive to the left of it.
        let to_vehicle = pose.at - leg.start;
        let offset = leg.direction().perp_dot(to_vehicle);
        drive.command_turn = K_HEADING * heading_error - K_OFFSET * offset;
        let to_stop = distance_to_stop(&route);
        let mut speed = leg
            .speed_m_s
            .min((2.0 * PLAN_BRAKE_SHARE * limits.brake * to_stop.max(0.0)).sqrt());
        if fields.warning {
            speed = speed.min(SLOW_M_S);
        }
        drive.command_speed = speed;
        if speed == 0.0 && drive.speed == 0.0 {
            // Standing still: only a turn on the spot rotates the vehicle,
            // not the line follower's corrections of rounding errors.
            drive.command_turn = 0.0;
        }
    }
}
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
/// A point of the track network: a dock, a junction, a place to wait.
#[derive(Component, Clone, Debug, PartialEq, Reflect)]
#[reflect(Component)]
pub struct TrackNode {
    /// Where it is on the floor plan, in meters.
    pub at: Vec2,
    /// Whether a vehicle may stop here and wait for the track ahead without
    /// blocking anyone: a dock or a place before a junction, not a junction
    /// itself or the middle of a lane both directions use.
    pub waits: bool,
}

/// One direction of travel from one node to another. A lane that vehicles
/// drive both ways has a segment each way.
#[derive(Component, Clone, Copy, Debug, PartialEq, Reflect)]
#[reflect(Component)]
pub struct TrackSegment {
    /// The speed limit on this segment, m/s.
    pub speed_m_s: f32,
}

/// Relationship: the node this segment leaves.
#[derive(Component, Debug)]
#[relationship(relationship_target = SegmentsOut)]
pub struct SegmentFrom(pub Entity);

/// On a node: the segments that leave it.
#[derive(Component, Debug)]
#[relationship_target(relationship = SegmentFrom, linked_spawn)]
pub struct SegmentsOut(Vec<Entity>);

/// Relationship: the node this segment enters.
#[derive(Component, Debug)]
#[relationship(relationship_target = SegmentsIn)]
pub struct SegmentTo(pub Entity);

/// On a node: the segments that enter it.
#[derive(Component, Debug)]
#[relationship_target(relationship = SegmentTo, linked_spawn)]
pub struct SegmentsIn(Vec<Entity>);
```

A lane that vehicles drive both ways, such as the spur into a dock, has a segment each
way. Networks are written down as a `TrackPlan`, named nodes and lanes, which spawns
them. The chapter's hall, in `src/hall.rs`, is a one-way loop around a rectangle of 20 by
12 meters, with spurs to two line ends (P1, P2), four drop docks at the warehouse (D1 to
D4) and five parking places (K1 to K5), and a cross aisle north through its middle:

```rust
/// The hall's track network.
pub fn plan() -> TrackPlan {
    let mut plan = TrackPlan::default();
    let mut node = |name, x: f32, y: f32, waits| {
        plan.nodes.push((name, Vec2::new(x, y), waits));
    };
    // The loop's corners: vehicles stop there to turn, so they may wait.
    node("C1", 4.0, 2.0, true);
    node("C2", 24.0, 2.0, true);
    node("C3", 24.0, 14.0, true);
    node("C4", 4.0, 14.0, true);
    // The bottom aisle: five parking spurs, a waiting point before each.
    for (i, x) in [7.0, 10.0, 13.0, 19.0, 22.0].into_iter().enumerate() {
        node(WAIT_K[i], x - 1.5, 2.0, true);
        node(JUNCTION_K[i], x, 2.0, false);
        node(PARKING[i], x, -0.5, true);
    }
    // The cross aisle, one way north from the bottom aisle to the top one.
    node("WX", 14.5, 2.0, true);
    node("JXB", 16.0, 2.0, false);
    node("WXN", 16.0, 12.5, true);
    node("JXT", 16.0, 14.0, false);
    node("WT", 17.5, 14.0, true);
    // The warehouse aisle: four drop docks.
    for (i, y) in [4.5, 7.5, 10.5, 13.0].into_iter().enumerate() {
        node(WAIT_D[i], 24.0, y - 1.5, true);
        node(JUNCTION_D[i], 24.0, y, false);
        node(DROP[i], 26.5, y, true);
    }
    // The line ends, on the way down the left aisle.
    for (i, y) in [10.0, 6.0].into_iter().enumerate() {
        node(WAIT_P[i], 4.0, y + 1.5, true);
        node(JUNCTION_P[i], 4.0, y, false);
        node(PICKUP[i], 1.5, y, true);
    }

    // The loop and the cross aisle, one way, through every waiting point
    // and junction in order.
    let aisles: [&[&str]; 5] = [
        &[
            "C1", "WK1", "JK1", "WK2", "JK2", "WK3", "JK3", "WX", "JXB", "WK4", "JK4",
            "WK5", "JK5", "C2",
        ],
        &[
            "C2", "WD1", "JD1", "WD2", "JD2", "WD3", "JD3", "WD4", "JD4", "C3",
        ],
        &["C3", "WT", "JXT", "C4"],
        &["C4", "WP1", "JP1", "WP2", "JP2", "C1"],
        &["JXB", "WXN", "JXT"],
    ];
    for aisle in aisles {
        for pair in aisle.windows(2) {
            plan.lanes.push((pair[0], pair[1], AISLE_M_S, false));
        }
    }
    // The spurs, both ways.
    for (junctions, docks) in [
        (&JUNCTION_K[..], &PARKING[..]),
        (&JUNCTION_D[..], &DROP[..]),
        (&JUNCTION_P[..], &PICKUP[..]),
    ] {
        for (junction, dock) in junctions.iter().zip(docks) {
            plan.lanes.push((junction, dock, SPUR_M_S, true));
        }
    }
    plan
}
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
/// The network as a `petgraph` graph, for routing. The entities stay the
/// source of truth; this is a cache, rebuilt by `rebuild_track_graph`
/// whenever a node or a segment is added, changed or removed.
#[derive(Resource, Default)]
pub struct TrackGraph {
    graph: DiGraph<Stop, Hop>,
    index: EntityHashMap<NodeIndex>,
    /// The fastest speed limit of the network: the routing heuristic
    /// divides distances by it, so it never overestimates a travel time.
    top_speed_m_s: f32,
    /// How often the cache was rebuilt.
    pub rebuilds: u32,
}
```

A system rebuilds it whenever a node or a segment was added, changed or removed, and
otherwise returns at once. It adds nodes in entity order, so the same network gives the
same graph and the same routes in every run:

```rust
/// Rebuilds the cache when the network changed since the last run. The
/// nodes go in in entity order, so the same network gives the same graph,
/// and the same routes, in every run.
#[allow(clippy::type_complexity)]
pub fn rebuild_track_graph(
    mut cache: ResMut<TrackGraph>,
    nodes: Query<(Entity, &TrackNode)>,
    segments: Query<(Entity, &TrackSegment, &SegmentFrom, &SegmentTo)>,
    changed: Query<
        (),
        Or<(
            Changed<TrackNode>,
            Changed<TrackSegment>,
            Changed<SegmentFrom>,
            Changed<SegmentTo>,
        )>,
    >,
    mut removed_nodes: RemovedComponents<TrackNode>,
    mut removed_segments: RemovedComponents<TrackSegment>,
) {
    let removed = removed_nodes.read().count() + removed_segments.read().count();
    if changed.is_empty() && removed == 0 {
        return;
    }
    let mut graph = DiGraph::new();
    let mut index = EntityHashMap::default();
    let mut sorted: Vec<_> = nodes.iter().collect();
    sorted.sort_by_key(|(entity, _)| *entity);
    for (entity, node) in sorted {
        let stop = Stop {
            entity,
            at: node.at,
            waits: node.waits,
        };
        index.insert(entity, graph.add_node(stop));
    }
    let mut top_speed_m_s: f32 = 0.0;
    let mut sorted: Vec<_> = segments.iter().collect();
    sorted.sort_by_key(|(entity, ..)| *entity);
    for (entity, segment, from, to) in sorted {
        let (Some(&a), Some(&b)) = (index.get(&from.0), index.get(&to.0)) else {
            continue;
        };
        let length = graph[a].at.distance(graph[b].at);
        let hop = Hop {
            segment: entity,
            speed_m_s: segment.speed_m_s,
            time_s: length / segment.speed_m_s,
        };
        graph.add_edge(a, b, hop);
        top_speed_m_s = top_speed_m_s.max(segment.speed_m_s);
    }
    cache.graph = graph;
    cache.index = index;
    cache.top_speed_m_s = top_speed_m_s.max(f32::EPSILON);
    cache.rebuilds += 1;
}
```

Routing is `petgraph`'s A* on travel times. Its heuristic, the straight-line distance at
the network's top speed, never overestimates a travel time, so A* finds the fastest
route:

```rust
/// The fastest route from `start` to `goal`: A* on travel times, with
/// the straight-line distance at the network's top speed as the
/// heuristic. Returns the travel time at the speed limits and the legs,
/// or `None` if `goal` cannot be reached.
pub fn route(&self, start: Entity, goal: Entity) -> Option<(f32, Vec<Leg>)> {
    let (&from, &to) = (self.index.get(&start)?, self.index.get(&goal)?);
    let target = self.graph[to].at;
    let (time_s, path) = astar(
        &self.graph,
        from,
        |node| node == to,
        |edge| edge.weight().time_s,
        |node| self.graph[node].at.distance(target) / self.top_speed_m_s,
    )?;
    let legs = path
        .windows(2)
        .map(|pair| {
            // The fastest of the segments between two nodes, if
            // there are several.
            let edge = self
                .graph
                .edges_connecting(pair[0], pair[1])
                .min_by(|a, b| a.weight().time_s.total_cmp(&b.weight().time_s))
                .expect("A* returned a path along existing edges");
            let (a, b) = (self.graph[pair[0]], self.graph[pair[1]]);
            Leg {
                segment: edge.weight().segment,
                from: a.entity,
                to: b.entity,
                start: a.at,
                end: b.at,
                speed_m_s: edge.weight().speed_m_s,
                waits_at_end: b.waits,
            }
        })
        .collect();
    Some((time_s, legs))
}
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
let world = app.world_mut();
let (from, to) = (node(world, "JXB"), node(world, "WXN"));
let closed: Vec<Entity> = world
    .query::<(Entity, &SegmentFrom, &SegmentTo)>()
    .iter(world)
    .filter(|(_, a, b)| a.0 == from && b.0 == to)
    .map(|(entity, ..)| entity)
    .collect();
for segment in closed {
    world.despawn(segment);
}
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
/// The legs a vehicle still has to drive: `legs[0]` is the one it is on.
/// The first `reserved` legs are reserved (`traffic::reserve`).
#[derive(Component, Debug, Default, Clone)]
pub struct Route {
    pub legs: VecDeque<Leg>,
    pub reserved: usize,
    /// Distance driven along routes before the current leg, and along it, m.
    pub driven_m: f32,
    pub along_m: f32,
}

impl Route {
    /// The distance the vehicle has driven along its routes: the position
    /// reservations are measured in.
    pub fn odometer(&self) -> f32 {
        self.driven_m + self.along_m
    }

    /// The odometer reading at the end of leg `i`.
    pub fn distance_to_end_of(&self, i: usize) -> f32 {
        self.driven_m + self.legs.iter().take(i + 1).map(Leg::length).sum::<f32>()
    }

    /// How much reserved track lies ahead of the vehicle, m.
    pub fn reserved_ahead(&self) -> f32 {
        match self.reserved {
            0 => 0.0,
            n => self.distance_to_end_of(n - 1) - self.odometer(),
        }
    }

    /// Starts a new route from where the vehicle stands, at the end of the
    /// last one.
    pub fn start(&mut self, legs: Vec<Leg>) {
        self.driven_m += self.along_m;
        self.along_m = 0.0;
        self.legs = legs.into();
        self.reserved = 0;
    }

    pub fn is_done(&self) -> bool {
        self.legs.is_empty()
    }
}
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
/// A piece of floor that one vehicle at a time may occupy.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Zone {
    /// A node and the floor around it: a vehicle turning on the spot there
    /// sweeps a circle.
    Node(Entity),
    /// The floor between two nodes, whichever way a vehicle drives it: the
    /// two segments of a lane used both ways are one zone.
    Lane(Entity, Entity),
}

impl Zone {
    pub fn lane(a: Entity, b: Entity) -> Self {
        if a < b {
            Zone::Lane(a, b)
        } else {
            Zone::Lane(b, a)
        }
    }
}
```

A vehicle holds a zone until its whole body has left it: until its center is a body
length and a margin past the zone's far end. `release` checks that every step:

```rust
/// Releases the zones every vehicle has completely left.
pub fn release(
    mut reservations: ResMut<Reservations>,
    mut vehicles: Query<(Entity, &Vehicle, &Route, &mut Holds)>,
) {
    for (entity, vehicle, route, mut holds) in &mut vehicles {
        let clear = vehicle.length_m + RELEASE_MARGIN_M;
        let at = route.odometer();
        holds.0.retain(|&(zone, end)| {
            let keep = at < end + clear;
            if !keep && reservations.held.get(&zone) == Some(&entity) {
                reservations.held.remove(&zone);
            }
            keep
        });
    }
}
```

How far ahead should a vehicle reserve? The obvious answer is the next segment and the
node at its end, one at a time. The other is the railway's: a *block*, every zone up to
the next node where the vehicle may wait, all at once or none:

```rust
/// How far ahead a vehicle reserves.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ReservePolicy {
    /// The next segment and the node at its end, one at a time.
    NextSegment,
    /// Every zone up to the next node where it may wait, all at once or
    /// none: a block, as on a railway.
    #[default]
    ToWaitingPoint,
}
```

`reserve` asks for the next block when the end of the vehicle's reserved track comes
within its stopping distance at top speed plus a meter, so that a vehicle with a clear
way ahead never slows down for a reservation, and never holds more than it needs. It
serves the vehicles in the order of their names, so that two asking for the same zone
in the same step always resolve the same way:

```rust
/// Reserves the track ahead of every vehicle that comes near the end of its
/// reserved track, in a fixed order (by name), so that two vehicles asking
/// for the same zone in the same step always resolve the same way.
pub fn reserve(
    policy: Res<ReservePolicy>,
    time: Res<Time>,
    mut reservations: ResMut<Reservations>,
    mut vehicles: Query<(
        Entity,
        &Name,
        &Vehicle,
        &mut Route,
        &mut Holds,
        &mut WaitingFor,
        &mut VehicleStats,
    )>,
) {
    let mut order: Vec<_> = vehicles.iter_mut().collect();
    order.sort_by(|a, b| a.1.cmp(b.1));
    for (vehicle, _, spec, mut route, mut holds, mut waiting, mut stats) in order {
        *waiting = WaitingFor::default();
        let lookahead =
            spec.limits.stopping_distance(spec.limits.speed) + LOOKAHEAD_MARGIN_M;
        while route.reserved < route.legs.len() && route.reserved_ahead() < lookahead {
            // The block: the next leg, or every leg up to a waiting point.
            let first = route.reserved;
            let mut last = first;
            if *policy == ReservePolicy::ToWaitingPoint {
                while !route.legs[last].waits_at_end && last + 1 < route.legs.len() {
                    last += 1;
                }
            }
            let zones: Vec<(Zone, f32)> = (first..=last)
                .flat_map(|i| {
                    let end = route.distance_to_end_of(i);
                    zones_of(&route.legs[i]).map(|zone| (zone, end))
                })
                .collect();
            let blocked = zones.iter().find_map(|(zone, _)| {
                let holder = *reservations.held.get(zone)?;
                (holder != vehicle).then_some((*zone, holder))
            });
            if let Some((zone, holder)) = blocked {
                // Only the vehicle that is already standing at the end of
                // its reserved track is waiting; one still driving is not.
                if route.reserved == 0 {
                    let dt = time.delta_secs_f64();
                    *reservations.waited_s.entry(zone).or_default() += dt;
                    stats.waiting_s += dt;
                }
                *waiting = WaitingFor {
                    zone: Some(zone),
                    holder: Some(holder),
                };
                break;
            }
            for (zone, end) in zones {
                reservations.held.insert(zone, vehicle);
                match holds.0.iter_mut().find(|(held, _)| *held == zone) {
                    Some((_, held_end)) => *held_end = held_end.max(end),
                    None => holds.0.push((zone, end)),
                }
            }
            route.reserved = last + 1;
        }
    }
}
```

### A deadlock, and the rule that avoids it

The fourth part of `ch12_routes` sends two vehicles through a corridor from opposite
ends. V1 starts at L1 and drives to R1, V2 starts at R2 and drives to L2; the corridor
from A through M to B is driven both ways, and only the four ends are places to wait:

```rust
/// A corridor from A to B through M, driven both ways, with two places to
/// wait at each end. V1 drives from L1 to R1, V2 from R2 to L2.
pub fn corridor_plan() -> TrackPlan {
    TrackPlan {
        nodes: vec![
            ("L1", Vec2::new(-6.0, 1.0), true),
            ("L2", Vec2::new(-6.0, -1.0), true),
            ("A", Vec2::new(-3.0, 0.0), false),
            ("M", Vec2::new(0.0, 0.0), false),
            ("B", Vec2::new(3.0, 0.0), false),
            ("R1", Vec2::new(6.0, 1.0), true),
            ("R2", Vec2::new(6.0, -1.0), true),
        ],
        lanes: vec![
            ("L1", "A", 1.0, true),
            ("L2", "A", 1.0, true),
            ("A", "M", 1.0, true),
            ("M", "B", 1.0, true),
            ("B", "R1", 1.0, true),
            ("B", "R2", 1.0, true),
        ],
    }
}
```

![The corridor: V1 drives from L1 to R1, V2 from R2 to L2. Only the four ends (green) are places to wait; A, M and B are not.](../images/ch12-corridor.svg)

Every vehicle that cannot reserve records the zone it needs and who holds it. Those
records are a wait-for graph, with an edge from each waiting vehicle to the holder, and
a cycle in it is a deadlock. Since each vehicle waits for at most one other, following
the pointers finds every cycle:

```rust
/// The vehicles that wait for each other in a circle, if any: a cycle in
/// the wait-for graph, where every waiting vehicle points to the holder of
/// the zone it needs. Each vehicle waits for at most one other, so
/// following the pointers from each vehicle finds every cycle.
pub fn deadlocked(waits: &BTreeMap<Entity, Entity>) -> Option<Vec<Entity>> {
    for &start in waits.keys() {
        let mut path = vec![start];
        let mut at = start;
        while let Some(&next) = waits.get(&at) {
            if let Some(i) = path.iter().position(|&v| v == next) {
                return Some(path[i..].to_vec());
            }
            path.push(next);
            at = next;
        }
    }
    None
}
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
/// Mounts a safety scanner at the front of every new vehicle body: a fan of
/// beams over 270° in a plane `SCAN_HEIGHT_M` above the floor, which sees
/// everything but the vehicle itself.
fn mount_scanner(
    add: On<Add<VehicleBody>>,
    vehicles: Query<&Vehicle>,
    mut commands: Commands,
) {
    let Ok(vehicle) = vehicles.get(add.entity) else {
        return;
    };
    let center_height = GROUND_CLEARANCE_M + BODY_HEIGHT_M / 2.0;
    let origin = Vec3::new(vehicle.length_m / 2.0, SCAN_HEIGHT_M - center_height, 0.0);
    let sees = SpatialQueryFilter::from_mask([
        FlowLayer::Fixture,
        FlowLayer::Part,
        FlowLayer::Held,
        FlowLayer::Station,
        FlowLayer::Vehicle,
    ])
    .with_excluded_entities([add.entity]);
    let half = 135f32.to_radians();
    let mut scanner = Scanner::new(
        origin,
        Dir3::X,
        Dir3::Y,
        (-half, half),
        SCAN_BEAMS,
        SCAN_RANGE_M,
        sees,
    );
    scanner.per_step = SCAN_BEAMS.div_ceil(2);
    commands.entity(add.entity).insert(scanner);
}
```

The scan plane is 100 mm above the floor. An empty euro pallet is 144 mm high: at 150
mm, the scanner would look straight over it (Exercise 2).

A field is an area in front of the vehicle. The protective field covers the distance
driven during the scanner's and controller's response time, the emergency stop and a
margin; the warning field adds a stop at the service brake, so that the vehicle can slow
down before anything enters the protective field:

```rust
/// The size of both fields, from the vehicle's front edge.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FieldSet {
    pub protective_m: f32,
    pub warning_m: f32,
    pub half_width_m: f32,
}

impl FieldSet {
    /// The fields for driving at `speed`: the protective field covers the
    /// distance driven during the response time and the emergency stop,
    /// the warning field also a stop at the service brake, so that the
    /// vehicle can slow down before anything enters the protective field.
    pub fn for_speed(vehicle: &Vehicle, speed: f32) -> Self {
        let limits = &vehicle.limits;
        let response = speed * RESPONSE_S;
        let emergency = speed * speed / (2.0 * limits.emergency_brake);
        let protective_m = response + emergency + PROTECTIVE_MARGIN_M;
        let warning_m = protective_m
            + (response + limits.stopping_distance(speed)).max(WARNING_MARGIN_M);
        Self {
            protective_m,
            warning_m,
            half_width_m: vehicle.width_m / 2.0 + SIDE_MARGIN_M,
        }
    }

    /// Which fields a hit at `point` (vehicle frame, from the front edge)
    /// is in: (protective, warning).
    pub fn contains(&self, point: Vec2) -> (bool, bool) {
        let beside = point.y.abs() <= self.half_width_m;
        let ahead = point.x >= 0.0;
        (
            ahead && beside && point.x <= self.protective_m,
            ahead && beside && point.x <= self.warning_m,
        )
    }
}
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
/// What the fields report, and how long the protective field has been
/// clear.
#[derive(Component, Clone, Copy, Debug, PartialEq, Reflect)]
#[reflect(Component)]
pub struct FieldState {
    pub protective: bool,
    pub warning: bool,
    pub clear_s: f32,
    /// The fields' size at the last check, for drawing them.
    pub protective_m: f32,
    pub warning_m: f32,
}

impl Default for FieldState {
    /// A vehicle starts with clear fields.
    fn default() -> Self {
        Self {
            protective: false,
            warning: false,
            clear_s: RESTART_AFTER_S,
            protective_m: 0.0,
            warning_m: 0.0,
        }
    }
}

impl FieldState {
    /// Updates the state from the hits of one sweep. The fields are those of
    /// the vehicle's current speed, but never smaller than those of the
    /// creep speed it drives at with something in the warning field: a
    /// vehicle that stopped for an object does not inch toward it, field
    /// after field. Returns whether the vehicle must brake hard.
    pub fn update(
        &mut self,
        vehicle: &Vehicle,
        speed: f32,
        hits: impl IntoIterator<Item = Vec2>,
        dt: f32,
    ) -> bool {
        let fields = FieldSet::for_speed(vehicle, speed.max(SLOW_M_S));
        let (mut protective, mut warning) = (false, false);
        for point in hits {
            let (p, w) = fields.contains(point);
            protective |= p;
            warning |= w;
        }
        self.clear_s = if protective { 0.0 } else { self.clear_s + dt };
        (self.protective, self.warning) = (protective, warning);
        (self.protective_m, self.warning_m) = (fields.protective_m, fields.warning_m);
        // Brake while something is in the field, and until it has been
        // clear for a moment: the vehicle restarts by itself, as an AGV in
        // automatic mode does.
        self.clear_s < RESTART_AFTER_S
    }
}
```

`read_fields` turns the beams' latest ranges into points in the vehicle's frame and
hands them to the field state, which sets the drive's emergency brake:

```rust
/// What every vehicle's scanner saw in its fields: the beams' latest ranges
/// as points in the vehicle's frame, measured from its front edge.
fn read_fields(
    time: Res<Time>,
    mut vehicles: Query<
        (&Vehicle, &Scanner, &mut FieldState, &mut Drive),
        With<VehicleBody>,
    >,
) {
    let dt = time.delta_secs();
    for (vehicle, scanner, mut fields, mut drive) in &mut vehicles {
        let hits = scanner
            .ranges
            .iter()
            .enumerate()
            .filter_map(|(beam, range)| {
                let range = (*range)?;
                let point = scanner.origin + scanner.direction(beam as u32) * range;
                Some(Vec2::new(point.x - vehicle.length_m / 2.0, -point.z))
            });
        drive.emergency = fields.update(vehicle, drive.speed, hits, dt);
    }
}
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
/// A vehicle's 2D body at `at`, heading `heading`: a kinematic rectangle.
pub fn vehicle_body_2d(
    vehicle: &Vehicle,
    at: Vec2,
    heading: f32,
) -> impl Bundle + use<> {
    (
        VehicleBody2d,
        FloorPose { at, heading },
        RigidBody::Kinematic,
        Collider::rectangle(vehicle.length_m, vehicle.width_m),
        Position(at),
        Rotation::radians(heading),
        Transform::from_translation(at.extend(0.0))
            .with_rotation(Quat::from_rotation_z(heading)),
    )
}

/// Marks a vehicle with a 2D body.
#[derive(Component, Debug, Default)]
pub struct VehicleBody2d;
```

Its scanner is a fan of 2D rays, and its pose needs no conversion. The crate depends on
both Avian crates:

```toml
# The same hall as a 2D floor plan, for the fleet study: Avian's 2D crate,
# without its rendering features.
avian2d = { workspace = true, features = ["2d", "parry-f32", "parallel"] }
# The vehicles' drive, track network, traffic rules and scanner fields,
# written for the twin's physical mode.
twin2-physics = { path = "../twin2-physics" }
```

Can the two share one app? Not as they come: each `PhysicsPlugins` adds the plugins of
`bevy_transform_interpolation`, a crate both use, and the second app of them panics with
"plugin was already added in application". Leave the interpolation plugin out of one of
them, and both step their own bodies, each on its own clock, side by side; a test in
`tests/vehicles.rs` checks both claims:

```rust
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
/// What a vehicle is doing.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq)]
pub enum Task {
    /// Nothing to do, parked or on its way to park.
    #[default]
    Idle,
    /// Driving to a pickup dock for a tote, loading it, driving it to a
    /// drop dock, unloading it.
    ToPickup(Job),
    Loading(Job, f64),
    ToDrop(Job, Entity),
    Unloading(Job, f64),
}

/// A full tote, waiting at a pickup dock since `ready_s`; the dispatcher
/// sets when it sent a vehicle for it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Job {
    pub tote: u32,
    pub pickup: Entity,
    pub ready_s: f64,
    pub assigned_s: f64,
}

/// The totes waiting for a vehicle, and what happened to those delivered.
#[derive(Resource, Debug)]
pub struct Jobs {
    pub waiting: VecDeque<Job>,
    /// Time to move a tote onto or off a vehicle, s.
    pub transfer_s: f64,
    pub delivered: u32,
    /// From a tote being ready to a vehicle starting to load it, s.
    pub tote_waits_s: Vec<f64>,
    /// The next drop dock, in turn.
    next_drop: usize,
}

impl Default for Jobs {
    fn default() -> Self {
        Self {
            waiting: VecDeque::new(),
            transfer_s: 15.0,
            delivered: 0,
            tote_waits_s: Vec::new(),
            next_drop: 0,
        }
    }
}

/// A vehicle has loaded a tote and leaves the pickup dock with it.
#[derive(Message, Clone, Copy, Debug)]
pub struct ToteLoaded {
    pub job: Job,
    pub vehicle: Entity,
}

/// A vehicle has unloaded a tote at the warehouse.
#[derive(Message, Clone, Copy, Debug)]
pub struct ToteDelivered {
    pub job: Job,
    pub vehicle: Entity,
}
```

The dispatcher hands the oldest waiting tote to the idle vehicle that can reach it
first. An idle vehicle on its way to park counts too: it keeps the track it has reserved,
which it may already be on, and goes on from the end of it. Otherwise a vehicle that has
just delivered a tote drives all the way to a parking place before it can take the next,
and all the way back.

```rust
/// Hands the oldest waiting tote to the idle vehicle that can reach it
/// first, parked or on its way to park, and sends idle vehicles without a
/// tote to a free parking place.
fn dispatch(
    time: Res<Time>,
    graph: Res<TrackGraph>,
    reservations: Res<Reservations>,
    mut jobs: ResMut<Jobs>,
    docks: Query<(Entity, &Dock)>,
    mut vehicles: Query<(Entity, &Name, &mut Task, &mut Route, &AtNode)>,
) {
    while let Some(&job) = jobs.waiting.front() {
        let best = vehicles
            .iter()
            .filter(|(_, _, task, _, _)| **task == Task::Idle)
            .filter_map(|(entity, name, _, route, at)| {
                // From the end of the track it holds, which it drives first,
                // or from where it is parked.
                let (time_s, _) = graph.route(commit_point(route, at), job.pickup)?;
                let ahead_s = route
                    .legs
                    .front()
                    .map_or(0.0, |leg| route.reserved_ahead() / leg.speed_m_s);
                Some((time_s + ahead_s, name.as_str().to_owned(), entity))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
        let Some((_, _, vehicle)) = best else {
            break;
        };
        jobs.waiting.pop_front();
        let (_, _, mut task, mut route, at) = vehicles.get_mut(vehicle).unwrap();
        send_to(&graph, &mut route, at, job.pickup).expect("checked above");
        *task = Task::ToPickup(Job {
            assigned_s: time.elapsed_secs_f64(),
            ..job
        });
    }

    // Idle vehicles away from a parking place go to the nearest free one: a
    // place no vehicle holds and none is driving to.
    let mut places: Vec<Entity> = docks
        .iter()
        .filter(|(_, dock)| **dock == Dock::Parking)
        .map(|(entity, _)| entity)
        .collect();
    places.sort();
    let mut taken: Vec<Entity> = vehicles
        .iter()
        .map(|(_, _, _, route, at)| route.legs.back().map_or(at.0, |leg| leg.to))
        .collect();
    taken.extend(reservations.held.keys().filter_map(|zone| match zone {
        Zone::Node(node) => Some(*node),
        Zone::Lane(..) => None,
    }));
    let mut idle: Vec<_> = vehicles
        .iter_mut()
        .filter(|(_, _, task, route, at)| {
            **task == Task::Idle && route.is_done() && !places.contains(&at.0)
        })
        .collect();
    idle.sort_by(|a, b| a.1.cmp(b.1));
    for (_, _, _, mut route, at) in idle {
        let nearest = places
            .iter()
            .filter(|place| !taken.contains(place))
            .filter_map(|&place| Some((graph.route(at.0, place)?.0, place)))
            .min_by(|a, b| a.0.total_cmp(&b.0));
        if let Some((_, place)) = nearest {
            send_to(&graph, &mut route, at, place);
            taken.push(place);
        }
    }
}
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
# Free navigation for the mobile robots: Recast builds the navigation mesh
# from the hall's static Avian colliders, and landmass plans and steers on
# it. Only this chapter uses them, so they are not workspace dependencies.
bevy_rerecast = { version = "0.6.0", default-features = false }
avian_rerecast = "0.7.0"
bevy_landmass = "0.13.0"
landmass_rerecast = "0.4.0"
```

### The hall as Recast sees it

Inside the loop, the hall of the AGVs is empty: the track-guided vehicles never leave
their lanes, and nothing else needed to stand there. A robot that plans its own path
must know what stands there, so the robots' hall has two blocks of shelving, with the
cross aisle between them (`src/hall.rs`):

```rust
/// What stands inside the loop: two blocks of shelving, with the cross
/// aisle between them, as rectangles on the floor plan (center, size), m.
/// The track-guided vehicles never leave their lanes, which keep 1.5 m from
/// the blocks, so the hall of their programs leaves the blocks out; vehicles
/// that plan their own paths need them.
pub const BLOCKS: [(Vec2, Vec2); 2] = [
    (Vec2::new(10.0, 7.75), Vec2::new(9.0, 8.5)),
    (Vec2::new(19.875, 7.75), Vec2::new(5.25, 8.5)),
];
/// The blocks' height, m.
pub const BLOCK_HEIGHT_M: f32 = 2.0;
```

`hall_amr` in `src/lib.rs` spawns the walls and blocks as static bodies, a floor for
Recast to stand on (the AGVs' hall has none), and the robots. A robot is a tote carrier
like the AGVs: the same `Vehicle`, body, drive and scanner, with an `Amr` component that
holds its stops in place of a route, and a landmass agent. The new code is in
`src/amr.rs`, and most of the trial's time went into its settings:

```rust
/// What Recast needs to know about the robots and the hall.
pub fn navmesh_settings() -> NavmeshSettings {
    NavmeshSettings {
        // Cells of 0.1 m across and 0.05 m high: fine enough for aisles a
        // few meters wide and for a pallet's 144 mm.
        cell_size_fraction: AMR_RADIUS_M / 0.1,
        cell_height_fraction: AMR_RADIUS_M / 0.05,
        // Recast's defaults are for people, who step over 0.9 m. A tote
        // carrier climbs nothing: a pallet must be an obstacle, not a step.
        walkable_climb: 0.02,
        // Recast rasterizes surfaces, not solids: inside a closed box it
        // finds a floor with 2 m of headroom, and another on top. Each block
        // is marked as no floor, from below the floor to above its top.
        // (Pallets need no such rule: they are lower than a robot, and
        // narrower.)
        area_volumes: BLOCKS
            .iter()
            .map(|&(center, size)| not_floor(center, size))
            .collect(),
        ..NavmeshSettings::from_agent_3d(AMR_RADIUS_M, AMR_HEIGHT_M)
    }
}

/// A volume that marks a rectangle of the floor plan (center, size) as no
/// floor, at any height. Recast's volumes take the world's x and z.
fn not_floor(center: Vec2, size: Vec2) -> ConvexVolume {
    let (min, max) = (center - size / 2.0, center + size / 2.0);
    ConvexVolume {
        vertices: [
            (min.x, min.y),
            (max.x, min.y),
            (max.x, max.y),
            (min.x, max.y),
        ]
        .map(|(x, y)| Vec2::new(x, -y))
        .to_vec(),
        min_y: -1.0,
        max_y: BLOCK_HEIGHT_M + 1.0,
        area: AreaType::NOT_WALKABLE,
    }
}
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
/// Builds the mesh once, and again whenever an obstacle came or went. The
/// island that holds it for landmass is spawned with the first request.
fn request_navmesh(
    mut commands: Commands,
    mut generator: NavmeshGenerator,
    mut mesh: ResMut<HallNavmesh>,
    archipelagos: Query<Entity, With<Archipelago3d>>,
) {
    match mesh.handle.clone() {
        None => {
            let Ok(archipelago) = archipelagos.single() else {
                return;
            };
            let handle = generator.generate(navmesh_settings());
            commands.spawn((
                Name::new("hall floor"),
                Island3dBundle {
                    island: Island,
                    archipelago_ref: ArchipelagoRef3d::new(archipelago),
                    nav_mesh: NavMeshHandle3d(handle.clone()),
                },
            ));
            mesh.handle = Some(handle);
        }
        Some(handle) if mesh.stale => {
            if !generator.regenerate(&handle, navmesh_settings()) {
                // A build is under way: ask again when it is done.
                return;
            }
        }
        Some(_) => return,
    }
    mesh.stale = false;
    mesh.requested = Some(Instant::now());
}
```

What may come and go carries an `Obstacle` component, and two observers mark the mesh
stale when one is added or removed. `request_navmesh` runs in `Update`; Recast's plugin
takes the request in `PostUpdate` of the same frame, runs the backend there, and hands
the build to a thread. A pallet is an obstacle like any other static body:

```rust
/// A pallet on the floor at `at`, its long side along the aisle: a static
/// body, which the scanners see and Recast cuts out of the mesh, and an
/// `Obstacle`, so that the mesh is rebuilt when it comes and goes.
pub fn pallet(at: Vec2) -> impl Bundle {
    (
        Name::new("pallet"),
        Obstacle,
        RigidBody::Static,
        Collider::cuboid(PALLET.x, PALLET.y, PALLET.z),
        Transform::from_translation(world_at(at, PALLET.y / 2.0)),
    )
}
```

Two things surprised the trial. `landmass_rerecast` removes Recast's mesh from
`Assets<Navmesh>` once it has converted it, so a program that wants to count or draw
Recast's polygons must do so when `NavmeshReady` fires; `HallNavmesh` keeps the counts
for that reason. And a headless run outpaces the build. A build takes about 10 ms on
the M4 Pro, less than a step at 64 Hz, but a headless loop runs a step in about a tenth
of a millisecond, so the robots drove a hundred steps, a second and a half of simulated
time, on the old mesh. The headless programs and tests wait:

```rust
/// Waits for a build that is under way, in a headless run. Recast builds on
/// another thread, in about 10 ms: within a step of a real-time run, but a
/// headless loop runs a hundred steps in that time, and the robots would
/// drive on the old mesh all along. Bevy's `PostUpdate` collects a finished
/// build.
pub fn finish_builds(app: &mut App) {
    while app.world().resource::<HallNavmesh>().requested.is_some() {
        std::thread::sleep(Duration::from_millis(1));
        app.world_mut().run_schedule(PostUpdate);
    }
}
```

### Steering a differential drive

landmass plans for agents in an *archipelago*, which holds its islands. Each robot is
an agent with the robot's radius and speed and a target, its next stop:

```rust
/// The archipelago that plans for the robots: one island, the hall's floor,
/// once the first mesh is built.
pub fn archipelago() -> impl Bundle {
    (
        Name::new("archipelago"),
        Archipelago3d::new(ArchipelagoOptions::from_agent_radius(AMR_RADIUS_M)),
    )
}

/// What a robot needs besides its vehicle and body: a landmass agent with
/// the robot's size and speed, heading for its first stop.
pub fn amr_agent(archipelago: Entity, amr: &Amr, vehicle: &Vehicle) -> impl Bundle {
    (
        Agent3dBundle {
            agent: default(),
            settings: AgentSettings {
                radius: AMR_RADIUS_M,
                desired_speed: vehicle.limits.speed,
                max_speed: vehicle.limits.speed,
            },
            archipelago_ref: ArchipelagoRef3d::new(archipelago),
        },
        AgentTarget3d::Point(world_at(amr.target(), 0.0)),
        TargetReachedCondition::Distance(Some(REACHED_M)),
    )
}
```

A character in a game moves at its desired velocity. A tote carrier cannot move
sideways, and it brakes and accelerates within its data sheet. `steer` stands between
the two: it turns a desired velocity into the commands of the AGVs' drive.

```rust
/// Turns landmass's desired velocity into drive commands. A differential
/// drive cannot move sideways: a robot facing far from where it should go
/// turns on the spot first; otherwise it drives at the desired speed, less
/// the part that points off its heading, and steers toward it. It slows to
/// stop at its target, and to a creep while something is in its warning
/// field; the protective field brakes it through `Drive::emergency`, as it
/// does the AGVs.
fn steer(
    mut amrs: Query<(
        &Amr,
        &Vehicle,
        &FloorPose,
        &FieldState,
        &AgentDesiredVelocity3d,
        &mut Drive,
    )>,
) {
    for (amr, vehicle, pose, fields, desired, mut drive) in &mut amrs {
        let v = desired.velocity();
        let wanted = Vec2::new(v.x, -v.z);
        if amr.dwell_until.is_some() || wanted.length() < 0.01 {
            (drive.command_speed, drive.command_turn) = (0.0, 0.0);
            continue;
        }
        let limits = &vehicle.limits;
        let error = wrap(wanted.to_angle() - pose.heading);
        if error.abs() > TURN_FIRST_RAD {
            let rate = (2.0 * limits.turn_accel * error.abs()).sqrt();
            drive.command_speed = 0.0;
            drive.command_turn = error.signum() * rate.min(limits.turn_rate);
            continue;
        }
        let to_target = pose.at.distance(amr.target());
        let mut speed = (wanted.length() * error.cos())
            .min((2.0 * PLAN_BRAKE_SHARE * limits.brake * to_target).sqrt());
        if fields.warning {
            speed = speed.min(SLOW_M_S);
        }
        drive.command_speed = speed;
        drive.command_turn = K_HEADING * error;
    }
}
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
# The vehicles after the line (Chapter 12). pickup_s and round_trip_s are
# the discrete mode's model of a trip, as twin2-headless --physical
# measures it.
[vehicles]
fleet = 2
tote_capacity = 24
dock_places = 2
distance_m = 20.0
transfer_s = 15.0
pickup_s = 76.8
round_trip_s = 151.4
```

The plant `line1-agv` is Chapter 11's calibrated fast line with this table. Its packers
now fill totes at a dock after the packing belt, and stop when there is no room. The dock
is a component of the line's last station, in `twin2-core`, because both modes have it:

```rust
/// On the line's last station, with vehicles: the dock and its totes.
#[derive(Component, Reflect, Debug, Default, Clone, PartialEq)]
#[reflect(Component)]
#[type_path = "twin"]
#[require(LineExit)]
pub struct ToteDock {
    /// Parts in the tote being filled, and since when it is full, if it is.
    pub filling: u32,
    pub filled_at_s: Option<f64>,
    /// The other full totes at the dock: since when each is full.
    pub full: VecDeque<f64>,
    /// Totes filled, taken by a vehicle, and delivered to the warehouse.
    pub totes: u32,
    pub taken: u32,
    pub delivered: u32,
    /// Seconds the taken totes waited, full, for a vehicle, in all.
    pub waited_s: f64,
    /// Trips measured in the physical mode: their number, and the seconds
    /// from sending a vehicle until it took the tote and until it was free
    /// again, in all.
    pub trips: u32,
    pub pickup_s: f64,
    pub round_trip_s: f64,
}

impl ToteDock {
    /// Whether the packers can put a part in a tote now.
    pub fn has_room(&self, config: &VehiclesConfig) -> bool {
        self.filling < config.tote_capacity
    }

    /// Full totes at the dock.
    pub fn ready(&self) -> u32 {
        self.full.len() as u32 + u32::from(self.filled_at_s.is_some())
    }

    /// One part into the tote being filled.
    pub fn pack(&mut self, config: &VehiclesConfig, now: f64) {
        self.filling += 1;
        if self.filling == config.tote_capacity {
            self.filled_at_s = Some(now);
            self.totes += 1;
        }
        self.settle(config);
    }

    /// A vehicle takes the tote that has waited longest.
    pub fn take(&mut self, config: &VehiclesConfig, now: f64) {
        let since = match self.full.pop_front() {
            Some(since) => since,
            None => {
                let Some(since) = self.filled_at_s.take() else {
                    return;
                };
                self.filling = 0;
                since
            }
        };
        self.taken += 1;
        self.waited_s += now - since;
        self.settle(config);
    }

    /// A full tote makes way for an empty one while there is a free place.
    fn settle(&mut self, config: &VehiclesConfig) {
        let free = (self.full.len() as u32 + 1) < config.dock_places;
        if let (Some(since), true) = (self.filled_at_s, free) {
            self.full.push_back(since);
            self.filled_at_s = None;
            self.filling = 0;
        }
    }
}
```

### In the physical mode

The robot cell's packers ask the dock before they pack:

```rust
/// The packers take a part that has rested at the packing belt's end. With
/// vehicles (Chapter 12), they pack it into the tote at the dock, and leave
/// it on the belt while there is no room.
fn pack_parts(
    mut commands: Commands,
    clock: Single<&SimClock>,
    config: Res<LineConfig>,
    mut stations: Query<(&mut RobotCell, Option<&mut ToteDock>)>,
    ends: Query<&CollidingEntities>,
    waiting: Query<&WaitingForPacker>,
) {
    let now = clock.now_s;
    for (mut robot, mut dock) in &mut stations {
        let Ok(inside) = ends.get(robot.packing_end) else {
            continue;
        };
        for &part in inside.iter() {
            let room = match (&dock, &config.vehicles) {
                (Some(dock), Some(vehicles)) => dock.has_room(vehicles),
                _ => true,
            };
            match waiting.get(part) {
                Err(_) => {
                    commands.entity(part).insert(WaitingForPacker(now));
                }
                Ok(since) if room && now - since.0 >= PACK_AFTER_S => {
                    robot.packed += 1;
                    if let (Some(dock), Some(vehicles)) =
                        (dock.as_mut(), &config.vehicles)
                    {
                        dock.pack(vehicles, now);
                    }
                    commands.entity(part).despawn();
                }
                Ok(_) => {}
            }
        }
    }
}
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
/// The track after the line, on the floor plan. `end` is the packing belt's
/// end, `u` its direction, `v` to its left; `distance_m` from the dock to
/// the warehouse. A one-way loop, the dock on a spur from its near side,
/// two drop docks on spurs from its far side, three parking places on the
/// side between.
pub fn track_plan(end: Vec2, u: Vec2, distance_m: f32) -> TrackPlan {
    let v = u.perp();
    let at = |a: f32, b: f32| end + u * a + v * b;
    let (near, far) = (3.5, 3.5 + distance_m);
    let mut nodes = vec![
        ("P", at(1.2, 0.0), true),
        ("C1", at(near, -4.0), true),
        ("C2", at(far, -4.0), true),
        ("C3", at(far, 4.0), true),
        ("C4", at(near, 4.0), true),
        ("WP", at(near, 1.5), true),
        ("JP", at(near, 0.0), false),
        ("WD1", at(far, -2.5), true),
        ("JD1", at(far, -1.0), false),
        ("D1", at(far + 2.0, -1.0), true),
        ("WD2", at(far, 0.5), true),
        ("JD2", at(far, 2.0), false),
        ("D2", at(far + 2.0, 2.0), true),
    ];
    let mut bottom = vec!["C1"];
    for (k, (place, junction, wait)) in PARKING.into_iter().enumerate() {
        let a = near + 3.0 * (k + 1) as f32;
        nodes.push((wait, at(a - 1.5, -4.0), true));
        nodes.push((junction, at(a, -4.0), false));
        nodes.push((place, at(a, -6.5), true));
        bottom.extend([wait, junction]);
    }
    bottom.push("C2");
    let mut lanes = Vec::new();
    for aisle in [
        &bottom[..],
        &["C2", "WD1", "JD1", "WD2", "JD2", "C3"],
        &["C3", "C4"],
        &["C4", "WP", "JP", "C1"],
    ] {
        for pair in aisle.windows(2) {
            lanes.push((pair[0], pair[1], 1.0, false));
        }
    }
    for (junction, dock) in [("JP", "P"), ("JD1", "D1"), ("JD2", "D2")]
        .into_iter()
        .chain(PARKING.map(|(place, junction, _)| (junction, place)))
    {
        lanes.push((junction, dock, 0.5, true));
    }
    TrackPlan { nodes, lanes }
}
```

Nodes and vehicles are parts of the robot cell (`CellPartOf`), so they go with the line
when it is rebuilt. Then the plugin connects the dock to the jobs: a job for every tote
that fills, and the dock learns when a vehicle took a tote and when it delivered it,
measuring the trips as it goes:

```rust
/// A job for every tote that filled up at the dock.
fn post_jobs(
    clock: Single<&SimClock, With<ProductionLine>>,
    mut jobs: ResMut<Jobs>,
    mut docks: Query<(&ToteDock, &mut Delivery)>,
) {
    for (dock, mut delivery) in &mut docks {
        while delivery.posted < dock.totes {
            delivery.posted += 1;
            jobs.waiting.push_back(Job {
                tote: delivery.posted,
                pickup: delivery.pickup,
                ready_s: clock.now_s,
                assigned_s: clock.now_s,
            });
        }
    }
}

/// The dock learns when its totes leave and arrive, and measures the trips
/// that the discrete mode's `pickup_s` and `round_trip_s` model.
fn follow_totes(
    time: Res<Time>,
    config: Res<LineConfig>,
    clock: Single<&SimClock, With<ProductionLine>>,
    mut loaded: MessageReader<ToteLoaded>,
    mut delivered: MessageReader<ToteDelivered>,
    mut docks: Query<(&mut ToteDock, &Delivery)>,
) {
    let Some(params) = config.vehicles else {
        loaded.clear();
        delivered.clear();
        return;
    };
    let now = time.elapsed_secs_f64();
    for event in loaded.read() {
        for (mut dock, delivery) in &mut docks {
            if delivery.pickup == event.job.pickup {
                dock.take(&params, clock.now_s);
                dock.pickup_s += now - event.job.assigned_s;
            }
        }
    }
    for event in delivered.read() {
        for (mut dock, delivery) in &mut docks {
            if delivery.pickup == event.job.pickup {
                dock.delivered += 1;
                dock.trips += 1;
                dock.round_trip_s += now - event.job.assigned_s;
            }
        }
    }
}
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
/// After the tick's transfers and the cell: without a cell, completed parts
/// go into the tote; free vehicles are sent for full totes that no vehicle
/// is on its way to; a vehicle takes its tote `pickup_s` after it was sent
/// and is free `round_trip_s` after; without a cell, the last station is
/// blocked while there is no room in a tote.
pub(crate) fn run_discrete_delivery(
    config: Res<LineConfig>,
    line: Single<&SimClock, With<ProductionLine>>,
    mut completed: MessageReader<PartCompleted>,
    mut docks: Query<(
        &mut ToteDock,
        &mut DiscreteDelivery,
        &mut LineExit,
        Has<DiscreteCell>,
    )>,
) {
    let arrived = completed.read().count();
    let Some(params) = config.vehicles else {
        return;
    };
    let now = line.now_s;
    for (mut dock, mut delivery, mut exit, has_cell) in &mut docks {
        if !has_cell {
            for _ in 0..arrived {
                dock.pack(&params, now);
            }
        }
        while delivery.pickups.front().is_some_and(|at| *at <= now) {
            delivery.pickups.pop_front();
            dock.take(&params, now);
        }
        let before = delivery.busy_until_s.len();
        delivery.busy_until_s.retain(|until| *until > now);
        dock.delivered += (before - delivery.busy_until_s.len()) as u32;
        while (delivery.busy_until_s.len() as u32) < params.fleet
            && dock.ready() > delivery.pickups.len() as u32
        {
            delivery.pickups.push_back(now + f64::from(params.pickup_s));
            delivery
                .busy_until_s
                .push(now + f64::from(params.round_trip_s));
        }
        if !has_cell {
            let blocked = !dock.has_room(&params);
            if exit.blocked != blocked {
                exit.blocked = blocked;
            }
        }
    }
}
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
