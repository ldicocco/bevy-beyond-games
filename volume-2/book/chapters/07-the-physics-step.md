# Chapter 7 · The Physics Step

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
watch it and run it without a window. Its example is the simplest piece of material
handling there is, a gravity chute that carries parts from one level of a line to the
next. It ends with a problem the twin must solve first: its simulation ticks every
half second, and physics needs steps of about a sixtieth.

**In this chapter you will learn:**

- what bodies, colliders and mass properties are, and when a body should be dynamic,
  kinematic or static
- why a model in meters needs Avian's length unit, and what it changes
- where Avian's step runs in Bevy's schedules, and how to order your systems around it
- how the physics clock follows `Time<Fixed>`, and what substeps buy you
- why rendered motion needs interpolation, and why sensors must not read it
- how to see colliders and contacts with debug gizmos, and read the step's diagnostics
- how to run physics headless and faster than real time, and what a step costs
- how a 0.5 s simulation tick and a 64 Hz physics step share one twin

> [!NOTE]
> **Avian for Bevy 0.20.** Avian 0.8, released on 20 October 2026, is the release for
> Bevy 0.20, and Volume 2's workspace requires it in `code/Cargo.toml`. Older tutorials
> show Avian 0.7 or earlier: 0.8 changes continuous collision detection and double
> precision, and some names; the API in this chapter was checked against 0.8.0.

## Bodies, colliders and mass

The code of this chapter lives in `code/crates/ch07-physics`: a small library in
`src/` (a headless app and the chute) and four programs in `examples/`. The chute is
a sheet-metal slide inclined at 25 degrees, 1.6 m long, between an upper belt at
1.4 m and a run-out table at 0.7 m. Pump housings, the parts of Volume 1's twin, leave
the upper belt at its speed of 0.4 m/s, slide down between two guards, land on the
table's rubber mat and come to rest, where they are taken off. Nothing in it is
exotic, and that is the point: every question of this chapter shows up in it.

### Three kinds of body

A rigid body is something that moves as a whole: it has a position, an orientation, a
velocity and a mass. A collider is the shape it touches the world with. Most entities
in this part have both, but they are separate ideas: a pallet carrying a fixture is
one body with several colliders, and a light barrier (Chapter 8) is a collider that
belongs to no moving body at all. Avian distinguishes three kinds of body, and
choosing the right one is most of the modeling:

| Kind | Moved by | Effect on others | On a production line |
|---|---|---|---|
| Dynamic | forces, contacts and joints | pushes, and is pushed back | parts, totes, a pallet on a belt |
| Kinematic | your systems, by velocity or position | pushes, but is never pushed | a lift, a robot on a programmed path |
| Static | nothing | blocks | frames, guards, the floor, a fixed stop |

In the chute, every part is dynamic and everything else is static. A kinematic body
is for something that moves along a path you prescribe and must not yield, however
hard a part pushes back: a lift table that rises at its rated speed, whatever it
carries.

Each kind is a value of the `RigidBody` component. The chute's static pieces all come
from one helper in `src/chute.rs`:

```rust
/// A static box with friction, whose top face is centered on `top` and
/// which is turned by `rotation` about that point.
fn static_slab(
    name: &'static str,
    size: Vec3,
    top: Vec3,
    rotation: Quat,
    friction: f32,
    look: Look,
) -> impl Bundle {
    let center = top - rotation * Vec3::new(0.0, size.y / 2.0, 0.0);
    (
        Name::new(name),
        Slab { size, look },
        RigidBody::Static,
        Collider::cuboid(size.x, size.y, size.z),
        Friction::new(friction),
        Transform::from_translation(center).with_rotation(rotation),
    )
}
```

`RigidBody` requires the components the solver works on, so they arrive with it
(required components, Volume 1, Chapter 2): `Position` and `Rotation`, the body's
pose in the physics world, `LinearVelocity` and `AngularVelocity`, and the computed
mass properties. `Position` and `Rotation` are the state the solver integrates;
`Transform` is what the rest of Bevy sees, and Avian keeps the two in step, as the
next section shows. `RigidBody` is also an *immutable* component (Volume 1, Chapter 7):
a body that changes kind, a part that becomes static once it is clamped in a fixture,
gets a new value inserted, never a mutated one, so that Avian's hooks see every
change.

`Slab` is the chute's own component. It records the box's size and what it is made of,
so that a view can give it a mesh. The physics needs neither, and the headless
programs of this chapter never draw a thing.

### Shapes

`Collider::cuboid` takes the full lengths of a box, not its half extents. Choose the
simplest shape that gives the right contacts. Primitives (boxes, spheres, cylinders,
capsules) are the cheapest and the most robust; `Collider::compound` combines several
of them into one body; convex hulls and triangle meshes built from geometry come next,
through Avian's `collider-from-mesh` feature. A pump housing has bosses and flanges, but
on a chute it touches the sheet with its flat base, and a box of its outer dimensions
behaves the same. Colliders for real CAD geometry, and what each
kind costs, are Volume 3, Chapter 7.

### Mass, friction and restitution

A dynamic body needs mass, angular inertia and a center of mass. Avian computes all
three from its colliders and their `ColliderDensity`, unless you say otherwise. The
default density is 1, which in a model in meters means 1 kg per cubic meter, a
thousandth of water: a box of the housing's size would weigh less than a gram.
Gravity accelerates light and heavy parts alike, so a part alone on a chute would not
show the mistake; a part that a pusher must move, or that strikes another part, would.
The chute spawns its parts with the mass from the data sheet:

```rust
/// Releases a part onto the chute every `RELEASE_INTERVAL_S` seconds, with
/// the speed of the upper belt.
fn feed_parts(
    mut commands: Commands,
    time: Res<Time>,
    mut stats: ResMut<ChuteStats>,
    mut next_release_s: Local<f64>,
) {
    let now = time.elapsed_secs_f64();
    if now < *next_release_s {
        return;
    }
    *next_release_s += RELEASE_INTERVAL_S;
    stats.released += 1;

    let tilt = Quat::from_rotation_z(-CHUTE_ANGLE);
    let start = CHUTE_TOP + tilt * Vec3::new(0.08, PART_SIZE.y / 2.0, 0.0);
    commands.spawn((
        Name::new("part"),
        Part {
            released_s: now,
            left_chute_s: None,
            resting_s: 0.0,
        },
        Slab {
            size: PART_SIZE,
            look: Look::Part,
        },
        RigidBody::Dynamic,
        Collider::cuboid(PART_SIZE.x, PART_SIZE.y, PART_SIZE.z),
        // The mass from the data sheet; Avian scales the inertia it computes
        // from the shape to match. Without it, the collider's density of 1
        // would make the housing weigh less than a gram.
        Mass(PART_MASS),
        Friction::new(0.5),
        LinearVelocity(tilt * Vec3::X * BELT_SPEED),
        Transform::from_translation(start).with_rotation(tilt),
    ));
}
```

`Mass` overrides the computed mass, and Avian scales the inertia it computes from the
shape to match, so `Mass(1.2)` and a density of 1.2 kg over the box's volume give the
same body. The part starts on the chute, turned to its slope, with the belt's speed
along it. `Local<f64>` keeps the next release time, so the feeder releases a part
every two simulated seconds however long the step is.

Friction and restitution (bounciness) are components too. `Friction::new(0.5)` sets
the static and dynamic coefficients together; the defaults are 0.5 for friction and 0
for restitution. When two bodies touch, their coefficients are combined, by default
as the average: the housing's 0.5 on the chute's 0.25 gives 0.375, on the rubber mat's
0.6 it gives 0.55. Other rules (minimum, maximum, product, geometric mean) are chosen
with `with_combine_rule`. Real coefficients come from tables or, better, from a
measurement on the real chute: tilt it until a part starts to slide.

### Meters, and the length unit

Write the model in SI units: meters, kilograms, seconds. Avian's defaults agree with
that, gravity included (`Gravity` is 9.81 m/s² downward), and so does every engineer
who will read your code. There is one catch. A physics engine needs tolerances that
are lengths: how close two shapes must be before the narrow phase generates contacts
for them, how fast an overlap may be pushed apart, below which speed a body may go to
sleep. Avian's are tuned for moving bodies about one *length unit* in size, and the
unit is one meter unless you change it. A pump housing is about ten centimeters long,
so the chapter's library sets it:

```rust
/// Avian's tolerances are tuned for moving bodies about one length unit in
/// size. The parts of this chapter are about ten centimeters long, and the
/// world is in meters.
pub const LENGTH_UNIT: f32 = 0.1;
```

and every app passes it to Avian with
`PhysicsPlugins::default().with_length_unit(LENGTH_UNIT)`. The unit changes neither
your inputs nor Avian's outputs: positions stay in meters, forces in newtons. It
scales the internal thresholds: the contact tolerance of 0.02 units becomes 2 mm
instead of 2 cm, which at the default would be a quarter of the housing's height; the
speed at which overlaps are resolved, the speed below which restitution is ignored,
the sleep threshold, and the size of debug drawings follow. The batch run later in
this chapter shows what it changes in the results.

## Where the step runs

Avian's step is a schedule of its own, `PhysicsSchedule`, and `PhysicsPlugins` runs it
from one system in another schedule, by default `FixedPostUpdate`. That one decision
places physics inside Bevy's fixed timestep, which you know from Volume 1, Chapter 9:
`RunFixedMainLoop` runs `FixedMain` as many times as the accumulated virtual time
allows, and every run is one fixed step, of the fixed schedules in order.

In `FixedPostUpdate`, Avian adds five system sets, chained in this order and placed
before Bevy's transform propagation:

- `PhysicsSystems::First`, empty, for your systems that must come first;
- `PhysicsSystems::Prepare`, which takes in what changed since the last step: new
  bodies and colliders, transforms you wrote, mass properties;
- `PhysicsSystems::StepSimulation`, the one system that runs `PhysicsSchedule`;
- `PhysicsSystems::Writeback`, which copies `Position` and `Rotation` back to
  `Transform`;
- `PhysicsSystems::Last`, empty again.

![One frame of an app with physics. Every fixed step runs FixedUpdate, then the physics step in FixedPostUpdate; after the last step, interpolation eases the rendered transforms.](../images/ch07-frame.svg)

`PhysicsPlugins::new(schedule)` runs the step from another schedule. `Update` would
make it a variable step, one per frame; that is fine for a toy and wrong for a model,
whose results would then depend on the frame rate.

### Your systems around the step

A fixed step is a scan cycle. A PLC reads its inputs, executes its program and writes
its outputs, every cycle, with the plant evolving in between. With physics in
`FixedPostUpdate`, Bevy's fixed step has the same shape, and the plant is the solver.
Your systems in `FixedUpdate` read what the last physics step left, decide, and write
commands; the physics step that follows in the same fixed step carries them out. The
signal layer of Chapter 6 already runs in `FixedUpdate`, with its `Acquire`,
`Control` and `Dispatch` sets, so sensors, control logic and actuators fall into
place around the step without any extra ordering.

The chute's plugin does the same with three sets of its own:

```rust
/// The chute's systems, on either side of the physics step.
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ChuteSystems {
    /// `FixedUpdate`, before the step: read the state the last step left
    /// (sensors), then act (feed a part).
    Sense,
    Act,
    /// `FixedPostUpdate`, after the step: measure what it just did.
    Measure,
}
```

```rust
impl Plugin for ChutePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<ChuteStats>()
            .configure_sets(
                FixedUpdate,
                (ChuteSystems::Sense, ChuteSystems::Act).chain(),
            )
            .configure_sets(
                FixedPostUpdate,
                ChuteSystems::Measure.after(PhysicsSystems::StepSimulation),
            )
            .add_systems(Startup, spawn_chute)
            .add_systems(
                FixedUpdate,
                (
                    (take_off_parts, count_lost_parts).in_set(ChuteSystems::Sense),
                    feed_parts.in_set(ChuteSystems::Act),
                ),
            )
            .add_systems(
                FixedPostUpdate,
                measure_contacts.in_set(ChuteSystems::Measure),
            );
    }
}
```

`Sense` notes parts that passed the bottom edge of the chute, and takes off parts that
have come to rest; `Act` releases the next part; `Measure` runs after the step, in
`FixedPostUpdate`, to look at the contacts the step just produced. A body spawned by
`feed_parts` takes part in the same fixed step's physics: the commands of
`FixedUpdate` are applied when that schedule ends, and `PhysicsSystems::Prepare`
picks the new body up a moment later. A short test showed it: a body spawned in
`FixedUpdate` had already fallen by 1.4 mm when a system after the step looked at it.

### Avian's own schedules

`PhysicsSchedule` and the substep schedule inside it use the single-threaded executor,
and their build settings report ambiguities (Volume 1, Chapter 6) as errors. A system
you add to `PhysicsSchedule` without an ordering conflicts with Avian's exclusive
systems, and the app panics when the schedule is first built, naming the two systems.
Put it in one of the step's sets instead, for example
`.in_set(PhysicsStepSystems::First)`. Most of your systems belong outside, though, in
the fixed schedules around the step; only code that must run between the broad phase
and the solver, or once per substep, goes inside. The BRP method `schedule.graph`
(Volume 1, Chapter 17) lists every system of `PhysicsSchedule` and its ordering, and
Volume 3, Chapter 6 draws it as a graph.

## The physics clock and substeps

Volume 1, Chapter 9 chose the oven model's step from the physics of the oven: short
enough for explicit Euler to stay stable and accurate. A rigid-body solver has the
same problem, made harder by contacts and joints, which are very stiff. With too long
a step, a part resting on a table sinks into it and is pushed out again, a chain of
joints sags, and a small, fast part passes a thin guard between two steps without
ever touching it.

Shortening the fixed step cures this, but it also makes everything else in the fixed
schedules run more often: control logic, KPI accounting, every system of the twin.
Substeps split only the solver's work.

The broad phase (which pairs of colliders have overlapping bounding boxes) and the
narrow phase (contact points, normals and penetration depths for those pairs) run once
per step. The solver then prepares its constraints and runs the substep schedule
`SubstepCount` times, six by default. Each substep integrates velocities (gravity,
forces), solves contacts and joints, integrates positions, and relaxes the
velocities. Restitution, continuous collision detection and sleeping close the step.
The fixed step decides how often the world is observed and controlled, and how often
contacts are found; the substep count decides how stiff and stable the mechanics are
between those moments.

![What runs once per physics step, and what runs once per substep.](../images/ch07-step.svg)

### Three clocks inside a step

`Time<Physics>` is the physics clock. It follows the clock of the schedule that runs
the step, which in `FixedPostUpdate` is `Time<Fixed>`: each step advances it by the
fixed step, times a relative speed that is 1 unless you change it. `Time<Substeps>`
divides that by the substep count. Inside `PhysicsSchedule` the generic `Time` is a
copy of `Time<Physics>`, inside the substep schedule a copy of `Time<Substeps>`, just
as Bevy makes it a copy of `Time<Fixed>` in `FixedUpdate`.

The program `ch07_clock_lab` is Volume 1, Chapter 9's clock laboratory with physics
added. It steps an app by hand, one display frame per `app.update()`, and drops one
housing from 2 m. Three probes count what ran in each frame and note the generic
`Time` they saw:

```rust
fn probe_fixed(time: Res<Time>, mut probe: ResMut<FrameProbe>) {
    // In FixedUpdate, the generic `Time` is a copy of `Time<Fixed>`.
    probe.fixed_steps += 1;
    probe.fixed_delta = time.delta();
}

fn probe_physics(time: Res<Time>, mut probe: ResMut<FrameProbe>) {
    // In the PhysicsSchedule, it is a copy of `Time<Physics>`.
    probe.physics_steps += 1;
    probe.physics_delta = time.delta();
}

fn probe_substep(time: Res<Time>, mut probe: ResMut<FrameProbe>) {
    // In the SubstepSchedule, it is a copy of `Time<Substeps>`.
    probe.substeps += 1;
    probe.substep_delta = time.delta();
}
```

The physics probe is in `PhysicsStepSystems::First`, for the reason just given. The
setup and the script:

```rust
let mut app = headless_physics_app();
app.init_resource::<FrameProbe>()
    .insert_resource(display_rate(144.0))
    .add_systems(Startup, spawn_part)
    .add_systems(FixedUpdate, probe_fixed)
    .add_systems(
        PhysicsSchedule,
        probe_physics.in_set(PhysicsStepSystems::First),
    )
    .add_systems(SubstepSchedule, probe_substep)
    .add_systems(Update, print_frame);
// `app.run()` would do this; an app updated by hand must do it itself.
// Avian creates its diagnostics resources in `Plugin::finish`.
app.finish();
app.cleanup();
```

```rust
let run_frames = |app: &mut App, n: u32| {
    for _ in 0..n {
        app.update();
    }
};
println!("-- display at 144 Hz, fixed step 64 Hz, 6 substeps");
run_frames(&mut app, 7);

println!("-- display at 30 Hz");
app.insert_resource(display_rate(30.0));
run_frames(&mut app, 3);

println!("-- Time<Physics> paused");
app.world_mut().resource_mut::<Time<Physics>>().pause();
run_frames(&mut app, 2);

println!("-- Time<Physics> resumed at relative speed 0.5");
let mut physics = app.world_mut().resource_mut::<Time<Physics>>();
physics.unpause();
physics.set_relative_speed(0.5);
run_frames(&mut app, 2);

println!("-- physics at 1.0, Time<Virtual> at 4x (max_delta raised)");
app.world_mut()
    .resource_mut::<Time<Physics>>()
    .set_relative_speed(1.0);
let mut virt = app.world_mut().resource_mut::<Time<Virtual>>();
virt.set_relative_speed(4.0);
virt.set_max_delta(Duration::from_secs(1));
run_frames(&mut app, 2);
```

`app.finish()` and `app.cleanup()` are what `app.run()` does before the first update
(Volume 1, Chapters 4 and 11). With Avian they are not optional: some of its plugins
create their resources in `Plugin::finish`, and without that call the first step
panics on a missing diagnostics resource. Run it with:

```sh
cargo run -p ch07-physics --example ch07_clock_lab
```

```text
            steps     delta [ms]      clocks [s]     over-     y [m]
frm  dt  fix phy sub   phys  sub    fixed physics  step    Position Transf.
-- display at 144 Hz, fixed step 64 Hz, 6 substeps
  1   0.0   0   0    0    0.0  0.0   0.000  0.000  0.00   2.000  2.000
  2   6.9   0   0    0    0.0  0.0   0.000  0.000  0.44   2.000  2.000
  3   6.9   0   0    0    0.0  0.0   0.000  0.000  0.89   2.000  2.000
  4   6.9   1   1    6   15.6  2.6   0.016  0.016  0.33   1.999  2.000
  5   6.9   0   0    0    0.0  0.0   0.016  0.016  0.78   1.999  1.999
  6   6.9   1   1    6   15.6  2.6   0.031  0.031  0.22   1.995  1.998
  7   6.9   0   0    0    0.0  0.0   0.031  0.031  0.67   1.995  1.996
-- display at 30 Hz
  8  33.3   2   2   12   15.6  2.6   0.062  0.062  0.80   1.980  1.982
  9  33.3   2   2   12   15.6  2.6   0.094  0.094  0.93   1.956  1.957
 10  33.3   3   3   18   15.6  2.6   0.141  0.141  0.07   1.901  1.920
-- Time<Physics> paused
 11  33.3   2   1    6   15.6  2.6   0.172  0.141  0.20   1.878  1.878
 12  33.3   2   0    0    0.0  0.0   0.203  0.141  0.33   1.878  1.878
-- Time<Physics> resumed at relative speed 0.5
 13  33.3   2   2   12    7.8  1.3   0.234  0.156  0.47   1.853  1.860
 14  33.3   2   2   12    7.8  1.3   0.266  0.172  0.60   1.825  1.831
-- physics at 1.0, Time<Virtual> at 4x (max_delta raised)
 15  33.3   9   9   54   15.6  2.6   0.406  0.312  0.13   1.468  1.511
 16  33.3   8   8   48   15.6  2.6   0.531  0.438  0.67   0.987  1.010
```

At 144 frames per second, a 15.6 ms step fits into a frame about every other time:
frames 2 and 3 run no step at all, only the overstep grows, and frame 4 runs one
physics step of six substeps of 2.6 ms. At 30 frames per second each frame runs two
or three. Physics steps and fixed steps match one for one, and the two clocks show the
same time, until the script changes the physics clock.

### Pausing and slowing physics

`Time<Physics>` can be paused and slowed on its own, through the `PhysicsTime`
extension trait: `pause`, `unpause` and `set_relative_speed`. A paused physics clock
stops the bodies while the fixed schedules go on, which suits an editor that lets you
move parts by hand while the control logic keeps running. In frame 12 nothing moves.
Frame 11 shows a quirk of Avian 0.8: the first fixed step after the pause still runs
a full physics step, because the clock's delta still holds the previous step's length,
and only the clock's elapsed time ignores it. The part moved from 1.901 to 1.878 m
while the physics clock stood at 0.141 s. It is a known off-by-one (issue #776 in
Avian's tracker) that a later release may fix; the twin never meets it, because it
pauses the virtual clock, which stops the fixed steps themselves.

The relative speed is the more important lesson. At 0.5, frames 13 and 14 run the
same number of steps as before, but each one is half as long: 7.8 ms, with substeps of
1.3 ms. The physics clock now falls behind the fixed clock. Slowing physics this way
changes the step the solver integrates with, and with it the results. Changing the
speed of the virtual clock, as frames 15 and 16 do at four times real time, changes
only how many steps of the same length run per frame (nine, then eight). For a model,
speed is always the virtual clock's business: the twin's `SimSpeed` and `max_delta`
(Volume 1, Chapters 9 and 27) work for physics unchanged, and the physical results do
not depend on how fast you watch them.

### Fast parts and thin sheet metal

A step is a jump. A body that moves farther in one step than the thickness of what is
in its way can end up on the other side of it without the narrow phase ever seeing an
overlap. Dropped from 3 m onto a sheet like the chute's, a housing reaches 7.7 m/s and
moves 12 cm per step at 64 Hz, against a sheet of 1 cm. Avian 0.8 sweeps such bodies
by default: a dynamic body that moves more than half its smallest thickness in a step is
traced from its old position to its new one, and moved back to the time of impact if
the sweep hits a static or kinematic body. With the sweep, the dropped housing comes
to rest on the sheet even at 16 Hz; without it, which
`SweptCcd::new().with_filter(CcdFilter::NONE)` on the part arranges, it falls
straight through, at 16 Hz and at 64 Hz alike. Sweeps
are not made against other dynamic bodies unless the `SweptCcd` component asks for
it, and speculative contacts, which predict a collision before it happens, are opt-in
through `SpeculativeCcd`.

> [!NOTE]
> **Changed in Avian 0.8:** swept continuous collision detection is on by default for
> fast dynamic bodies, `SweptCcd`'s two velocity thresholds became one `threshold`
> relative to the body's thickness, and speculative collision, on by default before
> through a speculative margin, is now opt-in with `SpeculativeCcd`.

This gives a tuning order for any new model. Choose the fixed step from what must be
observed and controlled: the fastest signal and the shortest control cycle. Choose the
substeps from the stiffest mechanism: contacts that must not sink, chains of joints
that must not sag. Then look at the small, fast bodies, and decide whether the default
sweep is enough.

## Interpolation: smooth motion from a stepped world

At Bevy's default of 64 fixed steps per second and a display at 60 or 144 frames,
some frames see no physics step and some see two. Draw bodies where the last step left
them and the motion stutters. Volume 1's twin met the same problem at a coarser scale
and solved it in the view, placing parts from the fixed clock's elapsed time plus its
overstep (Volume 1, Chapter 27). Avian does the same for the bodies that ask for it,
through `bevy_transform_interpolation`, which `PhysicsPlugins` includes. The clock
lab's housing asks with one component:

```rust
commands.spawn((
    FallingPart,
    RigidBody::Dynamic,
    Collider::cuboid(0.12, 0.08, 0.10),
    Transform::from_xyz(0.0, 2.0, 0.0),
    // Ease the rendered transform between the last two physics steps.
    TransformInterpolation,
));
```

Interpolation works on `Transform`, in three places of the frame. In `FixedFirst`,
before any fixed system runs, it puts back the transform the last step produced; in
`FixedLast` it notes the new one; and after the fixed loop, in `RunFixedMainLoop`, it
sets `Transform` between the two, by the fixed clock's overstep fraction. The last
two columns of the clock lab show the result. In frame 4 the step has moved the part
to 1.999 m, but with an overstep of a third, the rendered transform is still at
2.000 m; in frame 10, with an overstep of 0.07, it is at 1.920 m, close to where the
previous step left it, while the physics state is already at 1.901 m. The picture is
always a little behind the model, by up to one step, and in return it moves smoothly.

`TransformInterpolation` is opt-in per entity;
`PhysicsInterpolationPlugin::interpolate_all()`, set on the plugin group, turns it on
for every body.
`TransformExtrapolation` predicts forward from the velocities instead of looking back,
and `TransformHermiteEasing` uses the velocities to bend the path between two steps,
which helps fast-turning wheels. A `Transform` that you write in `Update` is taken as
a jump: interpolation stops for that body until the next fixed step.

One rule follows. Interpolation changes what you see, not what the model computed.
In `Update` and `PostUpdate`, the `Transform` of an interpolated body lies between two
physics steps and depends on the frame rate, so it differs from run to run. Sensors,
control logic and recordings read the state of the last step: `Position` and
`Rotation` anywhere, or `Transform` inside the fixed schedules, where interpolation
has put the step's value back. The chute's sensors read `Position` in `FixedUpdate`,
which is right on both counts.

## Seeing what the engine sees

A physics bug rarely looks like one. A part hovers a few millimeters above the table,
bounces off nothing, or sticks at the edge of the chute, and the first suspect is
always the solver. Most of the time the cause is a collider that does not match the
visible mesh: a box given half extents where full lengths were meant, a collider
placed on the wrong entity, a scaled transform. Avian's debug rendering shows the
colliders themselves.

### Debug rendering

`PhysicsDebugPlugin` (the `debug-plugin` feature, on by default) is not part of
`PhysicsPlugins`; you add it. It draws with the gizmos of Volume 1, Chapter 19, in a
gizmo group of its own, `PhysicsGizmos`, whose configuration says what to draw:
collider outlines, each body's axes, sleeping bodies in a dimmer color, joints, and
the rays and shapes of spatial queries (Chapter 10). Bounding boxes and contacts are
off by default. The chute's window program turns contacts on and the axes off, which
at this scale cross the whole scene:

```rust
fn main() {
    App::new()
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: "Gravity chute".into(),
                resolution: (1280, 720).into(),
                ..default()
            }),
            ..default()
        }))
        .add_plugins((
            PhysicsPlugins::default().with_length_unit(LENGTH_UNIT),
            // Colliders, contacts and joints as gizmos (`debug-plugin`).
            PhysicsDebugPlugin,
            // Timers and counters in the `DiagnosticsStore`, and a panel
            // that shows them (`bevy_diagnostic`, `diagnostic_ui`).
            PhysicsDiagnosticsPlugin,
            PhysicsDiagnosticsUiPlugin,
            ChutePlugin,
        ))
        .insert_gizmo_config(
            PhysicsGizmos::default()
                .without_axes()
                .with_contact_point_color(tailwind::LIME_400.into())
                .with_contact_normal_color(tailwind::SKY_400.into()),
            GizmoConfig::default(),
        )
        .insert_resource(Interpolate(true))
        .add_systems(Startup, (spawn_view, spawn_settings_text))
        .add_systems(
            Update,
            (decorate_slabs, interpolate_new_parts, keys, show_settings),
        )
        .run();
}
```

Because it is a gizmo group, debug rendering is a layer you toggle like any other in
Volume 1, Chapter 19: `GizmoConfigStore::config_mut::<PhysicsGizmos>()` returns the
group's general configuration (with its `enabled` flag) and Avian's own settings,
which you can change while the app runs. A `DebugRender` component overrides the
colors for one entity. The outlines are drawn after transform propagation, from
`GlobalTransform`, so they move with the interpolated meshes; contact points are drawn
where the narrow phase found them, at the physics state.

### Diagnostics

Avian measures every step as it runs. Each part of the engine keeps its timers and
counters in a resource of its own, reset at the start of every step:
`CollisionDiagnostics` for the broad and narrow phases (with the number of contact
pairs), `SolverDiagnostics` for each stage of the solver, `SpatialQueryDiagnostics`,
and a few more. They exist in every app, headless ones included, so a batch run can
read them directly. With the `bevy_diagnostic` feature, `PhysicsDiagnosticsPlugin`
also writes them to Bevy's `DiagnosticsStore`, next to the frame time of Volume 1,
Chapter 14's `DiagnosticsOverlay`, with averages over recent steps; with
`diagnostic_ui`, `PhysicsDiagnosticsUiPlugin` shows them in a panel of its own, with
counts of bodies, colliders and joints and the time of the whole step.

## Putting it together: the chute

The window program, `ch07_chute`, adds a view to the chute's plugin and nothing else
to its physics. Its `main` is the listing above: Bevy's default plugins, Avian with the
chapter's length unit, debug rendering, diagnostics and their panel, and `ChutePlugin`.
The view gives every new `Slab` a box mesh of the collider's size, which is all it
takes for the outlines and the meshes to agree:

```rust
/// The view: a box mesh of the collider's size for every new slab.
fn decorate_slabs(
    mut commands: Commands,
    slabs: Query<(Entity, &Slab), Added<Slab>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    for (entity, slab) in &slabs {
        let color = match slab.look {
            Look::Frame => tailwind::SLATE_500,
            Look::Belt => tailwind::SLATE_700,
            Look::Sheet => tailwind::ZINC_500,
            Look::Rubber => tailwind::STONE_800,
            Look::Part => tailwind::ORANGE_500,
        };
        commands.entity(entity).insert((
            Mesh3d(meshes.add(Cuboid::from_size(slab.size))),
            MeshMaterial3d(materials.add(StandardMaterial {
                base_color: color.into(),
                perceptual_roughness: 0.7,
                ..default()
            })),
        ));
    }
}
```

Parts spawn in `FixedUpdate`, without any idea of how they will be drawn; this system
decorates them in the next `Update`, as the twin's view decorates its stations. A
second system gives new parts `TransformInterpolation` while interpolation is on:

```rust
fn interpolate_new_parts(
    mut commands: Commands,
    parts: Query<Entity, Added<Part>>,
    interpolate: Res<Interpolate>,
) {
    if interpolate.0 {
        for entity in &parts {
            commands.entity(entity).insert(TransformInterpolation);
        }
    }
}
```

The keys change what this chapter has discussed while the chute runs. The digits set
the fixed step to 16, 32, 64 or 128 Hz, the arrows change the substep count, `I`
switches interpolation, `S` slows the virtual clock to a quarter of real time, and `D`,
`C` and `T` switch the debug layer, the contacts and the diagnostics panel. The
resources they change come in two system parameters of the file's own, `StepSettings`
and `DebugLayers`:

```rust
fn keys(
    mut commands: Commands,
    input: Res<ButtonInput<KeyCode>>,
    settings: StepSettings,
    layers: DebugLayers,
    mut stats: ResMut<ChuteStats>,
    parts: Query<Entity, With<Part>>,
) {
    let StepSettings {
        mut fixed,
        mut virt,
        mut substeps,
        mut interpolate,
    } = settings;
    let DebugLayers {
        mut gizmos,
        mut diagnostics_ui,
    } = layers;
    for (key, hz) in [
        (KeyCode::Digit1, 16.0),
        (KeyCode::Digit2, 32.0),
        (KeyCode::Digit3, 64.0),
        (KeyCode::Digit4, 128.0),
    ] {
        if input.just_pressed(key) {
            fixed.set_timestep_hz(hz);
            *stats = ChuteStats::default();
        }
    }
    if input.just_pressed(KeyCode::ArrowUp) {
        substeps.0 = (substeps.0 + 1).min(24);
        *stats = ChuteStats::default();
    }
    if input.just_pressed(KeyCode::ArrowDown) {
        substeps.0 = (substeps.0 - 1).max(1);
        *stats = ChuteStats::default();
    }
    if input.just_pressed(KeyCode::KeyI) {
        interpolate.0 = !interpolate.0;
        for entity in &parts {
            if interpolate.0 {
                commands.entity(entity).insert(TransformInterpolation);
            } else {
                commands.entity(entity).remove::<TransformInterpolation>();
            }
        }
    }
    if input.just_pressed(KeyCode::KeyS) {
        let speed = if virt.relative_speed() < 1.0 {
            1.0
        } else {
            0.25
        };
        virt.set_relative_speed(speed);
    }
    let (config, physics) = gizmos.config_mut::<PhysicsGizmos>();
    if input.just_pressed(KeyCode::KeyD) {
        config.enabled = !config.enabled;
    }
    if input.just_pressed(KeyCode::KeyC) {
        let on = physics.contact_point_color.is_none();
        physics.contact_point_color = on.then_some(tailwind::LIME_400.into());
        physics.contact_normal_color = on.then_some(tailwind::SKY_400.into());
    }
    if input.just_pressed(KeyCode::KeyT) {
        diagnostics_ui.enabled = !diagnostics_ui.enabled;
    }
}
```

Changing the step or the substeps resets the statistics in the corner, so they always
describe the current setting. Run it with:

```sh
cargo run -p ch07-physics --example ch07_chute
```

![The gravity chute at 64 Hz with six substeps. A housing slides down the chute; collider outlines (orange) match the meshes, Avian's diagnostics panel is on the left, and the program's own statistics are at the bottom right.](../images/screens/ch07_chute.png)

Try the low step rates with interpolation off and the virtual clock slowed: at 16 Hz
the parts jump down the chute in visible steps, and with `I` they glide again, while
the statistics, measured from the physics state, do not change. The diagnostics panel
shows how little this scene costs: a total step of about a tenth of a millisecond,
most of it overhead around a handful of contacts.

## Physics without a window

Nothing in a physics model needs a renderer. The chapter's library builds a headless
app with exactly what Avian needs:

```rust
/// An app that steps physics without a window or a renderer.
///
/// Avian needs the transform plugin (it reads and writes `Transform` and
/// `GlobalTransform`), and with its default features the asset, mesh and
/// scene plugins too: the collider cache of `collider-from-mesh` keeps
/// colliders built from `Mesh` assets, and the `bevy_scene` feature builds
/// colliders for loaded scenes.
pub fn headless_physics_app() -> App {
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        TransformPlugin,
        AssetPlugin::default(),
        bevy::mesh::MeshPlugin,
        bevy::scene::ScenePlugin,
        PhysicsPlugins::default().with_length_unit(LENGTH_UNIT),
    ));
    app
}
```

`MinimalPlugins` brings the task pools, time and a runner (Volume 1, Chapter 4);
`TransformPlugin` the transform propagation that Avian reads and writes. The asset,
mesh and scene plugins are there because of two of Avian's default features:
`collider-from-mesh` keeps a cache of colliders built from mesh assets and listens for
mesh events, and `bevy_scene` builds colliders for loaded scenes. A crate that does
not need them can leave both features out, and with them the plugins; the twin does
exactly that later in this chapter. Debug rendering and interpolation need nothing
headless: without a `PhysicsDebugPlugin` nothing is drawn, and interpolation only
moves the bodies that ask for it.

Everything Volume 1 taught about headless runs carries over.
`TimeUpdateStrategy::FixedTimesteps(n)` advances exactly `n` fixed steps per update,
`max_delta` must be raised to match (Volume 1, Chapters 9 and 27), and an experiment
is one `App` per run, read back from its `World` (Volume 1, Chapter 11).

### A batch of runs

`ch07_chute_batch` runs the chute for ten simulated minutes at six settings of step
and substeps:

```rust
/// The settings to compare: the fixed step in Hz, and the substep count.
const SETTINGS: [(f64, u32); 6] = [
    (16.0, 6),
    (32.0, 6),
    (64.0, 1),
    (64.0, 6),
    (64.0, 12),
    (128.0, 6),
];
```

One run is a fresh app, stepped as fast as the machine allows:

```rust
/// One run: a fresh app, stepped as fast as possible, read back at the end.
fn run((step_hz, substeps): (f64, u32)) -> (ChuteStats, Duration) {
    let step = Duration::from_secs_f64(1.0 / step_hz);
    let mut app = headless_physics_app();
    app.add_plugins(ChutePlugin)
        .insert_resource(Time::<Fixed>::from_duration(step))
        .insert_resource(SubstepCount(substeps))
        .insert_resource(TimeUpdateStrategy::FixedTimesteps(STEPS_PER_UPDATE))
        // Let one update carry all of its fixed steps (Volume 1, Chapter 9).
        .insert_resource(Time::<Virtual>::from_max_delta(step * STEPS_PER_UPDATE));
    app.finish();
    app.cleanup();
    // Every schedule, Avian's included, runs its systems one after another.
    for (_label, schedule) in app.world_mut().resource_mut::<Schedules>().iter_mut() {
        schedule.set_executor(SingleThreadedExecutor::new());
    }

    let started = Instant::now();
    while app.world().resource::<Time<Fixed>>().elapsed() < RUN {
        app.update();
    }
    let wall = started.elapsed();
    (app.world().resource::<ChuteStats>().clone(), wall)
}
```

It switches every schedule, Avian's included, to the single-threaded executor, and
`main` creates Bevy's compute pool with a single thread before any app exists:

```rust
// All parallelism comes from the worker threads: a compute pool of one
// thread, created before any app, makes Avian's parallel loops run
// inline (Volume 1, Chapter 11).
ComputeTaskPool::get_or_init(|| TaskPoolBuilder::new().num_threads(1).build());
```

This is Volume 1, Chapter 11's parameter sweep, for the same reason. Bevy's task pools
are process-wide, so the parallelism of a batch has to live somewhere, and the useful
place is the outermost one: whole runs side by side on worker threads, each run
sequential inside. Avian's `parallel` feature splits some of its loops over the
compute pool; with one thread in the pool, those loops simply run on the calling
thread. The program runs every setting twice, once alone to measure its cost and once
on a worker thread per core, and compares the two results field by field. The
measurements come from the chute's `Measure` system, which looks at every contact the
step produced:

```rust
/// The deepest overlap among all touching contacts of this step.
fn measure_contacts(collisions: Collisions, mut stats: ResMut<ChuteStats>) {
    let deepest = collisions
        .iter()
        .flat_map(|pair| pair.manifolds.iter())
        .flat_map(|manifold| manifold.points.iter())
        .map(|point| point.penetration)
        .fold(0.0_f32, f32::max);
    stats.max_penetration = stats.max_penetration.max(deepest);
    stats.penetration_sum += f64::from(deepest);
    stats.steps += 1;
}
```

`Collisions` is Avian's system parameter for the contact pairs that touch. Each pair
has one or more manifolds, contact surfaces with a shared normal, and each manifold up
to a few points, each with the depth by which the shapes overlapped when the narrow
phase found it. The sensor side reads positions and velocities the last step left:

```rust
/// Notes when a part passes the bottom edge of the chute, and takes a part
/// off the table once it has rested for a quarter of a second. Reads the
/// positions and velocities the last physics step left.
fn take_off_parts(
    mut commands: Commands,
    time: Res<Time>,
    mut parts: Query<(
        Entity,
        &mut Part,
        &Position,
        &LinearVelocity,
        &AngularVelocity,
    )>,
    mut stats: ResMut<ChuteStats>,
) {
    let now = time.elapsed_secs_f64();
    for (entity, mut part, position, linear, angular) in &mut parts {
        let past_edge = position.x - chute_bottom().x;
        if part.left_chute_s.is_none() && past_edge > 0.0 {
            // The step overshot the edge: back up by the distance past it.
            let crossed_s = now - f64::from(past_edge / linear.x);
            part.left_chute_s = Some(crossed_s);
            stats.left_chute += 1;
            stats.chute_time_sum_s += crossed_s - part.released_s;
        }
        let at_rest = linear.length() < 0.01 && angular.length() < 0.05;
        part.resting_s = if at_rest {
            part.resting_s + time.delta_secs_f64()
        } else {
            0.0
        };
        if part.resting_s >= 0.25 && position.y > TABLE_TOP {
            let rested_since = now - part.resting_s;
            stats.taken_off += 1;
            stats.transit_sum_s += rested_since - part.released_s;
            stats.rest_x_sum += f64::from(position.x);
            commands.entity(entity).despawn();
        }
    }
}
```

A part crosses the bottom edge of the chute somewhere between two steps, so the time
of crossing is corrected by the distance past the edge at the part's speed; without
that, every time on the chute is rounded up to the next step. Run it with:

```sh
cargo run -p ch07-physics --example ch07_chute_batch
```

```text
step  sub   us per  real-time  chute   rest x  penetration [mm]  lost  same
[Hz]        step    factor     [s]     [m]     mean    max
  16    6    27.4      2277x   1.492   0.827   0.495   0.599     0  yes
  32    6    25.7      1214x   1.492   0.831   0.128   0.220     0  yes
  64    1    17.8       879x   1.492   0.826   0.317   2.635     0  yes
  64    6    25.3       618x   1.492   0.834   0.033   0.055     0  yes
  64   12    34.6       452x   1.492   0.834   0.032   0.038     0  yes
 128    6    25.1       311x   1.492   0.834   0.008   0.013     0  yes
301 parts per run, 10 simulated minutes
one run at a time:   5.70 s
14 worker threads:   2.97 s
```

### What the table says

**Smooth motion is easy.** A part sliding down an incline is textbook mechanics: with
the combined friction of 0.375, it accelerates at $g(\sin\theta - \mu\cos\theta)
\approx 0.81$ m/s², and from 0.4 m/s it covers the 1.50 m to the edge in 1.493 s.
Every setting, even 16 Hz, gets within two milliseconds of that. A smooth motion under
a constant force is exactly what the integrator does well.

**Contacts are not.** The penetration columns fall steadily as the step or the substep
shrinks: half a millimeter on average at 16 Hz, eight thousandths of a millimeter at
128 Hz. The two knobs are not equivalent. At 64 Hz with a single substep, the deepest
overlap is 2.6 mm, worse than at 16 Hz with six substeps, whose substeps are shorter
(10.4 ms against 15.6 ms); contact stiffness is a matter of the substep. But 64 Hz with twelve
substeps and 128 Hz with six have the same substep of 1.3 ms, and the second one
still overlaps a quarter as much: the contact points themselves are found once per
step.

**The length unit matters.** Where the part comes to rest depends on how it tips off
the end of the chute onto the rubber at 1.6 m/s, the most demanding moment of the
run. With the length unit of 0.1, all six settings agree within 8 mm. At the
default unit of one meter, the same six settings put the part at 0.771, 0.830, 0.772,
0.833, 0.834 and 0.799 m: a scatter of six centimeters, with no trend in the step at
all. The 2 cm contact tolerance of a one-meter unit, a quarter of the housing's
height, is the likeliest culprit. Every part is released the same way, so the column
is essentially one landing per setting; moving the release point by a millimeter or
two moves it by a centimeter at most, so the scatter belongs to the settings, not to
chaos.

**The cost is mostly fixed.** One step costs 18 to 35 microseconds. Each substep adds
about 1.5 µs here, and the rest is the same at every setting: running the fixed
schedules, the broad and narrow phases, the bookkeeping around a handful of bodies.
At 64 Hz with six substeps the chute runs 600 times faster than real time, so the step
rate is what a long run pays for: twice the rate, half the speed. Every run agreed
exactly with its twin on another thread, and the batch took half as long on fourteen
threads as one run at a time, which is as fast as its slowest run, the one at 128 Hz,
allows.

For the twin's material handling this suggests Bevy's default of 64 Hz and Avian's
default of six substeps, with the length unit set to the parts' size: penetration of
a few hundredths of a millimeter, landing results that do not move when the step
does, and a cost that leaves room for many more bodies.

## Two time scales in one twin

Volume 1's twin ticks every 0.5 s of simulated time; physics needs steps of about a
sixtieth of a second. The answer is one clock, not two: the twin keeps owning
`Time<Fixed>`, and in the physical mode its step becomes the physics step. Its systems
already read `dt` from `Time` instead of assuming half a second, so a tick and a
physics step stay the same thing:

| | Discrete mode | Physical mode |
|---|---|---|
| Step | 0.5 s | 64 Hz, Bevy's default, with six substeps |
| Ticks per simulated hour | 7,200 | 230,400 |
| A part arrives | when its transit time has elapsed | when it reaches the end of its belt |
| Good for | flow: throughput, lead times, what-if batches | geometry: mechanisms, collisions, jams |

The mode is chosen at startup, and each does what it is good at.

### Is the model still right at 64 Hz?

The twin's stations count down their cycle and their time to the next failure in
`f32` fields, `remaining_s` and `until_failure_s`, now decremented 32 times as often.
Repeated subtraction usually accumulates rounding error, but not here: the step is
1/64 s, a power of two, which `f32` and `f64` represent exactly, and subtracting it
from any `f32` below $2^{18}$ s, about 73 hours, is exact as well. Bevy's own
documentation of `Time<Fixed>` gives this as one reason for its default of 64 Hz; at
60 Hz every tick would round.

`ch07_twin_clock` checks the rest by running the twin's model, unchanged, for a
quarter of a simulated hour in four ways:

```rust
#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Discrete,
    Ticks64Hz,
    Physical,
    PhysicalMultiThreaded,
}

fn twin_app(mode: Mode) -> App {
    let step_s = if mode == Mode::Discrete {
        0.5
    } else {
        PHYSICS_STEP_S
    };
    let core = TwinCorePlugin {
        config: Some(LineConfig {
            step_s,
            ..default()
        }),
        ..default()
    };
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, StatesPlugin, core));
    if matches!(mode, Mode::Physical | Mode::PhysicalMultiThreaded) {
        // `twin2-physics` asks for Avian without `collider-from-mesh` and
        // `bevy_scene`, but this crate enables Avian's default features, and
        // Cargo builds one Avian for both: the app needs their plugins.
        app.add_plugins((
            AssetPlugin::default(),
            bevy::mesh::MeshPlugin,
            bevy::scene::ScenePlugin,
            TwinPhysicsPlugin,
        ));
    }
    // One simulated minute per update, whatever the step.
    let steps_per_update = (60.0 / step_s) as u32;
    app.insert_resource(TimeUpdateStrategy::FixedTimesteps(steps_per_update))
        .insert_resource(Time::<Virtual>::from_max_delta(Duration::from_secs(60)));
    app.finish();
    app.cleanup();
    if mode == Mode::PhysicalMultiThreaded {
        // Undo the plugin's choice: Bevy's default executor.
        for label in [
            FixedFirst.intern(),
            FixedPreUpdate.intern(),
            FixedPostUpdate.intern(),
            FixedLast.intern(),
        ] {
            app.edit_schedule(label, |schedule| {
                schedule.set_executor(MultiThreadedExecutor::new());
            });
        }
    }
    app
}
```

```sh
cargo run -p ch07-physics --example ch07_twin_clock
```

```text
mode                       step     ticks   wall [s]  real-time  parts  lead time
                           [ms]                       factor     made   [min]
discrete                  500.00     1800     0.030     29594x     17      5.24
64 Hz, no physics          15.62    57600     0.784      1148x     17      5.21
physical                   15.62    57600     1.525       590x     17      5.21
physical, multithreaded    15.62    57600     5.337       169x     17      5.21
```

The line makes the same 17 parts at either tick. The lead time is 1.8 seconds shorter
at 64 Hz, because the discrete mode rounds every event up to the next half second: a
part that finishes a cycle 0.2 s into a tick leaves at its end. That is the discrete
mode's resolution, and it is one more reason why the two modes are compared
statistically (Chapter 2), not run for run.

The cost is the other half of the answer. A tick of the model costs about 15 µs at
either step, so the 32 times as many ticks make a quarter of an hour 26 times slower:
a thousand times real time instead of thirty thousand. Avian's step, with no bodies
yet, doubles that. The last row is the same physical mode with Bevy's default,
multithreaded executor in the fixed schedules around the step, and it is three and a
half times slower again. Those schedules hold a few small systems each, and handing
them to other threads 64 times a simulated second costs far more than it saves, as
Volume 1 found for the twin's `FixedUpdate`.

### The physical mode starts here

Those measurements are the first content of a new crate, `twin2-physics`, which will
hold everything of the physical mode: belts and parts as bodies in Chapter 8, the
robot cell in Chapter 9, vehicles in Chapter 12. Its constants record the decisions of
this chapter:

```rust
/// The physical mode's tick: 64 Hz, Bevy's default fixed step. A power of
/// two, so it is exact in `f32` and `f64`, and so are the twin's countdowns
/// decremented by it.
pub const PHYSICS_STEP_S: f64 = 1.0 / 64.0;
/// The longest tick the physical mode accepts. A line file with a longer
/// step (the discrete mode's half second) gets `PHYSICS_STEP_S` instead.
pub const MAX_PHYSICS_STEP_S: f64 = 1.0 / 30.0;
/// Avian's tolerances are tuned for moving bodies about one length unit in
/// size. The twin's parts are pump housings about ten centimeters long.
pub const LENGTH_UNIT: f32 = 0.1;
/// Solver substeps per tick: Avian's default.
pub const SUBSTEPS: u32 = 6;
/// The fastest the physical mode runs, as a multiple of real time. A window
/// at 60 frames per second then runs up to about 17 ticks per frame.
pub const MAX_SPEED: f64 = 16.0;
```

The plugin adds Avian with the length unit, puts the fixed schedules on the
single-threaded executor, and adds two small guards (the belts' collision hooks and
`FlowPlugin` next to Avian's are Chapter 8's):

```rust
/// The physical mode. Add it next to `TwinCorePlugin`.
pub struct TwinPhysicsPlugin;

impl Plugin for TwinPhysicsPlugin {
    fn build(&self, app: &mut App) {
        // Avian reads and writes transforms; `MinimalPlugins` has none.
        if !app.is_plugin_added::<TransformPlugin>() {
            app.add_plugins(TransformPlugin);
        }
        // The step runs in `FixedPostUpdate` (Avian's default), after the
        // twin's tick and its signals in `FixedUpdate`: actuator commands
        // written in the tick act in the same step, and sensors read in the
        // next tick see its result. Since Chapter 8, belts move their
        // surfaces through collision hooks (`PhysicalTransportPlugin`
        // builds them).
        let physics = PhysicsPlugins::default()
            .with_length_unit(LENGTH_UNIT)
            .with_collision_hooks::<BeltHooks>();
        app.add_plugins((physics, FlowPlugin))
            .insert_resource(SubstepCount(SUBSTEPS))
            .add_systems(
                OnEnter(AppState::Ready),
                keep_physics_step.before(TwinStartup),
            )
            .add_systems(
                PreUpdate,
                keep_physics_step.run_if(
                    in_state(AppState::Ready).and_then(resource_changed::<LineConfig>),
                ),
            )
            .add_systems(First, cap_speed);

        // Every fixed schedule on the single-threaded executor, as the core
        // does for `FixedUpdate`. Avian's own schedules already use it, and
        // its parallel work happens inside its systems; around them, handing
        // a few small systems to other threads 64 times a second costs more
        // than it saves (Volume 2, Chapter 7 measures it).
        for schedule in [
            FixedFirst.intern(),
            FixedPreUpdate.intern(),
            FixedPostUpdate.intern(),
            FixedLast.intern(),
        ] {
            app.edit_schedule(schedule, |schedule| {
                schedule.set_executor(SingleThreadedExecutor::new());
            });
        }
    }
}
```

The physical mode's step is configuration, like every other value of the line: a line
file sets it with `step_s = 0.015625`, the optional key Chapter 1 gave the line file.
A line file without it would bring back the discrete mode's half second, and physics
with half-second steps is nonsense, so the plugin replaces a step that is too long, and
says so:

```rust
/// Makes sure the line ticks fast enough for physics. Runs before the line
/// is built, and whenever its configuration changes: a line file without
/// `step_s` would otherwise bring back the discrete mode's half second.
fn keep_physics_step(mut config: ResMut<LineConfig>) {
    if config.step_s > MAX_PHYSICS_STEP_S {
        warn!(
            "the physical mode needs a short step: {} s instead of {} s",
            PHYSICS_STEP_S, config.step_s
        );
        config.step_s = PHYSICS_STEP_S;
    }
}
```

It runs when the twin becomes ready, before the set `TwinStartup` builds the line, and
again whenever the configuration changes. The second guard caps the speed. The
window's speed buttons write the line entity's `SimSpeed`, and the core turns it into
the virtual clock's relative speed in `PreUpdate`; the cap runs in `First`, before
that, on a speed that changed:

```rust
/// Caps the speed in the physical mode. Runs in `First`, before the core
/// applies the line's `SimSpeed` to the virtual clock in `PreUpdate`, and
/// only looks at a speed that changed.
fn cap_speed(mut speeds: Query<&mut SimSpeed, Changed<SimSpeed>>) {
    for mut speed in &mut speeds {
        if speed.0 > MAX_SPEED {
            speed.0 = MAX_SPEED;
        }
    }
}
```

At 16 times real time a window at 60 frames per second runs about 17 ticks per frame,
a few milliseconds of work now and a budget to watch as bodies arrive. Pausing needs
nothing new: the twin pauses its virtual clock (Volume 1, Chapter 9), which stops the
fixed steps, and with them the physics.

The crate asks for Avian without the features that bring Bevy's rendering along:

```toml
# Avian without the features that bring Bevy's rendering along: no debug
# rendering, no picking, no colliders from meshes or scenes. A headless build
# of the physical twin compiles no renderer; the view enables debug
# rendering for itself.
avian3d = { workspace = true, features = [
    "3d",
    "parry-f32",
    "xpbd_joints",
    "parallel",
] }
```

A headless build of the physical twin, the Raspberry Pi's of Chapter 16 for example,
then compiles no renderer and needs no asset or mesh plugins, only the transforms the
plugin adds itself. Its tests, in `tests/clock.rs`, run the twin with nothing but
`MinimalPlugins`, `StatesPlugin`, the core and this plugin, and check what this section
promised: one physics step per tick, the physics clock equal to the twin's simulated
time, no steps while the line is paused, a discrete step replaced, the speed capped.
Chapter 8 adds the plugin to the binaries, behind a command-line option, once there
are belts and parts to step; debug rendering then becomes a layer of the twin's view,
toggled by a key.

## When not to use Avian

- **Questions about flow, not geometry.** Throughput, lead times and bottlenecks are
  the discrete mode's, a thousand times faster and as accurate for what they measure.
  Kinematics alone (where is the tool for these joint angles?) is transforms and
  hierarchies (Volume 1, Chapter 8); no solver needed.
- **Material that is not rigid.** Deformable parts, cables, fluids and granular flow
  (a hopper of screws, a bulk conveyor) are neither Avian's nor Rapier's. Use a
  dedicated solver, or a process model as in Chapter 6.
- **Rapier.** `bevy_rapier3d` (and `bevy_rapier2d`) brings a mature standalone engine
  to Bevy, and version 0.37.0 supports Bevy 0.20 since 10 October. Prefer it when the
  same engine must also run outside Bevy, or when a team already knows it. Its bodies
  live in Rapier's own data structures, mirrored to components. This volume uses
  Avian because its ECS-native design lets schedules, observers, saving and recording
  treat physics like any other Bevy code.

## Common pitfalls

- **No `app.finish()` before a manual `app.update()`.** Avian creates resources in
  `Plugin::finish`; an app driven by hand panics on the first step without it.
- **An unordered system in `PhysicsSchedule`.** Avian's schedules treat ambiguities as
  errors. Add your system to one of the step's sets, or better, outside the schedule.
- **No mass.** Without `Mass` or a density, a part's density is 1 kg per cubic meter.
  It slides correctly, and fails as soon as it pushes or is pushed.
- **The default length unit for small parts.** Ten-centimeter parts in a world tuned
  for one-meter bodies give results that move with the step. Set the unit to your
  moving bodies' size.
- **Slowing physics with `Time<Physics>`.** Its relative speed changes the solver's
  step, and the results with it. Change the virtual clock's speed instead.
- **Sensors that read the rendered `Transform`.** In `Update`, an interpolated body's
  transform is between two steps. Read `Position`, or read in the fixed schedules.
- **A slim crate in a full build.** Cargo builds one Avian per build, with the union
  of the features its users ask for (Volume 1, Chapter 28). A headless app in a build
  where another crate enables `collider-from-mesh` needs the asset and mesh plugins,
  as `ch07_twin_clock` does.

## Summary

- A rigid body is dynamic, kinematic or static, and its collider is a separate shape.
  Use the simplest shape that gives the right contacts, the mass from the data sheet,
  and a length unit the size of your moving bodies.
- Avian's step runs in `FixedPostUpdate`, inside Bevy's fixed timestep. Systems in
  `FixedUpdate` read what the last step left and command the next one, like a scan
  cycle; new bodies join the same fixed step's physics.
- `Time<Physics>` follows `Time<Fixed>`, and `Time<Substeps>` divides it. The fixed
  step decides how often the world is observed and contacts are found, the substeps
  how stiff the contacts and joints are. Control speed with the virtual clock, never
  with the physics clock's relative speed.
- Interpolation eases `Transform` between the last two steps for display. Models read
  `Position`, or `Transform` inside the fixed schedules.
- `PhysicsDebugPlugin` draws colliders and contacts as a gizmo layer; Avian's
  diagnostics resources time every step, headless too, and its panel shows them.
- Headless physics needs `MinimalPlugins`, transforms and, with Avian's default
  features, assets, meshes and scenes. Batch runs belong one per thread,
  single-threaded inside.
- The twin keeps one clock. Its physical mode ticks at 64 Hz with six substeps,
  correctly and about 600 times faster than real time before any bodies, and
  `twin2-physics` starts with the plugin that sets it up.

## Exercises

1. **Higher rates.** Add 256 Hz and 512 Hz to the batch's settings. Do the chute time
   and the rest position move? What does each doubling of the rate cost?
   *Hint:* add `(256.0, 6)` and `(512.0, 4)` to `SETTINGS`; compare the cost per step
   and the real-time factor separately, since one is per step and the other per
   simulated minute.
2. **The default unit.** Reproduce the scatter of rest positions at a length unit of
   one meter, then find the largest unit at which all settings agree within a
   centimeter.
   *Hint:* `headless_physics_app` passes `LENGTH_UNIT` to `with_length_unit`; make it
   a parameter of the function, or insert `PhysicsLengthUnit` after the plugins.
3. **Through the sheet.** Drop a housing onto the chute from 3 m, with and without
   swept CCD, at 16 and 64 Hz, and find the lowest drop height at which it falls
   through without CCD at 64 Hz.
   *Hint:* `SweptCcd::new().with_filter(CcdFilter::NONE)` on the part turns the sweep
   off; a part that falls through ends below the table, where `count_lost_parts`
   finds it.
4. **Extrapolation.** In `ch07_chute`, add a key that switches the parts between
   interpolation and extrapolation, and watch a part land on the table at 16 Hz in
   slow motion. Where does extrapolation go wrong?
   *Hint:* `TransformExtrapolation` is a component like `TransformInterpolation`;
   remove one before inserting the other.
5. **A light barrier in the scan cycle.** Add a system to the chute's `Sense` set that
   reports, for each part, the first fixed step in which its `Position` is past the
   chute's bottom edge, and compare those times with the corrected ones in
   `ChuteStats`. How large is the difference at 16 Hz, and what does that mean for a
   real light barrier read by a PLC every 10 ms?
   *Hint:* the uncorrected time is `now` when `past_edge` first turns positive; the
   difference is up to one step.
