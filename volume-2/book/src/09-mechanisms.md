# Mechanisms: Joints, Motors and a Robot Cell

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
> **Avian for Bevy 0.20.** As in Chapters 7 and 8, the workspace builds the commit of
> Avian's main branch that ported it to Bevy 0.20. This chapter found several
> behaviors of its joints and motors by measuring them; the release may change any of
> them, and the lab program shows each one, so you can check.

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

```rust,ignore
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
{{#include ../../code/crates/ch09-mechanisms/examples/ch09_joint_lab.rs:despawn}}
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
{{#include ../../code/crates/twin2-physics/src/mechanisms.rs:grip_of}}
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
{{#include ../../code/crates/ch09-mechanisms/examples/ch09_joint_lab.rs:sleeping_motor}}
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
{{#include ../../code/crates/ch09-mechanisms/examples/ch09_joint_lab.rs:far_target}}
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
{{#include ../../code/crates/twin2-physics/src/mechanisms.rs:encoders}}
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
{{#include ../../code/crates/twin2-physics/src/mechanisms.rs:cylinder}}
```

The `Cylinder` sits on the joint's entity, next to the `PrismaticJoint` that
`cylinder_joint` builds: a slide with the stroke as its limits and a velocity motor,
`AccelerationBased` with `damping: 1.0`. The motor reaches the throttled speed within
each substep if its force allows; the force limit stands for the pressure; the limits
are the end of the stroke. The reed switches are positions along the stroke, read after
each step into `CylinderState`. The valve reaches the motor just before the step:

```rust
{{#include ../../code/crates/twin2-physics/src/mechanisms.rs:drive_cylinders}}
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
{{#include ../../code/crates/ch09-mechanisms/examples/ch09_joint_lab.rs:cylinder_lab}}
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
{{#include ../../code/crates/ch09-mechanisms/src/sorter.rs:pusher}}
```

As in Chapter 8's cell, the plant writes what perfect sensors would report and follows
what reached its valves; eight signals connect it to the control logic. The sequence is
a resource with a step and the time it started:

```rust
{{#include ../../code/crates/ch09-mechanisms/src/sorter.rs:control_sorter}}
```

Each step gives its command once, when it is entered, and waits for the switch that
confirms it: the pusher's extended switch after the extend command, its retracted
switch after the retract command, the pin's lowered switch, the barrier going clear as
the part leaves. A confirmation that does not come within the step's time limit stops
the sorter in `Fault`, with the step that timed out. A reading whose quality is not good
confirms nothing. The operator's reset (`R`) retracts the pusher and raises the pin once
nothing stands over it.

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
{{#include ../../code/crates/twin2-physics/src/mechanisms.rs:vacuum_cup}}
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
{{#include ../../code/crates/twin2-physics/src/mechanisms.rs:grip_frame}}
```

With it, the part moved 3 mm in the first step, the distance the cup rose, and did not
turn. The vacuum applies it just before the step:

```rust
{{#include ../../code/crates/twin2-physics/src/mechanisms.rs:apply_vacuum}}
```

A held part must not collide with the cup that holds it: the cup presses on it, the
contact pushes it out, the joint pulls it back, and the solver fights itself. The obvious
tool, `JointCollisionDisabled` on the grip's joint, removes the contacts the two bodies
already have when it is inserted, but in the commit this volume builds it removes them
behind the back of the collision events: a sensor collider on the same body, such as the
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
{{#include ../../code/crates/twin2-physics/src/mechanisms.rs:scara_joints}}
```

The shoulder's frame on the column is turned to the arm's facing, so its angle is zero
there: robots are installed facing their work, and the cell's arm faces halfway between
its pick and its place spot. The motors are spring-dampers at 30 Hz, with torque limits
of 60 and 30 N m. The forearm hangs 10 cm below the upper arm, as on a real SCARA, and
the quill is the `Cylinder` of the sorter, mounted on the forearm's tip and sliding
downward. Its cup is a child collider, with the sensor:

```rust
{{#include ../../code/crates/twin2-physics/src/mechanisms.rs:scara_cup}}
```

### Inverse kinematics

Moving the arm means choosing the two angles that put the forearm's tip above a point.
For two links in a plane this has a closed-form solution:

```rust
{{#include ../../code/crates/twin2-physics/src/mechanisms.rs:inverse_kinematics}}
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
{{#include ../../code/crates/twin2-physics/src/mechanisms.rs:move_to}}
```

`Trapezoid` is the profile of a unit move, from 0 to 1; its speed and acceleration are
the tightest that each axis's limits allow for its share of the move (3 and 4 rad/s,
12 and 16 rad/s²). Every fixed step, the setpoints for the end of the step reach the
motors:

```rust
{{#include ../../code/crates/twin2-physics/src/mechanisms.rs:drive_scaras}}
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
{{#include ../../code/crates/ch09-mechanisms/examples/ch09_joint_sag.rs:full_reach}}
```

```sh
cargo run -p ch09-mechanisms --example ch09_joint_sag
```

```text
-- holding a 1.2 kg part straight out at 0.75 m, after 2 s (tilt: the part's)
step rate   shoulder   elbow cup drop    tilt
            gap [mm]    [mm]     [mm]   [deg]
  64 Hz x  1  268.16  427.81   235.94  124.31
  64 Hz x  2  304.97  155.07  -828.57  125.79
  64 Hz x  6    0.55    0.26    12.63    2.56
  64 Hz x 12    0.34    0.16     3.94    0.52
  64 Hz x 24    0.07    0.10     1.53    0.16
 128 Hz x  6    0.21    0.36     6.15    0.81
 256 Hz x  6    0.05    0.06     1.66    0.27
-- picking the part and swinging it a quarter turn in 0.77 s, at 64 Hz
quill   stroke  substeps  lifted   tilt  path error  in position
                                 [deg]    [deg]  after
0.8 kg  110 mm   6        yes     12.0      2.1  1.75 s
0.8 kg  120 mm   6        yes    170.1    296.9  never
0.8 kg  120 mm  12        no     176.1    258.6  never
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
{{#include ../../code/crates/twin2-physics/src/cell.rs:sequence}}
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
{{#include ../../code/crates/twin2-physics/src/cell.rs:measure_cells}}
```

The control logic reads readings and writes commands:

```rust
{{#include ../../code/crates/twin2-physics/src/cell.rs:control_cells}}
```

And the plant follows what reached its actuators; the arm's controller plans a move to
the taught position it was sent to:

```rust
{{#include ../../code/crates/twin2-physics/src/cell.rs:actuate_cells}}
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
{{#include ../../code/crates/ch09-mechanisms/src/scara_cell.rs:spawn_cell}}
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
{{#include ../../code/crates/twin2-physics/src/robot_cell.rs:layout}}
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
{{#include ../../code/crates/twin2-physics/src/robot_cell.rs:finish_parts}}
```

The model's part is gone at that moment, despawned with its `PartCompleted` message; the
body that takes its place has a `Finished` component with the part's serial, and leaves
the twin at the packing belt's end, where the packers take it. Until now, a finished part
could always leave the line. With a cell after it, the line's end becomes a place that
can refuse parts, and the core gets a second, small seam, next to Chapter 8's:

```rust
{{#include ../../code/crates/twin2-core/src/model.rs:line_exit}}
```

`hand_off` keeps the finished part in the last station while its `LineExit` is blocked,
exactly as it keeps a part in front of a full conveyor. The robot cell sets it from its
exit belt, a buffer of the control like a conveyor's capacity:

```rust
{{#include ../../code/crates/twin2-physics/src/robot_cell.rs:gate_exit}}
```

A fault in the cell becomes an alarm at the cell:

```rust
{{#include ../../code/crates/twin2-physics/src/robot_cell.rs:alarm_on_fault}}
```

The cell stays in its fault until someone resets it, the exit belt fills, and from the
fourth finished part on Inspect holds its part: the line backs up from its end, and its
KPIs show why. Two tests in `tests/robot_cell.rs` say that both halves work:

```rust
{{#include ../../code/crates/twin2-physics/tests/robot_cell.rs:packs_test}}
```

```rust
{{#include ../../code/crates/twin2-physics/tests/robot_cell.rs:fault_test}}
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
- **`JointCollisionDisabled` next to a sensor on the same body.** In the commit this volume
  builds, the sensor keeps the other body in its `CollidingEntities`. Change collision
  layers instead.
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
