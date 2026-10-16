// harness: headless
//! Zoom limits in two units, and views from code.
//!
//! Prints the size of one pixel at a distance, from the formula and as
//! Bevy's `PanOrbitCamera` measures it, for views of several heights and a
//! window with a scale factor of 2; then views set from yaw, pitch and
//! distance, read back from the camera's transform.
//!
//! Demonstrates: ZoomLimits, length_per_pixel_at_view_space_pos, logical
//! pixels, RenderTarget::None, transform_around and angles_around.
//!
//! Run with: `cargo run -p ch04-cameras --example ch04_view_math`

use std::f32::consts::FRAC_PI_4;

use bevy::camera::RenderTarget;
use bevy::camera_controller::pan_orbit_camera::prelude::zoom::length_per_pixel_at_view_space_pos;
use bevy::math::DVec3;
use bevy::prelude::*;
use bevy::window::{WindowRef, WindowResolution};
use ch04_cameras::limits::size_per_pixel;
use ch04_cameras::trace::headless_app;
use ch04_cameras::views::{ViewAngles, angles_around, transform_around};

const HEIGHTS: [u32; 4] = [600, 800, 1080, 1600];
const DISTANCES: [f32; 3] = [0.12, 0.6, 2.0];

fn main() {
    // ANCHOR: cameras
    let mut app = headless_app(());
    // Cameras that render nowhere, with views of several heights...
    let mut cameras = Vec::new();
    for height in HEIGHTS {
        let size = UVec2::new(height * 16 / 10, height);
        let camera = (Camera3d::default(), RenderTarget::None { size });
        cameras.push((format!("{height} px"), app.world_mut().spawn(camera).id()));
    }
    // ...and one in a window of 2560 x 1600 physical pixels at a scale
    // factor of 2, such as a laptop with a high-density screen.
    let resolution = WindowResolution::new(2560, 1600).with_scale_factor_override(2.0);
    let window = app.world_mut().spawn(Window {
        resolution,
        ..default()
    });
    let target = RenderTarget::Window(WindowRef::Entity(window.id()));
    let scaled = app.world_mut().spawn((Camera3d::default(), target)).id();
    cameras.push(("1600 px at 2x".to_string(), scaled));
    app.update();
    // ANCHOR_END: cameras

    // ANCHOR: table
    println!("Size of one pixel in the middle of a 45-degree view, in mm");
    print!("{:<10}", "distance");
    for height in HEIGHTS {
        print!("{:>9}", format!("{height} px"));
    }
    println!();
    for distance in DISTANCES {
        print!("{:<10}", format!("{distance:.2} m"));
        for height in HEIGHTS {
            let size = size_per_pixel(distance, FRAC_PI_4, height as f32);
            print!("{:>9.3}", size * 1000.0);
        }
        println!();
    }
    // ANCHOR_END: table

    // ANCHOR: measure
    println!();
    println!("The controller's measurement at 0.6 m, in mm");
    println!(
        "{:<16}{:>10}{:>10}{:>11}",
        "view", "logical", "formula", "measured"
    );
    for (name, entity) in &cameras {
        let camera = app.world().get::<Camera>(*entity).unwrap();
        let logical = camera.logical_viewport_size().unwrap();
        let formula = size_per_pixel(0.6, FRAC_PI_4, logical.y);
        let anchor = DVec3::new(0.0, 0.0, -0.6);
        let measured = length_per_pixel_at_view_space_pos(camera, anchor).unwrap();
        println!(
            "{name:<16}{:>10}{:>10.3}{:>11.3}",
            format!("{} px", logical.y),
            formula * 1000.0,
            measured * 1000.0
        );
    }
    // ANCHOR_END: measure

    // ANCHOR: round_trip
    println!();
    println!("Views set from yaw, pitch and distance, read back from the transform");
    println!("{:<26}read back", "set");
    let focus = Vec3::new(0.0, 0.08, 0.0);
    for (yaw, pitch, radius) in [(0.6, 0.45, 0.6), (-2.5, 1.2, 1.5), (3.0, -0.3, 0.2)] {
        let view = ViewAngles { yaw, pitch, radius };
        let back = angles_around(focus, &transform_around(focus, view));
        println!(
            "{:<26}{:.3}, {:.3}, {:.3}",
            format!("{yaw:.3}, {pitch:.3}, {radius:.3}"),
            back.yaw,
            back.pitch,
            back.radius
        );
    }
    // ANCHOR_END: round_trip
}
