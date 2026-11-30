# Chapter 10 · Spatial Queries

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
impl FlowLayer {
    /// What a sensor that sees only parts lets through.
    pub fn sees_parts() -> SpatialQueryFilter {
        SpatialQueryFilter::from_mask(FlowLayer::Part)
    }
}
```

## A beam is not a box

The sensors of this chapter are in `twin2-physics/src/sensing.rs`, and like Chapter 8's
belts and barriers they know nothing about the twin. The simplest is a light barrier
modeled as what it is, a beam from the sender to the receiver:

```rust
/// A light barrier as its beam: a ray from the sender to the receiver,
/// interrupted while it hits something it may see. The ray is a
/// `RayCaster`, which Avian casts after every step; the barrier reads its
/// hits. Spawn it without a transform: the caster's origin is then in world
/// coordinates.
#[derive(Component, Debug, Clone, Copy, PartialEq)]
pub struct RayBarrier {
    pub interrupted: bool,
    /// When `interrupted` last changed, on the physics clock: the end of the
    /// step whose positions the ray saw.
    pub changed_at_s: f64,
    /// Rising edges: gaps between parts, as with Chapter 8's barriers.
    pub edges: u32,
}

impl Default for RayBarrier {
    fn default() -> Self {
        Self {
            interrupted: false,
            changed_at_s: f64::NEG_INFINITY,
            edges: 0,
        }
    }
}

/// A beam barrier from `sender` to `receiver` that sees what `sees` lets
/// through.
pub fn ray_barrier(
    sender: Vec3,
    receiver: Vec3,
    sees: SpatialQueryFilter,
) -> impl Bundle {
    let beam = receiver - sender;
    let direction = Dir3::new(beam).expect("the sender and the receiver differ");
    (
        RayBarrier::default(),
        // The first hit is all a barrier needs.
        RayCaster::new(sender, direction)
            .with_max_distance(beam.length())
            .with_max_hits(1)
            .with_query_filter(sees),
    )
}
```

The beam is a `RayCaster` with a maximum distance of the beam's length, so anything
beyond the receiver does not count, and one hit at most, which is all a barrier needs.
The barrier entity has no transform, so the caster's origin and direction are in world
coordinates; on an entity with a `Position` and `Rotation`, or a parent that has them,
they would be local, and the beam would move with its machine. After Avian has cast the
rays, the barrier reads them:

```rust
/// A beam barrier's level, from its caster's hits.
fn read_ray_barriers(
    physics: Res<Time<Physics>>,
    mut barriers: Query<(&mut RayBarrier, &RayHits)>,
) {
    let now = physics.elapsed_secs_f64();
    for (mut barrier, hits) in &mut barriers {
        let interrupted = !hits.is_empty();
        if interrupted != barrier.interrupted {
            barrier.interrupted = interrupted;
            barrier.changed_at_s = now;
            if interrupted {
                barrier.edges += 1;
            }
        }
    }
}
```

It runs in `SensingSystems`, a set that `SensingPlugin` places after
`PhysicsSystems::Writeback` and after Avian's `SpatialQuerySystems`:

```rust
/// Reads the sensors of this module after every physics step. Requires
/// `PhysicsPlugins`, whose `SpatialQueryPlugin` casts the `RayCaster`s.
pub struct SensingPlugin;

impl Plugin for SensingPlugin {
    fn build(&self, app: &mut App) {
        app.configure_sets(
            FixedPostUpdate,
            SensingSystems
                .after(PhysicsSystems::Writeback)
                .after(SpatialQuerySystems),
        )
        .add_systems(
            FixedPostUpdate,
            (
                read_ray_barriers,
                read_distance_sensors,
                read_curtains,
                sweep_scanners,
            )
                .in_set(SensingSystems),
        );
    }
}
```

### One part, two barriers

The chapter's first program, `ch10_ray_lab`, runs six small experiments without a
window. The first puts both kinds of barrier at the same place, a beam at `x = 0.8 m`
through the middle of a sensor box 1 cm thick, and lets one housing ride through them at
0.3 m/s:

```rust
const BEAM_X: f32 = 0.8;

fn beam_race() {
    let mut app = stepped(headless_app());
    app.init_resource::<Rows>()
        .init_resource::<Stamps>()
        .add_systems(FixedPostUpdate, record_beams.after(SensingSystems));
    let world = app.world_mut();
    let mut commands = world.commands();
    straight_belt(&mut commands, "belt", (-0.2, 2.2), 0.0, 0.14, 0.3);
    let y = mid_height();
    commands.spawn((
        part(
            HOUSING,
            "part".into(),
            Vec3::new(0.2, y, 0.0),
            Quat::IDENTITY,
        ),
        Tracked,
    ));
    // Chapter 8's barrier, a box 1 cm thick, and a beam through its middle.
    commands.spawn(barrier(
        Vec3::new(0.01, 0.01, 0.12),
        Vec3::new(BEAM_X, y, 0.0),
        Quat::IDENTITY,
    ));
    commands.spawn(ray_barrier(
        Vec3::new(BEAM_X, y, -0.10),
        Vec3::new(BEAM_X, y, 0.10),
        FlowLayer::sees_parts(),
    ));
    world.flush();
    for _ in 0..240 {
        app.update();
    }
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
fn what_a_ray_sees() {
    let mut app = stepped(headless_app());
    let world = app.world_mut();
    let mut commands = world.commands();
    // A belt at rest, and things in a row on it.
    straight_belt(&mut commands, "belt", (-0.2, 2.2), 0.0, 0.14, 0.0);
    let y = mid_height();
    let at = |x: f32| Vec3::new(x, y, 0.0);
    commands.spawn((
        Name::new("barrier (a sensor)"),
        barrier(Vec3::new(0.01, 0.01, 0.12), at(0.3), Quat::IDENTITY),
    ));
    let mut place = |name: &str, x: f32| {
        commands
            .spawn(part(HOUSING, name.into(), at(x), Quat::IDENTITY))
            .id()
    };
    let disabled = place("part, body disabled", 0.6);
    let no_collider = place("part, collider disabled", 0.9);
    place("part", 1.2);
    let held = place("part, held", 1.5);
    commands.entity(disabled).insert(RigidBodyDisabled);
    commands.entity(no_collider).insert(ColliderDisabled);
    commands.entity(held).insert(FlowLayer::held());
    commands.spawn(fixture(
        "stop",
        Vec3::new(0.02, 0.10, 0.14),
        at(2.21),
        Quat::IDENTITY,
        0.15,
        Look::Steel,
    ));
    world.flush();
    app.update();

    let filters = [
        ("all layers", SpatialQueryFilter::default()),
        ("parts only", FlowLayer::sees_parts()),
    ];
    for (label, filter) in filters {
        let hits = app
            .world_mut()
            .run_system_cached_with(cast_along_belt, filter)
            .unwrap();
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
/// The parts of the chapter's line, as boxes: length along the belt, height
/// and width, in meters.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PartKind {
    /// The pump housing of Chapters 7 to 9.
    Housing,
    /// The housing's cover: flat.
    Cover,
    /// The assembled pump body: tall.
    PumpBody,
    /// A housing of the next size up, wider than the funnel it must pass.
    Oversized,
}

impl PartKind {
    pub fn size(self) -> Vec3 {
        match self {
            PartKind::Housing => Vec3::new(0.12, 0.08, 0.10),
            PartKind::Cover => Vec3::new(0.14, 0.03, 0.10),
            PartKind::PumpBody => Vec3::new(0.10, 0.14, 0.09),
            PartKind::Oversized => Vec3::new(0.14, 0.09, 0.15),
        }
    }

    pub fn mass(self) -> f32 {
        match self {
            PartKind::Housing => 1.2,
            PartKind::Cover => 0.4,
            PartKind::PumpBody => 2.0,
            PartKind::Oversized => 1.8,
        }
    }
}
```

### A light curtain

A measuring light curtain is two posts with a row of senders on one and receivers on the
other, each pair a beam. Which beams a part blocks tells its height, and how long they
stay blocked, at a known belt speed, its length. Real curtains have beams 5 to 30 mm
apart and report the highest blocked beam, or the pattern of all of them, every few
milliseconds. In `sensing.rs` a curtain is one component:

```rust
/// A measuring light curtain: `beams` parallel beams, `pitch_m` apart along
/// `stack`, each from a sender on one post to its receiver `length_m` away
/// along `across`. Which beams are blocked tells the height and the profile
/// of what passes. At most 64 beams, one bit each, the lowest first.
#[derive(Component, Debug, Clone, PartialEq)]
pub struct LightCurtain {
    /// The sender of the lowest beam, in world coordinates.
    pub first_sender: Vec3,
    pub across: Dir3,
    pub stack: Dir3,
    pub beams: u32,
    pub pitch_m: f32,
    pub length_m: f32,
    pub sees: SpatialQueryFilter,
    /// One bit per beam: set while the beam is blocked.
    pub blocked: u64,
    pub changed_at_s: f64,
}

impl LightCurtain {
    pub fn new(
        first_sender: Vec3,
        across: Dir3,
        stack: Dir3,
        beams: u32,
        pitch_m: f32,
        length_m: f32,
        sees: SpatialQueryFilter,
    ) -> Self {
        assert!((1..=64).contains(&beams), "a curtain has 1 to 64 beams");
        Self {
            first_sender,
            across,
            stack,
            beams,
            pitch_m,
            length_m,
            sees,
            blocked: 0,
            changed_at_s: f64::NEG_INFINITY,
        }
    }

    /// The sender of `beam`, counted from 0 at the lowest.
    pub fn sender(&self, beam: u32) -> Vec3 {
        self.first_sender + self.stack * self.pitch_m * beam as f32
    }

    pub fn is_blocked(&self, beam: u32) -> bool {
        self.blocked & (1 << beam) != 0
    }

    /// The highest blocked beam, if any.
    pub fn highest(&self) -> Option<u32> {
        (self.blocked != 0).then(|| 63 - self.blocked.leading_zeros())
    }
}
```

A curtain casts its beams on demand, all of them after every step, and keeps a bit per
beam:

```rust
/// Every beam of every curtain, on demand: one ray each.
fn read_curtains(
    physics: Res<Time<Physics>>,
    spatial: SpatialQuery,
    mut curtains: Query<&mut LightCurtain>,
) {
    let now = physics.elapsed_secs_f64();
    for mut curtain in &mut curtains {
        let mut blocked = 0u64;
        for beam in 0..curtain.beams {
            let hit = spatial.cast_ray(
                curtain.sender(beam),
                curtain.across,
                curtain.length_m,
                true,
                &curtain.sees,
            );
            if hit.is_some() {
                blocked |= 1 << beam;
            }
        }
        if blocked != curtain.blocked {
            curtain.blocked = blocked;
            curtain.changed_at_s = now;
        }
    }
}
```

### A laser distance sensor

A laser distance sensor looks along its beam and reports the distance to the first thing
it meets. Mounted above a belt, looking down, it measures the height of whatever passes
under it; mounted at a belt's entry, looking along it, the free length in front of the
entry (the twin's lasers, later in this chapter). Its reading has a case that a barrier
does not: nothing in range. A real sensor reports that as such, not as zero, and so
does this one:

```rust
/// A laser distance sensor: the distance along its beam to the first thing
/// it may see. `None` is a reading of its own, "no target in range", which a
/// real sensor reports as such, not as zero.
#[derive(Component, Debug, Clone, Copy, PartialEq)]
pub struct DistanceSensor {
    pub range_m: f32,
    pub distance_m: Option<f32>,
    /// What the beam hit.
    pub target: Option<Entity>,
    /// The physics time of the positions it measured.
    pub at_s: f64,
}

/// A distance sensor at `origin`, looking along `direction`.
pub fn distance_sensor(
    origin: Vec3,
    direction: Dir3,
    range_m: f32,
    sees: SpatialQueryFilter,
) -> impl Bundle {
    (
        DistanceSensor {
            range_m,
            distance_m: None,
            target: None,
            at_s: f64::NEG_INFINITY,
        },
        RayCaster::new(origin, direction)
            .with_max_distance(range_m)
            .with_max_hits(1)
            .with_query_filter(sees),
    )
}
```

### A profile scanner

A scanner sweeps a laser beam over a fan with a rotating mirror and measures a distance
at each angle. Lying in a horizontal plane on a vehicle, it is the 2D lidar of Chapter
12; standing in a vertical plane across a belt, it measures the cross-section of every
part that passes, which is what profile sensors on inspection lines do. The component
takes the fan's axis, its zero direction and its angles:

```rust
/// A scanning laser, or 2D lidar: a fan of `rays` beams across `up`, from
/// `start_rad` to `end_rad` counterclockwise about `up` from `zero`. A
/// rotating mirror sweeps the fan, so a real scanner measures a sector at a
/// time: `per_step` beams in each physics step (`rays` for a whole fan).
/// `origin`, `zero` and `up` are local to the entity's `Position` and
/// `Rotation` if it has them, as a `RayCaster`'s are, so a scanner on a
/// vehicle (Chapter 12) moves with it.
#[derive(Component, Debug, Clone, PartialEq)]
pub struct Scanner {
    pub origin: Vec3,
    pub zero: Dir3,
    pub up: Dir3,
    pub start_rad: f32,
    pub end_rad: f32,
    pub rays: u32,
    pub range_m: f32,
    pub per_step: u32,
    pub sees: SpatialQueryFilter,
    /// The latest range of every beam; `None`: nothing in range.
    pub ranges: Vec<Option<f32>>,
    /// The next beam to cast, and how many sweeps are complete.
    pub next: u32,
    pub sweeps: u32,
}

impl Scanner {
    pub fn new(
        origin: Vec3,
        zero: Dir3,
        up: Dir3,
        (start_rad, end_rad): (f32, f32),
        rays: u32,
        range_m: f32,
        sees: SpatialQueryFilter,
    ) -> Self {
        assert!(rays >= 2, "a fan has at least two beams");
        Self {
            origin,
            zero,
            up,
            start_rad,
            end_rad,
            rays,
            range_m,
            per_step: rays,
            sees,
            ranges: vec![None; rays as usize],
            next: 0,
            sweeps: 0,
        }
    }

    /// The angle of `beam` about `up`, from `zero`.
    pub fn angle(&self, beam: u32) -> f32 {
        let share = beam as f32 / (self.rays - 1) as f32;
        self.start_rad + (self.end_rad - self.start_rad) * share
    }

    /// The local direction of `beam`.
    pub fn direction(&self, beam: u32) -> Vec3 {
        Quat::from_axis_angle(*self.up, self.angle(beam)) * *self.zero
    }
}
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
/// The next sector of every scanner, from where its body is now.
fn sweep_scanners(
    spatial: SpatialQuery,
    mut scanners: Query<(&mut Scanner, Option<&Position>, Option<&Rotation>)>,
) {
    for (mut scanner, position, rotation) in &mut scanners {
        let rotation = rotation.map_or(Quat::IDENTITY, |r| r.0);
        let origin = position.map_or(Vec3::ZERO, |p| p.0) + rotation * scanner.origin;
        for _ in 0..scanner.per_step.min(scanner.rays) {
            let beam = scanner.next;
            let direction = Dir3::new(rotation * scanner.direction(beam))
                .expect("a rotated unit vector");
            let hit = spatial.cast_ray(
                origin,
                direction,
                scanner.range_m,
                true,
                &scanner.sees,
            );
            scanner.ranges[beam as usize] = hit.map(|hit| hit.distance);
            scanner.next = (beam + 1) % scanner.rays;
            if scanner.next == 0 {
                scanner.sweeps += 1;
            }
        }
    }
}
```

The scanner computes each beam's direction from the entity's `Position` and `Rotation`
if it has them, like a `RayCaster`, so a scanner on a vehicle needs nothing else.

### The gate

The gauge builds its gate from the three: the curtain with 18 beams 10 mm apart, the
laser 40 cm above the belt, and the profiler 35 cm above it, with 41 beams over 60
degrees across the belt:

```rust
/// A measuring curtain of 18 beams, 10 mm apart, the lowest 5 mm above the
/// belt; its posts stand 13 cm to either side of the belt's middle.
pub const BEAMS: u32 = 18;
pub const PITCH_M: f32 = 0.010;
const FIRST_BEAM_M: f32 = 0.005;
const POST_Z: f32 = 0.13;
/// The laser looks straight down from 40 cm above the belt.
pub const LASER_MOUNT_M: f32 = 0.40;
/// The profile scanner, 35 cm above the belt: 41 beams over 60 degrees
/// across the belt, a whole profile in every step.
pub const PROFILER_MOUNT_M: f32 = 0.35;
const PROFILER_HALF_ANGLE: f32 = 0.52;
const PROFILER_BEAMS: u32 = 41;
/// The part of the profile that is the belt between its guides: the region
/// of interest. The guides are in the profile too.
const PROFILE_ROI_Z: f32 = 0.075;
```

```rust
// Parts and the belt with its guides: what a laser or a scanner would
// see. The curtain's beams run between the guides' tops and see parts
// only.
let solid = SpatialQueryFilter::from_mask([FlowLayer::Part, FlowLayer::Fixture]);
commands.spawn((
    Name::new("curtain"),
    GateSensor::Curtain,
    LightCurtain::new(
        Vec3::new(GATE_X, BELT_TOP + FIRST_BEAM_M, -POST_Z),
        Dir3::Z,
        Dir3::Y,
        BEAMS,
        PITCH_M,
        2.0 * POST_Z,
        FlowLayer::sees_parts(),
    ),
));
commands.spawn((
    Name::new("laser"),
    GateSensor::Laser,
    distance_sensor(
        Vec3::new(GATE_X, BELT_TOP + LASER_MOUNT_M, 0.0),
        Dir3::NEG_Y,
        0.6,
        solid.clone(),
    ),
));
commands.spawn((
    Name::new("profiler"),
    GateSensor::Profiler,
    Scanner::new(
        Vec3::new(GATE_X, BELT_TOP + PROFILER_MOUNT_M, 0.0),
        Dir3::NEG_Y,
        Dir3::X,
        (-PROFILER_HALF_ANGLE, PROFILER_HALF_ANGLE),
        PROFILER_BEAMS,
        0.6,
        solid,
    ),
));
```

The filters differ on purpose. The curtain's beams run between the guides and see parts
only. The laser and the profiler look down onto the belt, and a real one would see the
belt and the guides too: their filter has both layers, and the laser reads 400 mm when
no part is under it.

As in Chapter 6, the plant does not produce readings. It writes what perfect sensors
would report, the curtain's highest blocked beam, the laser's distance and the width of
the profile:

```rust
/// What perfect sensors would report, from the sensors' last reading after
/// the step: the curtain's highest blocked beam, the laser's distance, and
/// the width of the profile above the belt, inside the region of interest.
fn measure_gate(
    signals: Res<GaugeSignals>,
    curtain: Single<&LightCurtain>,
    laser: Single<&DistanceSensor>,
    profiler: Single<&Scanner>,
    mut truths: Query<&mut TrueValue>,
) -> Result {
    let beam = curtain.highest().map_or(0, |beam| beam + 1);
    truths.get_mut(signals.curtain)?.0 = Value::Number(f64::from(beam));
    if let Some(distance) = laser.distance_m {
        truths.get_mut(signals.distance)?.0 =
            Value::Number(f64::from(distance) * 1000.0);
    }
    truths.get_mut(signals.width)?.0 = Value::Number(profile_width(&profiler) * 1000.0);
    Ok(())
}

/// The profile's points that stand more than 5 mm above the belt, between
/// the guides: how far apart the outermost ones are.
fn profile_width(profiler: &Scanner) -> f64 {
    let mut across = Vec::new();
    for beam in 0..profiler.rays {
        let Some(range) = profiler.ranges[beam as usize] else {
            continue;
        };
        let point = profiler.origin + profiler.direction(beam) * range;
        if point.y > BELT_TOP + 0.005 && point.z.abs() < PROFILE_ROI_Z {
            across.push(point.z);
        }
    }
    let (min, max) = across
        .iter()
        .fold((f32::MAX, f32::MIN), |(a, b), &z| (a.min(z), b.max(z)));
    if across.is_empty() {
        0.0
    } else {
        f64::from(max - min)
    }
}
```

The width is what a profile sensor computes inside itself: the points of the profile
that stand above the belt, inside a region of interest that leaves out the guides,
which are in the profile too. The signal layer then adds what real sensors add:

```rust
fn spawn_signals(
    commands: &mut Commands,
    gate: Entity,
    source: Entity,
) -> GaugeSignals {
    let mut spawn = |name: &str, unit: &str, period_s, imperfections, initial| {
        let tag = format!("gauge.{name}");
        let signal = Signal {
            tag: tag.clone(),
            kind: SignalKind::Sensor,
            value: ValueKind::Number,
            unit: unit.to_string(),
            address: String::new(),
            scale: 1.0,
            offset: 0.0,
            period_s,
            timeout_s: None,
            deadband: 0.0,
            low: None,
            high: None,
        };
        let entity = spawn_signal(commands, &signal, gate, source);
        let sim = simulated(RUN_SEED, &tag, Value::Number(initial), imperfections);
        commands.entity(entity).insert(sim);
        entity
    };
    let ideal = Imperfections::IDEAL;
    // A laser triangulation sensor: 0.1 mm steps, 0.3 mm of noise, a value
    // in every step. The curtain reports its highest beam when it changes;
    // the profiler computes the width itself, to the millimeter.
    let laser = Imperfections {
        noise_sd: 0.3,
        resolution: 0.1,
        ..ideal
    };
    let profiler = Imperfections {
        resolution: 1.0,
        ..ideal
    };
    let step = Some(1.0 / 64.0);
    GaugeSignals {
        curtain: spawn("curtain", "beam", None, ideal, 0.0),
        distance: spawn("distance", "mm", step, laser, 400.0),
        width: spawn("width", "mm", step, profiler, 0.0),
    }
}
```

### Naming the parts

The gauge's program reads readings only. A part starts when the curtain is blocked and
ends when it clears; in between, it keeps the highest beam, the laser's shortest
distance and the widest profile, and the device times of the curtain's two changes give
the length:

```rust
/// The gauge's program: from readings only. A part starts when the curtain
/// is blocked and ends when it clears; in between, the highest beam, the
/// laser's shortest distance and the widest profile are kept. The device
/// times of the curtain's two changes give the part's length.
fn gauge_program(
    signals: Res<GaugeSignals>,
    readings: Query<&Reading>,
    mut gauge: ResMut<Gauge>,
    under_gate: Query<(&Position, &Truth)>,
) -> Result {
    let curtain = readings.get(signals.curtain)?;
    let distance = readings.get(signals.distance)?;
    let width = readings.get(signals.width)?;
    let good = |r: &Reading| r.quality.is_good().then(|| r.value.to_f64());
    let beam = good(curtain).unwrap_or(0.0) as u32;
    match (gauge.passing, beam > 0) {
        (None, true) => {
            gauge.passing = Some(Passing {
                since_s: curtain.at_s,
                beam,
                laser_mm: None,
                width_mm: None,
                truth: None,
            })
        }
        (Some(mut passing), true) => {
            passing.beam = passing.beam.max(beam);
            if let Some(d) = good(distance) {
                passing.laser_mm = Some(passing.laser_mm.map_or(d, |m: f64| m.min(d)));
            }
            if let Some(w) = good(width) {
                passing.width_mm = Some(passing.width_mm.map_or(w, |m: f64| m.max(w)));
            }
            // For checking only: the truth about the part at the gate.
            passing.truth = passing.truth.or_else(|| {
                under_gate
                    .iter()
                    .find(|(p, _)| (p.x - GATE_X).abs() < 0.08)
                    .map(|(_, truth)| *truth)
            });
            gauge.passing = Some(passing);
        }
        (Some(passing), false) => {
            gauge.passing = None;
            let length_mm =
                (curtain.at_s - passing.since_s) * f64::from(BELT_SPEED) * 1000.0;
            let laser_mm = passing
                .laser_mm
                .map(|d| f64::from(LASER_MOUNT_M) * 1000.0 - d);
            let verdict = classify(passing.beam, length_mm);
            let truth = passing.truth.unwrap_or(Truth::Upright(PartKind::Housing));
            gauge.count += 1;
            if verdict.agrees_with(truth) {
                gauge.right += 1;
            }
            let serial = gauge.count;
            gauge.measured.push_front(Measurement {
                serial,
                beam: passing.beam,
                length_mm,
                laser_mm,
                width_mm: passing.width_mm,
                verdict,
                truth,
            });
            gauge.measured.truncate(8);
        }
        (None, false) => {}
    }
    Ok(())
}

/// Heights from the curtain: beam `k` (from 1) is `5 + 10 (k - 1)` mm above
/// the belt, so a part of height `h` blocks beams up to the one just below
/// `h`. Lengths separate the two parts of similar height.
fn classify(beam: u32, length_mm: f64) -> Verdict {
    match beam {
        1..=4 if length_mm > 125.0 => Verdict::Cover,
        7..=8 => Verdict::Housing,
        10 if length_mm > 110.0 => Verdict::HousingOnItsSide,
        14 => Verdict::PumpBody,
        _ => Verdict::Unknown,
    }
}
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
#[test]
fn the_gauge_names_every_part_in_two_minutes() {
    let mut app = headless_app();
    app.add_plugins((
        SignalsPlugin::default(),
        SimulationSourcePlugin,
        GaugePlugin,
    ))
    .insert_resource(TimeUpdateStrategy::FixedTimesteps(1));
    app.finish();
    app.cleanup();
    let mut verdicts = std::collections::HashMap::new();
    for _ in 0..(120 * 64) {
        app.update();
        let gauge = app.world().resource::<Gauge>();
        if let Some(last) = gauge.measured.front() {
            verdicts.insert(last.serial, (last.verdict, last.truth));
        }
    }
    let gauge = app.world().resource::<Gauge>();
    assert!(gauge.count >= 40, "only {} parts measured", gauge.count);
    assert_eq!(gauge.right, gauge.count, "{verdicts:?}");
    // Every kind came along, the housing on its side too.
    for kind in [
        Verdict::Cover,
        Verdict::Housing,
        Verdict::HousingOnItsSide,
        Verdict::PumpBody,
    ] {
        assert!(verdicts.values().any(|(v, _)| *v == kind), "no {kind:?}");
    }
}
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
/// Whether a box of `size`, centered at `center` and turned by `rotation`,
/// overlaps nothing `sees` lets through: the question a feeder or a gripper
/// asks before it sets a part down. Exact for the positions the last step
/// left, and for a body spawned since: Avian adds a collider to its tree as
/// soon as it is inserted.
pub fn spot_is_free(
    spatial: &SpatialQuery,
    size: Vec3,
    center: Vec3,
    rotation: Quat,
    sees: &SpatialQueryFilter,
) -> bool {
    let shape = Collider::cuboid(size.x, size.y, size.z);
    spatial
        .shape_intersections(&shape, center, rotation, sees)
        .is_empty()
}
```

The third experiment sets a part down at a belt's entry, under a sensor collider like
the twin's entry barrier, and asks both, in the next system of the same tick:

```rust
/// Runs after `place_once` in the same tick: its commands are applied
/// in between, so the part exists when this system asks.
fn look_at_entry(
    mut s: ResMut<SetDown>,
    spatial: SpatialQuery,
    barrier: Single<&Barrier, With<EntryBarrier>>,
) {
    let free = spot_is_free(
        &spatial,
        HOUSING.size(),
        entry_center(),
        Quat::IDENTITY,
        &FlowLayer::sees_parts(),
    );
    if !free && s.query_saw.is_none() {
        s.query_saw = Some(s.step);
    }
    if barrier.interrupted && s.barrier_saw.is_none() {
        s.barrier_saw = Some(s.step);
    }
}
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
/// Sets the next part down when it is due and a shape query says the
/// entry spot is free: no part placed into another, without waiting for a
/// sensor to catch up (the feeder of Chapter 8 needed a cycle for that).
fn feed(
    mut commands: Commands,
    physics: Res<Time<Physics>>,
    spatial: SpatialQuery,
    mut feeder: ResMut<Feeder>,
) {
    let now = physics.elapsed_secs_f64();
    if !feeder.on || now < feeder.next_s || now - feeder.last_s < FEEDER_CYCLE_S {
        return;
    }
    let roll: f64 = feeder.rng.random();
    let (kind, truth, rotation) = match roll {
        r if r < 0.25 => (
            PartKind::Cover,
            Truth::Upright(PartKind::Cover),
            Quat::IDENTITY,
        ),
        r if r < 0.50 => (
            PartKind::PumpBody,
            Truth::Upright(PartKind::PumpBody),
            Quat::IDENTITY,
        ),
        r if r < 0.90 => (
            PartKind::Housing,
            Truth::Upright(PartKind::Housing),
            Quat::IDENTITY,
        ),
        _ => (
            PartKind::Housing,
            Truth::OnItsSide,
            Quat::from_rotation_x(std::f32::consts::FRAC_PI_2),
        ),
    };
    let extent = rotation * kind.size();
    let center = Vec3::new(ENTRY_X, BELT_TOP + extent.y.abs() / 2.0, 0.0);
    // The spot a part of any kind needs, a centimeter longer.
    let spot = Vec3::new(0.15, 0.06, 0.12);
    let free = spot_is_free(
        &spatial,
        spot,
        Vec3::new(ENTRY_X, BELT_TOP + 0.04, 0.0),
        Quat::IDENTITY,
        &FlowLayer::sees_parts(),
    );
    if !free {
        return;
    }
    feeder.released += 1;
    let name = format!("part {}", feeder.released);
    commands.spawn((part(kind, name, center, rotation), truth));
    feeder.last_s = now;
    let wait = Exp::new(1.0 / MEAN_RELEASE_S)
        .unwrap()
        .sample(&mut feeder.rng);
    feeder.next_s = now + wait;
}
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
/// A box-shaped body where it stands: its size, the center of its box and
/// its rotation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BoxPose {
    pub size: Vec3,
    pub center: Vec3,
    pub rotation: Quat,
}

/// What a box-shaped body would meet first if it moved `gap_m` along
/// `direction`: a cast of its own shape. A body at rest touches what it
/// rests on and what it leans against, and a cast that starts touching hits
/// at once; so the cast uses a copy `slim_m` smaller in every dimension,
/// which clears the belt below and the guides beside, and travels the
/// extra half of `slim_m` ahead. The hit's `distance` is the gap in front
/// of the body itself.
pub fn ahead(
    spatial: &SpatialQuery,
    body: BoxPose,
    direction: Dir3,
    gap_m: f32,
    slim_m: f32,
    sees: &SpatialQueryFilter,
) -> Option<ShapeHitData> {
    let slim = (body.size - Vec3::splat(slim_m)).max(Vec3::splat(0.001));
    let shape = Collider::cuboid(slim.x, slim.y, slim.z);
    let config = ShapeCastConfig::from_max_distance(gap_m + slim_m / 2.0);
    let mut hit = spatial.cast_shape(
        &shape,
        body.center,
        body.rotation,
        direction,
        &config,
        sees,
    )?;
    hit.distance = (hit.distance - slim_m / 2.0).max(0.0);
    Some(hit)
}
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
/// The control logic's jam detection, from the barrier's reading: blocked
/// for longer than a part takes to pass. The barrier reports changes only,
/// so the time it has been blocked comes from the controller's own clock,
/// as a PLC's timer would.
fn watch_eye(
    mut logic: ResMut<EyeLogic>,
    clock: Res<SignalClock>,
    readings: Query<&Reading>,
    funnel: Single<Entity, With<Funnel>>,
    mut commands: Commands,
) -> Result {
    let eye = readings.get(logic.signal)?;
    let blocked = eye.quality.is_good() && eye.value == Value::Bool(true);
    match (blocked, logic.blocked_since) {
        (true, None) => logic.blocked_since = Some(eye.at_s),
        (false, Some(_)) => {
            logic.blocked_since = None;
            logic.raised = false;
        }
        _ => {}
    }
    if let Some(since) = logic.blocked_since
        && !logic.raised
        && clock.now_s - since > EYE_JAM_S
    {
        logic.raised = true;
        commands.trigger(JamDetected {
            entity: *funnel,
            at_s: clock.now_s,
            part: None,
            text: format!("funnel eye blocked for more than {EYE_JAM_S:.0} s"),
        });
    }
    Ok(())
}
```

The first version of this function timed the blockage with the reading's own time stamp,
`eye.at_s - since`, and never raised an alarm. A barrier's signal reports changes only:
while it stays blocked, no new sample arrives, and the reading keeps the time of the
change. A PLC's timer runs on the controller's clock, and so must this one:
`SignalClock::now_s`. The alarm itself is an entity event on the funnel, observed by the
alarm list (Volume 1, Chapter 7):

```rust
/// Triggered on the funnel. `part` is `None` when the control logic raised
/// it: a barrier knows that something blocks it, not which part.
#[derive(EntityEvent, Debug, Clone)]
pub struct JamDetected {
    pub entity: Entity,
    pub at_s: f64,
    pub part: Option<Entity>,
    pub text: String,
}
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
/// The model's diagnosis, in every tick. A part at rest on the running belt
/// is asked what lies within a centimeter ahead of it. Another part: it
/// queues behind that one. Anything else, or nothing at all, for a second:
/// it is stuck, and the event says by what.
fn watch_parts(
    mut commands: Commands,
    physics: Res<Time<Physics>>,
    spatial: SpatialQuery,
    parts: Query<
        (
            Entity,
            &PartKind,
            &Position,
            &Rotation,
            &LinearVelocity,
            Option<&AtRest>,
            Option<&Stuck>,
        ),
        Without<Funnel>,
    >,
    is_part: Query<(), With<PartKind>>,
    names: Query<&Name>,
    funnel: Single<Entity, With<Funnel>>,
) {
    let now = physics.elapsed_secs_f64();
    for (entity, kind, position, rotation, velocity, at_rest, stuck) in &parts {
        if velocity.length() > AT_REST_MPS {
            if at_rest.is_some() || stuck.is_some() {
                commands.entity(entity).remove::<(AtRest, Stuck)>();
            }
            continue;
        }
        if stuck.is_some() {
            continue;
        }
        let sees = SpatialQueryFilter::from_excluded_entities([entity]);
        let body = BoxPose {
            size: kind.size(),
            center: position.0,
            rotation: rotation.0,
        };
        let hit = ahead(&spatial, body, Dir3::X, 0.01, 0.004, &sees);
        // `AtRest` counts the time a rest has gone unexplained: behind
        // another part, it starts again with every look.
        let queued = hit.is_some_and(|hit| is_part.contains(hit.entity));
        let since = match (queued, at_rest) {
            (true, _) | (false, None) => {
                commands.entity(entity).insert(AtRest(now));
                continue;
            }
            (false, Some(&AtRest(since))) => since,
        };
        if now - since < WATCH_AFTER_S {
            continue;
        }
        let by = hit.map_or(entity, |hit| hit.entity);
        commands.entity(entity).insert(Stuck { by, since_s: since });
        let what = if by == entity {
            "nothing ahead".to_string()
        } else {
            names.get(by).map_or("?".into(), ToString::to_string)
        };
        let name = names.get(entity).map_or("?".into(), ToString::to_string);
        commands.trigger(JamDetected {
            entity: *funnel,
            at_s: now,
            part: Some(entity),
            text: format!(
                "{name} ({kind:?}) stuck at x = {:.2} m, by {what}",
                position.x
            ),
        });
    }
}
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
#[test]
fn the_oversized_part_jams_and_both_detections_notice() {
    let mut app = headless_app();
    app.add_plugins((
        SignalsPlugin::default(),
        SimulationSourcePlugin,
        JamCellPlugin,
    ))
    .insert_resource(TimeUpdateStrategy::FixedTimesteps(1));
    app.finish();
    app.cleanup();
    for _ in 0..(60 * 64) {
        app.update();
    }
    let alarms: Vec<String> = app
        .world()
        .resource::<Alarms>()
        .0
        .iter()
        .map(|(_, text)| text.clone())
        .collect();
    assert!(
        alarms.iter().any(|a| a.contains("funnel eye blocked")),
        "{alarms:?}"
    );
    assert!(
        alarms
            .iter()
            .any(|a| a.contains("Oversized") && a.contains("funnel plate")),
        "{alarms:?}"
    );
    // Only oversized parts are stuck; the housings behind them queue.
    let world = app.world_mut();
    let mut stuck = world.query::<(&PartKind, &Stuck)>();
    let kinds: Vec<_> = stuck.iter(world).map(|(kind, _)| *kind).collect();
    assert!(!kinds.is_empty());
    assert!(kinds.iter().all(|k| *k == PartKind::Oversized), "{kinds:?}");
}
```

## Neighbor search without a hand-built hash

Volume 1, Chapter 12 found every point's neighbors within a radius with a sorted grid,
and the layout of that index mattered as much as having one. Avian keeps an index of its
colliders anyway; if the points of a simulation are bodies already, the trees are free.
`ch10_neighbors` repeats Volume 1's benchmark with Avian's queries next to its two grid
versions. The points are Volume 1's, from the same generator and seed, each now also a
collider, a sphere a micrometer across that interacts with nothing:

```rust
/// An app with `n` points of Volume 1's benchmark, each also a collider:
/// a sphere a micrometer across, in the default layer, that interacts with
/// nothing. A dynamic body, so that it moves when given a velocity.
fn app_with_points(n: usize) -> App {
    let density = MEAN_NEIGHBORS / (std::f32::consts::PI * RADIUS * RADIUS);
    let side = (n as f32 / density).sqrt();
    let mut rng = ChaCha8Rng::seed_from_u64(7);
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        TransformPlugin,
        AssetPlugin::default(),
        bevy::mesh::MeshPlugin,
        bevy::scene::ScenePlugin,
        PhysicsPlugins::default(),
    ))
    .insert_resource(Gravity::ZERO)
    .insert_resource(Side(side))
    .insert_resource(TimeUpdateStrategy::FixedTimesteps(1));
    let points: Vec<_> = (0..n)
        .map(|_| Vec2::new(rng.random_range(0.0..side), rng.random_range(0.0..side)))
        .collect();
    app.world_mut().spawn_batch(points.into_iter().map(|p| {
        (
            Point(p),
            Neighbors::default(),
            RigidBody::Dynamic,
            Collider::sphere(0.5e-6),
            CollisionLayers::new(LayerMask::DEFAULT, LayerMask::NONE),
            Mass(1.0),
            Transform::from_xyz(p.x, 0.0, p.y),
        )
    }));
    app.finish();
    app.cleanup();
    // A few steps, so that Avian builds and optimizes its trees.
    for _ in 0..4 {
        app.update();
    }
    app
}
```

Avian can answer in two ways. `shape_intersections_callback` with a sphere of the search
radius finds the colliders that meet it, with an exact test of each candidate's shape.
`aabb_intersections_with_aabb_callback` uses the trees as a broad phase only: every
collider whose box meets the search square. Both need the exact distance check, because
a collider a micrometer across that meets a sphere of radius 1 can lie up to a
micrometer outside it:

```rust
/// Every point's neighbors from Avian's trees: the colliders that meet a
/// sphere of the search radius around the point, checked for the exact
/// distance between the points.
fn search_shapes(
    spatial: SpatialQuery,
    mut points: Query<(Entity, &Point, &mut Neighbors)>,
    others: Query<&Point>,
) {
    let sphere = Collider::sphere(RADIUS);
    let filter = SpatialQueryFilter::default();
    for (entity, point, mut neighbors) in &mut points {
        let center = Vec3::new(point.0.x, 0.0, point.0.y);
        let mut count = 0;
        spatial.shape_intersections_callback(
            &sphere,
            center,
            Quat::IDENTITY,
            &filter,
            |other| {
                let p = others.get(other).expect("every collider is a point");
                if other != entity && point.0.distance_squared(p.0) <= RADIUS * RADIUS {
                    count += 1;
                }
                true
            },
        );
        neighbors.0 = count;
    }
}

/// The same with the trees as a broad phase only: every collider whose
/// bounding box meets the search square, checked for the exact distance.
fn search_boxes(
    spatial: SpatialQuery,
    mut points: Query<(Entity, &Point, &mut Neighbors)>,
    others: Query<&Point>,
) {
    for (entity, point, mut neighbors) in &mut points {
        neighbors.0 = count_in_box(&spatial, &others, entity, point.0);
    }
}

/// The box search, from all cores: queries only read the trees.
fn search_boxes_parallel(
    spatial: SpatialQuery,
    mut points: Query<(Entity, &Point, &mut Neighbors)>,
    others: Query<&Point>,
) {
    points
        .par_iter_mut()
        .for_each(|(entity, point, mut neighbors)| {
            neighbors.0 = count_in_box(&spatial, &others, entity, point.0);
        });
}

fn count_in_box(
    spatial: &SpatialQuery,
    others: &Query<&Point>,
    entity: Entity,
    p: Vec2,
) -> u32 {
    let center = Vec3::new(p.x, 0.0, p.y);
    let half = Vec3::new(RADIUS, 1.0, RADIUS);
    let square = ColliderAabb::new(center, half);
    let mut count = 0;
    spatial.aabb_intersections_with_aabb_callback(square, |other| {
        let q = others.get(other).expect("every collider is a point");
        if other != entity && p.distance_squared(q.0) <= RADIUS * RADIUS {
            count += 1;
        }
        true
    });
    count
}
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
fn main() {
    App::new()
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: "A jam in a funnel".into(),
                resolution: (1280, 720).into(),
                ..default()
            }),
            ..default()
        }))
        .add_plugins((
            PhysicsPlugins::default()
                .with_length_unit(LENGTH_UNIT)
                .with_collision_hooks::<BeltHooks>(),
            FlowPlugin,
            SensingPlugin,
            // Picking against colliders, not triangles. It is not part of
            // `PhysicsPlugins`; `DefaultPlugins` bring `bevy_picking`.
            PhysicsPickingPlugin,
            PhysicsDebugPlugin,
            SignalsPlugin::default(),
            SimulationSourcePlugin,
            JamCellPlugin,
        ))
```

Every collider is pickable unless its entity has `Pickable::IGNORE`; a camera with a
`PhysicsPickingFilter` limits its rays to some layers, and
`PhysicsPickingSettings::require_markers` makes picking opt-in, for cameras and entities
with `PhysicsPickable`. In 3D the backend reports only the closest hit. Sensors are
colliders too, and a pointer over a barrier's box picks the barrier: give it
`Pickable::IGNORE`, as the twin's view does for its fixtures. The click itself is an
ordinary pointer event:

```rust
/// A click on a part's collider, reported by the collider picking backend
/// like any other pointer event.
fn select_on_click(click: On<PointerClick>, mut selected: ResMut<Selected>) {
    if click.button == PointerButton::Primary {
        selected.0 = Some(click.entity);
    }
}
```

The jam window's panel then shows the selected part, its speed, how long it has rested,
what holds it, and what it touches, from `Collisions`, the system parameter over Avian's
contact graph. The light barrier, the alarms and the feeder come bundled in a system
parameter of the file's own, `JamState`:

```rust
fn show_panel(
    mut text: Single<&mut Text, With<Panel>>,
    physics: Res<Time<Physics>>,
    selected: Res<Selected>,
    parts: Query<(
        &Name,
        &PartKind,
        &LinearVelocity,
        Option<&AtRest>,
        Option<&Stuck>,
    )>,
    collisions: Collisions,
    names: Query<&Name>,
    jam: JamState,
) {
    let JamState {
        eye,
        readings,
        alarms,
        feeder,
    } = jam;
    let now = physics.elapsed_secs_f64();
    let mut panel = String::new();
    if let Ok(reading) = readings.get(eye.signal) {
        panel += &format!(
            "funnel.eye at x = {EYE_X:.2} m: {} since {:.2} s ({})\n",
            reading.value, reading.at_s, reading.quality
        );
    }
    panel += "\nalarms, newest first:\n";
    for (at_s, alarm) in &alarms.0 {
        panel += &format!("  {at_s:>6.2} s  {alarm}\n");
    }
    panel += "\nselected part:\n";
    match selected.0.and_then(|e| parts.get(e).ok().map(|p| (e, p))) {
        Some((entity, (name, kind, velocity, at_rest, stuck))) => {
            panel += &format!("  {name} ({kind:?}), {:.3} m/s\n", velocity.length());
            if let Some(AtRest(since)) = at_rest {
                panel += &format!("  at rest for {:.1} s\n", now - since);
            }
            if let Some(stuck) = stuck {
                let by = names
                    .get(stuck.by)
                    .map_or("nothing".into(), ToString::to_string);
                panel += &format!("  stuck, held by {by}\n");
            }
            // Avian's contact graph: every collider this part touches now.
            let mut touching: Vec<String> = collisions
                .entities_colliding_with(entity)
                .map(|other| names.get(other).map_or("?".into(), ToString::to_string))
                .collect();
            touching.sort();
            touching.dedup();
            panel += &format!("  touches: {}\n", touching.join(", "));
        }
        None => panel += "  none: click a part\n",
    }
    panel += &format!(
        "\nparts released {}\nkeys: click select, C clear the jam, Space feeder ({}), D colliders",
        feeder.released,
        if feeder.on { "on" } else { "off" }
    );
    text.0 = panel;
}
```

### Triangles or colliders

What does a collider save? The sixth experiment times one pointer's ray against a part
as a CAD export would give it, a ball of 81,920 triangles, both ways:

```rust
fn pointer_ray() {
    let mut app = stepped(headless_app());
    // A detailed part, as a CAD export would give it: a ball 20 cm across
    // made of 81,920 triangles, with a sphere as its collider.
    let mesh = Sphere::new(0.1).mesh().ico(63).unwrap();
    let triangles = mesh.indices().unwrap().len() / 3;
    let aabb = mesh.get_aabb().unwrap();
    let world = app.world_mut();
    let handle = world.resource_mut::<Assets<Mesh>>().add(mesh);
    world.spawn((
        Detailed,
        Mesh3d(handle),
        aabb,
        // Mesh ray casts look at visibility, which a window would compute.
        Visibility::default(),
        RigidBody::Static,
        Collider::sphere(0.1),
        Transform::default(),
    ));
    app.update();
    let (mesh_us, collider_us) = app
        .world_mut()
        .run_system_cached(time_pointer_rays)
        .unwrap();
    println!("-- a pointer's ray against a part of {triangles} triangles");
    println!("  its triangles (MeshRayCast): {mesh_us:>8.2} us");
    println!("  its collider (SpatialQuery): {collider_us:>8.2} us");
}

/// The median of 101 rays from a camera 1 m away, each way.
fn time_pointer_rays(
    mut meshes: MeshRayCast,
    spatial: SpatialQuery,
    detailed: Query<(), With<Detailed>>,
) -> (f64, f64) {
    let ray = Ray3d::new(Vec3::new(-1.0, 0.03, 0.02), Dir3::X);
    // Headless: no camera decides what is visible, so cast against all.
    let filter = |entity| detailed.contains(entity);
    let settings = MeshRayCastSettings::default()
        .with_filter(&filter)
        .with_visibility(RayCastVisibility::Any);
    let median = |mut cast: Box<dyn FnMut() -> bool + '_>| {
        let mut samples: Vec<f64> = (0..101)
            .map(|_| {
                let start = Instant::now();
                assert!(cast(), "the ray hits the part");
                start.elapsed().as_secs_f64() * 1e6
            })
            .collect();
        samples.sort_by(f64::total_cmp);
        samples[50]
    };
    let filter = SpatialQueryFilter::default();
    let on_mesh = median(Box::new(|| !meshes.cast_ray(ray, &settings).is_empty()));
    let on_collider = median(Box::new(|| {
        spatial
            .cast_ray(ray.origin, ray.direction, 10.0, true, &filter)
            .is_some()
    }));
    (on_mesh, on_collider)
}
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
/// Relationship on a station's body: the station it stands for.
#[derive(Component, Debug)]
#[relationship(relationship_target = StationBody)]
pub struct BodyOf(pub Entity);

/// On a station: its body, which goes with it.
#[derive(Component, Debug)]
#[relationship_target(relationship = BodyOf, linked_spawn)]
pub struct StationBody(Entity);

impl StationBody {
    pub fn body(&self) -> Entity {
        self.0
    }
}

/// A station's footprint as a static body that queries see and nothing
/// collides with: a member of `FlowLayer::Station` that filters no layer.
fn station_body(station: Entity, placement: &Placement) -> impl Bundle {
    let size = placement.size;
    (
        Name::new("station body"),
        BodyOf(station),
        RigidBody::Static,
        Collider::cuboid(size.x, size.y, size.z),
        CollisionLayers::new(FlowLayer::Station, LayerMask::NONE),
        Transform::from_translation(placement.floor + Vec3::Y * size.y / 2.0),
    )
}
```

It belongs to the new layer `FlowLayer::Station` and filters none, so it never touches
anything: the physics of the belts is exactly what it was. But queries with that layer
in their mask see it, and so does the pointer. The view of the physical mode adds the
collider picking backend, and lets the stations' bodies select their stations:

```rust
/// In the physical mode, stations are picked by their bodies' colliders
/// (Chapter 10): a click on a body selects its station, and the station's
/// mesh no longer takes part in mesh picking.
fn pick_station_bodies(
    mut commands: Commands,
    bodies: Query<Entity, Added<BodyOf>>,
    stations: Query<Entity, Added<StationBody>>,
) {
    for body in &bodies {
        commands.entity(body).observe(
            |click: On<PointerClick>,
             bodies: Query<&BodyOf>,
             mut selected: ResMut<SelectedStation>| {
                if click.button == PointerButton::Primary
                    && let Ok(body) = bodies.get(click.entity)
                {
                    selected.0 = Some(body.0);
                }
            },
        );
    }
    for station in &stations {
        commands.entity(station).insert(Pickable::IGNORE);
    }
}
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
/// Every belt without a laser gets one, at its start, at the parts'
/// mid-height, looking along it; and the laser's signal, mounted on the
/// conveyor and fed by the twin's simulation. Both go with the conveyor.
fn build_lasers(
    mut commands: Commands,
    config: Res<LineConfig>,
    sources: Res<TwinSources>,
    belts: Query<(Entity, &PhysicalBelt, &ToStation), Without<QueueLaser>>,
    names: Query<&Name>,
) {
    for (conveyor, belt, to) in &belts {
        let path = belt.path;
        let origin = path.start + Vec3::Y * PART_SIZE.y / 2.0;
        let direction = Dir3::new(path.direction()).expect("a belt has a direction");
        // Parts, and the belt's fixtures: the stop ends every beam.
        let sees = SpatialQueryFilter::from_mask([FlowLayer::Part, FlowLayer::Fixture]);
        let range = path.length() + 0.05;
        let sensor = commands
            .spawn((
                Name::new("entry laser"),
                FixtureOf(conveyor),
                distance_sensor(origin, direction, range, sees),
            ))
            .id();
        let station = names.get(to.0).map_or("?".into(), |n| station_prefix(n));
        let tag = format!("{station}.infeed_distance");
        let signal = Signal {
            tag: tag.clone(),
            kind: SignalKind::Sensor,
            value: ValueKind::Number,
            unit: "m".into(),
            address: String::new(),
            scale: 1.0,
            offset: 0.0,
            period_s: Some(0.1),
            timeout_s: None,
            deadband: 0.0,
            low: None,
            high: None,
        };
        let signal = spawn_signal(&mut commands, &signal, conveyor, sources.simulation);
        // A time-of-flight laser: millimeter steps, two millimeters of noise.
        let laser = Imperfections {
            noise_sd: 0.002,
            resolution: 0.001,
            ..Imperfections::IDEAL
        };
        let initial = Value::Number(f64::from(path.length()));
        commands
            .entity(signal)
            .insert(simulated(config.seed, &tag, initial, laser));
        commands
            .entity(conveyor)
            .insert(QueueLaser { sensor, signal });
    }
}

/// What a perfect laser would report, from its last reading after the step.
fn measure_lasers(
    lasers: Query<&QueueLaser>,
    sensors: Query<&DistanceSensor>,
    mut truths: Query<&mut TrueValue>,
) {
    for laser in &lasers {
        let (Ok(sensor), Ok(mut truth)) =
            (sensors.get(laser.sensor), truths.get_mut(laser.signal))
        else {
            continue;
        };
        if let Some(distance) = sensor.distance_m {
            truth.0 = Value::Number(f64::from(distance));
        }
    }
}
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
/// The jam watch, four times a second. On a running belt, every part that
/// has not arrived and rests is asked what lies right ahead of it. A part:
/// it queues. The belt's stop: it waits there. Anything else, or nothing,
/// for a second: it is jammed, and the alarm says where and by what, once.
fn watch_belts(
    mut commands: Commands,
    line: Single<(&SimClock, &LineRun, &mut AlarmLog)>,
    watched: Watched,
    lookout: Lookout,
    mut stats: ResMut<TransportStats>,
    mut last_look_s: Local<f64>,
) {
    let Watched {
        conveyors,
        belts,
        parts,
    } = watched;
    let Lookout {
        spatial,
        is_part,
        fixtures,
        names,
    } = lookout;
    let (clock, run, mut alarms) = line.into_inner();
    let now = clock.now_s;
    if now - *last_look_s < WATCH_EVERY_S && now >= *last_look_s {
        return;
    }
    *last_look_s = now;
    for (conveyor, belt, to) in &conveyors {
        if belts.get(belt.belt).is_ok_and(|b| b.speed == 0.0) {
            continue;
        }
        let direction =
            Dir3::new(belt.path.direction()).expect("a belt has a direction");
        for carried in conveyor.load.iter().filter(|c| c.arrived_at.is_none()) {
            let Ok((part, position, rotation, velocity, at_rest, jammed)) =
                parts.get(carried.part)
            else {
                continue;
            };
            let entity = carried.part;
            if velocity.length() > AT_REST_MPS {
                if at_rest.is_some() || jammed.is_some() {
                    commands.entity(entity).remove::<(AtRest, Jammed)>();
                }
                continue;
            }
            if jammed.is_some() {
                continue;
            }
            let sees =
                SpatialQueryFilter::from_mask([FlowLayer::Part, FlowLayer::Fixture])
                    .with_excluded_entities([entity]);
            let body = BoxPose {
                size: PART_SIZE,
                center: position.0,
                rotation: rotation.0,
            };
            let hit = ahead(&spatial, body, direction, GAP_M, SLIM_M, &sees);
            let explained = hit.is_some_and(|hit| {
                is_part.contains(hit.entity)
                    || fixtures
                        .get(hit.entity)
                        .is_ok_and(|f| f.kind == FixtureKind::Stop)
            });
            // `AtRest` counts the time a rest has gone unexplained: queued,
            // or at the stop, it starts again with every look.
            let since = match (explained, at_rest) {
                (true, _) | (false, None) => {
                    commands.entity(entity).insert(AtRest(now));
                    continue;
                }
                (false, Some(&AtRest(since))) => since,
            };
            if now - since < WATCH_AFTER_S {
                continue;
            }
            let by = hit.map_or(entity, |hit| hit.entity);
            commands
                .entity(entity)
                .insert(Jammed { by, since_s: since });
            let what = if by == entity {
                "nothing ahead".to_string()
            } else {
                names.get(by).map_or("?".into(), ToString::to_string)
            };
            let before_stop = (belt.path.end - position.0).dot(*direction);
            let station = names.get(to.0).map_or("?".into(), Name::to_string);
            alarms.notice(
                now - run.started_at_s,
                &station,
                format!(
                    "part {} jammed on the infeed belt, {before_stop:.2} m before the \
                     stop, held by {what}",
                    part.serial
                ),
            );
            stats.jams += 1;
        }
    }
}
```

The rules are the funnel's, with one addition: a part resting against its belt's stop is
explained too, although the arrival barrier normally marks it arrived first. A jam is an
alarm at the station the belt feeds, and `TransportStats::jams` counts them.

The twin's parts never jam on their own: they are all the same size, and the belts are
straight. So the watch comes with a fault to drill it: an obstacle across a belt's
guides, a board lying on their tops, low enough that a housing's upper half runs into it:

```rust
/// Lays an obstacle across the guides of `conveyor`'s belt, `before_stop_m`
/// before its stop: a board 2 cm thick on the guides' tops, which a part's
/// upper half runs into. It goes with the conveyor.
pub fn drop_obstacle(
    commands: &mut Commands,
    conveyor: Entity,
    belt: &PhysicalBelt,
    before_stop_m: f32,
) -> Entity {
    let size = Vec3::new(0.10, 0.02, 0.20);
    let center = belt.path.at(belt.path.length() - before_stop_m)
        + Vec3::Y * (GUIDE_HEIGHT + size.y / 2.0);
    commands
        .spawn((
            Name::new("obstacle"),
            Obstacle,
            Fixture {
                size,
                kind: FixtureKind::Obstacle,
            },
            FixtureOf(conveyor),
            RigidBody::Static,
            Collider::cuboid(size.x, size.y, size.z),
            Transform::from_translation(center).with_rotation(belt.rotation()),
        ))
        .id()
}
```

Three tests in `tests/watch.rs` say that the pieces work. The stations are bodies that a
ray from above hits and no part has ever touched:

```rust
#[test]
fn stations_are_bodies_that_queries_see_and_parts_never_touch() {
    let mut app = twin(7);
    run_minutes(&mut app, 10.0);
    let world = app.world_mut();
    let mut stations =
        world.query_filtered::<(&Placement, &StationBody), With<Station>>();
    let stations: Vec<_> = stations
        .iter(world)
        .map(|(placement, body)| (*placement, body.body()))
        .collect();
    assert_eq!(stations.len(), 5);
    for (placement, body) in stations {
        // A ray straight down onto the station's middle hits its body.
        let above = placement.floor + Vec3::Y * (placement.size.y + 1.0);
        let hit = world
            .run_system_once(move |spatial: SpatialQuery| {
                let sees = SpatialQueryFilter::from_mask(FlowLayer::Station);
                spatial.cast_ray(above, Dir3::NEG_Y, 5.0, true, &sees)
            })
            .unwrap()
            .expect("the station's body");
        assert_eq!(hit.entity, body);
        // No part has ever touched it.
        let touching = world
            .run_system_once(move |collisions: Collisions| {
                collisions.entities_colliding_with(body).count()
            })
            .unwrap();
        assert_eq!(touching, 0);
    }
    let mut bodies = world.query::<&BodyOf>();
    assert_eq!(bodies.iter(world).count(), 5);
}
```

An obstacle on the belt into Mill jams the next part, the alarm says by what, and Mill
starves:

```rust
#[test]
fn an_obstacle_jams_a_belt_and_the_alarm_says_by_what() {
    let mut app = twin(7);
    run_minutes(&mut app, 5.0);
    assert!(jam_alarms(&app).is_empty());
    // Across the belt into Mill, 1.6 m before its stop.
    let world = app.world_mut();
    let mut belts = world.query::<(Entity, &PhysicalBelt, &ToStation)>();
    let mut names = world.query::<&Name>();
    let (conveyor, belt) = belts
        .iter(world)
        .find(|(_, _, to)| names.get(world, to.0).is_ok_and(|n| n.as_str() == "Mill"))
        .map(|(entity, belt, _)| (entity, *belt))
        .expect("a belt into Mill");
    let mut commands = world.commands();
    drop_obstacle(&mut commands, conveyor, &belt, 1.6);
    world.flush();
    let mill_starved = |app: &mut App| {
        let world = app.world_mut();
        let mut stations = world.query::<(&Name, &StationStats)>();
        stations
            .iter(world)
            .find(|(name, _)| name.as_str() == "Mill")
            .map_or(0.0, |(_, stats)| stats.starved_s)
    };
    let starved_before = mill_starved(&mut app);
    run_minutes(&mut app, 10.0);
    let alarms = jam_alarms(&app);
    assert_eq!(alarms.len(), 1, "{alarms:?}");
    assert!(alarms[0].starts_with("Mill: part"), "{alarms:?}");
    assert!(alarms[0].ends_with("held by obstacle"), "{alarms:?}");
    assert_eq!(app.world().resource::<TransportStats>().jams, 1);
    // Nothing reaches Mill any more: it starves.
    assert!(mill_starved(&mut app) - starved_before > 6.0 * 60.0);
}
```

And an hour without obstacles raises no jam, while the lasers stay between the entry and
the stop:

```rust
#[test]
fn an_hour_without_obstacles_raises_no_jam_and_the_lasers_see_the_queues() {
    let mut app = twin(42);
    let mut shortest = f64::MAX;
    for _ in 0..60 {
        run_minutes(&mut app, 1.0);
        let world = app.world_mut();
        let mut lasers = world.query::<(&QueueLaser, &PhysicalBelt)>();
        let lasers: Vec<_> = lasers.iter(world).map(|(l, b)| (*l, *b)).collect();
        assert_eq!(lasers.len(), 4);
        for (laser, belt) in lasers {
            let reading = world.get::<Reading>(laser.signal).unwrap();
            let distance = reading.value.to_f64();
            // Between the entry and the stop, give or take the noise.
            assert!(distance > -0.01, "{distance}");
            assert!(
                distance < f64::from(belt.path.length()) + 0.01,
                "{distance}"
            );
            shortest = shortest.min(distance);
        }
    }
    assert!(jam_alarms(&app).is_empty(), "{:?}", jam_alarms(&app));
    assert_eq!(app.world().resource::<TransportStats>().jams, 0);
    // A part on its way, or the end of a queue, came within a meter of an
    // entry at least once.
    assert!(shortest < 1.0, "{shortest}");
}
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
