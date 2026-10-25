// harness: headless
//! Registering a scan: the similarity transform from six survey targets,
//! what is left at each of them, and what that hides.
//!
//! The targets' scan positions come from the stand-in capture, picked with
//! a 1.5 cm error; with a real scan, they are read off it in a viewer.
//!
//! Run with: `cargo run -p ch13-realistic-views --example ch13_register`

use bevy::math::{DQuat, DVec3};
use ch13_realistic_views::capture::{capture_frame, picked_targets};
use ch13_realistic_views::register::{
    ReferencePoint, Registration, Similarity, leave_one_out, register,
};

fn main() {
    let frame = capture_frame();
    let points = picked_targets(&frame, 0.015, 7);

    println!("Six survey targets, picked in the scan and surveyed in the hall:\n");
    println!(
        "{:<17} {:>8} {:>8} {:>8}   {:>7} {:>7} {:>7}",
        "target", "scan x", "y", "z", "hall x", "y", "z"
    );
    for p in &points {
        println!(
            "{:<17} {:>8.4} {:>8.4} {:>8.4}   {:>7.2} {:>7.2} {:>7.2}",
            p.name, p.scan.x, p.scan.y, p.scan.z, p.hall.x, p.hall.y, p.hall.z
        );
    }

    // ANCHOR: fit
    let fit = register(&points).expect("six targets, not on one line");
    let missed = leave_one_out(&points).expect("five targets are enough");
    // ANCHOR_END: fit
    println!();
    print_transform(&fit.similarity);
    println!();
    print_residuals(&points, &fit, &missed);

    // Only a stand-in allows this: the frame it was made in is known.
    let s = &fit.similarity;
    let far = DVec3::new(22.0, 8.0, 12.0);
    let off = s.apply(frame.inverse().apply(far)).distance(far);
    println!(
        "\nAgainst the frame the stand-in was made in: scale off by {:.3} %, rotation by {:.3}\u{b0},\n\
         the hall's far corner ({}, {}, {}) off by {:.1} cm",
        (s.scale / frame.scale - 1.0) * 100.0,
        s.rotation.angle_between(frame.rotation).to_degrees(),
        far.x,
        far.y,
        far.z,
        off * 100.0
    );

    // One target picked 30 cm off, along the hall.
    let mut bad = points.clone();
    bad[4].scan += DVec3::X * 0.3 / frame.scale;
    let bad_fit = register(&bad).unwrap();
    let bad_missed = leave_one_out(&bad).unwrap();
    println!("\nWith {} picked 30 cm off:\n", bad[4].name);
    print_residuals(&bad, &bad_fit, &bad_missed);

    // A scan whose handedness was lost: one axis flipped.
    let mirrored: Vec<ReferencePoint> = points
        .iter()
        .map(|p| ReferencePoint {
            scan: p.scan * DVec3::new(-1.0, 1.0, 1.0),
            ..*p
        })
        .collect();
    let floor = register(&mirrored[..4]).unwrap();
    let all = register(&mirrored).unwrap();
    let up = floor.similarity.rotation * DVec3::NEG_Y;
    println!(
        "\nA mirrored scan: on the four floor targets, RMS {:.3} m, and the scan's up\n\
         points to ({:.2}, {:.2}, {:.2}) in the hall; on all six, RMS {:.2} m.",
        floor.rms(),
        up.x,
        up.y,
        up.z,
        all.rms()
    );

    // ANCHOR: config
    let q = canonical(s.rotation);
    println!("\nFor the view configuration:\n");
    println!("[scan]");
    println!("scale = {:.6}", s.scale);
    println!(
        "rotation = [{:.6}, {:.6}, {:.6}, {:.6}]",
        q.x, q.y, q.z, q.w
    );
    let t = s.translation;
    println!("translation = [{:.4}, {:.4}, {:.4}]", t.x, t.y, t.z);
    // ANCHOR_END: config
}

/// The same rotation with `w >= 0`: `q` and `-q` are one rotation, and this
/// one's angle is at most 180 degrees.
fn canonical(q: DQuat) -> DQuat {
    if q.w < 0.0 { -q } else { q }
}

fn print_transform(s: &Similarity) {
    let (axis, angle) = canonical(s.rotation).to_axis_angle();
    let up = s.rotation * DVec3::NEG_Y;
    println!("Registered: hall = scale * rotation * scan + translation");
    println!("  scale        {:.4} m per scan unit", s.scale);
    println!(
        "  rotation     {:.2}\u{b0} about ({:.3}, {:.3}, {:.3})",
        angle.to_degrees(),
        axis.x,
        axis.y,
        axis.z
    );
    println!(
        "  the scan's -y points to ({:.3}, {:.3}, {:.3}) in the hall: its up axis",
        up.x, up.y, up.z
    );
    let t = s.translation;
    println!(
        "  translation  ({:.2}, {:.2}, {:.2}) m: where the scan's origin is",
        t.x, t.y, t.z
    );
}

fn print_residuals(points: &[ReferencePoint], fit: &Registration, missed: &[f64]) {
    println!("{:<17} {:>9} {:>9}", "target", "residual", "left out");
    for ((p, r), m) in points.iter().zip(&fit.residuals).zip(missed) {
        println!("{:<17} {:>7.3} m {:>7.3} m", p.name, r, m);
    }
    println!("{:<17} {:>7.3} m", "RMS", fit.rms());
}
