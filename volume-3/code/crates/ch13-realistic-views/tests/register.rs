//! Registration: the transform it finds, what its residuals show, and what
//! they cannot show.

use bevy::math::{DQuat, DVec3};
use ch13_realistic_views::capture::{TARGETS, capture_frame, picked_targets};
use ch13_realistic_views::register::{
    ReferencePoint, RegistrationError, Similarity, leave_one_out, register,
};

/// The targets exactly where the capture's frame puts them.
fn exact_targets() -> Vec<ReferencePoint> {
    picked_targets(&capture_frame(), 0.0, 1)
}

#[test]
fn a_known_transform_comes_back() {
    let fit = register(&exact_targets()).unwrap();
    let frame = capture_frame();
    assert!((fit.similarity.scale - frame.scale).abs() < 1e-9);
    for axis in [DVec3::X, DVec3::Y, DVec3::Z] {
        let (found, made) = (fit.similarity.rotation * axis, frame.rotation * axis);
        assert!(found.distance(made) < 1e-9, "{found} against {made}");
    }
    assert!(fit.similarity.translation.distance(frame.translation) < 1e-9);
    assert!(fit.rms() < 1e-9);
}

#[test]
fn inverse_and_transform_agree_with_apply() {
    let frame = capture_frame();
    let p = DVec3::new(1.5, -0.2, 3.0);
    assert!(frame.inverse().apply(frame.apply(p)).distance(p) < 1e-12);
    let moved = frame.transform().transform_point(p.as_vec3()).as_dvec3();
    assert!(moved.distance(frame.apply(p)) < 1e-5);
}

// ANCHOR: picking_errors
/// Targets picked with a 1.5 cm error in each axis: the residuals are of
/// that size, and the transform is good to a fraction of it far from them.
#[test]
fn picking_errors_show_as_residuals() {
    let points = picked_targets(&capture_frame(), 0.015, 7);
    let fit = register(&points).unwrap();
    assert!((0.005..0.03).contains(&fit.rms()), "rms {}", fit.rms());
    let frame = capture_frame();
    assert!((fit.similarity.scale / frame.scale - 1.0).abs() < 0.002);
    // A point of the hall far from every target: the east end's roof edge.
    let far = DVec3::new(22.0, 8.0, 12.0);
    let error = fit
        .similarity
        .apply(frame.inverse().apply(far))
        .distance(far);
    assert!(error < 0.05, "error {error}");
}
// ANCHOR_END: picking_errors

#[test]
fn three_points_at_least_and_not_on_one_line() {
    let points = exact_targets();
    assert_eq!(
        register(&points[..2]),
        Err(RegistrationError::TooFewPoints(2))
    );
    assert!(register(&points[..3]).is_ok());
    let line: Vec<ReferencePoint> = (0..4)
        .map(|i| ReferencePoint {
            name: "on a line",
            scan: DVec3::X * f64::from(i),
            hall: DVec3::Z * 2.0 * f64::from(i),
        })
        .collect();
    assert_eq!(register(&line), Err(RegistrationError::Collinear));
}

#[test]
fn a_failed_registration_says_why() {
    let points = exact_targets();
    let error: Box<dyn std::error::Error> = register(&points[..1]).unwrap_err().into();
    assert_eq!(
        error.to_string(),
        "a registration needs 3 reference points, not 1"
    );
    assert_eq!(
        RegistrationError::Collinear.to_string(),
        "the reference points lie on one line"
    );
}

// ANCHOR: bad_pick
/// One target picked 30 cm off: the full fit spreads the error over all
/// of them; left out, the bad one misses by more than the others.
#[test]
fn a_bad_pick_stands_out_when_left_out() {
    let frame = capture_frame();
    let mut points = picked_targets(&frame, 0.015, 7);
    let shift = frame.inverse().scale * 0.3;
    points[4].scan += DVec3::X * shift;
    let fit = register(&points).unwrap();
    let worst = fit.residuals.iter().copied().fold(0.0, f64::max);
    assert!(
        worst < 0.25,
        "the full fit hides it: worst residual {worst}"
    );
    let missed = leave_one_out(&points).unwrap();
    assert!(missed[4] > 0.25, "left out it misses by {}", missed[4]);
    for (i, m) in missed.iter().enumerate().filter(|(i, _)| *i != 4) {
        assert!(*m < missed[4] / 1.5, "{} misses by {m}", TARGETS[i].name);
    }
}
// ANCHOR_END: bad_pick

// ANCHOR: mirror
/// A scan whose handedness was lost in a conversion (one axis flipped). On
/// four targets on the floor it fits as well as a correct one, with the hall
/// upside down; a target off the floor gives it away.
#[test]
fn floor_targets_cannot_tell_a_mirrored_scan() {
    let mirrored: Vec<ReferencePoint> = exact_targets()
        .into_iter()
        .map(|p| ReferencePoint {
            scan: p.scan * DVec3::new(-1.0, 1.0, 1.0),
            ..p
        })
        .collect();
    let floor = register(&mirrored[..4]).unwrap();
    assert!(floor.rms() < 1e-6, "floor only: rms {}", floor.rms());
    // The scan's up, its -y, now points down in the hall.
    let up = floor.similarity.rotation * DVec3::NEG_Y;
    assert!(up.y < -0.99, "up maps to {up}");
    let all = register(&mirrored).unwrap();
    assert!(
        all.rms() > 0.5,
        "with the column targets: rms {}",
        all.rms()
    );
}
// ANCHOR_END: mirror

#[test]
fn identity_fits_identical_points() {
    let points: Vec<ReferencePoint> = exact_targets()
        .into_iter()
        .map(|p| ReferencePoint { scan: p.hall, ..p })
        .collect();
    let fit = register(&points).unwrap();
    let id = Similarity::IDENTITY;
    assert!((fit.similarity.scale - id.scale).abs() < 1e-12);
    assert!(
        (fit.similarity.rotation * DVec3::X).distance(DQuat::IDENTITY * DVec3::X)
            < 1e-9
    );
    assert!(fit.similarity.translation.length() < 1e-9);
}
