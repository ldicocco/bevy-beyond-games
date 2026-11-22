//! The stand-in capture: it registers back onto the hall, and cleaning and
//! cropping remove what they should.

use bevy::prelude::*;
use bevy_gaussian_splatting::Gaussian3d;
use ch13_realistic_views::capture::{
    Rng, capture_frame, crop, inside_conveyor, inside_hall, inside_station,
    picked_targets, stand_in_hall, transform_gaussians,
};
use ch13_realistic_views::hall::LINE1;
use ch13_realistic_views::register::register;

fn position(g: &Gaussian3d) -> Vec3 {
    Vec3::from_array(g.position_visibility.position)
}

#[test]
fn the_stand_in_registers_back_onto_the_hall() {
    let hall = stand_in_hall(0.25, 1);
    let frame = capture_frame();
    let mut scan = hall.clone();
    transform_gaussians(&mut scan, &frame.inverse());
    // In the scan's frame, the hall is 3.65 times smaller and turned over.
    assert!((position(&scan[0]) - position(&hall[0])).length() > 1.0);

    let fit = register(&picked_targets(&frame, 0.0, 1)).unwrap();
    transform_gaussians(&mut scan, &fit.similarity);
    for (back, made) in scan.iter().zip(&hall) {
        assert!(position(back).distance(position(made)) < 1e-3);
        let (a, b) = (back.scale_opacity.scale, made.scale_opacity.scale);
        assert!((a[0] - b[0]).abs() < 1e-5 && (a[2] - b[2]).abs() < 1e-5);
    }
}

#[test]
fn a_moved_surfel_turns_with_its_surface() {
    // The first Gaussians are the floor's: flat, their thin axis vertical.
    let mut floor = stand_in_hall(0.5, 1)[..1].to_vec();
    let frame = capture_frame();
    transform_gaussians(&mut floor, &frame.inverse());
    let [w, x, y, z] = floor[0].rotation.rotation;
    let normal = Quat::from_xyzw(x, y, z, w) * Vec3::Z;
    let expected = frame.inverse().rotation.as_quat() * Vec3::Y;
    assert!(
        normal.distance(expected) < 1e-4,
        "{normal} against {expected}"
    );
}

#[test]
fn cleaning_removes_the_floaters_and_nothing_else() {
    let mut cloud = stand_in_hall(0.1, 1);
    let before = cloud.len();
    let to_hall = capture_frame();
    transform_gaussians(&mut cloud, &to_hall.inverse());
    let outside = crop(&mut cloud, &to_hall, |p| inside_hall(p, 0.3));
    cloud.retain(|g| g.scale_opacity.opacity >= 0.25);
    let removed = before - cloud.len();
    // One floater for every hundred Gaussians on surfaces.
    let floaters = before - before * 100 / 101;
    assert!(outside > 0 && outside < removed);
    assert!(removed.abs_diff(floaters) <= 1, "{removed} of {floaters}");
}

#[test]
fn cropping_empties_the_stations_and_the_conveyor() {
    let mut cloud = stand_in_hall(0.1, 1);
    let identity = ch13_realistic_views::register::Similarity::IDENTITY;
    let removed = crop(&mut cloud, &identity, |p| {
        !inside_station(p, 0.15) && !inside_conveyor(p, 0.1)
    });
    assert!(removed > 0);
    assert!(cloud.iter().all(
        |g| !inside_station(position(g), 0.0) && !inside_conveyor(position(g), 0.0)
    ));
}

#[test]
fn sizes_of_a_hall_sized_cloud() {
    // Third-degree spherical harmonics in 32-bit floats: 48 numbers of color,
    // plus position, rotation, scale and opacity.
    assert_eq!(std::mem::size_of::<Gaussian3d>(), 240);
    let count = stand_in_hall(0.06, 1).len();
    assert!((850_000..1_000_000).contains(&count), "{count} Gaussians");
}

#[test]
fn the_random_numbers_are_seeded_and_well_spread() {
    let uniform = |seed| {
        let mut rng = Rng::new(seed);
        (0..1000).map(|_| rng.uniform()).collect::<Vec<_>>()
    };
    assert_eq!(uniform(1), uniform(1));
    assert_ne!(uniform(1), uniform(2));
    assert!(uniform(3).iter().all(|u| (0.0..1.0).contains(u)));

    let mut rng = Rng::new(5);
    let draws: Vec<f64> = (0..20_000).map(|_| rng.normal()).collect();
    let n = draws.len() as f64;
    let mean = draws.iter().sum::<f64>() / n;
    let variance = draws.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / n;
    assert!(mean.abs() < 0.03, "mean {mean}");
    assert!((variance - 1.0).abs() < 0.05, "variance {variance}");
}

#[test]
fn the_stand_in_is_the_same_for_the_same_seed() {
    let positions = |seed| {
        stand_in_hall(0.5, seed)
            .iter()
            .map(position)
            .collect::<Vec<_>>()
    };
    assert_eq!(positions(1), positions(1));
    assert_ne!(positions(1), positions(2));
}

#[test]
fn the_regions_cleaning_and_cropping_ask_about() {
    // The hall's far corner is inside; a step beyond the east wall only with
    // a margin; below the floor, not at all.
    assert!(inside_hall(Vec3::new(22.0, 8.0, 12.0), 0.0));
    let beyond = Vec3::new(22.1, 4.0, 0.0);
    assert!(!inside_hall(beyond, 0.0) && inside_hall(beyond, 0.3));
    assert!(!inside_hall(Vec3::new(0.0, -0.1, 0.0), 0.0));
    // Every station's middle is a station's; between the Mill and the Drill,
    // the belt is the conveyor's, and a meter beside it is neither.
    for station in &LINE1 {
        assert!(inside_station(Vec3::new(station.x, 1.0, 0.0), 0.0));
    }
    let belt = Vec3::new(-3.5, 0.83, 0.0);
    assert!(inside_conveyor(belt, 0.0) && !inside_station(belt, 0.0));
    let aisle = Vec3::new(-3.5, 0.83, 1.0);
    assert!(!inside_conveyor(aisle, 0.0) && !inside_station(aisle, 0.0));
}
