// harness: headless
//! How stiff is a chain of joints? The numbers behind Chapter 7's advice.
//!
//! The arm of the chapter's robot cell (two links, a pneumatic quill and a
//! vacuum cup) first holds a part straight out at full reach for two
//! seconds, at several step rates and substep counts: how far its joints
//! have come apart, how far its cup has dropped, how far the part has
//! tilted. Then the arm picks a part with its cup and swings it through a
//! quarter turn, with a light and a heavy quill: how far the part tilts on
//! its grip, and whether the arm stays on its path.
//!
//! Run with: `cargo run -p ch09-mechanisms --example ch09_joint_sag`

use std::f32::consts::PI;

use avian3d::prelude::*;
use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use ch09_mechanisms::{BELT_TOP, PART_SIZE, headless_app, part};
use twin2_physics::cell::cell_arm;
use twin2_physics::mechanisms::{
    Cylinder, CylinderState, Scara, ScaraBodies, ScaraSpec, VacuumCup, grip_frame,
    spawn_scara,
};

/// A fresh app at `hz` steps per second with `substeps`, and an arm.
fn arm_app(hz: f64, substeps: u32, spec: &ScaraSpec) -> (App, ScaraBodies) {
    let mut app = headless_app();
    app.insert_resource(TimeUpdateStrategy::FixedTimesteps(1))
        .insert_resource(Time::<Fixed>::from_hz(hz))
        .insert_resource(SubstepCount(substeps));
    app.finish();
    app.cleanup();
    let world = app.world_mut();
    let bodies = spawn_scara(&mut world.commands(), spec);
    world.flush();
    app.update();
    (app, bodies)
}

fn pose(app: &App, body: Entity) -> (Vec3, Quat) {
    let world = app.world();
    (
        world.get::<Position>(body).unwrap().0,
        world.get::<Rotation>(body).unwrap().0,
    )
}

/// How far a part has tilted from upright, in degrees.
fn tilt(app: &App, body: Entity) -> f32 {
    (pose(app, body).1 * Vec3::Y)
        .angle_between(Vec3::Y)
        .to_degrees()
}

/// The distance between a revolute joint's two anchors, in millimeters.
fn gap(app: &App, joint: Entity) -> f32 {
    let joint = app.world().get::<RevoluteJoint>(joint).unwrap();
    let (p1, r1) = pose(app, joint.body1);
    let (p2, r2) = pose(app, joint.body2);
    let a1 = p1 + r1 * joint.local_anchor1().unwrap();
    let a2 = p2 + r2 * joint.local_anchor2().unwrap();
    a1.distance(a2) * 1000.0
}

// ANCHOR: full_reach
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
// ANCHOR_END: full_reach

// ANCHOR: pick_and_swing
/// The arm picks a part from a table with its cup, lifts it and swings it
/// through a quarter turn, as the cell does.
fn pick_and_swing(quill_kg: f32, stroke: f32, substeps: u32) {
    let top = BELT_TOP + PART_SIZE.y;
    let mut spec = cell_arm(Vec3::ZERO, -0.75 * PI, top);
    spec.quill_kg = quill_kg;
    spec.quill.stroke = stroke;
    let pick = spec.angles_for(
        Vec3::new(-0.55, top, 0.0),
        twin2_physics::mechanisms::Elbow::Left,
    );
    let place = spec.angles_for(
        Vec3::new(0.0, top, 0.55),
        twin2_physics::mechanisms::Elbow::Left,
    );
    spec.start = pick.unwrap();
    let (mut app, arm) = arm_app(64.0, substeps, &spec);
    app.world_mut().spawn((
        RigidBody::Static,
        Collider::cuboid(0.4, 0.04, 0.4),
        Transform::from_xyz(-0.55, BELT_TOP - 0.02, 0.0),
    ));
    let held = app
        .world_mut()
        .spawn(part(
            "part".into(),
            Vec3::new(-0.55, BELT_TOP + PART_SIZE.y / 2.0, 0.0),
            Quat::IDENTITY,
        ))
        .id();
    let run = |app: &mut App, steps: usize| {
        for _ in 0..steps {
            app.update();
        }
    };
    run(&mut app, 32);
    // Down, vacuum, up: the cell's sequence, by hand.
    app.world_mut()
        .get_mut::<Cylinder>(arm.quill_joint)
        .unwrap()
        .extend = true;
    run(&mut app, 24);
    app.world_mut().get_mut::<VacuumCup>(arm.cup).unwrap().valve = true;
    run(&mut app, 8);
    app.world_mut()
        .get_mut::<Cylinder>(arm.quill_joint)
        .unwrap()
        .extend = false;
    run(&mut app, 32);
    let lifted = app
        .world()
        .get::<CylinderState>(arm.quill_joint)
        .unwrap()
        .retracted;
    app.world_mut()
        .get_mut::<Scara>(arm.arm)
        .unwrap()
        .move_to(place.unwrap());
    let mut worst_tilt: f32 = 0.0;
    let mut worst_error: f32 = 0.0;
    let mut settled = None;
    for k in 1..=192 {
        app.update();
        worst_tilt = worst_tilt.max(tilt(&app, held));
        let scara = app.world().get::<Scara>(arm.arm).unwrap();
        let (setpoint, _) = scara.path.unwrap().setpoint();
        for axis in 0..2 {
            worst_error = worst_error.max((setpoint[axis] - scara.angles[axis]).abs());
        }
        if settled.is_none() && scara.in_position(0.0087) {
            settled = Some(k as f32 / 64.0);
        }
    }
    let settled = settled.map_or("never".to_string(), |t| format!("{t:.2} s"));
    println!(
        "{quill_kg:3.1} kg  {:3.0} mm  {substeps:2}        {:3}   {worst_tilt:6.1}  {:7.1}  {settled}",
        stroke * 1000.0,
        if lifted { "yes" } else { "no" },
        worst_error.to_degrees(),
    );
}
// ANCHOR_END: pick_and_swing

fn main() {
    println!(
        "-- holding a 1.2 kg part straight out at 0.75 m, after 2 s (tilt: the part's)"
    );
    println!("step rate   shoulder   elbow cup drop    tilt");
    println!("            gap [mm]    [mm]     [mm]   [deg]");
    for (hz, substeps) in [
        (64.0, 1),
        (64.0, 2),
        (64.0, 6),
        (64.0, 12),
        (64.0, 24),
        (128.0, 6),
        (256.0, 6),
    ] {
        full_reach(hz, substeps);
    }
    println!("-- picking the part and swinging it a quarter turn in 0.77 s, at 64 Hz");
    println!("quill   stroke  substeps  lifted   tilt  path error  in position");
    println!("                                 [deg]    [deg]  after");
    for (quill_kg, stroke, substeps) in [
        (0.8, 0.11, 6),
        (0.8, 0.12, 6),
        (0.8, 0.12, 12),
        (2.0, 0.11, 6),
        (2.0, 0.12, 6),
        (2.0, 0.11, 12),
    ] {
        pick_and_swing(quill_kg, stroke, substeps);
    }
}
