// harness: headless
//! How `f32` loses precision far from the origin, and what a local origin and
//! a cell-and-offset position do about it. Prints the spacing of `f32` and
//! `f64` values at increasing distances, a vehicle driving at 1 m/s at a real
//! UTM position, and a gripper seen from a camera through Bevy's own
//! `GlobalTransform`s, with and without a local origin. The same comparison
//! with `big_space` joins this program once that crate is released for Bevy
//! 0.20.
//!
//! Run with: `cargo run -p ch11-maps-and-grids --example ch11_precision`

use bevy::math::DVec3;
use bevy::prelude::*;
use ch11_maps_and_grids::precision::{
    GridPos, SiteOrigin, f32_move, f32_spacing, f64_spacing,
};

/// A hall corner in UTM zone 32 (easting, northing, height), near Munich.
const HALL: DVec3 = DVec3::new(691_000.0, 5_335_000.0, 520.0);

fn main() {
    spacing_table();
    vehicle();
    gripper();
}

fn spacing_table() {
    println!("distance    f32 spacing   f64 spacing   a 1 mm move, stored as f32");
    for (label, x) in [
        ("1 m", 1.0),
        ("100 m", 100.0),
        ("10 km", 10_000.0),
        ("100 km", 100_000.0),
        ("5,335 km", HALL.y),
    ] {
        println!(
            "{label:<10} {:>12} {:>13}   {}",
            length(f32_spacing(x as f32)),
            length(f64_spacing(x)),
            length(f32_move(x, 0.001)),
        );
    }
}

// ANCHOR: vehicle
/// A vehicle drives north at 1 m/s, sampled at 60 Hz. Its northing as an
/// `f32` world coordinate, and as an `f32` offset from a local origin.
fn vehicle() {
    let origin = SiteOrigin(HALL);
    println!("\nA vehicle at 1 m/s, sampled at 60 Hz, at northing 5,335,000 m:");
    println!("frame   true (m)   f32 world (m)   f32 local (m)");
    let (mut world_values, mut local_values) = (Vec::new(), Vec::new());
    for frame in 0..=120 {
        let north = HALL.y + f64::from(frame) / 60.0;
        let map = DVec3::new(HALL.x, north, HALL.z);
        // Straight into a Transform, in Bevy's axes (north is -Z).
        let world = -(north as f32);
        // Through the local origin.
        let local = origin.to_local(map).z;
        world_values.push(world);
        local_values.push(local);
        if frame % 15 == 0 {
            println!(
                "{frame:>5} {:>10.4} {:>15.4} {:>15.4}",
                north - HALL.y,
                -f64::from(world) - HALL.y,
                f64::from(-local),
            );
        }
    }
    world_values.dedup();
    local_values.dedup();
    println!(
        "distinct positions in 121 frames: {} in world coordinates, {} local",
        world_values.len(),
        local_values.len()
    );
}
// ANCHOR_END: vehicle

/// A gripper 12 m into the hall, seen from a camera 3 m away from it: once
/// with the hall's UTM position in its `Transform`, once with a local origin
/// at the hall's corner, and once as cells and offsets.
fn gripper() {
    // Where the gripper and the camera are, relative to the hall's corner,
    // in map axes (east, north, up).
    let gripper_in_hall = DVec3::new(12.345, 3.456, 1.2);
    let camera_in_hall = DVec3::new(15.0, 1.0, 3.0);
    // The exact view vector, in Bevy's axes.
    let corner = SiteOrigin(HALL);
    let exact = corner.to_local(HALL + gripper_in_hall)
        - corner.to_local(HALL + camera_in_hall);
    println!(
        "\nA gripper seen from a camera {:.4} m away:",
        exact.length()
    );
    println!("hall placed at       camera to gripper (m)   error");

    // ANCHOR: two_transforms
    for (label, origin) in [
        ("UTM coordinates", SiteOrigin(DVec3::ZERO)),
        ("a local origin", SiteOrigin(HALL)),
    ] {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, TransformPlugin));
        let world = app.world_mut();
        // The hall is placed by its origin; the gripper is a child at its
        // position in the hall, which a CAD model gives exactly.
        let hall = world
            .spawn(Transform::from_translation(origin.to_local(HALL)))
            .with_child(Transform::from_translation(
                corner.to_local(HALL + gripper_in_hall),
            ))
            .id();
        let camera = world
            .spawn(Transform::from_translation(
                origin.to_local(HALL + camera_in_hall),
            ))
            .id();
        app.update();
        // What the renderer computes: the gripper in the camera's space.
        let world = app.world_mut();
        let gripper = world.entity(hall).get::<Children>().unwrap()[0];
        let at = world.get::<GlobalTransform>(gripper).unwrap().translation();
        let view = world
            .get::<GlobalTransform>(camera)
            .unwrap()
            .affine()
            .inverse();
        let seen = view.transform_point3(at);
        println!(
            "{label:<20} {:>21.4}   {}",
            seen.length(),
            length(f64::from((seen - exact).length()))
        );
    }
    // ANCHOR_END: two_transforms

    // ANCHOR: grid_pos
    let gripper = GridPos::from_map(HALL + gripper_in_hall);
    let camera = GridPos::from_map(HALL + camera_in_hall);
    // In map axes; the exact vector in map axes is the difference above.
    let seen = gripper.relative_to(&camera);
    let error = (seen.as_dvec3() - (gripper_in_hall - camera_in_hall)).length();
    println!(
        "{:<20} {:>21.4}   {}",
        "cells and offsets",
        seen.length(),
        length(error),
    );
    println!(
        "  the gripper: cell {}, offset {:.3}",
        gripper.cell, gripper.offset
    );
    // ANCHOR_END: grid_pos
}

/// A length in the unit that reads best.
fn length(m: f64) -> String {
    if m == 0.0 {
        "0".into()
    } else if m < 1e-9 {
        format!("{m:.1e} m")
    } else if m < 1e-3 {
        format!("{:.3} um", m * 1e6)
    } else if m < 1.0 {
        format!("{:.3} mm", m * 1e3)
    } else {
        format!("{m:.3} m")
    }
}
