//! Box selection's two modes, and the box around a machine made of parts.

use std::f32::consts::FRAC_PI_2;

use bevy::camera::primitives::Aabb;
use bevy::math::Affine3A;
use bevy::prelude::*;
use ch10_selection::bounds::union_of_parts;
use ch10_selection::select::{BoxMode, box_selects};

// ANCHOR: box_test
#[test]
fn a_window_takes_what_is_inside_a_crossing_what_it_touches() {
    let start = Vec2::new(100.0, 100.0);
    let end = Vec2::new(300.0, 250.0);
    assert_eq!(BoxMode::of_drag(start, end), BoxMode::Window);
    assert_eq!(BoxMode::of_drag(end, start), BoxMode::Crossing);
    let drag = Rect::from_corners(start, end);
    let inside = Rect::new(120.0, 120.0, 200.0, 200.0);
    let across = Rect::new(250.0, 200.0, 400.0, 400.0);
    let outside = Rect::new(310.0, 100.0, 400.0, 200.0);
    for (target, window, crossing) in [
        (inside, true, true),
        (across, false, true),
        (outside, false, false),
    ] {
        assert_eq!(box_selects(drag, BoxMode::Window, target), window);
        assert_eq!(box_selects(drag, BoxMode::Crossing, target), crossing);
    }
}
// ANCHOR_END: box_test

#[test]
fn the_box_of_a_machine_holds_its_turned_parts() {
    // A part 2 x 1 x 1 m around its own origin, and the same part turned a
    // quarter turn about Y and moved 3 m along X.
    let aabb = Aabb::from_min_max(Vec3::new(-1.0, 0.0, -0.5), Vec3::new(1.0, 1.0, 0.5));
    let turned = Affine3A::from_rotation_translation(
        Quat::from_rotation_y(FRAC_PI_2),
        Vec3::new(3.0, 0.0, 0.0),
    );
    let union = union_of_parts([(Affine3A::IDENTITY, aabb), (turned, aabb)]).unwrap();
    let (min, max) = (Vec3::from(union.min), Vec3::from(union.max));
    assert!(min.abs_diff_eq(Vec3::new(-1.0, 0.0, -1.0), 1e-5), "{min}");
    assert!(max.abs_diff_eq(Vec3::new(3.5, 1.0, 1.0), 1e-5), "{max}");
    assert!(union_of_parts([]).is_none());
}
