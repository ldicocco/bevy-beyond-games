# Chapter 11 · Reproducible Physics

Volume 1's twin is reproducible bit for bit: the same seed gives the same result, and a
test proves it. Three choices made that possible: one random stream per station, an
explicit order wherever order matters, and a fixed timestep. The physical mode adds a
solver that performs thousands of floating-point operations per contact and step, a
search for touching bodies through a tree that is rebuilt as they move, and work spread
over threads. Does the guarantee survive?

It survives in levels. On one machine, with the same build and a fixed step, a physics
simulation can be as reproducible as the discrete twin, if you keep Volume 1's three
rules and add a few. Across operating systems and processors, it can be made
reproducible with Avian's `enhanced-determinism` feature. Across versions of Avian, Bevy
or the compiler, it cannot: there, you compare statistics instead of bits.

Reproducibility is not an academic nicety in a twin. A bug report you cannot replay, a
regression test that fails one run in twenty, a what-if study in which the difference
between two layouts is smaller than the noise between two runs: each costs days. A
saved scenario (Chapter 3) needs the same care: in the physical mode, a resumed run is
only as faithful as the physics state the scenario kept. And the chapter closes by
putting the physics to work as a measuring instrument, calibrating the twin's fast
discrete mode from its slow physical one. The programs are in
`code/crates/ch11-reproducible-physics`.

**In this chapter you will learn:**

- the three levels of reproducibility, and what each costs
- where nondeterminism can enter a physics simulation, and which doors were open, by
  measurement
- what Avian's `enhanced-determinism` feature changes, and when to turn it on
- how to draw physical variation from random streams that do not couple unrelated parts
  of a model
- how to test a physics simulation: state hashes, slicings of steps, invariants
- what a snapshot of physics state must keep, what can be rebuilt, what is lost, and how
  far a restored run drifts
- how to calibrate the discrete mode from measurements in the physical one

> [!NOTE]
> **Avian 0.8.** Everything this chapter measures about determinism holds for Avian
> 0.8.0, the release this volume uses, and for this machine (an Apple M4 Pro, macOS);
> the tests it adds are there to say when a release, or another machine, changes it.

## Three levels of reproducibility

| Level | Same result when | What it takes | Use it for |
|---|---|---|---|
| One machine | the same binary runs twice | a fixed step, a fixed order, seeded streams | debugging, replaying a bug, local tests |
| Across platforms | the same source runs on another OS or processor | all of the above, plus `enhanced-determinism` | CI on several platforms, shared scenarios, several users (Volume 3) |
| Across versions | Avian, Bevy or the compiler changes | not achievable | statistical comparison |

The third row is not a failure. Version 2 of the twin already accepts it: its random
streams come from `bevy_rand`, so it cannot match Volume 1's twin run for run, and the
two are compared over many seeds instead (Chapter 2). Physics adds one more reason to
work that way.

## Where nondeterminism can come from

A physics simulation is a long chain of floating-point operations, and contacts make it
sensitive: whether a part touches a guide in step 1,000 or step 1,001 can decide whether
it ends up first or second in a queue. A difference in the last bit of one number is
enough to send two runs apart. These are the doors through which a difference can come
in:

- **Variable steps.** Physics steps in fixed time (Chapter 7). If a step's length, or
  the number of steps, depended on how many frames the application drew, two runs would
  differ.
- **Order.** Volume 1, Chapter 11 showed that query order follows the archetype tables,
  which follow the history of spawns and despawns. An iterative solver's result depends
  on the order in which it visits contacts and joints.
- **Threads.** A sum of floating-point values depends on the order of its terms, and
  threads that add up partial results finish in any order (Volume 1, Chapter 11).
  Avian's `parallel` feature, on in the twin, spreads work over the compute pool.
- **Platforms.** The math library's trigonometric and other functions differ between
  operating systems in the last bit, and so does what the compiler may fuse or vectorize
  for one processor and not another.
- **Your own systems.** Two systems that change the same data without an order, a hash
  map iterated in its hash order, a random number from a stream another part of the model
  also uses.

Which of these were open in practice? The chapter's first program, `ch11_twice`, runs one
simulated minute of a belt scene again and again, changing one thing at a time, and
compares the state at the end. The scene is in `src/lib.rs`: a feeder sets housings onto
a belt at random intervals, each with a random offset across the belt, a random yaw and a
mass within tolerance; at the belt's end, a station takes the part at the stop when its
cycle is over. The station is slower than the feeder, so a queue builds up and parts push
each other: the contacts that make a simulation sensitive. The state is one hash over
every part's position, rotation and velocities:

```rust
/// A hash of every part's position, rotation and velocities, by serial
/// number: two runs that agree to the last bit have the same hash. FNV-1a
/// over the values' bytes, a hash with a fixed definition.
pub fn state_hash(world: &mut World) -> u64 {
    let mut parts = world.query::<(
        &Serial,
        &Position,
        &Rotation,
        &LinearVelocity,
        &AngularVelocity,
    )>();
    let mut rows: Vec<_> = parts.iter(world).collect();
    rows.sort_by_key(|(serial, ..)| **serial);
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    for (serial, position, rotation, linear, angular) in rows {
        let values = [
            position.x, position.y, position.z, rotation.x, rotation.y, rotation.z,
            rotation.w, linear.x, linear.y, linear.z, angular.x, angular.y, angular.z,
        ];
        let bytes = serial
            .0
            .to_le_bytes()
            .into_iter()
            .chain(values.into_iter().flat_map(f32::to_le_bytes));
        for byte in bytes {
            hash = (hash ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3);
        }
    }
    hash
}
```

The parts are visited in the order of their serial numbers, a stable identity, never in
query order, and the hash is FNV-1a, a function with a fixed definition (Chapter 2's stream
seeds use it too; Rust's `DefaultHasher` may change between releases). Each run is a fresh
app:

```rust
fn run(variant: Variant, steps_per_update: u32) -> Run {
    let mut app = headless_app();
    app.add_plugins(BeltScene(variant));
    app.finish();
    app.cleanup();
    let start = Instant::now();
    run_for(&mut app, SECONDS, steps_per_update);
    let time = start.elapsed();
    let world = app.world_mut();
    Run {
        hash: state_hash(world),
        released: world.resource::<Feeder>().released,
        taken: world.resource::<Station>().taken,
        time,
    }
}
```

```sh
cargo run -p ch11-reproducible-physics --example ch11_twice
```

```text
-- one minute of the belt scene (31 parts released, 21 taken), as a hash
  run 1, one step per update                   3ffe58a637aaa22d  same
  run 2, one step per update                   3ffe58a637aaa22d  same
  7 steps per update                           3ffe58a637aaa22d  same
  64 steps per update                          3ffe58a637aaa22d  same
  the static scene spawned in reverse order    3ffe58a637aaa22d  same
  1 compute thread instead of 6                3ffe58a637aaa22d  same
  a noisy sensor with a stream of its own      3ffe58a637aaa22d  same
  a noisy sensor on the feeder's stream        64df760a7dde66d3  DIFFERS
  nudge, then cap the speed                    00785531f4730d89  DIFFERS
  cap the speed, then nudge                    015c30c95f88786b  DIFFERS
  both, no order, nudge written first          015c30c95f88786b  DIFFERS
  both, no order, cap written first            00785531f4730d89  DIFFERS
  (without an order, the schedule ran cap first and nudge first)
enhanced-determinism: off; a minute in 894 ms (median of 4 runs)
```

### The doors that stayed shut

- **Twice is twice.** Two runs of the same build give the same hash.
- **Slicing does not matter.** One step per update, seven, or sixty-four: the same state
  after the same number of steps. Each step is the same computation whatever the frame
  around it, because every system that changes the model runs in the fixed schedules and
  reads the fixed clock.
- **The order of spawning did not matter here.** The belt, its guides and its stop
  spawned in reverse order get other entity ids, and the result was the same. That held
  for this scene and this release of Avian; it is not a promise, and the tests below
  keep checking it.
- **Threads did not matter.** The program starts itself again as a child process with a
  compute pool of one thread (the task pools are global, so a process cannot change them
  for one run of several):

```rust
// A child process of the experiment below: the same run on one compute
// thread. The task pools are global, so the parent cannot change them
// for one run; the apps' `TaskPoolPlugin` keeps a pool that exists.
if args.iter().any(|a| a == "--one-thread") {
    ComputeTaskPool::get_or_init(|| TaskPoolBuilder::new().num_threads(1).build());
    println!("{:016x}", run(Variant::default(), 1).hash);
    return;
}
```

  One thread or six, the same hash. Avian's parallel work happens inside its systems, over
  bodies and contact pairs that do not depend on each other, and nothing it computed here
  depended on which thread finished first.

Two lessons from getting these runs to compare at all. A program that runs "until a
minute has passed" with seven steps per update stops one step after one that runs
sixty-four steps per update: 3,840 steps do not divide by seven. And under Bevy's
`FixedTimesteps` strategy, the first update of an app only records the start and runs no
step: an app updated *n* times ran *n* - 1 updates' worth of steps. Compare runs at the
same step, never after the same number of updates:

```rust
/// Runs `app` until `seconds` of physics time have passed, at most
/// `steps_per_update` fixed steps per `app.update()`. The last update runs
/// only the steps that are left: runs compared with each other must stop at
/// the same step, whatever their slicing.
pub fn run_for(app: &mut App, seconds: f64, steps_per_update: u32) {
    loop {
        let now = app.world().resource::<Time<Physics>>().elapsed_secs_f64();
        let left = ((seconds - now) / PHYSICS_STEP_S).round() as u32;
        if left == 0 {
            return;
        }
        let steps = left.min(steps_per_update);
        app.insert_resource(TimeUpdateStrategy::FixedTimesteps(steps));
        app.update();
    }
}
```

### The doors that were open

The last six lines are differences on purpose, and two of them are lessons.

**A shared stream.** A noisy sensor over the belt draws its noise every step. With a
stream of its own, adding it changes nothing else: the parts land where they landed. Drawing
from the feeder's placement stream instead, the mistake, it takes numbers that the next
part's placement would have had, and the whole minute is different:

```rust
/// A noisy sensor over the belt, read every step. Its noise comes from its
/// own stream, or, the mistake, from the feeder's placement stream.
fn sense(mut sensor: ResMut<Sensor>, mut feeder: ResMut<Feeder>) {
    let noise: f32 = match sensor.rng.as_mut() {
        Some(own) => own.random_range(-0.001..0.001),
        None => feeder.placement.random_range(-0.001..0.001),
    };
    sensor.last = 0.4 + noise;
}
```

This is Chapter 2's rule, and physics makes it more important, not less. A model with one
stream for everything is a new experiment every time someone adds a sensor.

**Two systems without an order.** `nudge` pushes parts in the middle of the belt forward,
and `cap_speed` limits every part's speed. Both change `LinearVelocity`:

```rust
/// Gives the parts in the middle of the belt a small push forward.
fn nudge(mut parts: Query<(&Position, &mut LinearVelocity), With<Serial>>) {
    for (position, mut velocity) in &mut parts {
        if (0.8..1.0).contains(&position.x) {
            velocity.x += 0.05;
        }
    }
}

/// Keeps every part below 0.32 m/s.
fn cap_speed(mut parts: Query<&mut LinearVelocity, With<Serial>>) {
    for mut velocity in &mut parts {
        velocity.0 = velocity.0.clamp_length_max(0.32);
    }
}
```

```rust
let mut hashes = Vec::new();
for (label, pair) in [
    ("nudge, then cap the speed", Pair::NudgeFirst),
    ("cap the speed, then nudge", Pair::CapFirst),
    ("both, no order, nudge written first", Pair::Unordered(true)),
    ("both, no order, cap written first", Pair::Unordered(false)),
] {
    let variant = Variant {
        pair: Some(pair),
        ..default()
    };
    let hash = run(variant, 1).hash;
    hashes.push(hash);
    report(label, hash);
}
```

In either explicit order the results differ, as they should. Without an order, the
schedule picked one, and it was not the order in which the systems were written: written
`(nudge, cap_speed)`, they ran cap first; written the other way round, nudge first. The
schedule's single-threaded executor runs ambiguous systems in an order of its own,
fixed when the schedule is built, so a program is reproducible as long as nobody adds a
system, and then it is not. Volume 1, Chapter 6's ambiguity detection reports such pairs;
for a model, `.chain()` or `.before()` is the only order that counts.

## Across platforms: enhanced-determinism

IEEE 754 makes addition, multiplication, division and the square root exact to the last
bit on every platform. It says nothing about sines, cosines, arctangents and
exponentials: each platform's math library computes them its own way, and the last bit
may differ. Rust does not fuse multiplications and additions on its own, so that door is
shut, but transcendental functions are everywhere in a physics engine: in rotations, in
joint angles, in friction cones.

Avian's `enhanced-determinism` feature makes Avian, Bevy's math (`bevy_math`), its
collision library (parry) and its mass properties (`bevy_heavy`) use the `libm` crate, a
portable implementation in plain Rust, instead of the platform's functions. The chapter's
crate exposes it as a feature of its own:

```toml
[features]
# Avian's cross-platform deterministic math: `libm` instead of the
# platform's math library for trigonometry and other functions.
enhanced-determinism = ["avian3d/enhanced-determinism"]
```

```sh
cargo run -p ch11-reproducible-physics --example ch11_twice --features enhanced-determinism
```

```text
-- one minute of the belt scene (31 parts released, 21 taken), as a hash
  run 1, one step per update                   b2908f5bdf5998a3  same
  run 2, one step per update                   b2908f5bdf5998a3  same
  7 steps per update                           b2908f5bdf5998a3  same
  64 steps per update                          b2908f5bdf5998a3  same
  the static scene spawned in reverse order    b2908f5bdf5998a3  same
  1 compute thread instead of 6                b2908f5bdf5998a3  same
  a noisy sensor with a stream of its own      b2908f5bdf5998a3  same
  a noisy sensor on the feeder's stream        9390d41e59f7c400  DIFFERS
  nudge, then cap the speed                    55badaf212af495d  DIFFERS
  cap the speed, then nudge                    42e3574b2277591d  DIFFERS
  both, no order, nudge written first          42e3574b2277591d  DIFFERS
  both, no order, cap written first            55badaf212af495d  DIFFERS
  (without an order, the schedule ran cap first and nudge first)
enhanced-determinism: on; a minute in 1135 ms (median of 4 runs)
```

On this machine, the build with the feature agrees with itself in every row that agreed
before, and the counts of parts are the same, but every hash differs from the build
without it: `libm` and Apple's math library differ in the last bits of some results, and
a minute of contacts makes those bits visible. That is the point of the feature: a run on
Linux on an x86-64 processor, built with it, would give the same hashes as this one. This
chapter could not check that claim, because it had one machine. Avian's own continuous
integration checks a 2D scene with the feature on several platforms, against a hash in its
source; there is no such test for 3D.

The cost was too small to measure here. Each run of the program times the minute four
times and prints the median; over five runs of each build, alternating, the medians of
those were 1,000 ms without the feature and 997 ms with it, while single runs of either
build ranged from 867 to 1,135 ms.

## Randomness from streams

The physical mode has sources of variation the discrete mode does not: where a part lands
on a belt, how it is turned, its mass within tolerance, the friction of a worn guide, the
noise of every sensor (Chapter 6). The scene's feeder shows the pattern:

```rust
/// Sets a housing onto the belt's entry when one is due and the entry spot
/// is free (Chapter 10). Its placement and its mass come from the feeder's
/// own placement stream, its time from the release stream.
fn feed(
    mut commands: Commands,
    physics: Res<Time<Physics>>,
    spatial: SpatialQuery,
    mut feeder: ResMut<Feeder>,
) {
    let now = physics.elapsed_secs_f64();
    if now < feeder.next_s || now - feeder.last_s < FEEDER_CYCLE_S {
        return;
    }
    let spot = Vec3::new(ENTRY_X, BELT_TOP + PART_SIZE.y / 2.0, 0.0);
    let room = PART_SIZE + Vec3::new(0.04, -0.02, 0.04);
    if !spot_is_free(
        &spatial,
        room,
        spot,
        Quat::IDENTITY,
        &FlowLayer::sees_parts(),
    ) {
        return;
    }
    feeder.released += 1;
    let offset: f32 = feeder.placement.random_range(-0.02..0.02);
    let yaw: f32 = feeder.placement.random_range(-0.08..0.08);
    let mass = PART_MASS * feeder.placement.random_range(0.98..1.02);
    let center = Vec3::new(ENTRY_X, BELT_TOP + PART_SIZE.y / 2.0, offset);
    commands.spawn((
        Name::new(format!("part {}", feeder.released)),
        Serial(feeder.released),
        RigidBody::Dynamic,
        Collider::cuboid(PART_SIZE.x, PART_SIZE.y, PART_SIZE.z),
        Mass(mass),
        Friction::new(0.5),
        FlowLayer::part(),
        Transform::from_translation(center).with_rotation(Quat::from_rotation_y(yaw)),
    ));
    feeder.last_s = now;
    let wait = Exp::new(1.0 / MEAN_RELEASE_S)
        .unwrap()
        .sample(&mut feeder.release);
    feeder.next_s = now + wait;
}
```

Two streams, each keyed on the run seed, an owner and a purpose (Chapter 2): the release
times come from one, the placement and the mass from the other. A part's placement draws
three numbers, always three and always in the same order, so that a change to the mass
tolerance leaves the next part's offset alone. And the keys are names, never `Entity`
values, which depend on the order in which things were spawned (Volume 1, Chapter 11).
Adding a sensor, a belt or a station then leaves every other stream alone, and two
layouts can be compared with common random numbers (Chapter 8's transit study did).

## Testing a physics simulation

Volume 1, Chapter 14 tests at four levels, from plain functions to every legal system
order. Physics adds one rule: an exact comparison is only valid at the level of
reproducibility the test runs at. A test that compares hashes from two platforms without
`enhanced-determinism` may pass for months and then fail on one machine, which is worse
than failing at once. The chapter's crate has three tests in `tests/determinism.rs`.
Twice the same, whatever the slicing:

```rust
#[test]
fn twice_the_same_whatever_the_slicing() {
    let mut hashes = Vec::new();
    for steps_per_update in [1, 1, 7, 64] {
        let mut app = scene();
        run_for(&mut app, 20.0, steps_per_update);
        hashes.push(state_hash(app.world_mut()));
    }
    assert!(hashes.iter().all(|h| *h == hashes[0]), "{hashes:x?}");
}
```

Another runs the scene with its static bodies spawned in reverse order and with each of
the two noisy sensors, and checks what `ch11_twice` found: the same hash with the reverse
order and with the sensor's own stream, another with the feeder's. The third checks
invariants: every part released is on the belt or taken, and none has left the belt or
sunk into it:

```rust
#[test]
fn no_part_is_lost_and_none_leaves_the_belt() {
    let mut app = scene();
    for second in 1..=60 {
        run_for(&mut app, f64::from(second), 1);
        let world = app.world_mut();
        let released = world.resource::<Feeder>().released;
        let taken = world.resource::<Station>().taken;
        let mut parts = world.query_filtered::<&Position, With<Serial>>();
        let on_belt: Vec<Vec3> = parts.iter(world).map(|p| p.0).collect();
        // Conservation: every part released is on the belt or taken.
        assert_eq!(released, taken + on_belt.len() as u32);
        for p in on_belt {
            // On the belt, between its guides, and not sunk into it.
            assert!(p.y > BELT_TOP + 0.035 && p.y < BELT_TOP + 0.05, "{p}");
            assert!(p.z.abs() < 0.08, "{p}");
        }
    }
}
```

Invariants hold at every level of reproducibility, so they are the tests to run
everywhere. Hashes belong to the level they were computed at: on one machine, in one
build, for regression tests of your own code; across platforms only with
`enhanced-determinism`, and then as golden hashes in the repository, checked in CI on
every platform you support, and updated, with a note, whenever a dependency changes the
simulation on purpose. Statistics (the KPIs over many seeds within bounds, Little's law)
survive every change and are the only tests that do.

## Saving and restoring physics state

In the physical mode, the state of the physics is part of the model: bodies have positions
and velocities, a gripper holds a part, some bodies sleep. A scenario saved with Chapter
3's mechanism must carry that state, or a resumed run starts from a different plant. Even
then it will not match the uninterrupted run bit for bit, and a measurement can say by how
much. The chapter's second program, `ch11_physics_snapshot`, finds out. Its scene, in
`src/snapshot.rs`, has housings riding a belt into a queue at a stop, and a turntable, a
kinematic beam turning beside the belt, holding one more housing at its tip with a fixed
joint. After three seconds, it saves the dynamic entities with `moonshine-save`, restores
them into a new app, and runs both on, comparing every housing's position.

### What to keep, what to rebuild

```rust
/// Saves the scene's dynamic entities into `path`, with the components
/// `keep` names. Call it between two updates: between two physics steps.
pub fn save_state(world: &mut World, path: &Path, keep: Keep) {
    let mut components = WorldFilter::deny_all()
        .allow::<Name>()
        .allow::<Serial>()
        .allow::<Arm>()
        .allow::<BoxShape>()
        // What a body is: its kind, mass, friction and layers. The
        // collider is rebuilt from the shape.
        .allow::<RigidBody>()
        .allow::<Mass>()
        .allow::<Friction>()
        .allow::<CollisionLayers>()
        // Where it is: Avian's position and rotation, and the transform
        // that its writeback keeps equal to them. Without the transform, a
        // loaded body gets the default one that `RigidBody` requires, at
        // the origin, and the next step copies it over the position.
        .allow::<Position>()
        .allow::<Rotation>()
        .allow::<Transform>();
    if keep != Keep::Poses {
        // How fast it moves.
        components = components
            .allow::<LinearVelocity>()
            .allow::<AngularVelocity>();
    }
    if keep == Keep::SleepTimers {
        components = components.allow::<SleepTimer>();
    }
    if keep != Keep::NoJoint {
        // The grip: which body holds which part, and where. Not Avian's
        // `FixedJoint`: a loaded world maps entities through the
        // `Component` trait's `map_entities`, which Avian 0.8's joints leave
        // empty, so a loaded joint would name the bodies of the process that
        // saved it.
        components = components.allow::<Grip>().allow::<GripOf>();
    }
    let mut save = SaveWorld::default_into_file(path);
    save.components = components;
    world.trigger_save(save);
    world.flush();
}
```

Three kinds of data, three answers:

- **The state of motion is saved.** `Position`, `Rotation` and, unless a row of the
  experiment leaves them out, `LinearVelocity` and `AngularVelocity`. And `Transform`,
  which Avian's writeback keeps equal to them after every step. The first version of this
  function did not save it, and every body of the restored world jumped to the origin in
  its first step: `RigidBody` requires a `Transform`, the loaded entity got the default
  one, at the origin, and Avian's sync of changed transforms copied it over the position
  that had just been loaded.
- **What a body is, is saved where it reflects, and rebuilt where it does not.** The kind
  of body, its mass, friction and collision layers are plain values. A `Collider` holds a
  shape of the collision library, which Avian does not serialize; a component of the
  scene's own, `BoxShape`, describes it, and the collider is built again, as the twin builds
  its belts again from its configuration.
- **What the engine keeps for itself is lost.** The contact pairs with the impulses the
  solver accumulated over many steps (it starts each step from them: warm starting), the
  manifolds recycled from step to step (Chapter 8), the trees, the islands of bodies that
  sleep together. None of them is a component; all of them are rebuilt by the first step.

![What a physics snapshot keeps. The state of motion and what each body is are saved as components; colliders and the grip's joint are rebuilt from what they stand for, after the load and before the first step; what the engine keeps for itself is lost, and the first step rebuilds it. The restored run is a valid continuation, not the same run.](../images/ch11-snapshot.svg)

The grip needs care of its own. A joint is an entity that names two bodies by `Entity`,
and a loaded world has new entities, so the names must be mapped. Avian's `FixedJoint`
implements Bevy's `MapEntities` trait and registers `ReflectMapEntities`. But Bevy 0.20
maps a loaded component through the `Component` trait's own `map_entities`, which a
component derive leaves empty unless its fields are marked, and Avian 0.8's joints do
not mark theirs. A loaded `FixedJoint` names the bodies of the process that saved it,
and holds nothing. So the scene saves the grip as data of its own, with `#[entities]` on
the field that names a body, and makes the joint again, as Chapter 9's vacuum cup makes
one whenever it grips:

```rust
/// On a joint's entity: the part it holds. Despawning the part despawns the
/// joint (Chapter 9); saving them keeps the link, mapped to the new
/// entities like every relationship.
#[derive(Component, Reflect, Debug)]
#[reflect(Component)]
#[relationship(relationship_target = Grips)]
pub struct GripOf(pub Entity);

#[derive(Component, Reflect, Debug)]
#[reflect(Component)]
#[relationship_target(relationship = GripOf, linked_spawn)]
pub struct Grips(Vec<Entity>);

/// On a grip's entity: the body that holds the part, and where. Saved in
/// place of Avian's joint, which a loaded world does not map (see
/// `save_state`); the joint is made again from it after a load.
#[derive(Component, Reflect, Debug, Clone, Copy)]
#[reflect(Component)]
pub struct Grip {
    #[entities]
    pub holder: Entity,
    pub anchor: Vec3,
}
```

```rust
/// What a snapshot does not keep, made again from what it does: a collider
/// for every body with a shape, a joint for every grip.
fn rebuild(
    mut commands: Commands,
    shapes: Query<(Entity, &BoxShape), Without<Collider>>,
    grips: Query<(Entity, &Grip, &GripOf), Without<FixedJoint>>,
) {
    for (entity, shape) in &shapes {
        let size = shape.0;
        commands
            .entity(entity)
            .insert(Collider::cuboid(size.x, size.y, size.z));
    }
    for (entity, grip, part) in &grips {
        let joint =
            FixedJoint::new(grip.holder, part.0).with_local_anchor1(grip.anchor);
        commands.entity(entity).insert(joint);
    }
}
```

The grip is the state; the joint is how the physics implements it. Saving the state and
rebuilding the implementation is sturdier than saving the implementation, here and in
general. Restoring loads the snapshot into an app that has built its static scene, and
rebuilds before the first step:

```rust
/// A new app with the static scene, and the snapshot in `path` loaded into
/// it; its physics clock starts again at zero.
pub fn restore(path: &Path) -> App {
    let mut app = snapshot_app(false);
    // Startup: the static scene.
    app.update();
    let world = app.world_mut();
    world.trigger_load(LoadWorld::<DefaultUnloadFilter>::default_from_file(path));
    world.flush();
    // Colliders and joints before the first step.
    world.run_system_cached(rebuild).unwrap();
    world.flush();
    app
}
```

Before the first step, not in it: a first version rebuilt the colliders in `FixedFirst` of
the next update, and in that update's step a housing resting against the stop, its
collider new and its mass properties not yet computed, spun up to 1.7 radians per second.

### How far a restored run drifts

```sh
cargo run -p ch11-reproducible-physics --example ch11_physics_snapshot
```

```text
-- saved at 3 s, restored, run on next to the original
what was saved               gap, 0.1 s         1 s           5 s   turntable
poses                           33.7 mm    338.8 mm       84.7 mm   holds
poses and velocities             0.1 mm      0.7 mm        0.9 mm   holds
and the sleep timers             0.1 mm      0.7 mm        0.9 mm   holds
poses, velocities, no grip      44.4 mm   4922.2 mm   122703.9 mm   dropped it
```

- **Poses alone are not a state of motion.** Without velocities, the housings that rode the
  belt start again from rest and fall behind, and the turntable stops: a kinematic body's
  motion is its velocity, nothing else. The gap grows to a third of a meter in a second,
  and shrinks again as the parts of both runs come to rest in the queue.
- **Poses and velocities give a valid continuation.** The restored run stays within a
  millimeter of the original over five seconds: the price of the contact impulses and
  manifolds that a snapshot cannot carry. The housings in the queue settle again into
  slightly different contacts, and stay there.
- **The sleep timers add nothing here.** No body was asleep at three seconds (the queue's
  island was still being pushed), and saving how long each body had been at rest changed
  no digit.
- **Without the grip, the part falls.** The turntable keeps turning; its housing drops
  122.7 m in five seconds, which is free fall: the scene has no floor under the turntable.

A restored run is a valid continuation of the saved one, but not the same run. A test that
compares a restored run with an uninterrupted one bit for bit will fail; one that checks it
within a millimeter, or compares KPIs, will not.

## The twin, version 2

The twin gets four things in this chapter: tests of its physical mode, physics state in its
scenarios, a decision on `enhanced-determinism`, and a calibration of its discrete mode.

### Tests

`twin2-core` keeps Volume 1's determinism test for the discrete mode. The physical mode
gets its own in `twin2-physics/tests/determinism.rs`, with everything the physical mode
has: belts, the robot cell, the line's watch. The hash covers every body, the line's parts
and the finished parts by serial number, the arm's links by name, and the KPIs:

```rust
/// Every body of the line, parts and finished parts by serial number, and
/// the arm's links in a fixed order of their names: positions, rotations,
/// velocities. And the line's KPIs.
fn state_hash(world: &mut World) -> u64 {
    let mut rows: Vec<(String, [f32; 13])> = Vec::new();
    let mut bodies = world.query::<(
        Option<&Part>,
        Option<&Finished>,
        Option<&Name>,
        &Position,
        &Rotation,
        &LinearVelocity,
        &AngularVelocity,
    )>();
    for (part, finished, name, p, r, v, w) in bodies.iter(world) {
        let key = match (part, finished, name) {
            (Some(part), ..) => format!("part {:08}", part.serial),
            (_, Some(done), _) => format!("finished {:08}", done.serial),
            (.., Some(name)) => format!("body {name}"),
            _ => continue,
        };
        let values = [
            p.x, p.y, p.z, r.x, r.y, r.z, r.w, v.x, v.y, v.z, w.x, w.y, w.z,
        ];
        rows.push((key, values));
    }
    rows.sort_by(|a, b| a.0.cmp(&b.0));
    let kpis = line_state::<LineKpis>(world);
    let summary = format!("{} {} {}", kpis.completed, kpis.scrapped, kpis.avg_wip);
    let bytes = rows
        .iter()
        .flat_map(|(key, values)| {
            key.bytes()
                .chain(values.iter().flat_map(|v| v.to_le_bytes()))
                .collect::<Vec<_>>()
        })
        .chain(summary.bytes());
    bytes.fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3)
    })
}
```

```rust
#[test]
fn the_physical_twin_is_the_same_twice_and_whatever_the_slicing() {
    let first = run(7, 64, 5);
    assert_eq!(run(7, 64, 5), first, "the same run, again");
    assert_eq!(run(7, 1, 5), first, "one step per update");
    assert_eq!(run(7, 3840, 5), first, "a minute per update");
    assert_ne!(run(8, 64, 5), first, "another seed");
}
```

Five minutes of the physical twin give the same state to the last bit twice, at one step
per update, sixty-four, or a minute of steps per update; another seed gives another state.

### Physics state in scenarios

The core owns the lists of what a scenario saves (Chapter 3), and the core does not know
Avian. A resource lets other plugins add to the lists by type id:

```rust
/// Components that plugins outside the core add to a scenario: the
/// physical mode saves where its bodies are and how fast they move (Volume
/// 2, Chapter 11). The core does not know their types; it keeps their ids.
#[derive(Resource, Debug, Default, Clone)]
pub struct SavedExtras {
    components: Vec<TypeId>,
}

impl SavedExtras {
    /// Saves `T` too, on the model's entities that have it.
    pub fn allow<T: Component>(&mut self) -> &mut Self {
        let id = TypeId::of::<T>();
        if !self.components.contains(&id) {
            self.components.push(id);
        }
        self
    }
}

/// The components a scenario saves: the model's, and the extras that
/// plugins asked for.
pub fn saved_components_with(extras: Option<&SavedExtras>) -> WorldFilter {
    extras
        .into_iter()
        .flat_map(|extras| extras.components.iter())
        .fold(saved_components(), |filter, id| filter.allow_by_id(*id))
}
```

The physical transport adds what a part on a belt needs:

```rust
// A scenario saved in the physical mode keeps where every part is
// and how fast it moves (Chapter 11).
app.world_mut()
    .get_resource_or_init::<SavedExtras>()
    .allow::<Position>()
    .allow::<Rotation>()
    .allow::<LinearVelocity>()
    .allow::<AngularVelocity>();
```

and builds the belts of a loaded line with the parts where they were, moving as they
moved, instead of lining them up at the stop:

```rust
// Parts already on the conveyor: a scenario saved in the physical
// mode put them back where they were, moving as they moved
// (Chapter 11); the initial work in progress, or a scenario saved
// in the discrete mode, waits in a queue at the stop. The barrier
// decides again which of them has arrived.
for (k, carried) in conveyor.load.iter_mut().enumerate() {
    carried.arrived_at = None;
    let mut part = commands.entity(carried.part);
    match saved.get(carried.part) {
        Ok((position, part_rotation, linear, angular)) => {
            part.insert(part_body(entity, position.0, part_rotation.0));
            part.insert((
                linear.copied().unwrap_or_default(),
                angular.copied().unwrap_or_default(),
            ));
        }
        Err(_) => {
            let along = length - PART_SIZE.x * (k as f32 + 0.5);
            let center = path.at(along.max(ENTRY_M)) + up * PART_SIZE.y / 2.0;
            part.insert(part_body(entity, center, rotation));
        }
    }
}
```

No `Transform` is needed here: the twin's parts get their whole body from `part_body`,
with a transform made from the saved pose. Nor a joint: the robot cell is not saved. A
loaded line gets a new cell at home, with empty belts; the finished parts on the old exit
belt had been counted when the line completed them, and the cell's state matters to the
line only through those few parts. A scenario saved in the physical mode loads only into
the physical mode, because the step is part of the line's structure hash (Chapter 3), and
the discrete mode refuses it with "saved for another line".

The headless binary no longer refuses `--physical` with a scenario. Half an hour, saved:

```sh
cargo run -p twin2-app --bin twin2-headless -- --hours 0.5 --seed 42 --report --physical --save half.scn.ron
cargo run -p twin2-app --bin twin2-headless -- --hours 0.5 --report --physical --scenario half.scn.ron
```

```text
Scenario saved to half.scn.ron: run 1 at 0.5 h, format 1

Plant line1: Line 1 - pump housings, 5 stations, loaded in 0.01 s
Physical mode: conveyors as belts in Avian, 64 steps/s
Scenario half.scn.ron: "half", run 1 at 0.5 h, format 1
Simulated 0.5 h (seed 42) in 10.60 s of wall time: 170x real time

Line KPIs after 1.0 h
  output        63 good, 1 scrapped, 1 failures
  throughput    63.0 parts/h
  lead time     7.3 min (average)
  WIP           10 now, 8.36 average
  line OEE      86.6 %
  Little's law  L = 8.36, lambda * W = 7.65

station   avail   perf   qual    OEE   util starved blocked fails
Saw       90.0%  72.2% 100.0%  65.0%  70.1%    0.0%   19.9%     1
Mill     100.0%  85.2% 100.0%  85.2%  96.0%    4.0%    0.0%     0
Drill    100.0%  69.8% 100.0%  69.8%  80.0%   20.0%    0.0%     0
Wash     100.0%  55.1% 100.0%  55.1%  62.3%   37.7%    0.0%     0
Inspect  100.0%  48.0%  98.4%  47.2%  55.5%   44.5%    0.0%     0

Hourly KPIs written to twin2_kpis.csv
```

The second half hour, in a new process, from the file, ends with the uninterrupted hour's
numbers to the last digit of the report: 63 good parts, one scrapped, a lead time of 7.3
minutes, an average WIP of 8.36, and the same table for every station. The physics state
was restored closely enough that no part reached a station a tick earlier or later. Branches
work in the physical mode too, eight of them on as many threads:

```sh
cargo run -p twin2-app --bin twin2-headless -- --branches 8 --hours 0.5 --physical --scenario half.scn.ron
```

```text
Plant line1: Line 1 - pump housings, 5 stations
Scenario half.scn.ron: "half", run 1 at 0.5 h, format 1
8 branches of 0.5 h, branch seeds 1 to 8, in 96.1 s of wall time
  good parts      mean   29.1, sd   4.5, min   22.0, max   33.0
  failures        mean    0.6, sd   0.5, min    0.0, max    1.0
  lead time, min  mean    9.0, sd   1.3, min    7.9, max   11.3
```

Eight half hours took 96 seconds side by side, more than they would one after another (a
half hour takes 11): every branch's physics shares Avian's one compute pool. The
calibration below runs its physical seeds in sequence for that reason.

### enhanced-determinism, decided

`twin2-physics` and `twin2-app` get a feature `enhanced-determinism` that switches on
Avian's:

```toml
[features]
# Avian's cross-platform deterministic math (Volume 2, Chapter 11): off by
# default. Results agree across operating systems and processors only with
# it, and differ in the last bits from a build without it.
enhanced-determinism = ["avian3d/enhanced-determinism"]
```

It is off by default. The twin's tests run on one machine and compare runs of one build,
and a twin that sends its signals to a real plant never needs a bit-identical twin on
another platform. A build that must agree across platforms, CI on several systems or a
scenario shared between an engineer's laptop and a server, turns it on, and must then use it
everywhere: a scenario's physics, continued in a build with the feature, is not the run that
saved it. Volume 3, Chapter 15, where several users share one simulation, builds on this
decision; it does not need the feature either, because one process runs the physics and the
others receive its results.

### Calibrating the discrete mode

The two modes check each other: an hour of Line 1 with seed 42 gives the same KPIs in
both (Chapters 8 and 9). The conveyors need no calibration for that: the physical mode
sets each belt's speed from the conveyor's `transit_s`, and a free part arrives on time
to the hundredth of a second (Chapter 8). The agreement also rests on something Line 1
happens to have: its last station finishes a part a minute, and the robot cell after it
needs four seconds a part, so the cell never makes the line wait. The discrete mode knows
nothing of the cell, and on Line 1 it does not need to.

On a faster line it does. `line1-fast` is Line 1 for a smaller housing, each step about
twelve times as fast, so a part leaves the line every four seconds or so, about as fast
as the cell packs them. In the physical mode the exit belt fills, and the last station
waits for it; the discrete mode sends every finished part into nothing, and reports a
line that does not exist. Running the arm and its belts in the discrete mode would make it
the physical mode. What it can have is a model of what the cell does to the line, with
parameters measured in the physical mode, as a station's cycle time is a distribution
fitted to measurements. Seen from the line, the cell is a short conveyor and a server: a
finished part rides the exit belt for a while before the cell can take it, the cell takes
one part at a time and needs a while for each, and the last station must hold its part
while too many finished parts wait. Four numbers, in the line file's `[cell]` table:

```rust
/// The cell after the line, as the discrete mode models it.
#[derive(Reflect, Debug, Clone, Copy, PartialEq)]
pub struct CellConfig {
    /// How long a finished part rides the exit belt before the cell can
    /// take it, on a free belt, in seconds.
    pub transit_s: f32,
    /// Mean time the cell needs for one part, from the moment it starts on
    /// it until it is ready for the next, in seconds.
    pub cycle_s: f32,
    /// Coefficient of variation of that time.
    pub cycle_cv: f32,
    /// How many finished parts may wait for the cell before the line's
    /// last station must hold its part.
    pub buffer: u32,
}

/// On the line's last station, in the discrete mode: the cell's queue.
#[derive(Component, Reflect, Debug, Default, Clone, PartialEq)]
#[reflect(Component)]
#[type_path = "twin"]
#[require(LineExit)]
pub struct DiscreteCell {
    /// The finished parts waiting for the cell, on the exit belt or at its
    /// end: when each can be taken, in the order they left the line.
    pub waiting: VecDeque<f64>,
    /// When the cell is done with the part it works on, if any.
    pub busy_until_s: Option<f64>,
    /// Parts the cell has finished.
    pub packed: u32,
}

/// The cell's service times: a stream of its own (Volume 2, Chapter 2).
#[derive(Component, Reflect, Clone, Debug, PartialEq, Deref, DerefMut)]
#[reflect(Component)]
#[type_path = "twin"]
pub struct CellRng(pub ChaCha8Rng);
```

The model runs after the tick's transfers, in the discrete mode only; the physical mode
takes it off the last station and builds the robot cell instead:

```rust
/// After the tick's transfers: every part the line completed rides onto the
/// exit belt; the cell finishes its part when its time is up, and starts on
/// the first one waiting once it has reached the belt's end; the last
/// station is blocked while `buffer` parts wait, as `LineExit` blocks it in
/// front of the physical cell's exit belt. With totes (Chapter 12), the
/// cell packs into the tote at the dock, and holds its part while there is
/// no room.
pub(crate) fn run_discrete_cells(
    config: Res<LineConfig>,
    line: Single<&SimClock, With<ProductionLine>>,
    mut completed: MessageReader<PartCompleted>,
    mut cells: Query<(
        &mut DiscreteCell,
        &mut CellRng,
        &mut LineExit,
        Option<&mut ToteDock>,
    )>,
) {
    let arrived = completed.read().count();
    let Some(params) = config.cell else {
        return;
    };
    let now = line.now_s;
    for (mut cell, mut rng, mut exit, mut dock) in &mut cells {
        for _ in 0..arrived {
            cell.waiting.push_back(now + f64::from(params.transit_s));
        }
        let room = match (&dock, &config.vehicles) {
            (Some(dock), Some(vehicles)) => dock.has_room(vehicles),
            _ => true,
        };
        if room && cell.busy_until_s.is_some_and(|done| now >= done) {
            cell.busy_until_s = None;
            cell.packed += 1;
            if let (Some(dock), Some(vehicles)) = (dock.as_mut(), &config.vehicles) {
                dock.pack(vehicles, now);
            }
        }
        let ready = cell.waiting.front().is_some_and(|at| *at <= now);
        if cell.busy_until_s.is_none() && ready {
            cell.waiting.pop_front();
            let cycle = sample_lognormal(&mut rng.0, params.cycle_s, params.cycle_cv);
            cell.busy_until_s = Some(now + f64::from(cycle));
        }
        let blocked = cell.waiting.len() >= params.buffer as usize;
        if exit.blocked != blocked {
            exit.blocked = blocked;
        }
    }
}
```

The buffer acts through the same `LineExit` component the physical exit belt sets
(Chapter 9), so the last station is blocked in both modes by the same mechanism, and its
`blocked` share in the KPIs means the same in both. A test checks the model alone, with a
cell slow enough to decide the throughput:

```rust
#[test]
fn a_slow_cell_after_the_line_blocks_the_last_station() {
    let run = |cell: Option<CellConfig>| {
        let mut app = test_app(LineConfig {
            seed: 7,
            cell,
            ..default()
        });
        run_hours(&mut app, 4.0);
        let world = app.world_mut();
        let mut stations = world.query::<(&Station, &StationStats)>();
        let last_blocked_s = stations
            .iter(world)
            .find(|(station, _)| station.index == 4)
            .map(|(_, stats)| stats.blocked_s)
            .unwrap();
        (kpis(&app), last_blocked_s)
    };
    let (free, free_blocked) = run(None);
    // A cell that needs two minutes a part, behind a belt of 5 s and a
    // buffer of three: it decides the throughput, 30 parts an hour.
    let slow = CellConfig {
        transit_s: 5.0,
        cycle_s: 120.0,
        cycle_cv: 0.0,
        buffer: 3,
    };
    let (held, held_blocked) = run(Some(slow));
    assert_eq!(free_blocked, 0.0);
    assert!(held_blocked > 2.0 * 3600.0, "{held_blocked}");
    let rate = held.completed as f64 / 4.0;
    assert!((29.0..=31.5).contains(&rate), "{rate} parts an hour");
    assert!(free.completed > held.completed + 50);
}
```

`twin2-calibrate`, a binary of `twin2-app`, measures the parameters. It runs the plant's
line in the physical mode for several seeds, one after another, as the branches showed it
should, and records two times for every part:

```rust
/// What the calibration measures of the robot cell, in the physical mode.
#[derive(Resource, Default)]
struct CellTimes {
    /// For each finished part: from the moment it left the line to the
    /// moment the barrier at the pick spot first saw it.
    transits: Vec<f64>,
    /// For each part the cell took: from the moment its sequence left
    /// `WaitPart` for `Down` to the moment the arm, sent back to the pick
    /// spot, reported itself there, ready for the next part, or started on
    /// a part that was already waiting.
    services: Vec<f64>,
    left_line: HashMap<Entity, f64>,
    started_s: Option<f64>,
    last: Option<Step>,
}

fn measure_cell(
    line: Single<&SimClock, With<ProductionLine>>,
    cells: Query<(&PickPlaceCell, &Sequence)>,
    readings: Query<&Reading>,
    barriers: Query<&CollidingEntities>,
    new_parts: Query<Entity, Added<Finished>>,
    mut times: ResMut<CellTimes>,
) {
    let now = line.now_s;
    for part in &new_parts {
        times.left_line.insert(part, now);
    }
    let Some((cell, sequence)) = cells.iter().next() else {
        return;
    };
    if let Ok(at_pick) = barriers.get(cell.pick_barrier) {
        for part in at_pick.iter() {
            if let Some(left) = times.left_line.remove(part) {
                times.transits.push(now - left);
            }
        }
    }
    match (times.last, sequence.step) {
        // A pick starts. If the last one has not ended yet, the arm came
        // back to a part that was already waiting: this start is its end.
        (Some(Step::WaitPart), Step::Down) => {
            if let Some(started) = times.started_s.take() {
                times.services.push(sequence.since_s - started);
            }
            times.started_s = Some(sequence.since_s);
        }
        (_, Step::Fault) => times.started_s = None,
        _ => {}
    }
    if let (Step::WaitPart, Some(started)) = (sequence.step, times.started_s)
        && let Ok(arm) = readings.get(cell.signals.arm)
        && arm.value.to_f64() == position::PICK
    {
        times.services.push(arm.at_s - started);
        times.started_s = None;
    }
    times.last = Some(sequence.step);
}
```

The first version measured less, and the comparison at the end showed it. It timed the
service from `Down` back to `WaitPart`, and had no transit: the cell was a server behind a
buffer of three. With that model, the discrete line's last station was never blocked;
in the physical mode it was blocked 38% of the time. Two things were missing. The sequence
enters `WaitPart` as soon as the part is set down, while the arm still swings back to the
pick spot, and that swing belongs to the service. And a finished part rides the exit belt
for about five seconds, counting against the buffer, before the cell can take it: the
cell is a conveyor and a server, not a server alone. A second version measured both and
recorded only 41 services in eight hours: with parts waiting, the arm goes from one part
straight to the next, and never reports itself at the pick spot with the sequence in
`WaitPart`. Now the start of a pick also ends the service before it.

The fit is short, and then the discrete mode runs the same seeds without the cell and with
it:

```rust
// The physical mode measures the cell: the exit belt's transit on a
// free belt (the shortest of them), and the cell's service...
let physical = run_seeds(&config, &options, true);
let transits: Vec<f64> = physical.iter().flat_map(|r| r.transits.clone()).collect();
let services: Vec<f64> = physical.iter().flat_map(|r| r.services.clone()).collect();
let (_, _, transit, slowest) = summary(&transits);
let (mean, sd, min, max) = summary(&services);
let cell = CellConfig {
    transit_s: transit as f32,
    cycle_s: mean as f32,
    cycle_cv: (sd / mean) as f32,
    buffer: twin2_physics::robot_cell::EXIT_CAPACITY,
};
println!(
    "The exit belt, {} parts: {transit:.2} s on a free belt, up to {slowest:.2} s",
    transits.len()
);
println!(
    "The robot cell, {} parts: service {mean:.2} s mean, sd {sd:.2} s, \
     {min:.2} to {max:.2} s",
    services.len()
);
// ...and the discrete mode runs the same seeds without and with it.
let without = run_seeds(&config, &options, false);
let calibrated = LineConfig {
    cell: Some(cell),
    ..config.clone()
};
let with = run_seeds(&calibrated, &options, false);
```

The transit is the shortest one measured, a part on a free belt, as Chapter 8's free
travel: the model's queue adds the waiting itself, and the mean of the measured transits
would count it twice. The service is a mean and a coefficient of variation, as a station's
cycle time. The buffer is not measured at all: it is a constant of the cell, the exit
belt's capacity in its control.

```sh
cargo run -p twin2-app --bin twin2-calibrate -- --plant line1-fast --out crates/twin2-app/assets/plant/line1-fast-calibrated.line.toml
```

```text
Plant line1-fast: Line 1 - small housings; 8 seeds of 1 h each
The exit belt, 6196 parts: 4.88 s on a free belt, up to 10.67 s
The robot cell, 6184 parts: service 4.38 s mean, sd 0.22 s, 3.64 to 5.59 s

mode, mean of 8 seeds    parts/h   lead time   WIP   last station   wall time
                                       [min]          blocked [%]    per run [s]
physical                       776 +- 63     1.95   26.1         38.2         37.592
discrete, no cell              877 +-113     0.98   14.9          0.0          4.288
discrete, calibrated cell      775 +- 62     1.95   26.1         38.3          4.299

# The robot cell after the line, measured in the physical mode by
# twin2-calibrate: 6184 parts, 8 seeds of 1 h.
[cell]
transit_s = 4.875
cycle_s = 4.382
cycle_cv = 0.050
buffer = 3
written to crates/twin2-app/assets/plant/line1-fast-calibrated.line.toml
```

![Calibrating the discrete mode. The physical mode runs the line with the robot cell for eight seeds and measures, per part, the exit belt's transit and the cell's service; the fit becomes the line file's `[cell]` table; the discrete mode runs the same seeds with it, and the KPIs of both are compared.](../images/ch11-calibration.svg)

The first full run of this program, with Line 1's half-second tick, found one more fault,
and this one was in the discrete mode itself. With the calibrated cell, the discrete line
made 730 parts an hour, against 775 in the physical mode: the model of the cell was now
slower than the cell. The model counts a cycle down tick by tick (Chapter 7) and ends it
at the first tick at or after its time, so a half-second tick rounds every cycle up: the
cell's 4.39-second service took 4.5 or 5 seconds, and every station's cycle ended on the
next half second. Line 1, whose cycles last a minute, loses a fraction of a percent to
that; a line with three-second cycles loses six percent of its throughput, with or without
the cell. The physical mode never had the fault, because it replaces a step longer than
1/30 s with 1/64 s (Chapter 7). So `line1-fast` sets the physical step in its line
file, for both modes:

```toml
# The physical mode's step, 1/64 s, in the discrete mode too. The model ends
# a cycle at the first tick at or after its time, so Line 1's half-second
# tick would round every three-second cycle up, and cost this line six
# percent of its throughput; at the physical step the two modes differ only
# in how they move parts (Chapter 11).
step_s = 0.015625
```

At the same step, the two modes differ only in how they move parts, and the table above
is the result. Without the cell, the discrete mode overstates the throughput by an eighth,
halves the lead time and cuts the work in progress by two fifths: it describes a line
whose parts leave into nothing. With the calibrated cell it agrees with the physical mode
on every column, within a part an hour, a hundredth of a minute and a few tenths of a
percent, far inside the spread between seeds. The `line1-fast-calibrated` plant is that file; `--plant
line1-fast-calibrated` runs it in either mode.

The step also costs the discrete mode most of its speed: an hour took 0.15 seconds at a
half-second tick, and takes 4.3 seconds at 1/64 s, about thirty times as long; the
physical mode takes 38. The discrete mode is still the one for studies of months and many
seeds, because its runs are independent and can use every core at once (Chapter 3's
branches), while physical runs share Avian's compute pool. But its speed comes from the
tick, and the tick is only harmless while it is short against every time in the model.

The calibration holds as long as the cell does. A faster arm profile, a longer exit belt
or another part changes what the cell does to the line, and the physical mode measures it
again: eight hours of it took five minutes here. The model leaves out the cell's faults:
the discrete cell never stops, and a study of the cell's availability needs the physical
mode, or fault rates measured the same way. And the `buffer` comes from the cell's
control, not from the measurement. The physical gate also holds the line while a part
still covers the belt's entry, which the model leaves out; on this line, that made no
difference the table can show.

## When not to chase determinism

- **Interactive design work.** A run that differs in the last bit harms no one, and
  nobody replays a drag of a mouse.
- **Batch studies on one machine.** Same-machine determinism is enough; skip the feature
  and keep the tests that check what you rely on.
- **Several users with one authority** (Volume 3, Chapter 15). Clients that display what
  the authority computed need no determinism of their own.
- **Across versions.** Never promise it. This volume was written on the commit that
  ported Avian to Bevy 0.20 and moved to the 0.8.0 release seven pull requests later.
  Every hash in this chapter stayed the same, and so did the scenarios and the twin's
  hour with seed 42; what changed was Chapter 7's chute at its coarsest steps, Chapter
  9's arm with too few substeps, a tenth of a second in Chapter 19's fault suite, and
  the extremes of the calibration, whose means over eight seeds did not move. The next
  release may change every hash; the KPIs over many seeds should not.

## Common pitfalls

- **Comparing after the same number of updates.** Compare at the same step; the first
  update of a `FixedTimesteps` app runs none.
- **One random stream for everything.** Adding a sensor changes where every part lands.
  Give every source of variation a stream keyed on a name.
- **Trusting the order you wrote.** Two systems without an order run in the schedule's
  order, not in yours. Chain them.
- **Golden hashes at the wrong level.** A hash from another platform matches only with
  `enhanced-determinism`, and a hash from another version never.
- **A snapshot without velocities.** It restores a plant at rest, and kinematic machines
  stopped.
- **A snapshot without transforms.** A loaded body keeps the default transform that
  `RigidBody` requires, and the next step moves it there.
- **A loaded joint.** In Avian 0.8, it names the bodies of the process that saved it. Save what the joint stands for, and rebuild it.
- **Colliders rebuilt in the first step.** Rebuild them before it, or the first step works
  with bodies that have no mass properties yet.
- **A discrete tick long against the cycles.** Every cycle ends on the next tick, so a
  half-second tick slows a line of three-second cycles by several percent, and a
  calibration against the physical mode measures the tick, not the model.
- **Calibrating what you measured, not what the line sees.** A server alone was the first
  model of the cell, and it never blocked the line; the part's ride on the exit belt was
  half of what the cell does to it.

## Summary

- Reproducibility comes in levels: one machine, across platforms with
  `enhanced-determinism`, never across versions.
- Measured on one machine, the physical simulation did not depend on the slicing of steps
  into updates, on the order of spawning or on the number of threads. It did depend on a
  stream shared with another source of variation, and on the order of two unordered
  systems, which the schedule chose, not the source.
- `enhanced-determinism` swaps the platform's math functions for `libm`: results differ
  from a build without it, should agree across platforms with it (one machine could not
  check that), and cost nothing measurable.
- Draw every physical variation from a stream of its own, keyed on a name.
- Test with hashes at the level they were computed at, with invariants everywhere, and
  with statistics across versions.
- A snapshot keeps positions, velocities and transforms; colliders and joints are rebuilt
  from what they stand for; contact caches are lost, and a restored run stays within a
  millimeter for seconds.
- The twin's physical scenarios restore its parts in motion and give the same KPIs as an
  uninterrupted run.
- A discrete model of the robot cell, a conveyor and a server measured in the physical
  mode, gives the physical mode's KPIs within a part an hour, at nine times its speed;
  without it, the discrete mode describes a line that does not exist. Both modes must run
  at a step that is short against the model's cycles.

## Exercises

1. **A golden hash.** Add a test to the chapter's crate that compares the minute's hash
   with a value written in the test, and run it with and without `enhanced-determinism`.
   What would CI need to check it on Linux and Windows?
   *Hint:* two expected values, chosen by `cfg!(feature = "enhanced-determinism")`; a
   matrix job with one runner per platform.
2. **Every legal order.** Apply Volume 1, Chapter 14's schedule shuffling to the belt scene:
   build its `FixedUpdate` with the systems in random orders consistent with their
   constraints, and check that the hash does not change. Then remove the `.chain()` that
   orders `feed` and `take`.
   *Hint:* the chain is in `BeltScene::build`; `take` despawns a part `feed` may be
   placing behind.
3. **Sleep in the snapshot.** Save the snapshot later, when the queue has settled and its
   bodies sleep, with and without the `Sleeping` component. What does a loaded `Sleeping`
   do to a body that has no island yet?
   *Hint:* try saving at eight seconds; look for warnings in the log.
4. **The robot cell in a scenario.** Save the twin's robot cell too: its sequence, the arm's
   joint angles and the part in its cup. What must be rebuilt, and in which order?
   *Hint:* the arm's links are bodies with poses; the grip is Chapter 9's `GripOf`, saved as
   data like this chapter's `Grip`.
5. **Calibrate the belts.** Give the line file belt speeds instead of transit times, and let
   `twin2-calibrate` measure each conveyor's transit time in the physical mode, including
   the time the next part needs to move up to the stop after a station takes the front one.
   *Hint:* `Carried::entered_at` and `arrived_at` give each part's transit; average them per
   conveyor over the parts that arrived at a free stop.
6. **The longest step.** Find the longest step at which the calibrated discrete mode stays
   within one percent of the physical mode's throughput on `line1-fast`, and how fast it
   runs an hour there.
   *Hint:* change `step_s` in the calibrated line file and run `twin2-headless` over the same
   seeds; the physical mode keeps 1/64 s for any step longer than 1/30 s, so its row does
   not change. A cycle loses about half a step on average.
