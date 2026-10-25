# Chapter 8 · Material Flow: Conveyors, Sensors and Collision Events

In Volume 1's twin, the conveyor between Saw and Mill is a queue with room for four
parts and a transit time of twenty seconds. A part gets on, waits its twenty seconds,
and is then available to Mill; the 3D view slides it along the belt so that the
arithmetic looks like motion. The model never knows where a part is. For throughput
and lead time it does not need to.

Other questions need positions. How closely can parts follow each other before the
light barrier at a transfer stops seeing the gaps between them? When Mill stops and
parts keep arriving, do they line up against the stop, push each other off the belt,
or jam at the transfer? How many does the belt hold, and how hard do they push the
stop? In the physical mode of the twin, a belt carries parts as rigid bodies, its
capacity follows from its length and the size of the parts, and a part arrives when it
enters a sensor at the end of the belt, as it does on the real line.

That sensor is the center of this chapter. A light barrier becomes a collider that
detects but does not push, Avian reports what enters and leaves it as collision
events, and Chapter 6's signal model turns its state into readings. Along the way the
twin gets its most important refactoring: stations stop knowing how parts reach them,
so a queue and a physics engine can take turns as the transport. The chapter's
programs are in `code/crates/ch08-material-flow`; the belts and barriers they share
with the twin are a new module of `twin2-physics`, `flow`.

**In this chapter you will learn:**

- three ways to model a belt, and how a static body with a collision hook becomes a
  moving surface
- why a part at rest on a belt can miss the belt's new speed, and what to do about it
- how a sensor collider stands in for a light barrier, and why its collision layers
  must be explicit
- how collision events arrive as messages and as observed events, which of the two
  misses a despawned part, and when exactly a barrier sees a part
- how to turn a barrier's contacts into a reading with a device time and a quality
- how accumulation, back pressure and capacity emerge when parts are bodies, and how
  to measure the force on a stop
- how the twin separates stations from transport, so a queue or Avian moves its parts

> [!NOTE]
> **Avian 0.8.** Two of the behaviors this chapter works around, hook flags inserted
> after a collider and the meaning of a contact's `normal_impulse`, are those of Avian
> 0.8.0, the release this volume uses; a later release may change them.

## A belt in a physics engine

A real belt is a loop of fabric or rubber pulled by a drive drum, and parts ride on it
by friction. Simulating the loop itself, as a chain of links, would be expensive and
pointless. What matters to the parts is only the top surface: it stays where it is,
and it moves at the belt's speed. There are three ways to model that:

| Approach | How it works | Strength | Weakness |
|---|---|---|---|
| Moving surface | a static belt whose contacts carry a surface speed | parts slip, queue and jam as on a real belt | belt speed changes need care |
| Driven parts | a system sets the velocity of every part on the belt | full control, easy curves | fights the solver when parts collide |
| Parts on a path | parts are kinematic and follow the belt | cheap, exact transit times | no slip and no jams on the belt |

This chapter uses the first. It is the only one in which the line's troubles (slip,
back pressure, jams) emerge from the physics instead of being written into the model,
and they are exactly what the physical mode exists to show.

### A surface that moves

How can a body move its surface without moving? A kinematic belt with a velocity
would carry parts, but it would travel away with them. Avian's answer is contact
modification. Between computing the contacts of a pair and handing them to the
solver, the narrow phase calls user hooks, and a hook may change each contact
manifold, including its `tangent_velocity`: the speed at which the two surfaces should
slide past each other along the contact plane. Set it to the belt's speed, and the
solver's friction drags the part toward that speed, as a real belt would, while the
belt is a static body that never moves. Avian's own `conveyor_belt` example works this
way; the building block in `twin2-physics/src/flow.rs` is:

```rust
/// A belt: the top surface of this body moves at `speed` (m/s) along the
/// body's local `x` axis and carries what rests on it by friction. The body
/// itself stays where it is; usually it is `RigidBody::Static`.
///
/// Spawn it in one bundle with its collider. Avian reads the collider's
/// hook flags when it adds the collider to its tree, and in Avian 0.8,
/// inserting `ActiveCollisionHooks` later updates only the pair filter: a
/// belt added to an existing collider would never move.
#[derive(Component, Debug, Clone, Copy, PartialEq)]
#[require(ActiveCollisionHooks::MODIFY_CONTACTS)]
pub struct Belt {
    pub speed: f32,
}

/// The collision hooks that move the surfaces of belts. Read-only access
/// only: Avian may call hooks from several threads at once.
#[derive(SystemParam)]
pub struct BeltHooks<'w, 's> {
    belts: Query<'w, 's, (&'static Belt, &'static Rotation)>,
}

impl CollisionHooks for BeltHooks<'_, '_> {
    /// Called in the narrow phase for every contact pair with a belt, after
    /// the contacts are found and before the solver uses them.
    fn modify_contacts(&self, contacts: &mut ContactPair, _: &mut Commands) -> bool {
        // A manifold's `tangent_velocity` is the second collider's surface
        // velocity relative to the first's.
        let (belt, rotation, sign) =
            if let Ok((belt, rotation)) = self.belts.get(contacts.collider2) {
                (belt, rotation, 1.0)
            } else if let Ok((belt, rotation)) = self.belts.get(contacts.collider1) {
                (belt, rotation, -1.0)
            } else {
                return true;
            };
        let surface = sign * belt.speed * (rotation.0 * Vec3::X);
        for manifold in &mut contacts.manifolds {
            manifold.tangent_velocity = surface;
        }
        // Keep the contact.
        true
    }
}
```

Hooks are a system parameter: a struct that derives `SystemParam`, with read-only
queries and resources only, because Avian may call them from several threads at once.
The `CollisionHooks` trait has two methods. `filter_pairs` runs in the broad phase and
may reject a pair before its contacts are computed; `modify_contacts` runs in the
narrow phase with the pair's `ContactPair`, and returns whether to keep it. This one
finds out which of the two colliders is a belt, turns the belt's local `x` axis into
world space with its `Rotation`, and writes the surface velocity into every manifold.
The sign matters: a manifold's tangent velocity is the second collider's surface
relative to the first's.

Two rules govern hooks. Avian takes one set of hooks per app, given to its plugins when
they are built, so a library cannot install them for you. Every program of this
chapter builds Avian as the windowed one does:

```rust
fn main() {
    App::new()
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: "Belts and barriers".into(),
                resolution: (1280, 720).into(),
                ..default()
            }),
            ..default()
        }))
        .add_plugins((
            // The belts' surfaces move through collision hooks.
            PhysicsPlugins::default()
                .with_length_unit(LENGTH_UNIT)
                .with_collision_hooks::<BeltHooks>(),
            FlowPlugin,
            PhysicsDebugPlugin,
            // Chapter 6's signal layer, with the simulation as source.
            SignalsPlugin::default(),
            SimulationSourcePlugin,
            TransferCellPlugin,
        ))
        .insert_gizmo_config(
            PhysicsGizmos::default().without_axes(),
            GizmoConfig::default(),
        )
        .add_systems(Startup, (spawn_view, spawn_panel))
        .add_systems(Update, (decorate_slabs, keys, show_panel))
        .run();
}
```

And hooks run only for pairs in which one collider asks for them, with the
`ActiveCollisionHooks` component. `Belt` requires it, so a belt asks by being a belt,
on one condition: spawn the `Belt` in the same bundle as its collider. Avian copies a
collider's hook flags into its spatial tree when it adds the collider there, and in
Avian 0.8, inserting `ActiveCollisionHooks` later updates only the flag for pair
filtering. A `Belt` inserted on an existing collider carries nothing, and
nothing says why: the twin's first belts were built that way, and its parts sat still.

### Friction does the carrying

A part set on the belt at rest is accelerated by friction alone. The housing's
coefficient of 0.5 and the belting's 0.6 combine, as Chapter 7 explained, to their
average, so the part accelerates at $\mu g \approx 5.4$ m/s², reaches 0.3 m/s after
56 ms and has slipped 8 mm by then. From there on it rides at the belt's speed. Friction
also limits what a belt can do: a part held at a stop slips on the belt with the force
$\mu m g$, 6.5 N for the 1.2 kg housing, and pushes the stop with it. That is where back
pressure comes from.

The drive is an actuator in Chapter 6's sense: its command is a speed, its feedback
the speed reached. The chapter's cell ramps the belt toward the commanded speed at
0.5 m/s² and integrates the encoder on its drum from the same speed. `Belt::speed` is
the plant's state, and the hook reads it whenever it runs.

### When the belt stops

Whenever it runs: the barrier lab of the next sections, `ch08_barrier_lab`, stops a
belt with parts on it, waits two seconds, and starts it again:

```text
  8.00  belt stops: part 2 at 1.892 m
 10.00  3 of 3 parts asleep; belt starts again, no wake-up
 12.00  part 2 still at 1.905 m; belt wakes its load
 13.00  part 2 moving again, at 2.197 m
```

Started again at 10 s, the belt carried nothing. Two of Avian's optimizations meet
here. Bodies that rest for half a second (`TimeToSleep`) go to sleep, and Avian calls
hooks only for pairs in which at least one body is neither static nor sleeping: for a
part on a static belt, never once it sleeps. Waking the parts is not enough, though. A
first version of this code woke them, and they fell asleep again without moving. The
second optimization is contact recycling. When two bodies have barely moved relative to
each other since their contacts were last computed, by less than
`NarrowPhaseConfig::recycle_distance` (0.05 length units, 5 mm here), the narrow phase
reuses the old contacts with updated depths and skips everything after, the hooks
included. A part at rest on a static belt never moves relative to it, so it keeps the
surface speed of the step in which it came to rest: zero, for a belt that stopped. The
reverse is just as wrong: a part held against a stop keeps the old speed when its belt
stops, and moves off at it when the stop opens.

So a belt that changes speed makes sure that everything on it sees the change:

```rust
/// Makes a belt's new speed reach everything on it. Avian calls the hooks
/// only for contacts it computes afresh: the contacts of a body that has
/// hardly moved since the last step are reused as they were (contact
/// recycling), and a sleeping body is not simulated at all. A part at rest
/// on a belt, against a stop or on a stopped belt, would keep the surface
/// speed it had when it came to rest. So a belt that changes speed drops
/// the cached contacts of its pairs and wakes the bodies it carries.
fn restart_belt_contacts(
    belts: Query<Entity, Changed<Belt>>,
    mut graph: ResMut<ContactGraph>,
    sleeping: Query<(), With<Sleeping>>,
    mut commands: Commands,
) {
    for belt in &belts {
        let edges: Vec<_> = graph
            .contact_edges_with(belt)
            .map(|edge| (edge.id, [edge.body1, edge.body2]))
            .collect();
        for (id, bodies) in edges {
            if let Some((_, pair)) = graph.get_mut_by_id(id) {
                pair.recycling_cache = None;
            }
            for body in bodies.into_iter().flatten() {
                if sleeping.contains(body) {
                    commands.queue(WakeBody(body));
                }
            }
        }
    }
}
```

It runs in `FixedPostUpdate`, in Avian's set `PhysicsSystems::First`, after every system
that may have changed a belt in `FixedUpdate`. `ContactGraph` is the resource behind
Avian's `Collisions` parameter. Its edges know every pair a collider is in, and a pair
whose `recycling_cache` is cleared is computed afresh in the next narrow phase, hook
included. `WakeBody` is Avian's command for waking a body and its island; it fails for
a body that has no island, so it is queued only for sleeping ones. With the system, the
lab's parts move again at 12 s. Parts resting in a long queue should sleep: they cost
nothing until the station takes the front part, and removing a contact wakes the
island behind it.

## Sensors: colliders that only detect

A light barrier is a sender and a receiver on either side of the belt with a beam
between them; a part interrupts the beam. A proximity switch senses metal a few
millimeters from its face. Both answer one question: is something here? A sensor
collider answers the same question. It has a shape and takes part in collision
detection, but the solver ignores it: parts pass through untouched, and Avian keeps
track of the colliders inside it.

For a light barrier, the shape is a thin box across the belt at the parts' mid-height.
A beam is a line, not a box, so this barrier switches a little early and releases a
little late; the next section measures by how much, and Chapter 10 replaces it with a
ray cast where that matters. `twin2-physics` has a component for barriers:

```rust
/// A light barrier, or a proximity switch: a sensor collider across the
/// path of the parts. Parts pass through it untouched; its state follows the
/// contacts Avian found in the last physics step. Give it the layers of
/// [`FlowLayer::barrier`] explicitly (or spawn it with [`barrier`]): a
/// required component only fills a gap, and `Collider` already requires
/// the default layers.
#[derive(Component, Debug, Clone, Copy, PartialEq)]
#[require(Sensor, CollisionEventsEnabled, CollidingEntities)]
pub struct Barrier {
    /// At least one part is inside: the beam is interrupted.
    pub interrupted: bool,
    /// When `interrupted` last changed, on the physics clock, in seconds.
    pub changed_at_s: f64,
    /// Rising edges so far. Parts that touch each other interrupt the beam
    /// once: a barrier counts gaps, not parts.
    pub edges: u32,
}

impl Default for Barrier {
    fn default() -> Self {
        Self {
            interrupted: false,
            changed_at_s: f64::NEG_INFINITY,
            edges: 0,
        }
    }
}

/// A barrier of `size` (a thin box across the parts' path) at `center`.
pub fn barrier(size: Vec3, center: Vec3, rotation: Quat) -> impl Bundle {
    (
        Barrier::default(),
        FlowLayer::barrier(),
        RigidBody::Static,
        Collider::cuboid(size.x, size.y, size.z),
        Transform::from_translation(center).with_rotation(rotation),
    )
}
```

`Sensor` makes the collider a sensor, `CollisionEventsEnabled` asks for its collision
events (next section), and `CollidingEntities` asks Avian to keep the set of colliders
touching it, updated in every narrow phase. `Barrier` requires all three; its own
fields are the raw material of a reading.

### What a barrier may see

A barrier must see parts, not the belt, its guides or a stop. That is what collision
layers are for:

```rust
/// The collision layers of material flow. Two colliders interact only if
/// each one's memberships meet the other's filters.
#[derive(PhysicsLayer, Clone, Copy, Debug, Default)]
pub enum FlowLayer {
    /// Belts, guides, stops, frames and the floor: Avian's default layer.
    #[default]
    Fixture,
    /// Parts, which touch everything.
    Part,
    /// Barriers, which see parts and nothing else.
    Barrier,
    /// A part held by a gripper (Chapter 9): it touches what a part
    /// touches, but not the gripper's cup, and barriers do not see it.
    Held,
    /// The twin's stations as bodies (Chapter 10): queries and picking see
    /// them, nothing collides with them.
    Station,
    /// Vehicles (Chapter 12): kinematic bodies that push parts they meet,
    /// and that scanners see.
    Vehicle,
}

impl FlowLayer {
    /// The layers of a part.
    pub fn part() -> CollisionLayers {
        CollisionLayers::new(FlowLayer::Part, LayerMask::ALL)
    }

    /// The layers of a part held by a gripper (Chapter 9).
    pub fn held() -> CollisionLayers {
        CollisionLayers::new(FlowLayer::Held, [FlowLayer::Fixture, FlowLayer::Part])
    }

    /// The layers of a barrier: a member of its own layer, looking at parts.
    pub fn barrier() -> CollisionLayers {
        CollisionLayers::new(FlowLayer::Barrier, FlowLayer::Part)
    }
}
```

Every collider has `CollisionLayers`: the layers it belongs to and the layers it
interacts with. Two colliders interact only if each one's memberships meet the other's
filters, so a barrier that belongs to `Barrier` and filters `Part` sees parts and
nothing else. Parts get `FlowLayer::part()`, and everything else keeps the default,
which the derive makes the first variant. (`Held` is for parts in a gripper, Chapter
9, and `Station` for the twin's stations as bodies, Chapter 10.)

Why not make the layers a required component of `Barrier`, like `Sensor`? Because a
required component only fills a gap, and `Collider` requires `CollisionLayers` too,
with the default value. Whichever arrives first wins. The twin's first barriers were
spawned as colliders and given their `Barrier` after that, kept the default layers, and
reported the two guides they cross as parts, forever. `barrier()` spawns the whole
bundle with explicit layers, and a component given explicitly always wins over a
required one.

## Collision events

A barrier's contacts change as parts come and go, and Avian announces every change.
`CollisionStart` says that two colliders started touching, `CollisionEnd` that they
stopped. Both are written as messages for every pair in which at least one collider has
`CollisionEventsEnabled`, and both are triggered as entity events on each collider of
the pair that has it, with `collider1` the observed entity. Volume 1, Chapter 7's choice
applies: messages for frequent events processed in bulk, observers for rare events
about one entity. Barriers change many times a minute on every belt: messages. A part
falling off a belt is rare, and only the floor needs to know: an observer on the floor.

```rust
/// A rare event about one entity: an observer. The part left the belts.
fn part_fell(
    hit: On<CollisionStart>,
    parts: Query<(), With<RigidBody>>,
    mut stats: ResMut<CellStats>,
    mut commands: Commands,
) {
    if parts.contains(hit.collider2) {
        stats.fallen += 1;
        commands.entity(hit.collider2).despawn();
    }
}
```

The barrier lab puts both to the test. One belt, 2.4 m long, carries three housings at
0.3 m/s past barrier B1 to a fixed stop, in front of which stands barrier B2, with two
observers attached when it is spawned:

```rust
fn observe_start(
    start: On<CollisionStart>,
    names: Query<&Name>,
    mut seen: ResMut<Observed>,
) {
    let other = names
        .get(start.collider2)
        .map_or("?".into(), Name::to_string);
    seen.0.push(format!("Start {other}"));
}

fn observe_end(end: On<CollisionEnd>, names: Query<&Name>, mut seen: ResMut<Observed>) {
    let other = names.get(end.collider2).map_or("?".into(), Name::to_string);
    seen.0.push(format!("End {other}"));
}
```

After every step, a reporting system in `FixedPostUpdate` reads both kinds of message
and what the observers saw, and compares them with where part 1 actually is. The script
releases the parts, stops and restarts the belt (the lines quoted earlier), lets a
station take part 1 out of B2 by despawning it, and takes part 2 out of the simulation
by disabling its body and collider:

```rust
/// What happens to the parts, step by step.
fn script(
    mut commands: Commands,
    physics: Res<Time<Physics>>,
    mut belt: Single<&mut Belt>,
    b2: Single<&CollidingEntities, With<B2>>,
    parts: Query<(Entity, &Name, &Position, Has<Sleeping>)>,
    mut steps: Local<u32>,
) {
    // The physics clock before this fixed step's physics: the state's time.
    let step = *steps;
    *steps += 1;
    let now = physics.elapsed_secs_f64();
    let at = |s: f64| step == (s * 64.0).round() as u32;
    let entry = Vec3::new(0.1, TOP + PART_SIZE.y / 2.0, 0.0);
    for (k, release) in [0.0, 2.0, 4.0].into_iter().enumerate() {
        if at(release) {
            let mut part =
                commands.spawn(part(format!("part {}", k + 1), entry, Quat::IDENTITY));
            if k == 0 {
                part.insert(Tracked);
            }
        }
    }
    let name_of = |e: Entity| parts.get(e).map_or("?".into(), |p| p.1.to_string());
    let x_of = |n: &str| {
        parts
            .iter()
            .find(|p| p.1.as_str() == n)
            .map_or(f32::NAN, |p| p.2.x)
    };
    if at(8.0) {
        belt.speed = 0.0;
        println!("{now:6.2}  belt stops: part 2 at {:.3} m", x_of("part 2"));
    }
    if at(10.0) {
        let asleep = parts.iter().filter(|p| p.3).count();
        println!(
            "{now:6.2}  {asleep} of 3 parts asleep; belt starts again, no wake-up"
        );
        belt.speed = SPEED;
    }
    if at(12.0) {
        println!(
            "{now:6.2}  part 2 still at {:.3} m; belt wakes its load",
            x_of("part 2")
        );
        commands.insert_resource(WakeBelts);
        // Mark the belt changed: the wake-up follows a change of speed.
        belt.set_changed();
    }
    if at(13.0) {
        println!("{now:6.2}  part 2 moving again, at {:.3} m", x_of("part 2"));
    }
    if at(15.0) {
        for part in b2.iter() {
            println!(
                "{now:6.2}  station takes {} out of B2 (despawn)",
                name_of(*part)
            );
            commands.entity(*part).despawn();
        }
    }
    if at(17.0) {
        for part in b2.iter() {
            println!(
                "{now:6.2}  {} taken out of the simulation (disable)",
                name_of(*part)
            );
            commands
                .entity(*part)
                .insert((RigidBodyDisabled, ColliderDisabled));
        }
    }
    if at(18.5) {
        for (entity, name, ..) in &parts {
            if name.as_str() == "part 2" {
                println!("{now:6.2}  part 2 put back at the entry (enable)");
                commands
                    .entity(entity)
                    .remove::<(RigidBodyDisabled, ColliderDisabled)>()
                    .insert((
                        Position(entry),
                        Rotation::IDENTITY,
                        LinearVelocity::ZERO,
                    ));
            }
        }
    }
}
```

```sh
cargo run -p ch08-material-flow --example ch08_barrier_lab
```

```text
-- part 1 meets barrier B1 at x = 0.800 m (0.3 m/s, 64 Hz)
step  time [s]  front  back   overlaps  contacts  messages
 137    2.1406  0.7942  0.6742        no         0
 138    2.1562  0.7989  0.6789        no         0
 139    2.1719  0.8036  0.6836       yes         1  Start
B1 interrupted, stamped 2.1562 s
 166    2.5938  0.9302  0.8102        no         1
 167    2.6094  0.9349  0.8149        no         1
 168    2.6250  0.9395  0.8195        no         1
 169    2.6406  0.9442  0.8242        no         0  End
B1 clear, stamped 2.6250 s
-- three parts, a stopped belt and a station at the stop
  7.30  B2 message: Start part 1
  7.30  B2 observer: Start part 1
  7.30  B2 interrupted, stamped 7.2812 s
...
 15.00  station takes part 1 out of B2 (despawn)
 15.02  B2 message: End 164v0 (gone)
 15.02  B2 clear, stamped 15.0000 s
 15.22  B2 message: Start part 2
 15.22  B2 observer: Start part 2
 15.22  B2 interrupted, stamped 15.2031 s
 17.00  part 2 taken out of the simulation (disable)
 17.02  B2 message: End part 2
 17.02  B2 observer: End part 2
 17.02  B2 clear, stamped 17.0000 s
 17.22  B2 message: Start part 3
 17.22  B2 observer: Start part 3
 17.22  B2 interrupted, stamped 17.2031 s
 18.50  part 2 put back at the entry (enable)
11 collision messages, 4 observed events
```

### What the events say, and what they do not

Read the second half first. The despawned part produced a `CollisionEnd` message, naming
an entity that no longer exists, and no observed event. Avian writes the message when
the collider is removed, and triggers the observed events at the end of the next physics
step, from the messages, only for colliders that still exist; by then part 1 is gone,
and there is nothing to trigger the event on. The disabled part produced both. Eleven
messages, four observed events: a count of the parts in B2 kept by its observers would
still believe part 1 is there. The barrier itself is right. `CollidingEntities` lost
part 1 the moment it was removed, B2 went clear, and when part 2, woken by the lost
contact, moved up to the stop, B2 saw it.

That gives the rule this chapter's barriers follow: derive a sensor's state from the
current contacts, a level, not from the events, which are edges. A level is right
after every step, whatever happened to the events; it is also what a PLC reads from a
real barrier every scan, deriving the edges itself. Chapter 6's layer derives edges
from levels for the same reason.

### When a barrier sees a part

The first half follows part 1 through B1, step by step. The contacts of step 139
include the part, though the step before had left it 1.1 mm short of the beam; and the
part leaves the contacts only in step 169, by which time it is 9.5 mm past it. Three of
the step's mechanics are behind this, and the diagram shows where they sit:

![Where a barrier's state comes from. Contacts are found before the solver moves the bodies, so the barrier's level after step N describes the positions at its start, t(N-1); the systems of the next fixed step read it.](../images/ch08-barrier-step.svg)

Avian finds contacts in its broad and narrow phases, before the solver moves the
bodies, so the contacts of a step describe the positions the previous step left. The
narrow phase also counts colliders closer than its contact tolerance as touching:
0.02 length units, 2 mm here. And on the way out, contact recycling keeps the old
contact one step longer: with recycling switched off (`recycle_distance` set to zero),
the same part left the contacts in step 168. Measured against the part's true
positions, B1 rose 4 ms before the front reached the beam and fell 32 ms after the back
had cleared it. A barrier made of a sensor collider behaves like one about a millimeter
wider upstream and a centimeter wider downstream, at this speed: a step or two of
timing, and something like the switching hysteresis of a real barrier.

`read_barriers` turns contacts into the barrier's level after every step, and stamps a
change with the time the contacts belong to:

```rust
/// The time the contacts of the last physics step describe. Avian finds
/// contacts before the solver moves the bodies, so they belong to the
/// positions at the start of the step, one step before the clock's time.
pub fn contacts_time(physics: &Time<Physics>) -> f64 {
    physics.elapsed_secs_f64() - physics.delta_secs_f64()
}
```

```rust
/// The barriers follow the parts inside them, from the contacts of the step
/// that just ran. A level, not an edge: whatever happened to the events, the
/// barrier is right after every step.
fn read_barriers(
    physics: Res<Time<Physics>>,
    mut barriers: Query<(&mut Barrier, &CollidingEntities)>,
) {
    let seen_at = contacts_time(&physics);
    for (mut barrier, inside) in &mut barriers {
        let interrupted = !inside.is_empty();
        if interrupted != barrier.interrupted {
            barrier.interrupted = interrupted;
            barrier.changed_at_s = seen_at;
            if interrupted {
                barrier.edges += 1;
            }
        }
    }
}
```

The `edges` field counts rising edges, which is not counting parts. Two parts that
touch interrupt the beam once: a barrier counts gaps. In a queue against a stop the
parts touch, and the barrier in front of the stop sees one long interruption while the
queue rolls past it. Counting parts belongs to the model, which knows what is on each
conveyor; a barrier says whether a spot is occupied.

## From contacts to a signal

A barrier's level says that some collider is inside a box. The rest of the twin should
not care. In Chapter 6's terms the barrier is a sensor with a boolean reading, a device
time and a quality, and the physics engine is only the model behind its source. The
chapter's windowed program, `ch08_belt_sensors`, follows the whole path with Chapter 6's
cell rebuilt on Avian. An infeed belt carries housings to a right-angle transfer onto an
outfeed belt; on the outfeed, a pin stop holds parts back, and an operator takes them
off its end. Barriers watch the infeed's end, the stop and the outfeed's end, the
outfeed's drive ramps to its commanded speed, and an encoder counts its travel: six
signals fed by the simulation source, as in Chapter 6. The cell is in `src/cell.rs`.

The plant writes what perfect sensors would report, before the signal layer's `Acquire`
set:

```rust
/// What perfect sensors would report, from the last physics step: the
/// barriers' levels, the pin's height, the drive's speed and the drum's
/// travel.
fn measure_cell(
    signals: Res<CellSignals>,
    barriers: Query<(&Spot, &Barrier)>,
    pin: Single<&Position, With<Pin>>,
    outfeed: Single<&Outfeed>,
    mut truths: Query<&mut TrueValue>,
) -> Result {
    let level = |wanted: Spot| {
        let found = barriers.iter().find(|(spot, _)| **spot == wanted);
        Value::Bool(found.is_some_and(|(_, barrier)| barrier.interrupted))
    };
    let truth = [
        (signals.infeed_end, level(Spot::InfeedEnd)),
        (signals.at_stop, level(Spot::AtStop)),
        (signals.outfeed_end, level(Spot::OutfeedEnd)),
        (signals.stop, Value::Bool(pin.y >= PIN_RAISED_Y - 0.001)),
        (signals.drive, Value::Number(f64::from(outfeed.speed))),
        (signals.encoder, Value::Number(outfeed.travel_m * 1000.0)),
    ];
    for (entity, value) in truth {
        truths.get_mut(entity)?.0 = value;
    }
    Ok(())
}
```

Chapter 6's cell computed these from the parts' positions along an imaginary belt.
Here each one is a component the physics produced: a barrier's level, the pin's
`Position`, the outfeed's speed and travel. From there on nothing is new. The
simulation source samples the true values, adds each sensor's imperfections and
delivers samples; the layer applies them, detects edges, judges quality and follows
commands to their feedback.

### Device time is physics time

A sample carries the time at which its value was true. In a simulation, that is the
simulated time of the state it was measured on: not the frame in which a system
happened to look, and not the fixed clock, which in `FixedUpdate` is already a step
ahead of the physics state. The cell's signal clock follows the physics clock:

```rust
/// Signal time is the time of the physics state the plant is measured on:
/// in `FixedUpdate`, the state the last step left. Not the frame's time,
/// and not the fixed clock, which is already a step ahead.
fn follow_physics_clock(physics: Res<Time<Physics>>, mut clock: ResMut<SignalClock>) {
    clock.now_s = physics.elapsed_secs_f64();
}
```

A barrier's sample therefore carries the time of the physics state the last step left.
Its contacts are one step older, as the last section showed, and `Barrier::changed_at_s`
knows it; the difference, 16 ms, is far below anything this cell's logic can notice.
The order of magnitude is what matters. A reading stamped when a UI system noticed it
is late by up to a frame and by however long the app was busy, and a replay of the run,
or a real barrier wired to a PLC, would disagree with it.

### Imperfect barriers

Chapter 6's imperfections apply unchanged. The cell's barriers answer with a response
time of 4 ms (`delay_s`), which delays the sample's arrival, not the time it was true.
The `L` key dirties the stop barrier's lens: `stuck` freezes its value, for about a
minute at a time. Its reading keeps its good quality, because nothing in a frozen
signal says that it is frozen; only a plausibility check would, such as an encoder
that has turned two meters while the barrier never changed. A perfect barrier hides
timing bugs in the control logic, and so does a frozen one that nobody checks.

The actuators had a lesson of their own. The pin starts raised, and its feedback,
`true` while the pin is up, at first reported only changes, like the barriers. The
control logic's first command, raise, was then never confirmed: the feedback did not
change, no sample arrived after the command was sent, and the command timed out after
two seconds with the pin exactly where it should be. A PLC reads its inputs every scan,
whether they changed or not, and the cell's actuator feedback reports ten times a
second (`period_s`).

### The control logic

The cell's control logic reads readings, writes commands, and knows nothing about
Avian:

```rust
/// The cell's control logic. It reads readings and writes commands. The
/// pin may rise only while nothing is in front of it: a pin raised under a
/// part lifts it. A reading that cannot be trusted keeps it down.
fn control_cell(
    signals: Res<CellSignals>,
    requests: Res<Requests>,
    readings: Query<&Reading>,
    mut actuators: Query<&mut ActuatorCommand>,
) -> Result {
    let at_stop = readings.get(signals.at_stop)?;
    let clear = at_stop.quality.is_good() && at_stop.value == Value::Bool(false);
    let [mut stop, mut drive] =
        actuators.get_many_mut([signals.stop, signals.drive])?;
    let raised = stop.value == Some(Value::Bool(true));
    if !requests.hold {
        stop.set(Value::Bool(false));
    } else if !raised && clear {
        stop.set(Value::Bool(true));
    }
    let speed = if requests.run_outfeed {
        OUTFEED_SPEED
    } else {
        0.0
    };
    drive.set(Value::Number(speed));
    Ok(())
}
```

The interlock is the stop's barrier, which covers the spot in front of the pin and the
pin itself: a pin raised under a part lifts it, so the pin may rise only while the zone
is clear, and a reading that is not good keeps it down. With a dirty lens that shows a
part, the pin never rises again, the safe side for this logic. And because parts that
touch close every gap, a queue released by lowering the pin rolls through as a whole
before the pin can rise again. Real lines separate parts first, with a faster belt after
the stop or a second stop; the first exercise builds one.

## Accumulation and stops

The stop itself is a kinematic body, moved by what reached the actuator:

```rust
/// The actuators follow what reached them: the pin moves toward its end
/// position at its stroke speed, the drive ramps toward its speed, and the
/// drum turns with the belt.
fn actuate_cell(
    time: Res<Time>,
    signals: Res<CellSignals>,
    actuations: Query<&Actuation>,
    mut pin: Single<(&Position, &mut LinearVelocity), With<Pin>>,
    mut outfeed: Single<(&mut Outfeed, &mut Belt)>,
) {
    let dt = time.delta_secs();
    let reached = |entity| actuations.get(entity).ok().map(|a| a.0);
    let raise = reached(signals.stop)
        .and_then(|v| v.as_bool())
        .unwrap_or(true);
    let target = if raise { PIN_RAISED_Y } else { PIN_LOWERED_Y };
    // A kinematic body moves by its velocity; land exactly on the target.
    let (position, velocity) = &mut *pin;
    let remaining = target - position.y;
    let step = STOP_STROKE_SPEED * dt;
    velocity.y = remaining.clamp(-step, step) / dt;

    let wanted = reached(signals.drive).and_then(|v| v.as_number());
    let wanted = wanted.unwrap_or(0.0) as f32;
    let (state, belt) = &mut *outfeed;
    let change = DRIVE_ACCELERATION * dt;
    state.speed += (wanted - state.speed).clamp(-change, change);
    state.travel_m += f64::from(state.speed * dt);
    // Only a real change marks the belt changed, and resets its contacts.
    if belt.speed != state.speed {
        belt.speed = state.speed;
    }
}
```

A kinematic body moves by its velocity and is never pushed back, so the pin holds any
queue that forms against it. Its velocity is chosen so that it moves at its stroke speed
and lands exactly on its end position; Chapter 9 replaces it with a prismatic joint and
a motor, the way a pneumatic cylinder works. The drive ramps its speed and writes the
belt's `Belt::speed` only when it changed, so that `restart_belt_contacts` runs only
then. Run the cell with:

```sh
cargo run -p ch08-material-flow --example ch08_belt_sensors
```

![The chapter's cell after 25 seconds. Housings come in on the infeed (top), turn onto the outfeed at the transfer and queue at the raised pin; the translucent red boxes are the barriers, and the panel lists the six signals with their values, the device time at which each value was true, and its quality.](../images/screens/ch08_belt_sensors.png)

At first the stop holds. The queue grows back to the transfer and onto the infeed,
until the feeder finds its entry covered and waits: back pressure from the stop to the
start of the line, without a line of code that implements it. Space lets the parts
pass. The transfer turns them because the outfeed's surface pulls them along it while
the fence across the outfeed stops their sideways slide; they step down a centimeter
onto it, turn by about two degrees, and run along its near side. `B` stops the
outfeed's drive, and the parts on it fall asleep; started again, they move, through
`restart_belt_contacts`. `D` switches Avian's debug rendering, sensors included.

### What a belt holds

`ch08_transit_times` measures what one of the twin's belts does with a stream of parts.
The belt is 4.4 m long, the gap between two of the twin's stations, with guides 14 cm
apart for the 10 cm housings. A feeder sets parts onto the entry at random intervals
when the entry barrier is clear, at three rates; a station at the end takes the part in
front of the stop and works on it for 20 s, so it takes at most 180 parts an hour; and
the belt runs at three speeds, which give a free part 40, 20 and 10 s from end to end:

```rust
/// The belt between two of the twin's stations, and the twin's housings.
const LENGTH: f32 = 4.4;
/// Between the guides: the housing's 10 cm and 2 cm on either side.
const LANE: f32 = 0.14;
const TOP: f32 = 0.66;
/// Where a part is set on: its center 8 cm from the start.
const ENTRY: f32 = 0.08;
/// From the entry to the stop, less a part: what a free part travels.
const TRAVEL: f32 = LENGTH - ENTRY - PART_SIZE.x;
/// Belt speeds that give a free part 40, 20 and 10 s from end to end.
const SPEEDS: [f32; 3] = [TRAVEL / 40.0, TRAVEL / 20.0, TRAVEL / 10.0];
/// Parts released per hour, on average; the station takes up to 180.
const RATES: [f64; 3] = [90.0, 150.0, 240.0];
const STATION_CYCLE_S: f64 = 20.0;
/// The feeder's own cycle: it cannot place parts faster than this. A part
/// it has just placed reaches the entry barrier two steps later; without a
/// cycle, a short random gap would place the next part on top of it.
const FEEDER_CYCLE_S: f64 = 1.0;
```

Each of the nine runs is a fresh app for a simulated hour, stepped as fast as possible,
single-threaded inside and side by side on worker threads, as in Chapter 7. The feeder
draws its intervals from one stream per rate, so the three speeds see the same parts
arrive at the same moments: Chapter 2's common random numbers.

```sh
cargo run -p ch08-material-flow --example ch08_transit_times
```

```text
speed  rate  taken  free travel [s]  queued  on belt [s]  parts on belt  held  stop
[m/s]  [/h]  [/h]   mean     sd      [%]     mean   max   mean    max    [%]  [N]
0.105    90     95   40.59   0.000      42      50   103    1.3     6    0.0     0
0.105   150    153   40.59   0.000      70      80   243    3.4    13    0.1     6
0.105   240    179   40.59   0.000      99     468   720   26.7    36   18.3   217
0.210    90     95   20.31   0.000      42      30    84    0.8     5    0.0     0
0.210   150    154   20.31   0.000      67      60   224    2.6    12    0.0     4
0.210   240    179   20.31   0.000      99     455   720   26.3    36   17.7   221
0.420    90     95   10.20   0.000      42      20    74    0.5     4    0.0     0
0.420   150    154   10.20   0.000      67      50   214    2.1    11    0.0     3
0.420   240    180   10.20   0.000      99     450   720   26.0    36   17.5   223
a free part travels 4.20 m; deepest contact overlap 4.91 mm
```

**Free travel is exact.** A part that meets no queue reaches the stop 40.59 s after it
got on at the lowest speed: 40.57 s for the 4.26 m from the entry spot to the stop at
belt speed, and two hundredths for getting up to speed. The standard deviation is zero:
every free part takes the same time, as it should in a deterministic engine. This is
the number Chapter 11 calibrates the discrete mode's `transit_s` with.

**Queueing is queueing.** At 90 parts an hour the station is busy half the time, and
42% of the parts still come to rest behind another one; at 240 an hour, more than the
station can take, every part waits. The time on the belt grows with the load and,
once the queue dominates, hardly depends on the speed. None of this needs physics: the
discrete mode would give the same, a hundred times faster.

**Capacity is a result.** Overloaded, the belt fills until a part covers the entry,
and the feeder waits for 18% of the hour. The belt then holds 36 housings, its 4.38 m
from the entry spot to the stop in pieces of 12 cm. Volume 1's capacity of 4 is not
what the belt holds; it is how many parts the control lets onto it. The guides matter
as much as the length: with the guides 30 cm apart, a first version of this program
saw the full queue buckle sideways under its own pressure and fold into two lanes, and
the belt held 76.

**Back pressure is a force.** A full belt pushes the stop with about 220 N, a little
less than the 229 N of 36 housings that each slip on the belt with 6.35 N of friction.
The stop, its bracket and the first part of the queue must take that, and a gripper must
pull the first part out from under it; accumulation conveyors with zones, which switch a
zone off when the next one is occupied, exist for that reason (the third exercise). The
deepest overlap of any contact in the nine runs was 4.9 mm; if that matters, Chapter 7's
tuning order says what to change first: the substeps.

The force comes from the contacts' impulses:

```rust
/// The force of a body's contacts, in newtons. Each contact point keeps the
/// impulse of the step's last substep (`warm_start_normal_impulse`, the
/// solver's starting point for the next step); divided by the substep's
/// length, that is the force. `normal_impulse` sums the solver's passes and
/// is about twice as large.
fn stop_force(collisions: &Collisions, body: Entity, substeps: &Time<Substeps>) -> f32 {
    let impulse: f32 = collisions
        .collisions_with(body)
        .flat_map(|pair| pair.manifolds.iter())
        .flat_map(|manifold| manifold.points.iter())
        .map(|point| point.warm_start_normal_impulse)
        .sum();
    impulse / substeps.delta_secs()
}
```

Avian's documentation says that a contact's impulse divided by the time step is its
force. Measured under a single housing at rest on a belt, whose weight is 11.77 N,
`normal_impulse` divided by the step gave 24.9 N. The solver adds the accumulated
impulse into that field on each of its passes, a solve and a relaxation in every
substep, which makes it a good measure of whether a contact did anything in a step and a
poor one of its force. `warm_start_normal_impulse`, the impulse of the last substep,
which the solver starts the next step from, divided by the substep's length, gave 11.65
N.

The feeder had a lesson too. Its first version placed a part whenever the entry barrier
was clear. A part it has just placed reaches the barrier's level two steps later, and
whenever the random interval was shorter than that, the feeder put the next housing
into the first one; the two bodies pushed each other apart violently, and parts ended
up all over the belt. A real feeder has a cycle of its own, and this one waits at least
a second (`FEEDER_CYCLE_S`).

## Transfers between belts and stations

The cell's transfer is the simplest kind: a side transfer, where friction decides
whether parts turn, and here they do. With a pusher or a transfer unit (Chapter 9), the
turn becomes a mechanism that the control logic commands.

Between belts, a part spends time in stations, and a station takes it out of the
physics world while it works on it. Avian has two components for that.
`RigidBodyDisabled` takes a body out of the simulation, and `ColliderDisabled` takes a
collider out of collision detection; the entity keeps its mass, its collider and its
other components. The lab disables part 2 inside B2, which ends its contacts with both
kinds of `CollisionEnd`, and puts it back at the entry by removing both components and
setting its `Position`, `Rotation` and velocities: it rides again. A finished part is
set onto the next belt at rest, when the entry is clear; the twin's entry barrier stands
in for the shape query of Chapter 10, which can check that a spot is free before
anything is placed there.

A part below the belts has fallen off. That is an alarm, not a silent loss: the cell's
floor is a static collider with collision events, and its observer counts and removes
what lands on it. The twin does the same, and a conservation check (released =
completed + scrapped + in the line) catches anything that slips past.

## The transport seam

In Volume 1, the system `transfer_parts` does two jobs. It hands parts between
stations and conveyors, and, through `Conveyor::pop_arrived`, it decides when a part has
crossed a conveyor. Only the second job changes between the modes, so version 2
separates them (refactoring 2 of the plan of this series): stations put parts on a
conveyor's entry and take them from its arrival end, and a transport decides which
parts are at that end and whether the entry is clear.

![The transport seam. Stations see only a conveyor's entry and its arrival end; the conveyor's transport decides which parts have arrived and whether the entry is blocked: the discrete transport from the transit time, the physical one from barriers in Avian.](../images/ch08-transport-seam.svg)

```rust
/// A conveyor (buffer) between two stations: the parts on it, in the order
/// they got on, with a capacity and a transit time. Moving a part is a
/// cheap, immediate mutation of this component (no archetype change).
///
/// Since Volume 2, Chapter 8 the conveyor is a seam (refactoring 2 of the
/// plan of this series): stations put parts on its entry and take them from
/// its arrival end, and its [`Transport`] decides when a part reaches that
/// end and whether the entry is clear.
#[derive(Component, Reflect, Debug, Clone)]
#[reflect(Component)]
#[type_path = "twin"]
#[require(Transport)]
pub struct Conveyor {
    pub capacity: usize,
    pub transit_s: f32,
    /// Front = oldest part (the next one to leave). Mapped through
    /// `Carried`'s `MapEntities` when a scenario is loaded.
    #[entities]
    pub load: VecDeque<Carried>,
    /// Set by the transport while a part still covers the entry, so that
    /// the next one cannot be put on top of it. The discrete transport
    /// never sets it. Older scenario files load as clear.
    #[reflect(default)]
    pub entry_blocked: bool,
}

/// A part riding on a conveyor, the simulated time it got on, and the time
/// the transport found it at the arrival end.
#[derive(Reflect, MapEntities, Debug, Clone, Copy)]
#[type_path = "twin"]
pub struct Carried {
    #[entities]
    pub part: Entity,
    pub entered_at: f64,
    /// `None` while the part is on its way. Older scenario files load
    /// without it, and the transport decides again.
    #[reflect(default)]
    pub arrived_at: Option<f64>,
}

/// Which transport model moves the parts of a conveyor and decides when
/// they arrive (Volume 2, Chapter 8). Not saved: the plugins of the process
/// that loads a scenario decide again.
#[derive(Component, Reflect, Debug, Default, Clone, Copy, PartialEq, Eq)]
#[reflect(Component, Default)]
#[type_path = "twin"]
pub enum Transport {
    /// Volume 1's model: a part arrives when its transit time is over.
    #[default]
    Discrete,
    /// Another plugin moves the parts as bodies and decides when they
    /// arrive: the physical mode (`twin2-physics`).
    Physical,
}
```

```rust
impl Conveyor {
    /// Whether a station may put a part on the entry now.
    pub fn has_room(&self) -> bool {
        self.load.len() < self.capacity && !self.entry_blocked
    }

    /// Puts `part` on the entry at `now`.
    pub fn put_on(&mut self, part: Entity, now: f64) {
        self.load.push_back(Carried {
            part,
            entered_at: now,
            arrived_at: None,
        });
    }

    /// The parts at the arrival end, in the order they got on.
    pub fn arrived(&self) -> impl Iterator<Item = &Carried> {
        self.load
            .iter()
            .filter(|carried| carried.arrived_at.is_some())
    }

    /// Removes and returns the first part at the arrival end, if any.
    pub fn pop_arrived(&mut self) -> Option<Entity> {
        let index = self.load.iter().position(|c| c.arrived_at.is_some())?;
        self.load.remove(index).map(|carried| carried.part)
    }
}
```

`arrived_at` and `entry_blocked` are the seam: transports write them, and stations read
them through `has_room`, `arrived` and `pop_arrived`. `Transport` says which transport a
conveyor has. `Conveyor` requires it with the discrete one as its default, and it is not
saved: the plugins of the process that loads a scenario decide. A new set,
`SimSystems::Transport`, runs between `Process` and `Transfer`, and the discrete
transport is one system in it:

```rust
/// The discrete transport: every part whose transit time has elapsed
/// at `now` has arrived, at the moment it elapsed. Parts get on in
/// order and travel equally long, so they arrive in order.
pub fn arrive_after_transit(&mut self, now: f64) {
    let transit = f64::from(self.transit_s);
    for carried in &mut self.load {
        if carried.arrived_at.is_none() && now - carried.entered_at >= transit {
            carried.arrived_at = Some(carried.entered_at + transit);
        }
    }
}
```

```rust
/// The discrete transport, in `SimSystems::Transport`: on every conveyor
/// it moves, parts arrive when their transit time is over.
pub(crate) fn arrive_after_transit(
    clock: Single<&SimClock>,
    mut conveyors: Query<(&Transport, &mut Conveyor)>,
) {
    let now = clock.now_s;
    for (transport, mut conveyor) in &mut conveyors {
        if *transport != Transport::Discrete {
            continue;
        }
        // Only touch the component (and its change tick) when a part
        // arrives in this tick.
        let transit = f64::from(conveyor.transit_s);
        let due = conveyor
            .load
            .iter()
            .any(|c| c.arrived_at.is_none() && now - c.entered_at >= transit);
        if due {
            conveyor.arrive_after_transit(now);
        }
    }
}
```

A part arrives at the moment its transit time elapsed, which is what Volume 1 computed
on the fly, and the system touches a conveyor only when a part arrives, so its change
tick still means something. The refactoring changes nothing in the discrete mode: every
integration test of `twin2-core` passes unchanged, and the twin still produces Chapter
17's golden recording sample for sample. Older scenario files load without the new
fields, and the transport decides again in the first tick.

The parts' positions moved too (refactoring 4). Volume 1's view slid each part along its
belt from the time it got on. That computation is now in the model, next to the
layout, as `discrete_positions`, and the twin's view calls it with the model's clock
plus the fixed step's overstep; every view, and in Volume 3 every replication client,
gets the same positions from the same loads.

One thing does change in the physical mode, and the rules of Chapter 4 should know it:
on a belt, only the part at the stop has arrived. The discrete mode lets every part
whose transit is over wait at the arrival end, a small buffer from which a dispatch rule
may pick any part. A real belt offers its front part only, and a rule that picks by due
date needs a buffer that gives access to all of its parts.

## The twin, version 2

The physical mode now moves parts. `twin2-physics` has a second plugin,
`PhysicalTransportPlugin`, next to Chapter 7's `TwinPhysicsPlugin`, which builds Avian
with the belts' hooks and adds `FlowPlugin`. The two are separate so that Chapter 7's
measurements of the physics step alone stay reproducible: `TwinPhysicsPlugin` by itself
still ticks at 64 Hz with the discrete transport.

### Belts from the layout

An observer marks every new conveyor `Transport::Physical`, early enough that the view
never decorates it as a discrete belt. A system then builds the belt of every conveyor
that has none yet, at startup, after a rebuild and after a scenario is loaded. It runs
along the layout's belt path (`belt_path`: from the edge of one station to the edge of
the next, at 0.66 m), 14 cm wide between its guides, with a fixed stop at its end, a
barrier in front of the stop and one over the entry spot, all linked to the conveyor by
a relationship so that they go when it goes. Parts already on the conveyor, the initial
work in progress or a loaded scenario's, become bodies queued at the stop. The belt's
speed gives a free part the configured transit time:

```rust
/// The speed at which a free part, set on at the entry, reaches the arrival
/// barrier in `transit_s`: from the entry spot to the spot where its front
/// meets the barrier, half a part short of the stop.
pub fn belt_speed(path: &BeltPath, transit_s: f32) -> f32 {
    let travel = path.length() - ENTRY_M - PART_SIZE.x;
    travel.max(0.0) / transit_s.max(0.1)
}
```

Between Saw and Mill, that is 4.20 m in 20 s: 0.21 m/s. In the set
`SimSystems::Transport`, the physical transport reads its barriers and decides:

```rust
/// The physical transport's decisions, in `SimSystems::Transport`: a part
/// has arrived while the barrier in front of the stop sees it, and the
/// entry is blocked while a part covers it. Belts follow the configured
/// transit times, which a new line file may change.
fn arrive_at_barriers(
    clock: Single<&SimClock>,
    fixed: Res<Time<Fixed>>,
    mut conveyors: Query<(&PhysicalBelt, &mut Conveyor)>,
    barriers: Query<&CollidingEntities, With<Barrier>>,
    mut belts: Query<&mut Belt>,
) {
    // The barriers show the contacts of the last physics step, which were
    // found for the positions at its start: two steps before this tick.
    let seen_at = clock.now_s - 2.0 * fixed.timestep().as_secs_f64();
    for (physical, mut conveyor) in &mut conveyors {
        let (Ok(at_end), Ok(at_entry)) =
            (barriers.get(physical.arrival), barriers.get(physical.entry))
        else {
            continue;
        };
        let blocked = !at_entry.is_empty();
        if conveyor.entry_blocked != blocked {
            conveyor.entry_blocked = blocked;
        }
        let changes = conveyor
            .load
            .iter()
            .any(|c| at_end.contains(&c.part) != c.arrived_at.is_some());
        if changes {
            for carried in &mut conveyor.load {
                carried.arrived_at =
                    match (at_end.contains(&carried.part), carried.arrived_at) {
                        (true, None) => Some(seen_at),
                        (true, since) => since,
                        (false, _) => None,
                    };
            }
        }
        if let Ok(mut belt) = belts.get_mut(physical.belt) {
            let speed = belt_speed(&physical.path, conveyor.transit_s);
            if belt.speed != speed {
                belt.speed = speed;
            }
        }
    }
}
```

A part has arrived while the barrier in front of the stop sees it, and since the moment
the barrier's contacts belong to: two steps before the tick that reads them, one for the
contacts and one for the step since. After the stations' transfers, the transport gives
bodies to the parts that got on and takes them from the parts that got off:

```rust
/// After the stations' transfers: a part put on a belt becomes a body at
/// its entry, at rest; a part taken off leaves the simulation until it is
/// put on the next belt. Disabling keeps its body, collider and mass for
/// that moment.
fn sync_bodies(
    mut commands: Commands,
    conveyors: Query<(Entity, &Conveyor, &PhysicalBelt)>,
    riding: Query<(Entity, &OnBelt)>,
) {
    let mut on_belts = EntityHashSet::default();
    for (entity, conveyor, physical) in &conveyors {
        for carried in &conveyor.load {
            on_belts.insert(carried.part);
            if riding.get(carried.part).is_ok_and(|(_, on)| on.0 == entity) {
                continue;
            }
            commands
                .entity(carried.part)
                .remove::<(RigidBodyDisabled, ColliderDisabled)>()
                .insert(part_body(
                    entity,
                    physical.entry_center(),
                    physical.rotation(),
                ));
        }
    }
    for (part, _) in &riding {
        if !on_belts.contains(&part) {
            commands
                .entity(part)
                .remove::<OnBelt>()
                .insert((RigidBodyDisabled, ColliderDisabled));
        }
    }
}
```

The floor under the line has an observer like the cell's, which marks a part that hits
it; in the next tick the transport takes the part off its conveyor, despawns it and
raises an alarm, `part 17 fell off the infeed belt`, at the station the belt feeds.

### Capacity stays a control limit

The belt between Saw and Mill could hold 36 housings, the discrete conveyor four. The
physical transport keeps the four: a station still puts a part on a conveyor only if it
has room, and `has_room` still compares the load with the configured capacity, as
before, and now also checks for a blocked entry. Real lines limit their buffers the same
way, with a count kept by the control from the barriers at both ends of a section. The
two modes then describe the same line, and one test says that they do:

```rust
#[test]
fn both_modes_make_the_same_line() {
    let mut discrete = twin(false, 7);
    let mut physical = twin(true, 7);
    run_minutes(&mut discrete, 60.0);
    run_minutes(&mut physical, 60.0);
    let (d, p) = (kpis(&discrete), kpis(&physical));
    // The same streams, the same transit times: the same parts, give or
    // take one that the tick of the discrete mode makes a little later.
    assert!(d.completed.abs_diff(p.completed) <= 2, "{d:?}\n{p:?}");
    assert_eq!(d.scrapped, p.scrapped);
    let released = line_state::<PartSerials>(physical.world()).released;
    assert_eq!(released, p.completed + p.scrapped + p.wip as u64);
    assert_eq!(lost(&physical), 0);
}
```

The same seed in both modes gives the same streams of cycle times and failures, the
same transit times give the same arrivals, and an hour of the default line makes the
same parts, give or take one. The other two tests of `tests/transport.rs` check that
every part on a belt is a body on top of it and only the front one has arrived, and
that a part thrown over a guide falls, raises its alarm and shows in the balance of
parts.

### Signals in both modes

The standard signal `<station>.infeed_arrived` of Chapter 6 was documented as the light
barrier in front of the station, and in the physical mode it is one: `measure_plant`
reads `Conveyor::arrived` and does not know which transport filled it. `infeed_full`
follows `has_room`, a blocked entry included. Both modes produce the same signals, so a
controller outside the twin (Chapters 13 and 19) sees no difference, apart from timing.
The twin stamps its samples with its own clock, the time of the state the last step
left; a barrier's sample can be up to two steps, 31 ms, later than the moment its
contacts belong to. At the twin's time scale that is far below anything a KPI can see,
and the chapter's cell has shown what exact stamps take.

### In the binaries

Both binaries take `--physical`, and both add the physical mode with one helper, which
a build without the `physics` feature (`twin2-edge`, Chapter 16) rejects (the robot
cell is Chapter 9's, the line's watch Chapter 10's):

```rust
/// `--physical` (Volume 2, Chapter 8): the physical mode, in builds that
/// have it. The line's step becomes the physics step (Chapter 7), conveyors
/// become belts and parts bodies, a robot cell packs the finished parts
/// (Chapter 9), a watch with lasers looks after the belts (Chapter 10), and
/// vehicles carry the totes away if the line has them (Chapter 12).
pub fn add_physics(app: &mut App, physical: bool) -> Result<(), String> {
    if !physical {
        return Ok(());
    }
    #[cfg(feature = "physics")]
    {
        use twin2_physics::{
            DeliveryPlugin, LineWatchPlugin, PhysicalTransportPlugin, RobotCellPlugin,
            TwinPhysicsPlugin,
        };
        app.add_plugins((
            TwinPhysicsPlugin,
            PhysicalTransportPlugin,
            RobotCellPlugin,
            LineWatchPlugin,
            DeliveryPlugin,
        ));
        Ok(())
    }
    #[cfg(not(feature = "physics"))]
    {
        let _ = app;
        Err("--physical: this build has no physical mode (feature `physics`)".into())
    }
}
```

```sh
cargo run -p twin2-app --bin twin2-headless -- --hours 1 --seed 42 --report --physical
```

```text
Plant line1: Line 1 - pump housings, 5 stations, loaded in 0.01 s
Physical mode: conveyors as belts in Avian, 64 steps/s
Simulated 1 h (seed 42) in 13.46 s of wall time: 267x real time

Line KPIs after 1.0 h
  output        63 good, 1 scrapped, 1 failures
  throughput    63.0 parts/h
  lead time     7.3 min (average)
  WIP           10 now, 8.36 average
  line OEE      86.6 %
...
```

The same hour in the discrete mode makes the same 63 good parts and one scrapped, with
the same lead time and an average WIP of 8.35, in 0.13 s: 28,000 times real time against
267. That ratio is the whole argument of the last section.

The window adds the physical mode's view before the twin's own, because the view sizes
its part meshes when it is built (where the view starts, `--view`, is Chapter 9's,
with a view of the whole plant from Chapter 20, and `--obstacle-at` Chapter 10's):

```rust
// `--physical`: belts and parts in Avian, and their view. Before the
// twin's view, which sizes its part meshes when it is built.
if let Err(error) = add_physics(&mut app, args.physical)
    .and_then(|()| add_obstacle(&mut app, &args))
{
    eprintln!("{error}");
    return AppExit::error();
}
#[cfg(feature = "physics")]
if args.physical {
    let start = match args.view.as_str() {
        "cell" => PhysicalViewStart::RobotCell,
        "hall" => PhysicalViewStart::Hall,
        _ => PhysicalViewStart::FirstBelt,
    };
    app.add_plugins(TwinPhysicsViewPlugin)
        .insert_resource(start);
}
```

`TwinPhysicsViewPlugin`, in `twin2-viz` behind its feature `physics`, draws the belts'
fixtures with meshes of their colliders' size, the barriers in translucent red, gives
parts on belts `TransformInterpolation`, and makes Avian's debug rendering a layer that
`P` switches on and off, as Chapter 7 promised. Parts ten centimeters long are lost in a
view of the whole hall, so the physical mode starts next to the line's first belt; the
wheel zooms out. The physical mode runs at most at 16 times real time (Chapter 7) and
fast-forwards at most a quarter of an hour of warm-up:

```sh
cargo run -p twin2-app --bin twin2-app -- --physical
```

![The twin in its physical mode, next to its first belt: four housings, the conveyor's configured capacity, wait against the stop in front of Mill (right), the line's bottleneck. The red patch by Saw (left) is the entry barrier; the arrival barrier is inside the first housing.](../images/screens/ch08_twin_physical.png)

## When not to use physics for material flow

- **Throughput, lead time, buffer sizing, studies over months.** The discrete transport
  does them at 28,000 times real time and gives the same KPIs, calibrated from this
  chapter's measurements (Chapter 11). Physics answers what the discrete mode cannot:
  where parts are, what touches what, how hard.
- **Indexed motion.** A rotary indexing table or a walking-beam transfer moves every
  part one station per cycle: the timing is the model. Animate it kinematically.
- **Many belts and thousands of parts in real time.** Parts on paths, the table's third
  row, keep positions and barriers (as a comparison of positions) at a fraction of the
  cost, and switch to bodies only at the transfers where they interact.
- **Bulk material.** Granulate, powder and liquids are a flow model, not rigid bodies.

## Common pitfalls

- **A `Belt` inserted after its collider.** In Avian 0.8, the hook flag never reaches
  the collider's entry in the tree, and the belt carries nothing. Spawn the belt in one
  bundle.
- **A belt that restarts under sleeping or resting parts.** Hooks are skipped for
  sleeping bodies and for recycled contacts; without `restart_belt_contacts` the parts
  keep the surface speed of the moment they came to rest.
- **Collision layers as a required component.** `Collider` requires the default layers,
  and the first to arrive wins. Give barriers their layers explicitly.
- **Counting parts with observers.** A part despawned inside a sensor produces a
  `CollisionEnd` message and no observed event. Derive the state from
  `CollidingEntities`.
- **Trusting a barrier right after placing a part.** The barrier sees a new part two
  steps later. Anything that places parts needs a cycle of its own.
- **`normal_impulse` as a force.** At Avian's default settings it is about twice the
  impulse of the step. Divide `warm_start_normal_impulse` by the substep instead.
- **Guides much wider than the parts.** Under back pressure, a queue buckles sideways
  and the belt holds twice what it should.
- **Feedback that reports only changes.** It never confirms a command that its actuator
  already obeys; sample actuator feedback periodically, as a PLC does.

## Summary

- A belt is a static body whose contacts carry a surface speed, set by a collision hook
  in the narrow phase. One set of hooks per app; spawn the belt with its collider.
- When a belt changes speed, clear the recycling cache of its contact pairs and wake its
  sleeping bodies, or parts at rest on it miss the change.
- A light barrier is a sensor collider with `CollisionEventsEnabled`,
  `CollidingEntities` and explicit collision layers that see only parts. Its level comes
  from the current contacts, which describe the positions at the start of the last step,
  within the contact tolerance.
- Collision events arrive as messages for every pair and as observed events on
  colliders that ask; use messages in bulk and observers for rare events such as a part
  hitting the floor. A despawned part produces only the message.
- Through Chapter 6's simulation source, a barrier becomes a reading with a device time,
  the time of the physics state, and a quality, with imperfections such as a response
  time or a stuck value.
- With parts as bodies, back pressure, capacity and the force on a stop are results: a
  4.4 m belt holds 36 housings and pushes its stop with 220 N.
- The conveyor is a seam: stations use its entry and arrival end, and a discrete or a
  physical transport decides arrivals. The discrete mode is unchanged to the sample, and
  `--physical` runs the twin with belts in Avian, at 267 times real time.

## Exercises

1. **Singulation.** Release one part at a time at the cell's stop: let the outfeed after
   the pin be a second, faster belt, so that a gap opens behind each released part, and
   raise the pin when the stop's barrier sees that gap.
   *Hint:* split the outfeed fixture in two at `STOP_Z`, each with its own `Belt`;
   in `control_cell`, lower the pin while a part waits and `requests.hold` is off,
   and raise it on the barrier's falling edge.
2. **A plausibility check.** Detect the dirty lens. Raise an alarm when the outfeed's
   encoder has advanced by more than 1 m while `outfeed.at_stop` has not changed and the
   pin is down.
   *Hint:* remember the encoder's reading at the barrier's last edge (an observer of
   `Edge` on the signal entity), and compare in the `Control` set.
3. **Zero-pressure accumulation.** Divide the belt of `ch08_transit_times` into four
   zones, each a `Belt` with a barrier at its end, and stop a zone while the zone ahead
   is occupied. What does the stop feel now with a full belt?
   *Hint:* each zone's belt must be spawned with its `Belt`; `restart_belt_contacts`
   makes its speed changes reach the parts at rest.
4. **How early, how late.** Run the barrier lab at 0.1, 0.3 and 0.6 m/s, and with a
   length unit of 1 instead of 0.1. How do the early switch and the late release change?
   *Hint:* the contact tolerance and the recycle distance are lengths scaled by the
   unit; the step's share is a time.
5. **Counting with a barrier.** In the cell, let a queue of eight parts pass the stop
   and compare the stop barrier's rising edges with the parts the operator takes off.
   *Hint:* `Barrier::edges` on the `AtStop` barrier; why does a queue whose parts touch
   give one edge?
