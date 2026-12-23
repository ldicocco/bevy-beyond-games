# Chapter 9 · Mechanisms: Joints, Motors and a Robot Cell

A production line is more than belts. Between them stand pushers that move a part
sideways onto another belt, stops and lifts, clamps that hold a part while it is
drilled, and robots that pick parts from one line and place them on another. These
are mechanisms: rigid pieces connected so that they can move only in certain ways,
driven by electric motors or compressed air.

In a physics engine, a mechanism is bodies plus joints. A joint removes freedom: a
revolute joint lets two bodies turn about one axis, a prismatic joint lets them slide
along one. Limits stop the motion at the end of travel, and motors drive it. With
these three ideas you can model a pneumatic cylinder, a vacuum gripper and a small
robot arm, and each of them stands for a device you can buy, with the sensors that
come with it.

Volume 1 prepared both halves. A joint connects two bodies the way the edge entities
of Volume 1, Chapter 8 connect two nodes, and a motor is a controller in the fixed
step like the oven controller of Volume 1, Chapter 9. This chapter builds a sorter
with two pneumatic cylinders and a pick-and-place cell with a SCARA arm, measures how
stiff a chain of joints really is, and ends with the twin's robot cell, which takes
the finished parts off the end of the line and packs them. Its sequence of steps is
control logic that waits for sensors, separate from the plant it drives. The
chapter's programs are in `code/crates/ch09-mechanisms`; the mechanisms and the cell
they share with the twin are new modules of `twin2-physics`, `mechanisms` and `cell`.

**In this chapter you will learn:**

- what fixed, distance, prismatic, revolute and spherical joints leave free, and
  where a joint's frames are
- why a joint is an entity of its own, and what happens to it when one of its bodies
  goes away
- how limits and motors turn a joint into an axis you can drive, and three ways in
  which Avian's motors surprise
- how to model a pneumatic cylinder with its reed switches, and why its force is not
  always the force you set
- how to hold a part with a joint created on grip, without a jolt
- how to drive a SCARA arm along trapezoidal profiles with inverse kinematics, and how
  far a chain of joints sags
- how to write a pick-and-place sequence that waits on sensors, not on timers

> [!NOTE]
> **Avian 0.8.** This chapter found several behaviors of Avian's joints and motors by
> measuring them, in 0.8.0, the release this volume uses. A later release may change
> any of them, and the lab program shows each one, so you can check.

## Joints remove freedom

A free body can move in six ways: three translations and three rotations. A joint
connects two bodies and removes some of those freedoms from their relative motion.
What it leaves free decides which device it models:

| Joint | Leaves free | Real device |
|---|---|---|
| `FixedJoint` | nothing | a bolted bracket, a gripped part |
| `DistanceJoint` | all but the distance, within limits | a cable, a tie rod |
| `PrismaticJoint` | sliding along one axis | a cylinder, a linear axis, a lift |
| `RevoluteJoint` | rotation about one axis | a hinge, a turntable, a robot's shoulder |
| `SphericalJoint` | rotation about one point | a ball joint, a pendulum mount |

Where a joint attaches is given by a frame on each body: an anchor (a point) and a
basis (a rotation), both in the body's own coordinates. A revolute joint makes the two
anchors coincide and the two bases agree except for a turn about the hinge axis; a
prismatic joint lets the second anchor slide along the slider axis of the first
body's basis. `with_local_anchor1` and `with_local_basis1` set the first body's frame,
`with_local_anchor2` and `with_local_basis2` the second's; `with_anchor` takes one
point in world coordinates, which Avian converts to both bodies' local frames in the
next step. Most modeling errors in mechanisms are frames in the wrong coordinates: an
anchor given in the world where the body's frame was meant, or the other way round.
Avian's debug rendering draws a line from each body's center to its anchor, which makes
them visible.

The solver does not make a joint perfect. Avian solves joints with Extended
Position-Based Dynamics (XPBD, the `xpbd_joints` feature, on by default): once per
substep, after the contacts, it measures how far each joint's bodies have drifted from
what the joint allows and moves them back, one joint after the other, fixed joints
first, then revolute, spherical, prismatic and distance joints. A joint's compliance
of zero, the default, means "rigid" in the limit of many substeps. With six substeps a
chain of joints under load sags a little, and the next-to-last section of this chapter
measures how much. That is a property of the model to measure, not a bug to hide.

## Joints in the ECS

A joint is a component on an entity of its own. The component names the two bodies it
connects, as `body1` and `body2`:

```rust
let column = commands.spawn((RigidBody::Static, Collider::cuboid(0.2, 1.2, 0.2))).id();
let arm = commands.spawn((RigidBody::Dynamic, Collider::cuboid(0.4, 0.1, 0.1))).id();
commands.spawn(RevoluteJoint::new(column, arm).with_hinge_axis(Vec3::Y));
```

That is the edge entity of Volume 1, Chapter 8: a relation with data of its own
(frames, limits, a motor), stored as a row next to the rows of the things it relates.
Avian keeps a graph of its joints in a resource, `JointGraph`, which it updates from
hooks and observers when joints are added, changed and removed; its solver walks that
graph, not the entities. An entity holds one joint: inserting a second kind of joint
replaces the first. A joint entity must not be a body itself. `JointDisabled` on it
takes the joint out of the solver until you remove it again; `JointCollisionDisabled`
stops its two bodies from colliding with each other, and `JointDamping` slows their
relative motion.

### When a body goes away

What happens to a joint when one of its bodies is despawned? The chapter's first
program, `ch09_joint_lab`, tries it. Two blocks joined by a fixed joint fall freely; a
quarter of a second later, block `b` is despawned:

```rust
/// Two blocks, joined by a fixed joint, fall. One of them is despawned.
fn despawned_body(cleanup: bool) {
    let mut app = lab();
    let a = block(&mut app, Vec3::new(0.0, 5.0, 0.0), 1.0);
    let b = block(&mut app, Vec3::new(0.2, 5.0, 0.0), 1.0);
    let joint = FixedJoint::new(a, b).with_local_anchor1(Vec3::X * 0.2);
    let mut joint = app.world_mut().spawn(joint);
    if cleanup {
        // The joint goes with body `b`: a relationship whose target is
        // `linked_spawn` (the grip's relationship of `mechanisms`).
        joint.insert(GripOf(b));
    }
    let joint = joint.id();
    step(&mut app, 16);
    let before = position(&app, a).y;
    app.world_mut().despawn(b);
    step(&mut app, 32);
    let fell = before - position(&app, a).y;
    let left = app.world().get_entity(joint).is_ok();
    println!(
        "  {}: the joint {}, block a falls {fell:.2} m in the next 0.5 s",
        if cleanup {
            "with a relationship"
        } else {
            "a plain joint      "
        },
        if left { "remains" } else { "is gone" },
    );
}
```

```sh
cargo run -p ch09-mechanisms --example ch09_joint_lab
```

```text
-- a joint is an entity: block b of two falling blocks is despawned
  a plain joint      : the joint remains, block a falls 0.12 m in the next 0.5 s
  with a relationship: the joint is gone, block a falls 2.46 m in the next 0.5 s
  a dynamic child of a kinematic parent at 1 m/s, after 1 s: parent at x = 1.00 m
  and the child at x = 0.02 m
...
```

A block in free fall covers 2.46 m in that half second. Joined to a body that no longer
exists, block `a` covered 12 centimeters: the joint stayed, and kept holding `a` to
where `b` had been. The solver treats a missing body like a static one, and the joint's
frames stay as they were last computed, so the remaining body hangs from a ghost. Nothing
logs a warning.

So a joint must go with its bodies, and that is a job for a relationship (Volume 1,
Chapter 8). The grips of this chapter's vacuum cup use one:

```rust
/// Relationship, on a grip's joint: it holds this part. Despawning the part
/// despawns the joint, which would otherwise hold the cup where the part
/// was (`Grips` is `linked_spawn`).
#[derive(Component, Debug)]
#[relationship(relationship_target = Grips)]
pub struct GripOf(pub Entity);

/// On a part: the joints that hold it.
#[derive(Component, Debug)]
#[relationship_target(relationship = GripOf, linked_spawn)]
pub struct Grips(Vec<Entity>);
```

`GripOf` on the joint's entity points at the part; Bevy keeps the reverse side,
`Grips`, on the part, and `linked_spawn` despawns the joints with the part. With it,
the lab's second run finds the joint gone and block `a` in free fall. For a machine
whose bodies live and die together, such as an arm, the same relationship to the
machine's entity does the job.

### Hierarchy or joint

Bevy's hierarchy and Avian's joints both connect entities, and they answer different
questions. `ChildOf` makes a child follow its parent's transform. For Avian, a
collider entity without a body of its own below a body in the hierarchy belongs to that
body: the arm's vacuum cup below is a child collider of its quill, part of one rigid
body. A child with a `RigidBody` of its own is a body of its own: the lab's dynamic
child of a moving kinematic parent stayed where it was, and Avian rewrote its local
transform to keep it there. Use the hierarchy for shapes rigidly attached within one
body, and joints between bodies.

## Limits and motors

An unlimited prismatic joint slides forever; a real cylinder has a stroke and stops
hard at both ends. `with_limits(min, max)` on a prismatic joint and
`with_angle_limits(min, max)` on a revolute joint are those end stops, in meters and
radians. A motor drives the joint, and every prismatic and revolute joint carries one,
disabled until you give it a `LinearMotor` or an `AngularMotor` with `with_motor`. A
motor has a target velocity, a target position, a maximum force or torque, and a model
that says how hard it pulls toward its targets:

- `MotorModel::SpringDamper { frequency, damping_ratio }`, the default: a spring of
  the given natural frequency toward the target position, damped toward the target
  velocity, solved implicitly and therefore stable at any frequency. A servo axis.
- `MotorModel::AccelerationBased { stiffness, damping }`: in every substep, the
  velocity change is `damping` times the velocity error plus `stiffness` times the
  position error times the substep. With `stiffness: 0.0` it is a velocity controller,
  and `damping: 1.0` asks for the whole velocity error to vanish within one substep,
  as far as the force limit allows. A drive running at a set speed.
- `MotorModel::ForceBased { stiffness, damping }`: the same terms as a force, which
  must be tuned to the masses involved.

The solver runs a joint's motor before its limits, so the limits win: a motor that
drives into a limit pushes against it with whatever force it is allowed. The limit is
the clamp of each substep's correction: at most the maximum force times the substep's
length, as an impulse. Every real motor has a maximum force or torque, and the model
should have one too. A motor with unlimited force is a kinematic body in disguise:
nothing it carries can slow it down, so a pusher that strikes a jammed part shows no
trouble at all. Where motion really is exact and forces do not matter (a conveyor's
pin stop in Chapter 8, an industrial robot on a programmed path, which is very stiff), a
kinematic body is the honest model. Where loads matter, use a motor with a limit.

### Three surprises

The lab's second part found three behaviors that are easy to miss:

```text
-- motors
  asleep: true; moved 0.0 mm in 0.5 s after a new target, 100.0 mm after WakeBody
  400 kg on a 10 cm slide, max_force 100: there after 0.891 s, peak force 100 N
  400 kg on a 10 cm slide, max_force   0: there after 0.344 s, peak force 46020 N
  from -140 to +140 degrees with limits at +-150: after 2 s at -150.0 degrees
```

**A sleeping body ignores its motor.** A rod that has rested against its end stop for
half a second falls asleep (Chapter 8), and Avian does not simulate sleeping bodies.
Changing a joint does not wake them, so the rod ignored its new target until the lab
woke it with the `WakeBody` command:

```rust
/// A rod at rest falls asleep; then its motor gets a new target.
fn sleeping_motor() {
    let mut app = lab();
    let (rod, joint) = rod_on_slide(&mut app, 100.0, 1.0);
    let mut slide = app.world_mut().get_mut::<PrismaticJoint>(joint).unwrap();
    slide.motor.target_velocity = -0.3;
    step(&mut app, 128);
    let asleep = app.world().get::<Sleeping>(rod).is_some();
    let mut slide = app.world_mut().get_mut::<PrismaticJoint>(joint).unwrap();
    slide.motor.target_velocity = 0.3;
    step(&mut app, 32);
    let unwoken = position(&app, rod).x;
    app.world_mut().commands().queue(WakeBody(rod));
    step(&mut app, 32);
    println!(
        "  asleep: {asleep}; moved {:.1} mm in 0.5 s after a new target, \
         {:.1} mm after WakeBody",
        unwoken * 1000.0,
        position(&app, rod).x * 1000.0
    );
}
```

Avian's own motor example spawns its bodies with `SleepingDisabled`. That suits bodies
that move all the time, like the arm's links later on; a cylinder that waits for
minutes should sleep, and be woken when its valve switches.

**A force limit of zero means no limit.** The solver applies the limit only when it is
positive and finite. Driving 400 kg along a slide, a motor limited to 100 N needed
0.89 s for 10 cm; set to zero, the motor pushed with 46 kN and needed a third of the
time. Zero is exactly what a cylinder without air pressure should push with, so code
that maps a pressure to a force must disable the motor instead.

**A revolute motor takes the short way.** The motor wraps its position error into
plus or minus half a turn. An arm at -140 degrees told to go to +140 degrees turns the
short way, through 180 degrees, into its own limit at -150 degrees, and stays there:

```rust
/// An arm on a revolute joint with limits at +-150 degrees, at -140
/// degrees; its motor is told to go to +140 degrees.
fn far_target() {
    let mut app = lab();
    let base = app
        .world_mut()
        .spawn((RigidBody::Static, Transform::from_xyz(0.0, 1.0, 0.0)))
        .id();
    let start = -140f32.to_radians();
    let arm = app
        .world_mut()
        .spawn((
            RigidBody::Dynamic,
            Collider::cuboid(0.4, 0.05, 0.05),
            CollisionLayers::NONE,
            Mass(2.0),
            SleepingDisabled,
            Transform::from_xyz(0.0, 1.0, 0.0)
                .with_rotation(Quat::from_rotation_y(start)),
        ))
        .id();
    let motor = AngularMotor::new(MotorModel::SpringDamper {
        frequency: 4.0,
        damping_ratio: 1.0,
    })
    .with_target_position(start)
    .with_max_torque(50.0);
    let hinge = RevoluteJoint::new(base, arm)
        .with_hinge_axis(Vec3::Y)
        .with_angle_limits(-150f32.to_radians(), 150f32.to_radians())
        .with_motor(motor);
    let joint = app.world_mut().spawn(hinge).id();
    step(&mut app, 32);
    let mut hinge = app.world_mut().get_mut::<RevoluteJoint>(joint).unwrap();
    hinge.motor.target_position = 140f32.to_radians();
    step(&mut app, 128);
    let hinge = app.world().get::<RevoluteJoint>(joint).unwrap();
    let rotation = |e| app.world().get::<Rotation>(e).unwrap().0;
    let angle = revolute_angle(hinge, rotation(base), rotation(arm)).unwrap();
    println!(
        "  from -140 to +140 degrees with limits at +-150: after 2 s at {:.1} degrees",
        angle.to_degrees()
    );
}
```

A real servo drive would turn 280 degrees the long way, because it counts angles
without wrapping. The cure is the one a robot controller uses anyway: never send a far
target at once, but a setpoint that moves along a path, a few degrees ahead of the
arm in every step. The SCARA arm below does that.

### Reading a joint

A joint has no "current position" field. What its motor and limits measure, the angle
about its hinge or the distance along its slide, the solver computes from the two
bodies' positions and rotations inside the substep and throws away. An encoder on the
joint, a sensor in Chapter 6's sense, computes it the same way after each step:

```rust
/// The angle of a revolute joint about its hinge axis, in radians, from the
/// rotations of its two bodies: what an encoder on the joint would read,
/// computed as the joint's motor and limits compute it. `None` until the
/// joint's frames are known.
pub fn revolute_angle(joint: &RevoluteJoint, rot1: Quat, rot2: Quat) -> Option<f32> {
    let basis1 = rot1 * joint.local_basis1()?;
    let basis2 = rot2 * joint.local_basis2()?;
    let axis = basis1 * joint.hinge_axis;
    let across = joint.hinge_axis.any_orthonormal_vector();
    let (b1, b2) = (basis1 * across, basis2 * across);
    Some(f32::atan2(b1.cross(b2).dot(axis), b1.dot(b2)))
}

/// How far a prismatic joint has slid along its axis, in meters: the
/// distance between its two anchors, measured along the axis as the first
/// body carries it.
pub fn prismatic_position(
    joint: &PrismaticJoint,
    (pos1, rot1): (Vec3, Quat),
    (pos2, rot2): (Vec3, Quat),
) -> Option<f32> {
    let anchor1 = pos1 + rot1 * joint.local_anchor1()?;
    let anchor2 = pos2 + rot2 * joint.local_anchor2()?;
    let axis = rot1 * joint.local_basis1()? * joint.slider_axis;
    Some((anchor2 - anchor1).dot(axis))
}
```

`revolute_angle` takes a vector across the hinge axis in each body's frame and measures
the signed angle between them about the axis, as the solver does; it is zero where the
two frames agree. `prismatic_position` measures the distance between the two anchors
along the slider axis, as the first body carries it. Both return `None` until Avian has
converted a frame given in world coordinates to local ones. Forces come from a
component you insert on the joint's entity, `JointForces`: the solver writes the
joint's constraint force and torque into it after every step, and with `motor_force`
the force or torque its motor applied.

## A pneumatic cylinder

Most of a production line's motion is compressed air. A double-acting cylinder has a
piston in a barrel and two ports. A 5/2 valve connects one port to the supply and the
other to the exhaust: the cylinder extends, or, with the valve switched, retracts.
Two throttle valves limit the air flowing out, and with it the speed. The force is the
supply pressure times the piston's area: 121 N for a 16 mm bore at 6 bar. And two reed
switches, clamped onto the barrel at adjustable positions, close when the magnet in the
piston passes: the cylinder's only feedback.

In Chapter 6's terms, the valve is an actuator whose command is done when its feedback,
a reed switch, confirms it. The model follows the device:

```rust
/// On the entity of a prismatic joint: a double-acting pneumatic cylinder.
/// The joint's first body is the barrel's mount, the second the piston rod
/// with whatever it carries, and the joint's limits are the stroke, from 0
/// (retracted) to `stroke` (extended). A 5/2 valve always pressurizes one
/// side: the cylinder extends or retracts.
#[derive(Component, Debug, Clone)]
#[require(CylinderState)]
pub struct Cylinder {
    /// From fully retracted to fully extended, in meters.
    pub stroke: f32,
    /// The speed the throttle valves allow, in m/s, both ways.
    pub speed: f32,
    /// What the supply pressure gives: piston area x pressure, in newtons.
    /// Zero: no pressure, and the rod is free.
    pub force: f32,
    /// What reached the valve: extend, or retract.
    pub extend: bool,
    /// Where the reed switches sit along the stroke: the retracted switch
    /// closes below `retracted_at`, the extended one above `extended_at`.
    pub retracted_at: f32,
    pub extended_at: f32,
}

/// What a cylinder's sensors would report after the last step.
#[derive(Component, Debug, Clone, Copy, Default, PartialEq)]
pub struct CylinderState {
    /// Along the stroke, from the joint's two bodies, in meters.
    pub position: f32,
    pub retracted: bool,
    pub extended: bool,
}

impl Cylinder {
    /// A cylinder with its reed switches 2 mm from either end of the stroke.
    pub fn new(stroke: f32, speed: f32, force: f32) -> Self {
        Self {
            stroke,
            speed,
            force,
            extend: false,
            retracted_at: 0.002,
            extended_at: stroke - 0.002,
        }
    }

    /// Force from a bore in millimeters and a pressure in bar (gauge).
    pub fn force_from(bore_mm: f32, bar: f32) -> f32 {
        let radius = bore_mm / 2000.0;
        std::f32::consts::PI * radius * radius * bar * 1.0e5
    }
}

/// The joint of a cylinder that slides along `axis` (in the mount's frame)
/// from `anchor1` on the mount, with its rod's anchor at `anchor2`.
pub fn cylinder_joint(
    mount: Entity,
    rod: Entity,
    axis: Vec3,
    (anchor1, anchor2): (Vec3, Vec3),
    cylinder: &Cylinder,
) -> PrismaticJoint {
    PrismaticJoint::new(mount, rod)
        .with_slider_axis(axis)
        .with_local_anchor1(anchor1)
        .with_local_anchor2(anchor2)
        .with_limits(0.0, cylinder.stroke)
        // Velocity control: reach the throttled speed within a substep if
        // the force allows. No position target (`stiffness` zero).
        .with_motor(LinearMotor::new(MotorModel::AccelerationBased {
            stiffness: 0.0,
            damping: 1.0,
        }))
}
```

The `Cylinder` sits on the joint's entity, next to the `PrismaticJoint` that
`cylinder_joint` builds: a slide with the stroke as its limits and a velocity motor,
`AccelerationBased` with `damping: 1.0`. The motor reaches the throttled speed within
each substep if its force allows; the force limit stands for the pressure; the limits
are the end of the stroke. The reed switches are positions along the stroke, read after
each step into `CylinderState`. The valve reaches the motor just before the step:

```rust
/// A valve that switched reaches the joint's motor. A body at rest falls
/// asleep, and Avian simulates no sleeping body: a changed motor alone
/// would not move it, so the rod is woken.
fn drive_cylinders(
    mut cylinders: Query<(&Cylinder, &mut PrismaticJoint), Changed<Cylinder>>,
    sleeping: Query<(), With<Sleeping>>,
    mut commands: Commands,
) {
    for (cylinder, mut joint) in &mut cylinders {
        let motor = &mut joint.motor;
        // Avian reads a force limit of zero as "no limit". A cylinder
        // without pressure pushes with nothing: no motor at all.
        motor.enabled = cylinder.force > 0.0;
        motor.max_force = cylinder.force;
        motor.target_velocity = match cylinder.extend {
            true => cylinder.speed,
            false => -cylinder.speed,
        };
        if sleeping.contains(joint.body2) {
            commands.queue(WakeBody(joint.body2));
        }
    }
}
```

It runs only for cylinders whose valve or pressure changed, in the set
`MechanismSystems::Drive` inside Avian's `PhysicsSystems::First`, and it deals with
two of the three surprises: no pressure disables the motor, and a sleeping rod is woken.
`MechanismsPlugin` adds it with the readers in `MechanismSystems::Read`, after the step.

### Speed, load and pressure

The lab's third part puts the model to the test of a data sheet: a 16 mm cylinder at
0.5 m/s pushes a box 20 cm across a table, the box's friction on the table standing for
the load:

```rust
/// A 16 mm cylinder pushes a load across a table: the time from the valve
/// to the extended switch, at two pressures.
fn push_load(mass: f32, bar: f32) -> (Option<f32>, f32) {
    let mut app = lab();
    app.world_mut().spawn((
        RigidBody::Static,
        Collider::cuboid(3.0, 0.1, 1.0),
        Friction::new(0.6),
        Transform::from_xyz(0.0, -0.05, 0.0),
    ));
    let frame = app
        .world_mut()
        .spawn((RigidBody::Static, Transform::from_xyz(-0.2, 0.05, 0.0)))
        .id();
    // The rod and its pusher plate: 1.5 kg.
    let rod = app
        .world_mut()
        .spawn((
            RigidBody::Dynamic,
            Collider::cuboid(0.02, 0.06, 0.1),
            Mass(1.5),
            Transform::from_xyz(-0.2, 0.05, 0.0),
        ))
        .id();
    // The load: a box resting on the table, just in front of the plate.
    let size = Vec3::new(0.2, 0.1, 0.2);
    app.world_mut().spawn((
        RigidBody::Dynamic,
        Collider::cuboid(size.x, size.y, size.z),
        Mass(mass),
        Friction::new(0.5),
        Transform::from_xyz(-0.09, 0.05, 0.0),
    ));
    let mut cylinder = Cylinder::new(0.2, 0.5, Cylinder::force_from(16.0, bar));
    cylinder.extend = true;
    let slide =
        cylinder_joint(frame, rod, Vec3::X, (Vec3::ZERO, Vec3::ZERO), &cylinder);
    let joint = app
        .world_mut()
        .spawn((slide, cylinder, JointForces::new(), JointCollisionDisabled))
        .id();
    let mut took = None;
    let mut force: f32 = 0.0;
    for k in 1..=192_u16 {
        step(&mut app, 1);
        let pushed = app.world().get::<JointForces>(joint).unwrap();
        force = pushed.motor_force().abs();
        if took.is_none() && app.world().get::<CylinderState>(joint).unwrap().extended {
            took = Some(f32::from(k) / 64.0);
        }
    }
    (took, force)
}
```

```text
-- a 16 mm cylinder, 0.5 m/s, pushing a box 20 cm across a table
  load    friction  6 bar (121 N)        4 bar (80 N)
   1.2 kg    6.5 N    extended in 0.41 s     extended in 0.42 s
  10.0 kg   54.0 N    extended in 0.48 s     extended in 0.55 s
  18.0 kg   97.1 N    extended in 0.64 s     stalled at  80 N
  20.0 kg  107.9 N    extended in 0.88 s     stalled at  80 N
...
```

A light load moves at the throttled speed: 20 cm at 0.5 m/s, 0.40 s. As the load nears
the force, the stroke takes longer, because what is left of the force accelerates the
load more and more slowly, and a load beyond the force stalls the cylinder where it
stands. At 4 bar, 80 N, the 18 kg box never moves. On the line, a supply pressure that
drops in the afternoon shows up first as strokes that take longer, then as strokes that
never finish. Control logic that waits for the extended switch with a timeout notices
the second; a stroke time that is trended (the second exercise) notices the first.

### The force you set and the force you get

The last lines of the lab press the cylinder's rod against a wall 2 cm thick, at
6 bar, with three rod masses:

```text
-- the cylinder at 6 bar, its rod pressed against a wall 2 cm thick
  rod 0.5 kg: m v / h =  96 N, motor pushes  94.0 N, rod 50.0 mm past the wall's face
  rod 1.5 kg: m v / h = 288 N, motor pushes 120.6 N, rod  8.2 mm past the wall's face
  rod 4.0 kg: m v / h = 768 N, motor pushes 120.6 N, rod  3.1 mm past the wall's face
```

Two things are going on, and both are worth knowing before you trust a force from a
simulation.

**A velocity motor cannot push harder than its target speed asks for.** In every
substep it applies the impulse that would bring the rod to its target speed, `m v`, and
against a wall that impulse is spent and asked for again in the next substep: a force of
`m v / h`, with `h` the substep, 1/384 s. For a 0.5 kg rod at 0.5 m/s that is 96 N, less
than the 121 N the pressure gives, and the motor reported 94 N. With 1.5 kg and more,
the limit decides. A rod as light as the force class of its cylinder needs a speed
target high enough, or a mass that is realistic: the rod, the piston and what is
bolted to them.

**Contacts are springs.** Avian's contacts are soft constraints with a stiffness
proportional to the mass of the bodies involved. A steady force much larger than a
body's weight presses it visibly into whatever it touches: 8 mm for 121 N on 1.5 kg, and
on 0.5 kg the rod went right through the wall, until the end of its stroke stopped it.
The parts of this volume weigh a kilogram, the cylinders push with a hundred newtons, and
in normal operation the two never meet head on: the pusher moves a part across a belt
with a few newtons of friction. A jammed part is the exception, and in a simulation a
jam is something to detect (a stroke that does not finish), not to measure.

## A sorter

The chapter's first window, `ch09_pusher`, puts two cylinders to work. Housings come
along a belt; an upstream inspection has marked some of them as rejects. A pin, raised
by a 16 mm cylinder from below the belt, holds each part at the sorting spot, where a
light barrier sees it and a sensor reads its mark. A reject is pushed across the belt
onto a chute by a second 16 mm cylinder; a good part passes when the pin goes down. Both
cylinders are the `Cylinder` above, each with two reed switches. The pusher is a body
on a slide, with its head's mass and a frame to mount on:

```rust
// The pusher: a 16 mm cylinder on the near side, its head pushing
// across the belt (+z). Head and rod weigh 1.5 kg.
let head_center = Vec3::new(SPOT_X, top + 0.035, -(WIDTH + HEAD.z) / 2.0);
let head = commands
    .spawn((
        Name::new("pusher head"),
        Slab {
            size: HEAD,
            look: Look::Steel,
        },
        RigidBody::Dynamic,
        Collider::cuboid(HEAD.x, HEAD.y, HEAD.z),
        CollisionLayers::new(FlowLayer::Fixture, FlowLayer::Part),
        // A slippery plastic face. A head that drags the next part
        // sideways as it returns pulls the part's corner onto the end
        // of the near guide, where it catches.
        Friction::new(0.02).with_combine_rule(CoefficientCombine::Min),
        Mass(1.5),
        Transform::from_translation(head_center),
    ))
    .id();
let pusher = Cylinder::new(PUSH_STROKE, 0.5, Cylinder::force_from(16.0, 6.0));
let pusher_joint = commands
    .spawn((
        Name::new("pusher cylinder"),
        cylinder_joint(
            frame,
            head,
            Vec3::Z,
            (head_center - Vec3::X * SPOT_X, Vec3::ZERO),
            &pusher,
        ),
        pusher,
        JointForces::new(),
    ))
    .id();
```

As in Chapter 8's cell, the plant writes what perfect sensors would report and follows
what reached its valves; eight signals connect it to the control logic. The sequence is
a resource with a step and the time it started:

```rust
/// The sorter's sequence: commands once per step, then waits for the
/// switch that confirms it, with a timeout. A switch whose reading is not
/// good confirms nothing.
fn control_sorter(
    clock: Res<SignalClock>,
    signals: Res<SorterSignals>,
    mut sorter: ResMut<Sorter>,
    mut operator: ResMut<Operator>,
    readings: Query<&Reading>,
    mut actuators: Query<&mut ActuatorCommand>,
) -> Result {
    let now = clock.now_s;
    let is = |signal, wanted: bool| {
        readings
            .get(signal)
            .is_ok_and(|r| r.quality.is_good() && r.value == Value::Bool(wanted))
    };
    let [mut stop, mut pusher] =
        actuators.get_many_mut([signals.stop, signals.pusher])?;
    let step = sorter.step;
    let next = match step {
        Sort::Wait => (is(signals.at_stop, true) && is(signals.stop_raised, true))
            .then(|| {
                if is(signals.reject, true) {
                    pusher.set(Value::Bool(true));
                    Sort::Push
                } else {
                    stop.set(Value::Bool(false));
                    Sort::Lower
                }
            }),
        Sort::Push => is(signals.pusher_extended, true).then(|| {
            sorter.last_push_s = Some(now - sorter.since_s);
            pusher.set(Value::Bool(false));
            Sort::Return
        }),
        Sort::Return => is(signals.pusher_retracted, true).then(|| {
            sorter.rejected += 1;
            Sort::Wait
        }),
        Sort::Lower => is(signals.stop_lowered, true).then_some(Sort::Pass),
        Sort::Pass => is(signals.at_stop, false).then(|| {
            stop.set(Value::Bool(true));
            sorter.passed += 1;
            Sort::Raise
        }),
        Sort::Raise => is(signals.stop_raised, true).then_some(Sort::Wait),
        // An operator cleared the cause: retract the pusher, let a part
        // over the lowered pin pass, raise the pin once nothing is over it,
        // and start again.
        Sort::Fault => operator.reset.then(|| {
            operator.reset = false;
            pusher.set(Value::Bool(false));
            if is(signals.at_stop, false) {
                stop.set(Value::Bool(true));
                Sort::Raise
            } else if stop.value == Some(Value::Bool(false)) {
                Sort::Pass
            } else {
                Sort::Return
            }
        }),
    };
    if let Some(next) = next {
        if step == Sort::Fault {
            sorter.fault = None;
        }
        sorter.step = next;
        sorter.since_s = now;
    } else if let Some(limit) = step.timeout_s()
        && now - sorter.since_s > limit
    {
        sorter.fault = Some(step);
        sorter.step = Sort::Fault;
        sorter.since_s = now;
    }
    Ok(())
}
```

Each step gives its command once, when it is entered, and waits for the switch that
confirms it: the pusher's extended switch after the extend command, its retracted
switch after the retract command, the pin's lowered switch, the barrier going clear as
the part leaves. A confirmation that does not come within the step's time limit stops
the sorter in `Fault`, with the step that timed out. A reading whose quality is not good
confirms nothing. The operator's reset (`R`) retracts the pusher, lets a part over the
lowered pin pass, and raises the pin once nothing stands over it.

```sh
cargo run -p ch09-mechanisms --example ch09_pusher
```

![The sorter after 12 seconds. The pusher's head (gray block) pushes a reject (red) across the belt onto the chute in front; a good part (orange) waits behind it, and the next reject comes along the belt. The panel lists the sorter's signals with the device time at which each value was true; the last push took 0.50 s, the time the extended switch confirmed it.](../images/screens/ch09_pusher.png)

`J` puts a block across the chute's mouth. The next reject stops the pusher halfway, its
extended switch never closes, and after a second the sorter shows `Fault (Push timed
out)`. `P` lowers the supply pressure to 3 bar: the 1.2 kg housings still move at the
throttled speed. Before a pusher extends, a real sorter can check that its path is clear;
Chapter 10's shape casts can do that.

### What the first version taught

The sorter in the listing is its fifth version. The first four failed in ways that a
commissioning engineer would recognize, which is the point of simulating them:

- **A thin pusher plate** left the space behind it empty while it was extended. The
  next part slipped in behind the plate, and the returning plate shoved it off the
  belt's near side. Real pusher heads are blocks as deep as their stroke, and so is this
  one.
- **A barrier in the middle of the spot** saw a part 7 cm before it reached the pin. The
  push started early and caught the part off center. The barrier now sits just in front
  of the pin.
- **One belt through the stop** kept parts in a queue touching each other, so the barrier
  never saw a gap and the pin could not rise between two parts (Chapter 8's first
  exercise). The belt after the pin runs twice as fast, and five millimeters lower,
  because a box that slides from one box onto another of the same height catches on its
  edge.
- **A head with steel friction** dragged the waiting part sideways as it returned, until
  the part's corner caught on the end of the guide. The head has a slippery face now, as
  pusher heads with plastic pads do.

Each fault showed up as what it would be on a real line: a sequence that timed out, or
a part on the floor.

## A vacuum gripper

Grasping by friction is fragile in a rigid-body solver. Fingers must squeeze, contacts
jitter, and a part slips as soon as the arm accelerates. Many pick-and-place cells do
not grasp at all: they hold parts with vacuum cups, and a part held by a vacuum cup
behaves like a part welded to it until the vacuum is released.

So model it that way. When the cup's sensor sees a part and the vacuum is switched on,
create a fixed joint between the cup and the part; when the vacuum is switched off,
despawn the joint. The model then has the right behavior (a held part moves with the
cup, and its mass loads the arm's motors), and its failure modes are the real ones: no
part under the cup means no vacuum, and the control logic must notice.

```rust
/// On a sensor collider at the face of a vacuum cup: what the cup does. The
/// cup holds a part with a fixed joint between the cup's body and the part,
/// created when the vacuum is reached and despawned when it is released.
/// Give the sensor the layers of [`FlowLayer::barrier`] explicitly, as a
/// barrier's (Chapter 8): it sees parts and nothing else.
#[derive(Component, Debug, Clone)]
#[require(Sensor, CollidingEntities)]
pub struct VacuumCup {
    /// The body the cup is mounted on: the joint's first body.
    pub body: Entity,
    /// What reached the vacuum valve.
    pub valve: bool,
    /// The part held, and the joint that holds it.
    pub held: Option<(Entity, Entity)>,
    /// Since when a part has sealed the cup with the valve open.
    pub sealed_since_s: Option<f64>,
    /// A torn or dirty cup never reaches its vacuum (for fault drills).
    pub leaking: bool,
}

/// How long the vacuum takes to build up once a part seals the cup.
pub const VACUUM_BUILD_S: f64 = 0.06;
```

`VacuumCup` sits on a thin sensor collider at the cup's face, which sees parts the way a
barrier does, and names the body the cup is mounted on. The vacuum switch reports `true`
while the cup holds a part, which the cup grants only after a part has sealed it for
60 ms with the valve open. `leaking` stands for a torn cup, for fault drills.

### A joint without a jolt

The lab's fourth part creates a fixed joint between a cup turned by 30 degrees, rising
at 0.2 m/s, and a part at rest under it:

```text
-- a fixed joint created between a cup and a resting part: its first step
  default frames   : the part moved (0.010, 0.053, -0.000) m, turned 30.0 deg
  frame of the pose: the part moved (0.000, 0.003, -0.000) m, turned 0.0 deg
```

With the default frames, a fixed joint makes the two bodies' origins and rotations
coincide: the part jumped 5 cm into the cup and turned to the cup's orientation within
one step. A real cup holds a part where it touched it. The frame of the part's pose in
the cup body's coordinates does that:

```rust
/// The frame, in the cup body's coordinates, at which a part sits now. A
/// fixed joint with this as the first body's frame (and the part's own
/// origin as the second) holds the part where it is. With the default
/// frames, the joint would pull the part's center onto the cup's body and
/// turn it to the body's orientation, in one step.
pub fn grip_frame(cup: (Vec3, Quat), part: (Vec3, Quat)) -> Isometry3d {
    let (cup_position, cup_rotation) = cup;
    let (part_position, part_rotation) = part;
    let inverse = cup_rotation.inverse();
    Isometry3d::new(
        inverse * (part_position - cup_position),
        inverse * part_rotation,
    )
}
```

With it, the part moved 3 mm in the first step, the distance the cup rose, and did not
turn. The vacuum applies it just before the step:

```rust
/// The vacuum, before the step: a part that has sealed the open cup for
/// `VACUUM_BUILD_S` is gripped where it is; a closed valve releases it.
fn apply_vacuum(
    physics: Res<Time<Physics>>,
    mut cups: Query<(&mut VacuumCup, &CollidingEntities)>,
    bodies: Query<(&Position, &Rotation)>,
    joints: Query<(), With<FixedJoint>>,
    parts: Query<(), With<RigidBody>>,
    mut commands: Commands,
) {
    let now = physics.elapsed_secs_f64();
    for (mut cup, touching) in &mut cups {
        // A grip whose part went away (despawned with its joint) is over.
        if let Some((_, joint)) = cup.held
            && !joints.contains(joint)
        {
            cup.held = None;
        }
        if !cup.valve {
            cup.sealed_since_s = None;
            if let Some((part, joint)) = cup.held.take() {
                commands.entity(joint).try_despawn();
                commands.entity(part).try_insert(FlowLayer::part());
            }
            continue;
        }
        if cup.held.is_some() {
            continue;
        }
        let part = touching.iter().copied().find(|&e| parts.contains(e));
        let Some(part) = part.filter(|_| !cup.leaking) else {
            cup.sealed_since_s = None;
            continue;
        };
        let since = *cup.sealed_since_s.get_or_insert(now);
        if now - since + 1e-9 < VACUUM_BUILD_S {
            continue;
        }
        let (Some(at_cup), Some(at_part)) =
            (pose(&bodies, cup.body), pose(&bodies, part))
        else {
            continue;
        };
        let joint = commands
            .spawn((
                Name::new("grip"),
                FixedJoint::new(cup.body, part)
                    .with_local_frame1(grip_frame(at_cup, at_part)),
                GripOf(part),
            ))
            .id();
        // The cup presses on the part it holds; the solver should not push
        // them apart. A held part leaves the parts' layer for one the cup
        // ignores, and the narrow phase ends their contact as any other.
        commands.entity(part).insert(FlowLayer::held());
        cup.held = Some((part, joint));
    }
}
```

A held part must not collide with the cup that holds it: the cup presses on it, the
contact pushes it out, the joint pulls it back, and the solver fights itself. The obvious
tool, `JointCollisionDisabled` on the grip's joint, removes the contacts the two bodies
already have when it is inserted, but in Avian 0.8 it removes them behind the back of
the collision events: a sensor collider on the same body, such as the
cup's own sensor, keeps the part in its `CollidingEntities` forever. The first version of
the cell's arm placed a part, came back to the pick spot, and gripped the part it had
just placed, half a meter away on the packing belt. So a held part changes its collision
layers instead (Chapter 8), from `FlowLayer::part()` to `FlowLayer::held()`: a layer
that collides with fixtures and parts, but not with the cup, and that barriers do not
see. The narrow phase ends the contact with the cup as it ends any other, events and all.
On release the part gets its old layers back.

## A small robot arm

The SCARA arm (Selective Compliance Assembly Robot Arm) is the classic pick-and-place
robot: two links turning about vertical axes, shoulder and elbow, stiff in the vertical
and compliant in the horizontal, with a vertical axis at the end of the second link, the
quill. This chapter's arm has an upper arm of 40 cm and a forearm of 35 cm, a pneumatic
quill with a stroke of 11 cm, and the vacuum cup at the quill's tip. A real SCARA's quill
is a servo axis and turns about itself, a fourth axis that keeps a part's orientation; a
simple pick-and-place unit uses a cylinder and has no fourth axis, and so does this arm
(the first exercise adds it).

The arm is four bodies and three joints, plus the grip while it holds a part:

![The SCARA arm as entities. Bodies (blue) are connected by joints (green), each an entity of its own that names its two bodies; the grip (red) exists only while the cup holds a part. The cup and its sensor are child colliders of the quill: part of its body.](../images/ch09-arm-joints.svg)

```rust
// The joints. The shoulder's frame on the column is turned to the
// arm's facing, so its angle is zero there.
let torque = |limit| {
    AngularMotor::new(MotorModel::SpringDamper {
        frequency: 30.0,
        damping_ratio: 1.0,
    })
    .with_max_torque(limit)
};
let half_upper = Vec3::X * spec.upper_m / 2.0;
let shoulder_joint = commands
    .spawn((
        Name::new("shoulder"),
        RevoluteJoint::new(column, upper)
            .with_hinge_axis(up)
            .with_local_anchor1(shoulder - column_size.y / 2.0 * up - spec.base)
            .with_local_basis1(Quat::from_rotation_y(spec.facing))
            .with_local_anchor2(-half_upper)
            .with_angle_limits(-150f32.to_radians(), 150f32.to_radians())
            .with_motor(torque(spec.torque[0]).with_target_position(q1)),
        JointForces::new(),
    ))
    .id();
let elbow_joint = commands
    .spawn((
        Name::new("elbow"),
        RevoluteJoint::new(upper, fore)
            .with_hinge_axis(up)
            .with_local_anchor1(half_upper - up * spec.fore_drop)
            .with_local_anchor2(-Vec3::X * spec.fore_m / 2.0)
            .with_angle_limits(-145f32.to_radians(), 145f32.to_radians())
            .with_motor(torque(spec.torque[1]).with_target_position(q2)),
        JointForces::new(),
    ))
    .id();
let quill_joint = commands
    .spawn((
        Name::new("quill cylinder"),
        cylinder_joint(
            fore,
            quill,
            -up,
            (
                Vec3::X * spec.fore_m / 2.0 - up * LINK.y / 2.0,
                up * spec.quill_m / 2.0,
            ),
            &spec.quill,
        ),
        spec.quill.clone(),
        JointForces::new(),
    ))
    .id();
```

The shoulder's frame on the column is turned to the arm's facing, so its angle is zero
there: robots are installed facing their work, and the cell's arm faces halfway between
its pick and its place spot. The motors are spring-dampers at 30 Hz, with torque limits
of 60 and 30 N m. The forearm hangs 10 cm below the upper arm, as on a real SCARA, and
the quill is the `Cylinder` of the sorter, mounted on the forearm's tip and sliding
downward. Its cup is a child collider, with the sensor:

```rust
// The cup: a child collider of the quill, so part of the quill's body
// (a hierarchy for a rigid attachment), and the sensor at its face.
let cup_center = -up * (spec.quill_m / 2.0 + CUP_HEIGHT / 2.0);
let mut cup = Entity::PLACEHOLDER;
commands.entity(quill).with_children(|children| {
    children.spawn((
        Name::new("cup"),
        ArmShape {
            part: ArmPart::Cup,
            size: Vec3::new(2.0 * CUP_RADIUS, CUP_HEIGHT, 2.0 * CUP_RADIUS),
        },
        Collider::cylinder(CUP_RADIUS, CUP_HEIGHT),
        // The cup presses on parts, and touches nothing else.
        CollisionLayers::new(FlowLayer::Fixture, FlowLayer::Part),
        Transform::from_translation(cup_center),
    ));
    cup = children
        .spawn((
            Name::new("cup sensor"),
            VacuumCup::new(quill),
            FlowLayer::barrier(),
            Collider::cuboid(0.03, 0.006, 0.03),
            Transform::from_translation(
                cup_center - up * (CUP_HEIGHT / 2.0 + 0.002),
            ),
        ))
        .id();
});
```

### Inverse kinematics

Moving the arm means choosing the two angles that put the forearm's tip above a point.
For two links in a plane this has a closed-form solution:

```rust
/// Which way the elbow points, seen from above.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Elbow {
    Left,
    Right,
}

/// The shoulder and elbow angles that put the tip of a two-link arm (links
/// `upper` and `fore` long) at `target`, a point in the arm's plane relative
/// to the shoulder. Angles are counterclockwise seen from above, the
/// shoulder's from the arm's zero direction (`x`), the elbow's from the
/// upper arm. `None` if the target is out of reach.
pub fn inverse_kinematics(
    upper: f32,
    fore: f32,
    target: Vec2,
    elbow: Elbow,
) -> Option<[f32; 2]> {
    let reach2 = target.length_squared();
    let cos_elbow = (reach2 - upper * upper - fore * fore) / (2.0 * upper * fore);
    if !(-1.0..=1.0).contains(&cos_elbow) {
        return None;
    }
    let bend = cos_elbow.acos();
    let q2 = match elbow {
        Elbow::Left => bend,
        Elbow::Right => -bend,
    };
    let q1 =
        target.y.atan2(target.x) - (fore * q2.sin()).atan2(upper + fore * q2.cos());
    Some([q1, q2])
}

/// Where the tip is for the angles `q`: the inverse of the above.
pub fn forward_kinematics(upper: f32, fore: f32, q: [f32; 2]) -> Vec2 {
    let elbow = Vec2::from_angle(q[0]) * upper;
    elbow + Vec2::from_angle(q[0] + q[1]) * fore
}
```

The law of cosines gives the elbow angle from the distance to the target; there are two
solutions, elbow left or right, and the arm keeps to one. The shoulder angle is the
direction to the target minus the angle the forearm adds. The angles are counted
counterclockwise seen from above, as a turn about Bevy's `y` axis; the plane's second
axis is therefore the world's `-z`, which `plane_of` takes care of. `Scara::angles_for`
turns a world point into the arm's plane, relative to its facing, and asks this
function.

### Moving along a path

Sending the target angles to the motors at once would turn each joint as fast as its
motor can, in no coordinated way, and a far target the short way round. A robot
controller instead plans a path in joint space and streams setpoints along it. The
arm's moves follow a trapezoidal profile: accelerate, cruise, brake, scaled so that both
joints start and finish together:

```rust
/// Starts a move to the angles `to`, from the current setpoint (or the
/// encoders if the arm is idle). The unit profile is as fast as the
/// slower axis allows for its share of the move.
pub fn move_to(&mut self, to: [f32; 2]) {
    let from = match &self.path {
        Some(path) => path.setpoint().0,
        None => self.angles,
    };
    let mut speed = f32::INFINITY;
    let mut acceleration = f32::INFINITY;
    for axis in 0..2 {
        let distance = (to[axis] - from[axis]).abs();
        if distance > 1e-6 {
            speed = speed.min(self.speed[axis] / distance);
            acceleration = acceleration.min(self.acceleration[axis] / distance);
        }
    }
    let profile = if speed.is_finite() {
        Trapezoid {
            distance: 1.0,
            speed,
            acceleration,
        }
    } else {
        Trapezoid {
            distance: 0.0,
            speed: 1.0,
            acceleration: 1.0,
        }
    };
    self.path = Some(ScaraPath {
        from,
        to,
        profile,
        elapsed_s: 0.0,
    });
}
```

`Trapezoid` is the profile of a unit move, from 0 to 1; its speed and acceleration are
the tightest that each axis's limits allow for its share of the move (3 and 4 rad/s,
12 and 16 rad/s²). Every fixed step, the setpoints for the end of the step reach the
motors:

```rust
/// Each step, the setpoints of the moves in progress, for the end of the
/// step, reach the joints' motors: a target angle and the speed at which it
/// moves. The motors are position controllers; the speed lets them follow
/// the profile instead of lagging behind it.
fn drive_scaras(
    time: Res<Time>,
    mut arms: Query<&mut Scara>,
    mut joints: Query<&mut RevoluteJoint>,
) {
    let dt = time.delta_secs();
    for mut arm in &mut arms {
        let joint_entities = arm.joints;
        let Some(path) = arm.path.as_mut() else {
            continue;
        };
        path.elapsed_s += dt;
        let (angles, rates) = path.setpoint();
        for axis in 0..2 {
            if let Ok(mut joint) = joints.get_mut(joint_entities[axis]) {
                joint.motor.target_position = angles[axis];
                joint.motor.target_velocity = rates[axis];
            }
        }
    }
}
```

The target velocity matters as much as the target angle. A spring-damper motor pulls
toward its target position and damps toward its target velocity; given the profile's
velocity, it follows the path instead of lagging behind it, the velocity feedforward of
any servo drive. After the step, the encoders read both angles, and the arm is in
position when its move is over and both angles are within half a degree of the target,
nearly at rest.

Why 30 Hz? A motor sees only the two bodies its joint connects. The shoulder's motor
computes its correction for the upper arm alone, and the forearm, the quill and the part
hanging from the upper arm absorb much of it through the other joints. Tuned at 10 Hz,
the arm lagged its path by more than ten degrees in the swing; at 30 Hz the lag is two
to three degrees, as the next section measures. A motor's frequency on a chain is a
tuning knob, not the frequency you will observe.

## How stiff is a chain of joints?

The arm is a chain: column, shoulder, upper arm, elbow, forearm, slide, quill, grip,
part. Each joint is solved in turn, once per substep, and a chain under load ends each
substep with a little error at every joint. `ch09_joint_sag` measures it. First the arm
holds a part straight out at its full reach of 0.75 m for two seconds, at several step
rates and substep counts; then it picks a part from a table with its cup and swings it
through a quarter turn, as the cell does:

```rust
/// The arm straight out, holding a part under its cup, for two seconds.
fn full_reach(hz: f64, substeps: u32) {
    let mut spec = cell_arm(Vec3::ZERO, 0.0, BELT_TOP + PART_SIZE.y);
    spec.start = [0.0, 0.0];
    let face = spec.cup_face_height();
    let (mut app, arm) = arm_app(hz, substeps, &spec);
    let (quill, rotation) = pose(&app, arm.quill);
    let center = Vec3::new(quill.x, face - PART_SIZE.y / 2.0, quill.z);
    let held = app
        .world_mut()
        .spawn(part("part".into(), center, rotation))
        .id();
    app.update();
    let frame = grip_frame(pose(&app, arm.quill), pose(&app, held));
    app.world_mut()
        .spawn(FixedJoint::new(arm.quill, held).with_local_frame1(frame));
    let steps = (2.0 * hz) as usize;
    for _ in 0..steps {
        app.update();
    }
    let joints = app.world().get::<Scara>(arm.arm).unwrap().joints;
    let drop = (face - (pose(&app, held).0.y + PART_SIZE.y / 2.0)) * 1000.0;
    println!(
        "{hz:4.0} Hz x {substeps:2}  {:6.2}  {:6.2}  {:7.2}  {:6.2}",
        gap(&app, joints[0]),
        gap(&app, joints[1]),
        drop,
        tilt(&app, held),
    );
}
```

```sh
cargo run -p ch09-mechanisms --example ch09_joint_sag
```

```text
-- holding a 1.2 kg part straight out at 0.75 m, after 2 s (tilt: the part's)
step rate   shoulder   elbow cup drop    tilt
            gap [mm]    [mm]     [mm]   [deg]
  64 Hz x  1  211.13  190.07   -71.06  116.18
  64 Hz x  2  219.12  145.49  -443.45   65.48
  64 Hz x  6    0.55    0.26    12.63    2.56
  64 Hz x 12    0.34    0.16     3.94    0.52
  64 Hz x 24    0.07    0.10     1.53    0.16
 128 Hz x  6    0.21    0.36     6.15    0.81
 256 Hz x  6    0.05    0.06     1.66    0.27
-- picking the part and swinging it a quarter turn in 0.77 s, at 64 Hz
quill   stroke  substeps  lifted   tilt  path error  in position
                                 [deg]    [deg]  after
0.8 kg  110 mm   6        yes     12.0      2.1  1.75 s
0.8 kg  120 mm   6        no     167.0    264.8  never
0.8 kg  120 mm  12        no     174.8    288.9  never
2.0 kg  110 mm   6        yes      4.2      2.7  1.53 s
2.0 kg  120 mm   6        yes      4.6      2.9  1.77 s
2.0 kg  110 mm  12        yes      1.8      2.2  1.00 s
```

**Few substeps are not a little worse; they are wrong.** With one or two substeps the arm
came apart: joint gaps of tens of centimeters, a part turned over. From six on, the
joints stay together, within half a millimeter at the shoulder, and what remains is
sag: the cup ends 12.6 mm below where it should be, and the part hangs 2.6 degrees off
level. Twelve substeps cut the drop by three, twenty-four by eight. That is Chapter 7's tuning order at
work: the substeps come from the stiffest mechanism.

**Mass ratios matter as much.** The first quill weighed 0.8 kg, a light rod between a
2.5 kg forearm and a 1.2 kg part. An iterative solver converges slowly when a light body
sits between heavy ones, because each joint's correction moves the light body most and
the heavy ones hardly at all. Swinging the part, that quill let it tilt by 12 degrees on
its grip; and when the quill had first pressed its cup two centimeters onto the part,
the arm left its path entirely and never arrived, at six substeps and at twelve. A quill
of 2 kg, which is what a guided quill with its bearings and the cup's bracket weighs,
keeps the tilt at four degrees and arrives. The cell uses it, with a stroke of 11 cm that
presses the cup one centimeter onto a part, the travel of a spring-loaded cup.

**Settling costs time.** The swing takes 0.77 s on its profile; the arm is within half a
degree and nearly at rest after 1.53 s at six substeps and after 1.00 s at twelve. The
cell's cycle pays that twice.

For the twin, six substeps stay (Chapter 7 measured what they cost for the whole line),
and the arm is built for them: a quill of realistic mass, a stroke that does not crush,
and tolerances measured here. A study of the arm's accuracy itself would run its own
model at 24 substeps, or use a better tool (see the last section).

## The pick-and-place cycle

A real cell does not move on timers. Each step of its sequence waits for a sensor to
confirm the last one: the part is at the pick spot, the quill is down, the vacuum is
reached, the quill is up. If a confirmation does not come in time, the sequence stops in
a fault instead of placing nothing on the packing belt. Written this way, the sequence is
control logic, separate from the plant it drives, and the twin's robot cell can use the
same code. It lives in `twin2-physics/src/cell.rs`:

![The pick-and-place sequence. Each arrow is labeled with the confirmation the step waits for and, after the slash, the command that starts the next step. Steps with a time limit go to Fault when their confirmation does not come in time.](../images/ch09-pick-place.svg)

```rust
/// The steps of the cycle. Each waits for a sensor before the next command.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Step {
    /// The arm goes above the pick spot and waits for a part there.
    WaitPart,
    /// The quill goes down onto the part...
    Down,
    /// ...the vacuum is switched on and must be reached...
    Grip,
    /// ...and the quill comes up with the part.
    Up,
    /// The part waits above the pick spot until the place spot is clear.
    WaitPlace,
    /// The arm swings to the place spot...
    ToPlace,
    /// ...the quill goes down...
    PlaceDown,
    /// ...the vacuum is switched off and must be gone...
    Release,
    /// ...and the quill comes up empty. Then back to `WaitPart`.
    Leave,
    /// A confirmation did not come in time: the cell stops.
    Fault,
}

impl Step {
    /// How long a step may wait for its confirmation. Waiting for material
    /// is not a fault.
    pub fn timeout_s(self) -> Option<f64> {
        match self {
            Step::WaitPart | Step::WaitPlace | Step::Fault => None,
            Step::Grip | Step::Release => Some(0.5),
            Step::Down | Step::Up | Step::PlaceDown | Step::Leave => Some(1.5),
            Step::ToPlace => Some(3.0),
        }
    }
}

/// On the cell's entity: where its sequence is, since when, and what it
/// counted.
#[derive(Component, Debug, Clone)]
pub struct Sequence {
    pub step: Step,
    pub since_s: f64,
    /// The step that timed out, while in `Fault`.
    pub fault: Option<Step>,
    pub picked: u32,
    pub placed: u32,
    /// Time between the last two picks.
    pub cycle_s: Option<f64>,
    pub last_pick_s: Option<f64>,
}
```

The sequence is a component on the cell's entity, not a Bevy state (Volume 1, Chapter 10):
a plant has several cells, each in its own step. Waiting for material, a part at the
pick spot or a clear place spot, has no time limit; everything the cell does itself has
one, measured from the step's start.

### Ten signals

The cell has ten signals, made by `spawn_cell` and fed by whatever simulation source it
is given: the barriers at the pick and the place spot, the quill's reed switches, the
vacuum switch, the two encoders, and three actuators: the quill's valve, the vacuum
valve, and the arm. The arm is an actuator in the way a robot controller is one to a
PLC: its command is the number of a taught position (home, pick, place), and its
feedback is the number of the position it stands at, or -1 while it moves. The plant
measures them like this:

```rust
/// What perfect sensors would report after the last step: the barriers,
/// the quill's reed switches, the vacuum switch, the encoders, and the arm's
/// position when it stands at its goal.
fn measure_cells(
    cells: Query<&PickPlaceCell>,
    barriers: Query<&Barrier>,
    quills: Query<&CylinderState>,
    cups: Query<&VacuumCup>,
    arms: Query<&Scara>,
    actuations: Query<&Actuation>,
    mut truths: Query<&mut TrueValue>,
) {
    let mut set = |entity: Entity, value: Value| {
        if let Ok(mut truth) = truths.get_mut(entity) {
            truth.0 = value;
        }
    };
    for cell in &cells {
        let s = &cell.signals;
        let seen = |barrier| barriers.get(barrier).is_ok_and(|b| b.interrupted);
        set(s.part_at_pick, Value::Bool(seen(cell.pick_barrier)));
        set(s.place_occupied, Value::Bool(seen(cell.place_barrier)));
        if let Ok(quill) = quills.get(cell.bodies.quill_joint) {
            set(s.quill_up, Value::Bool(quill.retracted));
            set(s.quill_down, Value::Bool(quill.extended));
        }
        if let Ok(cup) = cups.get(cell.bodies.cup) {
            set(s.vacuum, Value::Bool(cup.vacuum()));
        }
        if let Ok(arm) = arms.get(cell.bodies.arm) {
            let [shoulder, elbow] = arm.angles.map(|a| f64::from(a.to_degrees()));
            set(s.shoulder, Value::Number(shoulder));
            set(s.elbow, Value::Number(elbow));
            let there = arm.in_position(IN_POSITION_RAD);
            let reached = cell.goal.filter(|_| there).unwrap_or(position::MOVING);
            set(s.arm, Value::Number(reached));
        }
        // The valves' feedback is what reached them.
        for valve in [s.quill, s.vacuum_valve] {
            if let Ok(reached) = actuations.get(valve) {
                set(valve, reached.0);
            }
        }
    }
}
```

The control logic reads readings and writes commands:

```rust
/// The cell's sequence: reads readings and writes commands. Each step
/// gives its command once and waits for the sensor that confirms it; a
/// confirmation that does not come in time stops the cell in `Fault`.
fn control_cells(
    clock: Res<SignalClock>,
    mut cells: Query<(Entity, &PickPlaceCell, &mut Sequence)>,
    readings: Query<&Reading>,
    mut actuators: Query<&mut ActuatorCommand>,
    mut commands: Commands,
) -> Result {
    let now = clock.now_s;
    for (entity, cell, mut sequence) in &mut cells {
        let s = &cell.signals;
        // A sensor's reading, if it is good: a switch that cannot be
        // trusted confirms nothing.
        let on = |signal| {
            readings
                .get(signal)
                .is_ok_and(|r| r.quality.is_good() && r.value == Value::Bool(true))
        };
        let off = |signal| {
            readings
                .get(signal)
                .is_ok_and(|r| r.quality.is_good() && r.value == Value::Bool(false))
        };
        let arm_at = |at: f64| {
            readings
                .get(s.arm)
                .is_ok_and(|r| r.quality.is_good() && r.value == Value::Number(at))
        };
        let [mut arm, mut quill, mut vacuum] =
            actuators.get_many_mut([s.arm, s.quill, s.vacuum_valve])?;
        let step = sequence.step;
        let next = match step {
            Step::WaitPart => {
                arm.set(Value::Number(position::PICK));
                (arm_at(position::PICK) && on(s.part_at_pick) && on(s.quill_up)).then(
                    || {
                        quill.set(Value::Bool(true));
                        Step::Down
                    },
                )
            }
            Step::Down => on(s.quill_down).then(|| {
                vacuum.set(Value::Bool(true));
                Step::Grip
            }),
            Step::Grip => on(s.vacuum).then(|| {
                quill.set(Value::Bool(false));
                sequence.picked += 1;
                sequence.cycle_s = sequence.last_pick_s.map(|last| now - last);
                sequence.last_pick_s = Some(now);
                Step::Up
            }),
            Step::Up => on(s.quill_up).then_some(Step::WaitPlace),
            Step::WaitPlace => off(s.place_occupied).then(|| {
                arm.set(Value::Number(position::PLACE));
                Step::ToPlace
            }),
            Step::ToPlace => arm_at(position::PLACE).then(|| {
                quill.set(Value::Bool(true));
                Step::PlaceDown
            }),
            Step::PlaceDown => on(s.quill_down).then(|| {
                vacuum.set(Value::Bool(false));
                Step::Release
            }),
            Step::Release => off(s.vacuum).then(|| {
                quill.set(Value::Bool(false));
                sequence.placed += 1;
                Step::Leave
            }),
            Step::Leave => on(s.quill_up).then_some(Step::WaitPart),
            Step::Fault => None,
        };
        if let Some(step) = next {
            sequence.step = step;
            sequence.since_s = now;
        } else if let Some(limit) = sequence.step.timeout_s()
            && now - sequence.since_s > limit
        {
            let step = sequence.step;
            sequence.fault = Some(step);
            sequence.step = Step::Fault;
            sequence.since_s = now;
            commands.trigger(CellFault {
                entity,
                step,
                at_s: now,
            });
        }
    }
    Ok(())
}
```

And the plant follows what reached its actuators; the arm's controller plans a move to
the taught position it was sent to:

```rust
/// The plant follows what reached its actuators: the quill's valve, the
/// vacuum valve, and the arm's controller, which plans a move to the
/// taught position it was sent to.
fn actuate_cells(
    mut cells: Query<&mut PickPlaceCell>,
    actuations: Query<&Actuation>,
    mut quills: Query<&mut Cylinder>,
    mut cups: Query<&mut VacuumCup>,
    mut arms: Query<&mut Scara>,
) {
    for mut cell in &mut cells {
        let s = cell.signals;
        let reached = |signal| actuations.get(signal).ok().map(|a| a.0);
        let down = reached(s.quill).and_then(|v| v.as_bool()).unwrap_or(false);
        if let Ok(mut quill) = quills.get_mut(cell.bodies.quill_joint)
            && quill.extend != down
        {
            quill.extend = down;
        }
        let suck = reached(s.vacuum_valve).and_then(|v| v.as_bool());
        if let Ok(mut cup) = cups.get_mut(cell.bodies.cup) {
            cup.valve = suck.unwrap_or(false);
        }
        let goal = reached(s.arm).and_then(|v| v.as_number());
        let start = cell.goal.is_none();
        if let Some(goal) = goal.or(start.then_some(position::HOME))
            && cell.goal != Some(goal)
            && let Ok(mut arm) = arms.get_mut(cell.bodies.arm)
        {
            let index = (goal.max(0.0) as usize).min(2);
            arm.move_to(cell.taught[index]);
            cell.goal = Some(goal);
        }
    }
}
```

A fault triggers `CellFault`, an entity event on the cell; whoever runs the cell observes
it, the chapter's window to show it, the twin to raise an alarm. `ResetCell` starts the
cycle again, raising the quill with whatever the cup holds.

### The chapter's cell

`ch09_scara_cell` builds the cell between two belts. The infeed runs toward the arm from
the west and ends at the pick spot; the packing belt starts at the place spot, south of
the arm, and runs away from it. An arm without a wrist axis turns a part by the angle it
swings through, here a quarter turn; with both belts pointing at the arm, a part leaves
the one and lands on the other the same way round. The spots' positions are all the cell
needs to know:

```rust
let source = commands
    .spawn((Name::new("simulation"), SimulationSource))
    .id();
let part_top = top + PART_SIZE.y;
let spec = CellSpec {
    prefix: "cell".to_string(),
    arm: cell_arm(Vec3::ZERO, facing(), part_top),
    pick: Vec3::new(pick_x, part_top, 0.0),
    place: Vec3::new(0.0, part_top, REACH),
    pick_barrier,
    place_barrier,
};
let (cell, _) = spawn_cell(&mut commands, &spec, source, RUN_SEED);
commands.insert_resource(ScaraCell(cell));
```

```sh
cargo run -p ch09-mechanisms --example ch09_scara_cell
```

![The chapter's robot cell after 24 seconds. The arm swings a housing from the infeed (left), where four more wait, to the packing belt (right). The panel shows the cell's signals: the arm's command (2, the place spot) has been sent, and its feedback is -1 while it moves; the vacuum switch holds. The trace at the bottom plots the shoulder's setpoint and encoder (amber) over eight seconds, and the elbow's (blue), which keeps its angle.](../images/screens/ch09_scara_cell.png)

The cell picks and places a housing every 4.3 seconds when parts are waiting. The trace
shows where the time goes: the shoulder's swings are steep, and between them come the
quill's strokes, the vacuum, and the settling after each swing. Avian's debug rendering
draws the joints: a white line from each body's center to its joint's anchor (`D` adds
the colliders). `V` tears the cup: the next grip waits for a vacuum that never comes, and
half a second later the panel shows `Fault (Grip timed out)`. `V` and then `R` repair the
cup and reset the cell, which raises its quill and tries the same part again.

## The twin, version 2

The plan of this series gives the twin a robot cell: after the last station, it takes
the finished parts and sets them on a short packing line. It is the
cell above, in a new module of `twin2-physics`, `robot_cell`, with its own plugin,
`RobotCellPlugin`, which both binaries add with the physical mode.

### Where the cell stands

The cell follows the line's layout (Chapter 1), as the belts do (Chapter 8): an exit belt
continues the line from the last station's far edge, the arm stands at its end, and the
packing belt leaves at a right angle, to the right of the line's direction:

```rust
/// Where the cell stands: the exit belt from the last station's far edge
/// along the line's direction, the pick spot at its end, the arm beyond it,
/// and the place spot a quarter turn to the right.
#[derive(Debug, Clone, Copy)]
pub struct CellLayout {
    pub exit: BeltPath,
    pub base: Vec3,
    /// The direction in which the arm faces, as an angle about `y`.
    pub facing: f32,
    pub pick: Vec3,
    pub place: Vec3,
    pub packing: BeltPath,
}

pub fn cell_layout(previous: &Placement, last: &Placement) -> CellLayout {
    let along = (last.floor - previous.floor).normalize_or(Vec3::X);
    let right = Quat::from_rotation_y(-std::f32::consts::FRAC_PI_2) * along;
    let top = Vec3::Y * BELT_TOP_M;
    let start = last.floor + along * last.size.x / 2.0 + top;
    let exit = BeltPath {
        start,
        end: start + along * EXIT_LENGTH,
    };
    let part_top = Vec3::Y * PART_SIZE.y;
    let pick = exit.end - along * PART_SIZE.x / 2.0 + part_top;
    let base = Vec3::new(pick.x, 0.0, pick.z) + along * REACH;
    let place = Vec3::new(base.x, pick.y, base.z) + right * REACH;
    let packing_start = place - part_top - right * (PART_SIZE.x / 2.0 + 0.03);
    let packing = BeltPath {
        start: packing_start,
        end: packing_start + right * PACKING_LENGTH,
    };
    // Facing halfway between the pick spot (behind, along -along) and the
    // place spot (to the right): an eighth of a turn past the right.
    let heading = f32::atan2(-along.z, along.x);
    CellLayout {
        exit,
        base,
        facing: heading - 0.75 * std::f32::consts::PI,
        pick,
        place,
        packing,
    }
}
```

`build_cell` builds the belts with `Fixture` components, so the view of Chapter 8 draws
them, spawns the cell with the twin's simulation source and the line's seed, and links
everything it made to the last station with a relationship, `CellPartOf`, whose target is
`linked_spawn`: a rebuilt line or a loaded scenario gets a new cell with its new last
station. The cell's ten signals are mounted on the cell's entity and go with it.

### Where the line ends

A part is completed when the last station hands it off, as in Volume 1, so the line's
measurements do not change. In the physical mode the hand-off puts a body on the exit
belt:

```rust
/// Every part completed in this tick becomes a body at the exit belt's
/// entry, at rest.
fn finish_parts(
    mut commands: Commands,
    mut completed: MessageReader<PartCompleted>,
    mut stations: Query<(Entity, &mut RobotCell)>,
    placements: Query<(&Station, &Placement)>,
) {
    let Some((station, mut robot)) = stations.iter_mut().next() else {
        completed.clear();
        return;
    };
    let mut line: Vec<_> = placements.iter().collect();
    line.sort_by_key(|(s, _)| s.index);
    let [.., (_, previous), (_, last)] = line.as_slice() else {
        return;
    };
    let layout = cell_layout(previous, last);
    let d = layout.exit.direction();
    let rotation = Quat::from_rotation_y(f32::atan2(-d.z, d.x));
    let center = layout.exit.at(PART_SIZE.x / 2.0 + 0.02) + Vec3::Y * PART_SIZE.y / 2.0;
    for done in completed.read() {
        robot.finished += 1;
        commands.spawn((
            Name::new(format!("part {} (finished)", done.serial)),
            Finished {
                serial: done.serial,
            },
            CellPartOf(station),
            RigidBody::Dynamic,
            Collider::cuboid(PART_SIZE.x, PART_SIZE.y, PART_SIZE.z),
            Mass(PART_MASS),
            Friction::new(FRICTION.1),
            FlowLayer::part(),
            Transform::from_translation(center).with_rotation(rotation),
        ));
    }
}
```

The model's part is gone at that moment, despawned with its `PartCompleted` message; the
body that takes its place has a `Finished` component with the part's serial, and leaves
the twin at the packing belt's end, where the packers take it. Until now, a finished part
could always leave the line. With a cell after it, the line's end becomes a place that
can refuse parts, and the core gets a second, small seam, next to Chapter 8's:

```rust
/// On the last station of a line whose finished parts go somewhere that can
/// refuse them (Volume 2, Chapter 9: the physical mode's robot cell): while
/// `blocked`, the station keeps its finished part (status `Blocked`), as it
/// would in front of a full conveyor. A line without it hands every
/// finished part off, as in Volume 1. Not saved: the plugins of the
/// process that loads a scenario decide again.
#[derive(Component, Reflect, Debug, Default, Clone, Copy, PartialEq, Eq)]
#[reflect(Component, Default)]
#[type_path = "twin"]
pub struct LineExit {
    pub blocked: bool,
}
```

`hand_off` keeps the finished part in the last station while its `LineExit` is blocked,
exactly as it keeps a part in front of a full conveyor. The robot cell sets it from its
exit belt, a buffer of the control like a conveyor's capacity:

```rust
/// The exit belt is a buffer of the control, like a conveyor's capacity:
/// the last station may hand off a finished part only while the belt's
/// entry is clear and fewer than `EXIT_CAPACITY` parts wait on it. Runs
/// before the next tick's transfers read it.
fn gate_exit(
    mut stations: Query<(&RobotCell, &mut LineExit)>,
    cells: Query<(Option<&Sequence>, Option<&CupGrips>)>,
    barriers: Query<&Barrier>,
) {
    for (robot, mut exit) in &mut stations {
        // The twin's sequence counts its picks. A controller outside the
        // twin tells it nothing, and the cup counts its grips (Chapter 19).
        let picked = match cells.get(robot.cell) {
            Ok((Some(sequence), _)) => sequence.picked,
            Ok((None, Some(grips))) => grips.count,
            _ => 0,
        };
        let waiting = robot.finished.saturating_sub(picked);
        let covered = barriers.get(robot.exit_entry).is_ok_and(|b| b.interrupted);
        let blocked = covered || waiting >= EXIT_CAPACITY;
        if exit.blocked != blocked {
            exit.blocked = blocked;
        }
    }
}
```

A fault in the cell becomes an alarm at the cell:

```rust
/// A step of the cell's sequence timed out: an alarm, at the cell. The
/// cell stays stopped until someone resets it (`ResetCell`), and the exit
/// belt fills up and blocks the line.
fn alarm_on_fault(
    fault: On<CellFault>,
    line: Single<(&SimClock, &LineRun, &mut AlarmLog)>,
) {
    let (clock, run, mut alarms) = line.into_inner();
    alarms.notice(
        clock.now_s - run.started_at_s,
        "robot cell",
        format!("{:?} timed out", fault.step),
    );
}
```

The cell stays in its fault until someone resets it, the exit belt fills, and from the
fourth finished part on Inspect holds its part: the line backs up from its end, and its
KPIs show why. Two tests in `tests/robot_cell.rs` say that both halves work:

```rust
#[test]
fn the_cell_packs_every_finished_part() {
    let mut app = twin(42);
    run_minutes(&mut app, 30.0);
    let completed = line_state::<LineKpis>(app.world()).completed;
    let (robot, sequence) = robot(&mut app);
    let world = app.world_mut();
    let in_cell = world.query::<&Finished>().iter(world).count() as u32;
    // Every completed part became a body after the line, and every one of
    // them was picked, placed and packed, or is still on its way.
    assert_eq!(u64::from(robot.finished), completed);
    assert_eq!(robot.finished, robot.packed + in_cell);
    assert!(in_cell <= 3, "{in_cell} parts in the cell");
    assert!(sequence.placed + 1 >= sequence.picked);
    assert_ne!(sequence.step, Step::Fault);
    let alarms = line_state::<AlarmLog>(app.world());
    assert!(
        alarms
            .recent
            .iter()
            .all(|alarm| alarm.station != "robot cell"),
        "{:?}",
        alarms.recent
    );
    // The cell never held the line up.
    assert_eq!(inspect_blocked_s(&mut app), 0.0);
}
```

```rust
#[test]
fn a_cell_in_a_fault_blocks_the_line() {
    let mut app = twin(42);
    run_minutes(&mut app, 5.0);
    // The cup tears: the next grip never reaches its vacuum.
    let world = app.world_mut();
    let cell = world
        .query::<&RobotCell>()
        .single(world)
        .expect("a cell")
        .cell;
    let cup = world.get::<PickPlaceCell>(cell).expect("a cell").bodies.cup;
    world.get_mut::<VacuumCup>(cup).expect("a cup").leaking = true;
    run_minutes(&mut app, 25.0);
    let (robot, sequence) = robot(&mut app);
    assert_eq!(sequence.step, Step::Fault);
    assert_eq!(sequence.fault, Some(Step::Grip));
    let alarms = line_state::<AlarmLog>(app.world());
    assert!(
        alarms
            .recent
            .iter()
            .any(|alarm| alarm.station == "robot cell" && alarm.text.contains("Grip")),
        "{:?}",
        alarms.recent
    );
    // The exit belt filled up, and Inspect held its finished part since.
    let waiting = robot.finished - sequence.picked;
    assert!(waiting >= 3, "{waiting} parts on the exit belt");
    assert!(inspect_blocked_s(&mut app) > 600.0);
}
```

In half an hour of the default line, every completed part is a body after the line, and
every one of them is packed or still on its way; the cell never blocks Inspect and
raises no alarm. With a torn cup after five minutes, the cell stops at `Grip`, the alarm
says so, three parts wait on the exit belt, and Inspect spends more than ten of the next
twenty-five minutes blocked.

### In the binaries

The physical mode's report is unchanged, as it should be:

```sh
cargo run -p twin2-app --bin twin2-headless -- --hours 1 --seed 42 --report --physical
```

```text
Plant line1: Line 1 - pump housings, 5 stations, loaded in 0.01 s
Physical mode: conveyors as belts in Avian, 64 steps/s
Simulated 1 h (seed 42) in 19.53 s of wall time: 184x real time

Line KPIs after 1.0 h
  output        63 good, 1 scrapped, 1 failures
  throughput    63.0 parts/h
  lead time     7.3 min (average)
  WIP           10 now, 8.36 average
...
```

The same 63 good parts and one scrapped as in Chapter 8, with the same lead time: the
cell kept up, and Inspect was never blocked. The arm, three more belts and the parts on
them cost a third of the speed, 184 times real time instead of 267. In the window,
`--view cell` starts the view next to the cell:

```sh
cargo run -p twin2-app --bin twin2-app -- --physical --view cell
```

![The twin's robot cell, 15.5 minutes into a run with seed 42, at real-time speed. Inspect (the yellow box, left) has finished its eighteenth part; the arm sets it, green, on the packing belt (right). The exit belt on the left is empty: the line finishes a part a minute, and the cell needs four seconds for it.](../images/screens/ch09_twin_cell.png)

Two things are not done. In the discrete mode the cell does not exist: a finished part
leaves the line as in Volume 1, and the plan's station whose cycle time comes from the
physical mode waits for Chapter 11. And the cell's signals are not in the twin's tag map,
so they have no protocol addresses; Chapter 19, where a PLC takes over the sequence, gives
them some.

## When not to use joints

- **Motion that is programmed and exact, where forces do not matter.** A pick-and-place
  study that asks whether the arm reaches, and how long a cycle takes, does not need a
  chain of joints: kinematic bodies moved along the path, or a plain transform hierarchy
  (Volume 1, Chapter 8), answer it exactly and cost nothing to tune.
- **Accurate robot dynamics.** Joint torques, payload limits and the deflection of a real
  arm need a model in reduced coordinates, which solves the chain as one system instead of
  joint by joint (a multibody solver, the kind robotics simulators use). A general
  rigid-body engine solves joints as constraints between free bodies, and this chapter has
  shown what that costs.
- **A robot that already has a model and a control stack.** A robot with a URDF
  description and a ROS 2 controller belongs to Chapter 18's tools, with the twin around
  it.
- **Grasping.** Unless the grasp itself is the question, hold parts with a joint created on
  grip, as here; fingers and friction in a rigid-body solver need far more substeps than a
  line can afford.

## Common pitfalls

- **Default frames on a joint created later.** A fixed joint between two bodies that do
  not already coincide pulls them together in one step. Give the frame of the current pose
  (`grip_frame`).
- **Despawning a body and not its joint.** The joint stays and holds the other body to a
  ghost. Despawn joints with their bodies through a relationship with `linked_spawn`.
- **A new motor target for a sleeping body.** Changing a joint does not wake its bodies.
  Wake them, or disable sleeping for bodies that move all the time.
- **A force limit of zero.** It means no limit at all. Disable the motor instead.
- **A far target for a revolute motor.** The motor takes the short way, through the
  limits if need be. Stream setpoints along a path.
- **A light body between heavy ones.** The solver converges slowly; give bodies realistic
  masses, and measure before trusting a chain.
- **`JointCollisionDisabled` next to a sensor on the same body.** In Avian 0.8, the
  sensor keeps the other body in its `CollidingEntities`. Change collision layers
  instead.
- **Forces from a simulation taken at face value.** A velocity motor pushes at most `m v / h`,
  and contacts are springs whose stiffness follows the bodies' masses.

## Summary

- A joint is a component on an entity of its own that names two bodies: frames, limits and
  a motor are its data. Avian solves joints with XPBD, once per substep, joint after joint.
- A relationship with `linked_spawn` despawns a joint with its body; without one, the joint
  holds the remaining body to where the other was. The hierarchy attaches colliders to a
  body; joints connect bodies.
- Motors are velocity or position controllers with a force limit, solved before the
  joint's limits. A sleeping body ignores them, a limit of zero means none, and a revolute
  motor's position error wraps.
- A pneumatic cylinder is a prismatic joint whose motor runs at the throttled speed with
  the pressure's force, and whose reed switches are positions along the stroke: strokes
  slow down near the force, and stall beyond it.
- A vacuum gripper is a fixed joint created on grip with the frame of the part's pose, and
  a held part changes its collision layers instead of disabling the joint's collisions.
- A SCARA arm follows trapezoidal profiles in joint space, with inverse kinematics and
  setpoints streamed to its motors. Its chain sags 12.6 mm at six substeps, a light quill
  can make it unstable, and settling doubles the time of a swing.
- A sequence that waits for sensors, with a time limit per step, turns the cell into
  control logic. The twin's robot cell packs every finished part, blocks the line through
  `LineExit` when it stops in a fault, and leaves the line's KPIs unchanged.

## Exercises

1. **A wrist.** Give the arm a fourth axis: a revolute joint between the quill and a short
   flange carrying the cup, with a motor, so that a part lands with the orientation the
   packing belt wants, whatever the layout.
   *Hint:* the wrist's target is the part's wanted yaw minus the shoulder and elbow
   angles; add it to `Scara`'s path as a third axis, and move the cup's colliders to the
   flange.
2. **Before the timeout.** Make the sorter notice a falling supply pressure before strokes
   time out: alarm when the pusher's stroke takes 30% longer than its average of the last
   twenty strokes. Try it with `P` and heavier parts.
   *Hint:* `Sorter::last_push_s` holds the time from the command to the extended switch;
   keep a running average in a resource.
3. **Tuning the arm.** Run `ch09_joint_sag` with the arm's motors at 10, 20 and 50 Hz, and
   with damping ratios of 0.7 and 1.5. Which gives the shortest settling time, and what
   happens to the path error?
   *Hint:* the frequency is set where `spawn_scara` builds its `torque` closure.
4. **A grip that breaks.** A vacuum cup of 25 mm radius at 0.8 bar of vacuum holds about
   150 N. Insert `JointForces` on the grip's joint, and let the cup drop a part whose joint
   force exceeds that; then find the arm acceleration at which a 1.2 kg part flies off.
   *Hint:* insert `JointDisabled` or despawn the joint, and switch the valve off so the
   vacuum switch drops.
5. **A servo quill.** Replace the pneumatic quill with a position-controlled linear axis: a
   `LinearMotor` with a spring-damper model and a trapezoidal profile of its own. Compare
   the cell's cycle time, and what the down switch has become.
   *Hint:* the reed switch becomes a position window on the encoder, like the arm's
   in-position check.
