//! Mechanisms (Volume 2, Chapter 9): joints with limits and motors as the
//! devices of a production line. Like [`flow`](crate::flow), these building
//! blocks know nothing about the twin:
//!
//! - [`Cylinder`]: a double-acting pneumatic cylinder, a prismatic joint
//!   whose motor runs at the speed its throttle valves allow, with the force
//!   its pressure gives, and two reed switches;
//! - encoders: [`revolute_angle`] and [`prismatic_position`] read a joint's
//!   position the way its motor and limits see it;
//! - [`VacuumCup`]: holds a part with a fixed joint, created when the vacuum
//!   is reached and removed when it is released;
//! - [`Scara`]: a two-link arm whose shoulder and elbow follow trapezoidal
//!   profiles computed by inverse kinematics, with a pneumatic quill.
//!
//! Commands reach the joints just before the physics step
//! ([`MechanismSystems::Drive`]), and the joints' positions are read just
//! after it ([`MechanismSystems::Read`]).

use avian3d::collider_tree::{ColliderTreeProxyKey, MovedProxies};
use avian3d::prelude::*;
use bevy::prelude::*;

use crate::flow::FlowLayer;

/// The systems of the mechanisms, in `FixedPostUpdate`.
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MechanismSystems {
    /// Just before the step: valves, setpoints and grips reach the joints.
    Drive,
    /// After the step: cylinders, encoders and vacuum switches read the
    /// joints.
    Read,
}

/// Cylinders, vacuum cups and SCARA arms.
pub struct MechanismsPlugin;

impl Plugin for MechanismsPlugin {
    fn build(&self, app: &mut App) {
        app.configure_sets(
            FixedPostUpdate,
            MechanismSystems::Drive.in_set(PhysicsSystems::First),
        )
        .configure_sets(
            FixedPostUpdate,
            MechanismSystems::Read.after(PhysicsSystems::StepSimulation),
        )
        .add_systems(
            FixedPostUpdate,
            (
                (drive_cylinders, drive_scaras, apply_vacuum, pair_relayered)
                    .chain()
                    .in_set(MechanismSystems::Drive),
                (read_cylinders, read_scaras)
                    .chain()
                    .in_set(MechanismSystems::Read),
            ),
        );
    }
}

// ANCHOR: encoders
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
// ANCHOR_END: encoders

/// A body's pose, for the encoders: static bodies too have `Position` and
/// `Rotation`.
fn pose(bodies: &Query<(&Position, &Rotation)>, body: Entity) -> Option<(Vec3, Quat)> {
    bodies.get(body).ok().map(|(p, r)| (p.0, r.0))
}

// ANCHOR: cylinder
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
// ANCHOR_END: cylinder

// ANCHOR: drive_cylinders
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
// ANCHOR_END: drive_cylinders

/// The reed switches, from the joint's position after the step.
fn read_cylinders(
    mut cylinders: Query<(&Cylinder, &PrismaticJoint, &mut CylinderState)>,
    bodies: Query<(&Position, &Rotation)>,
) {
    for (cylinder, joint, mut state) in &mut cylinders {
        let (Some(mount), Some(rod)) =
            (pose(&bodies, joint.body1), pose(&bodies, joint.body2))
        else {
            continue;
        };
        let Some(position) = prismatic_position(joint, mount, rod) else {
            continue;
        };
        state.set_if_neq(CylinderState {
            position,
            retracted: position <= cylinder.retracted_at,
            extended: position >= cylinder.extended_at,
        });
    }
}

// ANCHOR: vacuum_cup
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
// ANCHOR_END: vacuum_cup

// ANCHOR: grip_of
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
// ANCHOR_END: grip_of

impl VacuumCup {
    pub fn new(body: Entity) -> Self {
        Self {
            body,
            valve: false,
            held: None,
            sealed_since_s: None,
            leaking: false,
        }
    }

    /// The vacuum switch: true while the cup holds a part.
    pub fn vacuum(&self) -> bool {
        self.held.is_some()
    }
}

// ANCHOR: grip_frame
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
// ANCHOR_END: grip_frame

// ANCHOR: apply_vacuum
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
// ANCHOR_END: apply_vacuum

// ANCHOR: pair_relayered
/// Makes the broad phase pair the colliders whose layers just changed. In
/// the commit this volume builds, it looks for new pairs only among
/// proxies that moved: a part that the cup lets go of where it rests gets
/// its layers back but no contacts, and a barrier under it never sees it
/// (Chapter 19).
fn pair_relayered(
    changed: Query<&ColliderTreeProxyKey, Changed<CollisionLayers>>,
    mut moved: ResMut<MovedProxies>,
) {
    for key in &changed {
        moved.insert(*key);
    }
}
// ANCHOR_END: pair_relayered

// ANCHOR: trapezoid
/// A trapezoidal speed profile over a distance: accelerate at
/// `acceleration`, cruise at `speed`, brake. Short moves never reach the
/// cruising speed and become triangles.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Trapezoid {
    pub distance: f32,
    pub speed: f32,
    pub acceleration: f32,
}

impl Trapezoid {
    /// The peak speed and the time spent accelerating.
    fn ramp(&self) -> (f32, f32) {
        let peak = self.speed.min((self.distance * self.acceleration).sqrt());
        (peak, peak / self.acceleration)
    }

    pub fn duration(&self) -> f32 {
        let (peak, ramp) = self.ramp();
        if peak <= 0.0 {
            return 0.0;
        }
        2.0 * ramp + (self.distance - peak * ramp) / peak
    }

    /// Distance covered and speed at time `t`.
    pub fn at(&self, t: f32) -> (f32, f32) {
        let (peak, ramp) = self.ramp();
        let total = self.duration();
        let a = self.acceleration;
        if t <= 0.0 || peak <= 0.0 {
            (0.0, 0.0)
        } else if t >= total {
            (self.distance, 0.0)
        } else if t < ramp {
            (0.5 * a * t * t, a * t)
        } else if t <= total - ramp {
            (0.5 * peak * ramp + peak * (t - ramp), peak)
        } else {
            let left = total - t;
            (self.distance - 0.5 * a * left * left, a * left)
        }
    }
}
// ANCHOR_END: trapezoid

// ANCHOR: inverse_kinematics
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
// ANCHOR_END: inverse_kinematics

/// The arm's plane, seen from above: `x` is the world's `x`, and the
/// plane's `y` the world's `-z`, so that angles counterclockwise in the
/// plane are rotations about the world's `y` axis.
pub fn plane_of(world: Vec3) -> Vec2 {
    Vec2::new(world.x, -world.z)
}

// ANCHOR: scara
/// A SCARA arm: a static column, an upper arm turning about the shoulder,
/// a forearm turning about the elbow, both about vertical axes, and a
/// pneumatic quill at the forearm's tip. On the arm's own entity; the
/// joints are entities of their own.
#[derive(Component, Debug, Clone)]
pub struct Scara {
    pub upper_m: f32,
    pub fore_m: f32,
    /// The shoulder's axis, on the floor.
    pub base: Vec3,
    /// The direction, as an angle about `y` from `x`, in which the shoulder
    /// angle is zero: robots are installed facing their work.
    pub facing: f32,
    /// The shoulder's and the elbow's revolute joints.
    pub joints: [Entity; 2],
    /// Speed and acceleration limits of the two axes, in rad/s and rad/s².
    pub speed: [f32; 2],
    pub acceleration: [f32; 2],
    /// The move in progress, if any.
    pub path: Option<ScaraPath>,
    /// The angles the encoders read after the last step.
    pub angles: [f32; 2],
    /// The angular speeds, from the last two readings.
    pub rates: [f32; 2],
}

/// A move in joint space: both axes start and stop together, along one
/// trapezoidal profile scaled to each axis's distance.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScaraPath {
    pub from: [f32; 2],
    pub to: [f32; 2],
    /// The profile of a unit move: 0 at the start, 1 at the end.
    pub profile: Trapezoid,
    pub elapsed_s: f32,
}
// ANCHOR_END: scara

impl Scara {
    /// The shoulder and elbow angles that put the forearm's tip above
    /// `target` (a world point), with the elbow on the given side.
    pub fn angles_for(&self, target: Vec3, elbow: Elbow) -> Option<[f32; 2]> {
        let local = Vec2::from_angle(-self.facing).rotate(plane_of(target - self.base));
        inverse_kinematics(self.upper_m, self.fore_m, local, elbow)
    }

    // ANCHOR: move_to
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
        let profile = match speed.is_finite() {
            true => Trapezoid {
                distance: 1.0,
                speed,
                acceleration,
            },
            false => Trapezoid {
                distance: 0.0,
                speed: 1.0,
                acceleration: 1.0,
            },
        };
        self.path = Some(ScaraPath {
            from,
            to,
            profile,
            elapsed_s: 0.0,
        });
    }
    // ANCHOR_END: move_to

    /// Whether the arm has finished its move and stands at its target:
    /// within `tolerance` radians on both axes, and nearly still.
    pub fn in_position(&self, tolerance: f32) -> bool {
        self.path.as_ref().is_some_and(|path| {
            path.elapsed_s >= path.profile.duration()
                && (0..2).all(|axis| {
                    (self.angles[axis] - path.to[axis]).abs() < tolerance
                        && self.rates[axis].abs() < 10.0 * tolerance
                })
        })
    }
}

impl ScaraPath {
    /// The setpoint angles and angular speeds now.
    pub fn setpoint(&self) -> ([f32; 2], [f32; 2]) {
        let (s, ds) = self.profile.at(self.elapsed_s);
        let mut angles = [0.0; 2];
        let mut rates = [0.0; 2];
        for axis in 0..2 {
            let distance = self.to[axis] - self.from[axis];
            angles[axis] = self.from[axis] + distance * s;
            rates[axis] = distance * ds;
        }
        (angles, rates)
    }
}

// ANCHOR: drive_scaras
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
// ANCHOR_END: drive_scaras

/// The encoders on the shoulder and the elbow, after the step.
fn read_scaras(
    time: Res<Time>,
    mut arms: Query<&mut Scara>,
    joints: Query<&RevoluteJoint>,
    bodies: Query<(&Position, &Rotation)>,
) {
    let dt = time.delta_secs().max(1e-6);
    for mut arm in &mut arms {
        for axis in 0..2 {
            let Ok(joint) = joints.get(arm.joints[axis]) else {
                continue;
            };
            let (Some((_, rot1)), Some((_, rot2))) =
                (pose(&bodies, joint.body1), pose(&bodies, joint.body2))
            else {
                continue;
            };
            if let Some(angle) = revolute_angle(joint, rot1, rot2) {
                arm.rates[axis] = (angle - arm.angles[axis]) / dt;
                arm.angles[axis] = angle;
            }
        }
    }
}

// ANCHOR: scara_spec
/// What a SCARA arm is made of: dimensions in meters, masses in kilograms.
#[derive(Debug, Clone)]
pub struct ScaraSpec {
    /// The column's foot, on the floor.
    pub base: Vec3,
    pub facing: f32,
    /// The height of the upper arm's axis line above the floor.
    pub shoulder_height: f32,
    pub upper_m: f32,
    pub fore_m: f32,
    /// How far the forearm hangs below the upper arm.
    pub fore_drop: f32,
    pub upper_kg: f32,
    pub fore_kg: f32,
    /// The quill, a cylinder of its own: its length and mass, and its
    /// cylinder (stroke, speed, force).
    pub quill_m: f32,
    pub quill_kg: f32,
    pub quill: Cylinder,
    /// The angles the arm is spawned at.
    pub start: [f32; 2],
    /// Motor torque limits, in N m.
    pub torque: [f32; 2],
}
// ANCHOR_END: scara_spec

/// The bodies and joints of a spawned arm.
#[derive(Debug, Clone, Copy)]
pub struct ScaraBodies {
    /// The arm's entity, with [`Scara`].
    pub arm: Entity,
    pub column: Entity,
    pub upper: Entity,
    pub fore: Entity,
    pub quill: Entity,
    /// The shoulder's and the elbow's revolute joints.
    pub joints: [Entity; 2],
    /// The quill's cylinder (its prismatic joint).
    pub quill_joint: Entity,
    /// The vacuum cup's sensor, with [`VacuumCup`].
    pub cup: Entity,
}

/// The parts of an arm, for views.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArmPart {
    Column,
    Upper,
    Fore,
    Quill,
    Cup,
}

/// A box-shaped piece of an arm, for views: its full size.
#[derive(Component, Debug, Clone, Copy)]
pub struct ArmShape {
    pub part: ArmPart,
    pub size: Vec3,
}

const LINK: Vec2 = Vec2::new(0.07, 0.09);
const CUP_RADIUS: f32 = 0.025;
const CUP_HEIGHT: f32 = 0.02;

impl ScaraSpec {
    /// The angles for `target`, as [`Scara::angles_for`].
    pub fn angles_for(&self, target: Vec3, elbow: Elbow) -> Option<[f32; 2]> {
        let local = Vec2::from_angle(-self.facing).rotate(plane_of(target - self.base));
        inverse_kinematics(self.upper_m, self.fore_m, local, elbow)
    }

    /// The height of the cup's face with the quill retracted.
    pub fn cup_face_height(&self) -> f32 {
        self.shoulder_height - self.fore_drop - LINK.y / 2.0 - self.quill_m - CUP_HEIGHT
    }
}

// ANCHOR: spawn_scara
/// Spawns a SCARA arm: bodies, joints with limits and motors, the quill's
/// cylinder and the vacuum cup's sensor. Links are bodies, joints are
/// entities of their own that name two bodies: edges between nodes.
pub fn spawn_scara(commands: &mut Commands, spec: &ScaraSpec) -> ScaraBodies {
    let up = Vec3::Y;
    let shoulder = spec.base + up * spec.shoulder_height;
    let yaw = |angle: f32| Quat::from_rotation_y(spec.facing + angle);
    let [q1, q2] = spec.start;
    // Arm links collide with nothing: the cup alone touches parts.
    let link =
        |name: &str, part: ArmPart, size: Vec3, mass: f32, at: Vec3, rotation| {
            (
                Name::new(name.to_string()),
                ArmShape { part, size },
                RigidBody::Dynamic,
                Collider::cuboid(size.x, size.y, size.z),
                CollisionLayers::NONE,
                Mass(mass),
                // Driven every step: never asleep.
                SleepingDisabled,
                Transform::from_translation(at).with_rotation(rotation),
            )
        };
    let column_size = Vec3::new(0.16, spec.shoulder_height, 0.16);
    let column = commands
        .spawn((
            Name::new("column"),
            ArmShape {
                part: ArmPart::Column,
                size: column_size,
            },
            RigidBody::Static,
            Collider::cuboid(column_size.x, column_size.y, column_size.z),
            CollisionLayers::NONE,
            Transform::from_translation(spec.base + up * column_size.y / 2.0),
        ))
        .id();
    let upper_size = Vec3::new(spec.upper_m, LINK.y, LINK.x);
    let upper_center = shoulder + yaw(q1) * Vec3::X * spec.upper_m / 2.0;
    let upper = commands
        .spawn(link(
            "upper arm",
            ArmPart::Upper,
            upper_size,
            spec.upper_kg,
            upper_center,
            yaw(q1),
        ))
        .id();
    let elbow = shoulder + yaw(q1) * Vec3::X * spec.upper_m - up * spec.fore_drop;
    let fore_size = Vec3::new(spec.fore_m, LINK.y, LINK.x);
    let fore_center = elbow + yaw(q1 + q2) * Vec3::X * spec.fore_m / 2.0;
    let fore = commands
        .spawn(link(
            "forearm",
            ArmPart::Fore,
            fore_size,
            spec.fore_kg,
            fore_center,
            yaw(q1 + q2),
        ))
        .id();
    let tip = elbow + yaw(q1 + q2) * Vec3::X * spec.fore_m - up * LINK.y / 2.0;
    let quill_size = Vec3::new(0.03, spec.quill_m, 0.03);
    let quill = commands
        .spawn(link(
            "quill",
            ArmPart::Quill,
            quill_size,
            spec.quill_kg,
            tip - up * spec.quill_m / 2.0,
            yaw(q1 + q2),
        ))
        .id();

    // ANCHOR: scara_joints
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
    // ANCHOR_END: scara_joints

    // ANCHOR: scara_cup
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
    // ANCHOR_END: scara_cup
    let arm = commands
        .spawn((
            Name::new("SCARA"),
            Scara {
                upper_m: spec.upper_m,
                fore_m: spec.fore_m,
                base: spec.base,
                facing: spec.facing,
                joints: [shoulder_joint, elbow_joint],
                speed: [3.0, 4.0],
                acceleration: [12.0, 16.0],
                path: None,
                angles: spec.start,
                rates: [0.0; 2],
            },
        ))
        .id();
    ScaraBodies {
        arm,
        column,
        upper,
        fore,
        quill,
        joints: [shoulder_joint, elbow_joint],
        quill_joint,
        cup,
    }
}
// ANCHOR_END: spawn_scara
