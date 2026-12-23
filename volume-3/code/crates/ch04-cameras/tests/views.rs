//! Views from code, the conversions between distances and pixel sizes, the
//! limits that use them, and the viewport an egui area gives the camera.

use std::f32::consts::FRAC_PI_4;

use bevy::camera_controller::pan_orbit_camera::prelude::*;
use bevy::ecs::system::RunSystemOnce;
use bevy::prelude::*;
use bevy::window::{PrimaryWindow, WindowResolution};
use bevy_egui::egui;
use ch04_cameras::input::OrbitPivot;
use ch04_cameras::limits::{
    PitchLimits, clamp_pitch, distance_for_size, size_per_pixel, zoom_limits,
};
use ch04_cameras::scene::{BenchCamera, PIVOT};
use ch04_cameras::scene_view::{SceneView, fit_scene_camera};
use ch04_cameras::trace::{WINDOW, trace_app};
use ch04_cameras::views::{ViewAngles, angles_around, set_view, transform_around};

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

#[test]
fn a_view_from_code_stops_the_motion_and_resets_the_fallback_depth() {
    let mut transform = Transform::default();
    let mut controller = PanOrbitCamera {
        last_anchor_depth: -3.0,
        ..default()
    };
    let view = ViewAngles {
        yaw: 1.0,
        pitch: 0.3,
        radius: 0.8,
    };
    set_view(&mut transform, &mut controller, PIVOT, view);
    assert_eq!(transform, transform_around(PIVOT, view));
    assert!(matches!(
        controller.current_motion,
        motion::CurrentMotion::Stationary
    ));
    assert_eq!(controller.last_anchor_depth, f64::from(-0.8f32));
}

/// The pitch below the horizon of a camera's view.
fn pitch(transform: &Transform) -> f32 {
    (-transform.forward().y).asin()
}

#[test]
fn the_pitch_limit_turns_the_view_back_about_the_pivot() {
    let limits = PitchLimits {
        min: 5f32.to_radians(),
        max: 90f32.to_radians(),
    };
    let below = ViewAngles {
        yaw: 0.3,
        pitch: -0.4,
        radius: 0.5,
    };
    let mut world = World::new();
    let camera = world
        .spawn((
            transform_around(PIVOT, below),
            PanOrbitCamera::default(),
            limits,
            OrbitPivot(PIVOT),
        ))
        .id();
    world.run_system_once(clamp_pitch).unwrap();
    let transform = *world.get::<Transform>(camera).unwrap();
    assert!((pitch(&transform) - limits.min).abs() < 1e-4);
    // Turned about the pivot: same distance and yaw, still looking at it.
    let view = angles_around(PIVOT, &transform);
    assert!((view.radius - below.radius).abs() < 1e-5);
    assert!((view.yaw - below.yaw).abs() < 1e-4);
    let to_pivot = (PIVOT - transform.translation).normalize();
    assert!(to_pivot.dot(*transform.forward()) > 0.9999);

    // A view inside the limits is left alone.
    world.run_system_once(clamp_pitch).unwrap();
    assert_eq!(*world.get::<Transform>(camera).unwrap(), transform);
}

#[test]
fn a_view_straight_down_is_at_the_upper_pitch_limit_not_beyond_it() {
    let limits = PitchLimits {
        min: 5f32.to_radians(),
        max: 90f32.to_radians(),
    };
    // Views straight down, as the Top button ends, with different up
    // directions. For some of them, the forward vector's y comes out a
    // rounding error below -1.
    let mut world = World::new();
    let cameras: Vec<(Entity, Transform)> = (0..100u8)
        .map(|i| {
            let yaw = f32::from(i) * 0.0731;
            let up = Vec3::new(yaw.sin(), 0.0, yaw.cos());
            let top = Transform::from_xyz(0.0, 0.5, 0.0).looking_to(Vec3::NEG_Y, up);
            let camera = (top, PanOrbitCamera::default(), limits, OrbitPivot(PIVOT));
            (world.spawn(camera).id(), top)
        })
        .collect();
    world.run_system_once(clamp_pitch).unwrap();
    for (camera, top) in cameras {
        assert_eq!(*world.get::<Transform>(camera).unwrap(), top);
    }
}

#[test]
fn without_a_pivot_the_pitch_limit_turns_the_view_about_the_point_ahead() {
    let limits = PitchLimits {
        min: 5f32.to_radians(),
        max: 90f32.to_radians(),
    };
    let below = transform_around(
        PIVOT,
        ViewAngles {
            yaw: 0.3,
            pitch: -0.4,
            radius: 0.5,
        },
    );
    // A camera at rest turns about the point ahead at the last depth.
    let depth = 1.2;
    let ahead = below.translation + *below.forward() * depth;
    let mut world = World::new();
    let controller = PanOrbitCamera {
        last_anchor_depth: -f64::from(depth),
        ..default()
    };
    let camera = world.spawn((below, controller, limits)).id();
    world.run_system_once(clamp_pitch).unwrap();
    let transform = *world.get::<Transform>(camera).unwrap();
    assert!((pitch(&transform) - limits.min).abs() < 1e-4);
    // That point is still straight ahead, at the same depth.
    let still_ahead = transform.translation + *transform.forward() * depth;
    assert!(still_ahead.distance(ahead) < 1e-5);
}

#[test]
fn the_scene_view_becomes_the_cameras_viewport_in_physical_pixels() {
    let mut world = World::new();
    world.spawn((
        PrimaryWindow,
        Window {
            resolution: WindowResolution::new(1600, 900),
            ..default()
        },
    ));
    let camera = world.spawn((BenchCamera, Camera::default())).id();
    // At 2 pixels per point, the view's right and bottom edges are beyond
    // the window's, which cuts them.
    let rect =
        egui::Rect::from_min_max(egui::pos2(100.0, 50.0), egui::pos2(900.0, 500.0));
    world.insert_resource(SceneView {
        rect: Some(rect),
        pixels_per_point: 2.0,
    });
    let viewport = |world: &World| {
        let camera = world.get::<Camera>(camera).unwrap();
        let viewport = camera.viewport.as_ref();
        let viewport = viewport.map(|v| (v.physical_position, v.physical_size));
        (camera.is_active, viewport)
    };
    let fitted = Some((UVec2::new(200, 100), UVec2::new(1400, 800)));
    world.run_system_once(fit_scene_camera).unwrap();
    assert_eq!(viewport(&world), (true, fitted));

    // A pass that did not show the view switches the camera off; the
    // viewport waits for the view to come back.
    world.resource_mut::<SceneView>().rect = None;
    world.run_system_once(fit_scene_camera).unwrap();
    assert_eq!(viewport(&world), (false, fitted));
    world.resource_mut::<SceneView>().rect = Some(rect);
    world.run_system_once(fit_scene_camera).unwrap();
    assert_eq!(viewport(&world), (true, fitted));
}

#[test]
fn distance_limits_become_pixel_sizes_for_the_view_height() {
    let mut app = trace_app(false);
    let mut cameras = app
        .world_mut()
        .query_filtered::<(&Projection, &PanOrbitCamera), With<BenchCamera>>();
    let (projection, controller) = cameras.single(app.world()).unwrap();
    let Projection::Perspective(perspective) = projection else {
        panic!("the bench camera has a perspective projection");
    };
    let wanted = zoom_limits(0.12, 2.0, perspective.fov, WINDOW.y);
    let limits = &controller.zoom_limits;
    assert_eq!(limits.min_size_per_pixel, wanted.min_size_per_pixel);
    assert_eq!(limits.max_size_per_pixel, wanted.max_size_per_pixel);
}
