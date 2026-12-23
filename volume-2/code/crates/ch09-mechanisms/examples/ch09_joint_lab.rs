// harness: headless
//! A laboratory for joints in the ECS, motors and a pneumatic cylinder.
//!
//! Each experiment builds a small scene in a fresh headless app, steps it,
//! and prints what happened:
//!
//! 1. A joint is an entity of its own: what happens to a body when the
//!    other body of its joint is despawned, and what a relationship does
//!    about it. A dynamic body under a `ChildOf` parent.
//! 2. Motors: a new target for a sleeping body, a far target for a revolute
//!    motor, and a force limit of zero.
//! 3. A fixed joint created between two bodies, with default frames and
//!    with the frame of the current pose.
//! 4. A 16 mm pneumatic cylinder pushing loads across a table at two
//!    pressures: stroke times, and what its motor reports when it stalls.
//!
//! Run with: `cargo run -p ch09-mechanisms --example ch09_joint_lab`

use std::f32::consts::PI;

use avian3d::prelude::*;
use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use ch09_mechanisms::headless_app;
use twin2_physics::mechanisms::{
    Cylinder, CylinderState, GripOf, cylinder_joint, grip_frame, revolute_angle,
};

/// A fresh app, stepped one physics step per update.
fn lab() -> App {
    let mut app = headless_app();
    app.insert_resource(TimeUpdateStrategy::FixedTimesteps(1));
    app.finish();
    app.cleanup();
    app.update();
    app
}

fn step(app: &mut App, steps: usize) {
    for _ in 0..steps {
        app.update();
    }
}

fn position(app: &App, body: Entity) -> Vec3 {
    app.world().get::<Position>(body).map_or(Vec3::NAN, |p| p.0)
}

fn block(app: &mut App, at: Vec3, mass: f32) -> Entity {
    app.world_mut()
        .spawn((
            RigidBody::Dynamic,
            Collider::cuboid(0.1, 0.1, 0.1),
            Mass(mass),
            Transform::from_translation(at),
        ))
        .id()
}

// ANCHOR: despawn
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
// ANCHOR_END: despawn

/// A dynamic body spawned as the child of a kinematic one.
fn dynamic_child() {
    let mut app = lab();
    let parent = app
        .world_mut()
        .spawn((
            RigidBody::Kinematic,
            Transform::from_xyz(0.0, 2.0, 0.0),
            LinearVelocity(Vec3::X),
        ))
        .id();
    let child = app
        .world_mut()
        .spawn((
            RigidBody::Dynamic,
            Collider::cuboid(0.1, 0.1, 0.1),
            GravityScale(0.0),
            Transform::from_xyz(0.0, -0.3, 0.0),
            ChildOf(parent),
        ))
        .id();
    step(&mut app, 64);
    println!(
        "  a dynamic child of a kinematic parent at 1 m/s, after 1 s: parent at \
         x = {:.2} m\n  and the child at x = {:.2} m",
        position(&app, parent).x,
        position(&app, child).x
    );
}

/// A rod on a prismatic joint along `x`, with a velocity motor.
fn rod_on_slide(app: &mut App, force: f32, mass: f32) -> (Entity, Entity) {
    let frame = app
        .world_mut()
        .spawn((RigidBody::Static, Transform::from_xyz(0.0, 1.0, 0.0)))
        .id();
    let rod = app
        .world_mut()
        .spawn((
            RigidBody::Dynamic,
            Collider::cuboid(0.04, 0.04, 0.04),
            CollisionLayers::NONE,
            Mass(mass),
            Transform::from_xyz(0.0, 1.0, 0.0),
        ))
        .id();
    let joint = PrismaticJoint::new(frame, rod)
        .with_limits(0.0, 0.10)
        .with_motor(
            LinearMotor::new(MotorModel::AccelerationBased {
                stiffness: 0.0,
                damping: 1.0,
            })
            .with_target_velocity(0.3)
            .with_max_force(force),
        );
    let joint = app.world_mut().spawn((joint, JointForces::new())).id();
    (rod, joint)
}

// ANCHOR: sleeping_motor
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
// ANCHOR_END: sleeping_motor

/// A 400 kg slide with a force limit of 100 N, and with a limit of zero.
fn zero_force_limit() {
    for force in [100.0, 0.0] {
        let mut app = lab();
        let (rod, joint) = rod_on_slide(&mut app, force, 400.0);
        let mut took = None;
        let mut peak: f32 = 0.0;
        for k in 1..=96_u16 {
            step(&mut app, 1);
            let pushed = app.world().get::<JointForces>(joint).unwrap();
            peak = peak.max(pushed.motor_force().abs());
            if took.is_none() && position(&app, rod).x >= 0.099 {
                took = Some(f32::from(k) / 64.0);
            }
        }
        println!(
            "  400 kg on a 10 cm slide, max_force {force:>3}: there after {:.3} s, \
             peak force {peak:.0} N",
            took.unwrap_or(f32::NAN)
        );
    }
}

// ANCHOR: far_target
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
// ANCHOR_END: far_target

/// A part at rest on a table, under a kinematic cup turned 30 degrees and
/// rising at 0.2 m/s. A fixed joint is created between the two.
fn grip(frames: bool) {
    let mut app = lab();
    app.world_mut().spawn((
        RigidBody::Static,
        Collider::cuboid(2.0, 0.1, 2.0),
        Transform::from_xyz(0.0, -0.05, 0.0),
    ));
    let part = app
        .world_mut()
        .spawn((
            RigidBody::Dynamic,
            Collider::cuboid(0.12, 0.08, 0.10),
            Mass(1.2),
            Transform::from_xyz(0.0, 0.04, 0.0),
        ))
        .id();
    let cup = app
        .world_mut()
        .spawn((
            RigidBody::Kinematic,
            Transform::from_xyz(0.01, 0.09, 0.0)
                .with_rotation(Quat::from_rotation_y(PI / 6.0)),
        ))
        .id();
    step(&mut app, 32);
    let pose = |app: &App, e| {
        let w = app.world();
        (
            w.get::<Position>(e).unwrap().0,
            w.get::<Rotation>(e).unwrap().0,
        )
    };
    let (at_part, at_cup) = (pose(&app, part), pose(&app, cup));
    let mut joint = FixedJoint::new(cup, part);
    if frames {
        joint = joint.with_local_frame1(grip_frame(at_cup, at_part));
    }
    app.world_mut().spawn(joint);
    app.world_mut().get_mut::<LinearVelocity>(cup).unwrap().0 = Vec3::Y * 0.2;
    step(&mut app, 1);
    let (moved_to, turned_to) = pose(&app, part);
    let jump = moved_to - at_part.0;
    println!(
        "  {}: the part moved ({:.3}, {:.3}, {:.3}) m, turned {:.1} deg",
        if frames {
            "frame of the pose"
        } else {
            "default frames   "
        },
        jump.x,
        jump.y,
        jump.z,
        turned_to.angle_between(at_part.1).to_degrees()
    );
}

// ANCHOR: cylinder_lab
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
// ANCHOR_END: cylinder_lab

fn cylinder_table() {
    println!("  load    friction  6 bar (121 N)        4 bar (80 N)");
    for mass in [1.2, 10.0, 18.0, 20.0] {
        // Friction of the load on the table: the coefficients' average.
        let friction = 0.55 * mass * 9.81;
        let mut row = format!("  {mass:4.1} kg  {friction:5.1} N  ");
        for bar in [6.0, 4.0] {
            let (took, force) = push_load(mass, bar);
            row += &match took {
                Some(t) => format!("  extended in {t:.2} s   "),
                None => format!("  stalled at {force:3.0} N    "),
            };
        }
        println!("{}", row.trim_end());
    }
}

/// The force a velocity motor can apply against a stall, by rod mass.
fn stall_force() {
    println!("-- the cylinder at 6 bar, its rod pressed against a wall 2 cm thick");
    for mass in [0.5, 1.5, 4.0] {
        let mut app = lab();
        let frame = app
            .world_mut()
            .spawn((RigidBody::Static, Transform::from_xyz(0.0, 1.0, 0.0)))
            .id();
        let rod = app
            .world_mut()
            .spawn((
                RigidBody::Dynamic,
                Collider::cuboid(0.04, 0.04, 0.04),
                Mass(mass),
                GravityScale(0.0),
                SleepingDisabled,
                Transform::from_xyz(0.0, 1.0, 0.0),
            ))
            .id();
        app.world_mut().spawn((
            RigidBody::Static,
            Collider::cuboid(0.02, 0.2, 0.2),
            Transform::from_xyz(0.08, 1.0, 0.0),
        ));
        let mut cylinder = Cylinder::new(0.1, 0.5, Cylinder::force_from(16.0, 6.0));
        cylinder.extend = true;
        let slide =
            cylinder_joint(frame, rod, Vec3::X, (Vec3::ZERO, Vec3::ZERO), &cylinder);
        let joint = app
            .world_mut()
            .spawn((slide, cylinder, JointForces::new(), JointCollisionDisabled))
            .id();
        step(&mut app, 64);
        let force = app.world().get::<JointForces>(joint).unwrap().motor_force();
        let past = position(&app, rod).x + 0.02 - 0.07;
        println!(
            "  rod {mass:3.1} kg: m v / h = {:3.0} N, motor pushes {force:5.1} N, rod {:4.1} mm \
             past the wall's face",
            mass * 0.5 * 64.0 * 6.0,
            past * 1000.0,
        );
    }
}

fn main() {
    // In free fall, 0.25 s after the release: 2.45 m in the next 0.5 s.
    println!("-- a joint is an entity: block b of two falling blocks is despawned");
    despawned_body(false);
    despawned_body(true);
    dynamic_child();
    println!("-- motors");
    sleeping_motor();
    zero_force_limit();
    far_target();
    println!(
        "-- a fixed joint created between a cup and a resting part: its first step"
    );
    grip(false);
    grip(true);
    println!("-- a 16 mm cylinder, 0.5 m/s, pushing a box 20 cm across a table");
    cylinder_table();
    stall_force();
}
