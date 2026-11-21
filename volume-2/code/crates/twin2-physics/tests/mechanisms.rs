//! The mechanisms' arithmetic, without bodies (Volume 2, Chapter 9): the
//! trapezoidal profile, the SCARA arm's kinematics and its joint moves.

use std::f32::consts::FRAC_PI_2;

use bevy::prelude::*;
use twin2_physics::mechanisms::{
    Elbow, Scara, Trapezoid, forward_kinematics, inverse_kinematics,
};

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-5
}

#[test]
fn a_long_move_cruises_and_a_short_one_never_does() {
    let long = Trapezoid {
        distance: 2.0,
        speed: 1.0,
        acceleration: 2.0,
    };
    // Half a second up to speed, 1.5 s at it, half a second down.
    assert!(close(long.duration(), 2.5));
    assert_eq!(long.at(0.0), (0.0, 0.0));
    assert!(close(long.at(0.5).0, 0.25) && close(long.at(0.5).1, 1.0));
    assert!(close(long.at(1.25).0, 1.0) && close(long.at(1.25).1, 1.0));
    assert_eq!(long.at(2.5), (2.0, 0.0));
    assert_eq!(long.at(9.0), (2.0, 0.0));

    // Too short to reach 1 m/s: a triangle, peaking at 0.4 m/s halfway.
    let short = Trapezoid {
        distance: 0.08,
        ..long
    };
    assert!(close(short.duration(), 0.4));
    let (halfway, peak) = short.at(0.2);
    assert!(close(halfway, 0.04) && close(peak, 0.4));
    // No distance, no time.
    let none = Trapezoid {
        distance: 0.0,
        ..long
    };
    assert_eq!((none.duration(), none.at(1.0)), (0.0, (0.0, 0.0)));
}

#[test]
fn a_profile_moves_forward_without_jumps() {
    let profile = Trapezoid {
        distance: 1.0,
        speed: 0.8,
        acceleration: 3.0,
    };
    let steps = 400;
    let dt = profile.duration() / steps as f32;
    let mut last = 0.0;
    for i in 1..=steps {
        let (s, ds) = profile.at(i as f32 * dt);
        assert!(s >= last && s - last <= 0.8 * dt + 1e-5, "step {i}");
        assert!((0.0..=0.8 + 1e-6).contains(&ds), "step {i}");
        last = s;
    }
    assert!(close(last, 1.0));
    assert_eq!(profile.at(profile.duration()).0, 1.0);
}

#[test]
fn inverse_kinematics_inverts_forward_kinematics() {
    let (upper, fore) = (0.40, 0.35);
    for target in [
        Vec2::new(0.55, 0.0),
        Vec2::new(0.2, 0.5),
        Vec2::new(-0.3, -0.4),
        Vec2::new(0.0, 0.74),
    ] {
        for elbow in [Elbow::Left, Elbow::Right] {
            let q = inverse_kinematics(upper, fore, target, elbow).unwrap();
            let tip = forward_kinematics(upper, fore, q);
            assert!(tip.distance(target) < 1e-5, "{target} {elbow:?}: {tip}");
            // The elbow bends to the side asked for.
            assert_eq!(q[1] > 0.0, elbow == Elbow::Left, "{target} {elbow:?}");
        }
    }
    // Beyond the stretched arm, and inside the folded one.
    assert!(
        inverse_kinematics(upper, fore, Vec2::new(0.8, 0.0), Elbow::Left).is_none()
    );
    assert!(
        inverse_kinematics(upper, fore, Vec2::new(0.04, 0.0), Elbow::Left).is_none()
    );
}

fn arm() -> Scara {
    Scara {
        upper_m: 0.40,
        fore_m: 0.35,
        base: Vec3::new(1.0, 0.0, 2.0),
        facing: FRAC_PI_2,
        joints: [Entity::PLACEHOLDER; 2],
        speed: [3.0, 4.0],
        acceleration: [12.0, 16.0],
        path: None,
        angles: [0.0, 0.0],
        rates: [0.0, 0.0],
    }
}

#[test]
fn the_arm_reaches_world_points_from_where_it_faces() {
    let arm = arm();
    let tip = |target| {
        let q = arm.angles_for(target, Elbow::Right).unwrap();
        forward_kinematics(arm.upper_m, arm.fore_m, q)
    };
    // Facing a quarter turn from x: straight ahead is the world's -z, and
    // the arm's left is the world's -x. Heights do not matter.
    let ahead = tip(arm.base + Vec3::new(0.0, 0.3, -0.7));
    assert!(close(ahead.x, 0.7) && close(ahead.y, 0.0), "{ahead}");
    let left = tip(arm.base + Vec3::new(-0.6, 0.0, 0.0));
    assert!(close(left.x, 0.0) && close(left.y, 0.6), "{left}");
    assert!(arm.angles_for(arm.base + Vec3::X, Elbow::Left).is_none());
}

#[test]
fn both_axes_of_a_move_start_and_stop_together() {
    let mut arm = arm();
    arm.move_to([1.0, -0.5]);
    let mut path = arm.path.unwrap();
    // The shoulder's 1 rad at 3 rad/s and 12 rad/s² sets the pace; the
    // elbow's half radian follows the same profile.
    assert!(close(path.profile.duration(), 1.0 / 3.0 + 3.0 / 12.0));
    for t in [0.1, 0.3, 0.5] {
        path.elapsed_s = t;
        let ([shoulder, elbow], [rate1, rate2]) = path.setpoint();
        assert!(close(elbow, -0.5 * shoulder), "{t}");
        assert!(close(rate2, -0.5 * rate1), "{t}");
        assert!(rate1.abs() <= 3.0 + 1e-5);
    }
    path.elapsed_s = path.profile.duration();
    assert_eq!(path.setpoint(), ([1.0, -0.5], [0.0, 0.0]));

    // Not yet in position: the encoders still read the start.
    arm.path = Some(path);
    assert!(!arm.in_position(0.01));
    arm.angles = [1.0, -0.5];
    assert!(arm.in_position(0.01));

    // A move to where the arm already is takes no time.
    arm.move_to([1.0, -0.5]);
    assert_eq!(arm.path.unwrap().profile.duration(), 0.0);
}
