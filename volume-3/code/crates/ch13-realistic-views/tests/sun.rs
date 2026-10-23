//! The solar position against published values.

use bevy::prelude::*;
use ch13_realistic_views::sun::{
    Site, UtcTime, direction_to_sun, refracted_elevation, solar_position,
};

#[test]
fn julian_days_match_meeus() {
    // Meeus, Astronomical Algorithms, example 7.a: 4.81 October 1957.
    let sputnik = UtcTime {
        second: 24.0,
        ..UtcTime::new(1957, 10, 4, 19, 26)
    };
    assert!((sputnik.julian_day() - 2436116.31).abs() < 1e-6);
    // The epoch J2000.0.
    assert_eq!(UtcTime::new(2000, 1, 1, 12, 0).julian_day(), 2451545.0);
}

// ANCHOR: spa_reference
/// NREL's Solar Position Algorithm (Reda and Andreas, 2004) gives a worked
/// example: Golden, Colorado, 17 October 2003, 12:30:30 local time (UTC-7).
/// Its topocentric zenith angle, with refraction, is 50.11162 degrees and its
/// azimuth 194.34024 degrees. NOAA's simpler formulas must agree within a
/// few hundredths of a degree.
#[test]
fn agrees_with_nrel_spa_example() {
    let golden = Site {
        latitude_deg: 39.742476,
        longitude_deg: -105.1786,
    };
    let time = UtcTime {
        second: 30.0,
        ..UtcTime::new(2003, 10, 17, 19, 30)
    };
    let sun = solar_position(golden, time);
    let apparent = refracted_elevation(sun.elevation_deg);
    assert!(
        (apparent - (90.0 - 50.11162)).abs() < 0.03,
        "elevation {apparent}"
    );
    assert!(
        (sun.azimuth_deg - 194.34024).abs() < 0.03,
        "azimuth {}",
        sun.azimuth_deg
    );
}
// ANCHOR_END: spa_reference

/// The highest the sun gets in a day: 90 - latitude + declination.
fn highest(site: Site, year: i32, month: u32, day: u32) -> f64 {
    (0..1440)
        .map(|minute| {
            let time = UtcTime::new(year, month, day, minute / 60, minute % 60);
            solar_position(site, time).elevation_deg
        })
        .fold(f64::MIN, f64::max)
}

#[test]
fn noon_heights_in_munich() {
    // At the solstices the declination is plus and minus the axial tilt,
    // 23.44 degrees: the noon sun stands at 90 - 48.14 +- 23.44.
    let june = highest(Site::MUNICH, 2026, 6, 21);
    let december = highest(Site::MUNICH, 2026, 12, 21);
    assert!((june - 65.30).abs() < 0.05, "June {june}");
    assert!((december - 18.42).abs() < 0.05, "December {december}");
}

#[test]
fn directions_in_the_hall() {
    let at = |azimuth_deg, elevation_deg| {
        let position = solar_position(Site::MUNICH, UtcTime::new(2026, 6, 21, 10, 0));
        let position = ch13_realistic_views::sun::SolarPosition {
            azimuth_deg,
            elevation_deg,
            ..position
        };
        direction_to_sun(&position, Dir3::NEG_Z)
    };
    // With north at -z, east is +x and south is +z.
    assert!(at(90.0, 0.0).abs_diff_eq(Vec3::X, 1e-6));
    assert!(at(180.0, 0.0).abs_diff_eq(Vec3::Z, 1e-6));
    assert!(at(0.0, 0.0).abs_diff_eq(Vec3::NEG_Z, 1e-6));
    assert!(at(123.0, 90.0).abs_diff_eq(Vec3::Y, 1e-6));
}
