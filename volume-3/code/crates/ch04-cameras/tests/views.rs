//! Views from code and the conversions between distances and pixel sizes.

use std::f32::consts::FRAC_PI_4;

use bevy::prelude::*;
use ch04_cameras::limits::{distance_for_size, size_per_pixel, zoom_limits};
use ch04_cameras::views::{ViewAngles, angles_around, transform_around};

#[test]
fn a_view_survives_a_round_trip_through_the_transform() {
    let focus = Vec3::new(0.3, 0.1, -0.2);
    for view in [
        ViewAngles {
            yaw: 0.6,
            pitch: 0.45,
            radius: 0.6,
        },
        ViewAngles {
            yaw: -3.0,
            pitch: -1.2,
            radius: 4.0,
        },
    ] {
        let transform = transform_around(focus, view);
        let back = angles_around(focus, &transform);
        assert!((back.yaw - view.yaw).abs() < 1e-4);
        assert!((back.pitch - view.pitch).abs() < 1e-4);
        assert!((back.radius - view.radius).abs() < 1e-4);
        // The camera looks at the focus.
        let to_focus = (focus - transform.translation).normalize();
        assert!(to_focus.dot(*transform.forward()) > 0.9999);
    }
}

#[test]
fn distances_and_pixel_sizes_convert_both_ways() {
    let size = size_per_pixel(0.6, FRAC_PI_4, 800.0);
    assert!((size - 0.000_621).abs() < 1e-6);
    assert!((distance_for_size(size, FRAC_PI_4, 800.0) - 0.6).abs() < 1e-6);
    // The same distance is a smaller pixel in a taller view.
    assert!(size_per_pixel(0.6, FRAC_PI_4, 1600.0) < size);
    let limits = zoom_limits(0.12, 2.0, FRAC_PI_4, 800.0);
    assert!(limits.min_size_per_pixel < limits.max_size_per_pixel);
}
