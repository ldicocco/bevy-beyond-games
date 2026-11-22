//! Spacing, the local origin and cells with offsets.

use bevy::math::{DVec3, Vec3};
use ch11_maps_and_grids::precision::{
    CELL_EDGE, GridPos, SiteOrigin, f32_move, f32_spacing, f64_spacing,
};

#[test]
fn spacing_doubles_with_every_power_of_two() {
    assert_eq!(f32_spacing(1.0), 2f64.powi(-23));
    assert_eq!(f32_spacing(5_335_000.0), 0.5);
    assert_eq!(f32_spacing(10_000.0), 2f64.powi(-10));
}

#[test]
fn the_local_origin_changes_the_axes_and_keeps_the_millimeters() {
    let origin = SiteOrigin(DVec3::new(691_000.0, 5_335_000.0, 520.0));
    // 1 m east, 2 m north, 3 m up: +X, -Z and +Y in Bevy.
    let p = DVec3::new(691_001.0, 5_335_002.0, 523.0);
    assert_eq!(origin.to_local(p), Vec3::new(1.0, 3.0, -2.0));
    let q = DVec3::new(691_012.345, 5_335_003.456, 521.2);
    let back = origin.to_map(origin.to_local(q));
    assert!((back - q).length() < 1e-5, "{back} != {q}");
}

#[test]
fn cells_and_offsets_stay_precise_far_from_the_origin() {
    let a = GridPos::from_map(DVec3::new(691_999.999, 5_335_000.001, 0.0));
    let b = GridPos::from_map(DVec3::new(692_000.001, 5_334_999.999, 0.0));
    // Two points in different cells, 2.8 mm apart.
    assert_ne!(a.cell, b.cell);
    let d = b.relative_to(&a);
    assert!(
        (d.x - 0.002).abs() < 1e-4 && (d.y + 0.002).abs() < 1e-4,
        "{d}"
    );
}

#[test]
fn a_millimeter_move_vanishes_far_from_the_origin() {
    assert!((f32_move(1.0, 0.001) - 0.001).abs() < 1e-6);
    // At 100 km a step of f32 is 7.8 mm: a 1 mm move rounds to nothing.
    assert_eq!(f32_move(100_000.0, 0.001), 0.0);
    assert_eq!(f32_move(5_335_000.0, 0.001), 0.0);
    // ... but not in f64, whose spacing there is under a nanometer.
    assert!(f64_spacing(5_335_000.0) < 1e-9);
}

#[test]
fn negative_coordinates_take_the_cell_below() {
    let p = GridPos::from_map(DVec3::new(-0.5, 1500.0, -2000.0));
    assert_eq!(p.cell.to_array(), [-1, 1, -2]);
    assert_eq!(p.offset, Vec3::new(CELL_EDGE - 0.5, 500.0, 0.0));
    let origin = GridPos::from_map(DVec3::ZERO);
    assert_eq!(p.relative_to(&origin), Vec3::new(-0.5, 1500.0, -2000.0));
}
