# Chapter 9 · Mechanisms: Joints, Motors and a Robot Cell

> [!NOTE]
> **Sketch, 15 October 2026.** Part II, third chapter. Builds on Volume 1, Chapters 8
> (relationships and hierarchies) and 9 (time and the fixed timestep), and on Chapters
> 6, 7 and 8. Crates: `avian3d` (joints through the default `xpbd_joints` feature;
> joint motors in `dynamics/joints/motor.rs` on main). Bevy 0.20 status: `avian3d`
> 0.7.0 targets Bevy 0.19; a release on PR #1070 is promised for 17–18 October, and
> joint motors must be confirmed in it. Plan: Sections 5.4 (`bevy_urdf`), 7.1, 8.8 and
> 9.5.

A production line is more than belts. Between them stand pushers that move a part
sideways onto another belt, stops and lifts, clamps that hold a part while it is
drilled, and robots that pick parts from one line and place them on another. These
are mechanisms: rigid pieces connected so that they can move only in certain ways,
driven by electric motors or compressed air.

In a physics engine, a mechanism is bodies plus joints. A joint removes freedom: a
revolute joint lets two bodies turn about one axis, a prismatic joint lets them slide
along one. Limits stop the motion at the end of travel, and motors drive it. With
these three ideas you can model a pneumatic cylinder, a linear axis, a vacuum gripper
and a small robot arm, and each of them stands for a device you can buy.

Volume 1 prepared both halves. A joint connects two bodies the way the edge entities
of Volume 1, Chapter 8 connect two nodes, and a motor's controller is a fixed-step
loop like the oven controller of Volume 1, Chapter 9. The chapter ends with the twin's
robot cell, which picks parts from one line and places them on another, and whose
sequence of steps is control logic that a PLC can later take over.

**In this chapter you will learn:**
- what fixed, distance, prismatic, revolute and spherical joints leave free
- how limits and motors turn a joint into an axis you can drive
- how to model a pneumatic cylinder and a vacuum gripper, with their real sensors
- why a gripper is better modeled as a joint created on grip than as friction
- how to build a small robot arm from joints and drive it with inverse kinematics
- how to write a pick-and-place sequence that waits on sensors, not on timers

## Joints remove freedom

A free body can move in six ways: three translations and three rotations. A joint
connects two bodies and removes some of those freedoms from their relative motion.
What it leaves free decides which device it models:

| Joint | Leaves free | Real device |
|---|---|---|
| Fixed | nothing | a bolted bracket, a weld, a gripped part |
| Distance | everything but the distance, within limits | a cable, a tie rod, a spring |
| Prismatic | sliding along one axis | a pneumatic cylinder, a linear axis, a lift |
| Revolute | rotation about one axis | a hinge, a turntable, a robot's shoulder |
| Spherical | rotation about one point | a ball joint, a pendulum mount |

The solver does not make a joint perfect. Each substep it measures how far the two
bodies have drifted from what the joint allows and pulls them back. A long chain of
joints under load therefore sags a little, and more substeps make it stiffer
(Chapter 7). That is a property of the model to measure, not a bug to hide.

Plan:
- Anchors: where the joint attaches, in each body's own frame. Most modeling errors in
  mechanisms are anchors in the wrong frame; debug rendering shows them.
- The solver behind the default `xpbd_joints` feature (check what 0.20 uses for
  joints and for contacts, and what that means for stiffness).

## Joints in the ECS

Plan:
- A joint names the two bodies it connects and lives on an entity of its own (check
  in 0.20): an edge entity in the sense of Volume 1, Chapter 8.
- What happens to a joint when one of its bodies is despawned (check); a hook or a
  relationship can make the cleanup explicit.
- Hierarchy versus joints: `ChildOf` makes a child follow its parent's transform, a
  joint is a physical constraint. Use the hierarchy for rigid attachments within one
  body and joints between bodies (check how 0.20 treats a dynamic child).

## Limits and motors

An unlimited prismatic joint slides forever; a real cylinder has a stroke and stops
hard at both ends. Limits are those end stops. A motor drives the joint: either toward
a target velocity, as a conveyor drive runs at a set speed, or toward a target
position, as a servo axis does (check which modes the 0.20 motor offers and how it is
tuned: stiffness and damping, or a gain).

Every real motor has a maximum force or torque, and the model should have one too. A
motor with unlimited force is a kinematic body in disguise: nothing it carries can
slow it down, so a pusher that strikes a jammed part shows no trouble at all. Where
motion really is exact and forces do not matter (an industrial robot on a programmed
path is very stiff), a kinematic body is the honest model. Where loads matter, use a
motor with a limit.

Plan:
- Reading the joint's state each step: position along the axis or angle, and speed.
  That is the encoder of plan Section 8.8 (check what 0.20 exposes).
- A hand-written PD controller in the fixed step (Volume 1, Chapter 9) when the motor
  does not offer what a drive does.

## A pneumatic cylinder

Plan:
- A prismatic joint with limits at both ends of the stroke and a motor with a force
  limit, which stands for the air pressure.
- The real device: a double-acting cylinder, a valve that extends or retracts it, and
  two reed switches that report the end positions. In Chapter 6's terms: an actuator
  (the valve) whose command is done when its feedback (the switch) confirms it.
- Simulated switches compare the joint's position with the limits, plus a delay.
- Extend time depends on load: a pusher that meets a heavy part slows down, and a
  timeout in the control logic reports it. The example's pusher diverts parts from one
  belt to another (Chapter 8), and a shape cast checks clearance first (Chapter 10).

## A vacuum gripper

Grasping by friction is fragile in a rigid-body solver. Fingers must squeeze, contacts
jitter, and a part slips as soon as the arm accelerates. Many pick-and-place cells do
not grasp at all: they hold parts with vacuum cups, and a part held by a vacuum cup
behaves like a part welded to it until the vacuum is released.

So model it that way. When the cup's sensor detects a part and the vacuum is commanded
on, create a fixed joint between the cup and the part; when the vacuum is switched
off, remove the joint. The model then has the right behavior (a held part moves with
the cup, its mass loads the arm's motors), and its failure modes are the real ones: no
part under the cup means no vacuum, and the control logic must notice.

Plan:
- The vacuum switch as feedback: "vacuum reached" shortly after the command, only if a
  part is in contact. Check that 0.20 adds and removes joints without a jolt.

## A small robot arm

Plan:
- A SCARA arm, the classic pick-and-place robot: two revolute joints in a horizontal
  plane (shoulder, elbow), a prismatic vertical axis (the quill) and the vacuum cup.
- Inverse kinematics for two links has a closed-form solution of a dozen lines: from a
  target point to two angles, with the elbow on a chosen side.
- Motion: joint-space interpolation with a trapezoidal speed profile, setpoints written
  to the motors each fixed step. An encoder per joint feeds the signal layer.
- Why not a URDF model: `bevy_urdf` is on Bevy 0.16 (plan Section 5.4). `urdf-rs`
  with a custom asset loader is possible (Volume 1, Chapter 16); this chapter builds
  the arm directly.

## The pick-and-place cycle

A real cell does not move on timers. Each step of its sequence waits for a sensor to
confirm the last one: the part is at the pick position, the quill is down, the vacuum
is reached, the quill is up. If a confirmation does not come in time, the sequence
stops in a fault instead of placing nothing on the second belt. Written this way, the
sequence is control logic, separate from the plant it drives.

```rust
// Illustrative only: each step waits for a sensor before it moves on.
#[derive(Component)]
enum PickPlace { WaitPart, ToPick, Down, Grip, Up, ToPlace, Release, Fault }
```

Plan:
- One component per cell, not a Bevy state (Volume 1, Chapter 10): a plant has
  several cells, each in its own step.
- Timeouts per step, faults as entity events observed by the alarm list (Volume 1,
  Chapter 7).
- In version 2 the sequence belongs to the controller, not to the plant (plan Section
  9.3, refactoring 8), so OpenPLC or an ESP32 can run it instead (Chapter 19).

## The example

Plan:
- `ch09_pusher` (window): a belt with a pneumatic pusher that diverts parts to a
  second belt, its two reed switches and a light barrier; a panel shows the valve
  command, the switches and the joint position.
- `ch09_scara_cell` (window): the SCARA arm picks parts from one belt and places them
  on another; debug rendering shows joints and limits, and a gizmo plot (Volume 1,
  Chapter 19) traces the joint angles.
- `ch09_joint_sag` (headless): the arm holding a part at full reach; prints the joint
  error for several steps and substep counts, the numbers behind Chapter 7's advice.

## The twin, version 2

Plan:
- The robot cell of plan Section 9.5: it picks finished parts at the end of the line
  and places them on a short packing line (decision 21), in the physical mode, with
  its geometry in the layout configuration (Chapter 1).
- The cell's valves, motors, encoders, reed and vacuum switches in the signal layer
  (Chapter 6); its sequence in the built-in controller.
- In the discrete mode the cell is a station whose cycle time was measured in the
  physical mode (Chapter 11).

## When not to use joints

Plan:
- Motion that is programmed and exact, where forces do not matter: kinematic bodies,
  or plain transform hierarchies for reach studies (Volume 1, Chapter 8).
- Accurate robot dynamics (joint torques, payload limits): a general rigid-body
  engine solves joints as constraints between free bodies; a multibody solver in
  reduced coordinates is the better tool.
- A robot that already has a URDF model and a ROS 2 control stack: Chapter 18's tools,
  with the twin around it.

> [!IMPORTANT]
> **Open questions.** Confirm on the 0.20 release that joint motors are in it, which
> targets they take (velocity, position) and how force limits are set; how joints
> attach to bodies and what despawning does; how to read a joint's position; and that
> creating and removing a fixed joint between steps is clean. Measure sag at 64 Hz.
> Decide SCARA or a three-axis gantry (simpler, but less instructive), and the packing
> line's length and speed. Risk: motors were seen only on main, and their API
> may change. Fallback (plan Section 10): Part II and the physical mode move to the next
> edition, and the robot cell leaves the capstone with them.
