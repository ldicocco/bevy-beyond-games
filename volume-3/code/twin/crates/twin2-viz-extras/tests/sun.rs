//! The presentation look's clock: times from the view configuration.

use bevy::prelude::*;
use twin2_viz_extras::sun::{
    Site, SolarPosition, UtcTime, direction_to_sun, refracted_elevation,
    solar_position, sun_transform,
};

#[test]
fn times_parse_and_now_is_a_date() {
    let time: UtcTime = "2026-06-21T08:30Z".parse().unwrap();
    assert_eq!(time, UtcTime::new(2026, 6, 21, 8, 30));
    for bad in [
        "2026-06-21 08:30",
        "2026-13-01T00:00Z",
        "noon",
        "2026-06-21T25:00Z",
    ] {
        assert!(bad.parse::<UtcTime>().is_err(), "{bad}");
    }
    let now: UtcTime = "now".parse().unwrap();
    assert!(now.year >= 2026 && (1..=12).contains(&now.month));
}

#[test]
fn the_midsummer_sun_stands_high_over_munich() {
    let noon = solar_position(Site::MUNICH, UtcTime::new(2026, 6, 21, 11, 15));
    // 90 - 48.14 + 23.44 = 65.3 degrees at solar noon, in the south.
    assert!(
        (noon.elevation_deg - 65.3).abs() < 0.3,
        "{}",
        noon.elevation_deg
    );
    assert!(
        (noon.azimuth_deg - 180.0).abs() < 3.0,
        "{}",
        noon.azimuth_deg
    );
}

#[test]
fn julian_days_match_meeus() {
    // The epoch J2000.0, and Meeus's example 7.a: 1957 October 4.81.
    assert_eq!(UtcTime::new(2000, 1, 1, 12, 0).julian_day(), 2_451_545.0);
    let sputnik = UtcTime {
        second: 24.0,
        ..UtcTime::new(1957, 10, 4, 19, 26)
    };
    assert!((sputnik.julian_day() - 2_436_116.31).abs() < 1e-6);
}

fn sun_at(azimuth_deg: f64, elevation_deg: f64) -> SolarPosition {
    SolarPosition {
        azimuth_deg,
        elevation_deg,
        declination_deg: 0.0,
        equation_of_time_min: 0.0,
    }
}

#[test]
fn the_sun_shines_from_its_bearing_on_the_floor() {
    let close = |a: Vec3, b: Vec3| a.distance(b) < 1e-6;
    // North along -z: east is +x, south +z.
    let north = Dir3::NEG_Z;
    assert!(close(
        direction_to_sun(&sun_at(0.0, 0.0), north),
        Vec3::NEG_Z
    ));
    assert!(close(direction_to_sun(&sun_at(90.0, 0.0), north), Vec3::X));
    assert!(close(direction_to_sun(&sun_at(180.0, 0.0), north), Vec3::Z));
    assert!(close(
        direction_to_sun(&sun_at(123.0, 90.0), north),
        Vec3::Y
    ));
    let morning = direction_to_sun(&sun_at(90.0, 30.0), north);
    assert!(close(morning, Vec3::new(0.75_f32.sqrt(), 0.5, 0.0)));
    // North turned to +x: east is then +z.
    assert!(close(
        direction_to_sun(&sun_at(90.0, 0.0), Dir3::X),
        Vec3::Z
    ));
    // The light looks away from the sun.
    let light = sun_transform(&sun_at(200.0, 40.0), north);
    let to_sun = direction_to_sun(&sun_at(200.0, 40.0), north);
    assert!(close(*light.forward(), -to_sun));
}

#[test]
fn refraction_lifts_the_sun_most_at_the_horizon() {
    assert_eq!(refracted_elevation(88.0), 88.0);
    // 1735 arcseconds at the horizon, a few at 30 degrees.
    assert!((refracted_elevation(0.0) - 1735.0 / 3600.0).abs() < 1e-12);
    let lift = |h: f64| refracted_elevation(h) - h;
    assert!(lift(0.0) > lift(5.0) && lift(5.0) > lift(30.0) && lift(30.0) > 0.0);
    assert!(lift(30.0) < 0.03);
}
