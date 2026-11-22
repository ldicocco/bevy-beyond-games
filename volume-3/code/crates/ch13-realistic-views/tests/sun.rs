//! The solar position against published values.

use bevy::prelude::*;
use ch13_realistic_views::sun::{
    Site, UtcTime, direction_to_sun, refracted_elevation, solar_position, sun_transform,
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

#[test]
fn refraction_lifts_the_sun_most_at_the_horizon() {
    assert_eq!(refracted_elevation(90.0), 90.0);
    // At the horizon, 1735 arcseconds: about half a degree.
    assert!((refracted_elevation(0.0) - 1735.0 / 3600.0).abs() < 1e-12);
    let at_45 = refracted_elevation(45.0) - 45.0;
    assert!(at_45 > 0.0 && at_45 < 0.02, "{at_45}");
    // NOAA's formula is in pieces; where they meet, they agree to a few
    // arcseconds, so a mistyped coefficient would show as a jump.
    for boundary in [5.0, -0.575] {
        let lift = |h: f64| (refracted_elevation(h) - h) * 3600.0;
        let jump = lift(boundary + 1e-9) - lift(boundary - 1e-9);
        assert!(jump.abs() < 3.0, "{jump} arcseconds at {boundary}");
    }
}

#[test]
fn declination_and_equation_of_time_through_the_year() {
    let at = |month, day, hour, minute| {
        solar_position(Site::MUNICH, UtcTime::new(2026, month, day, hour, minute))
    };
    // The March equinox of 2026 is at 14:46 UTC: the sun crosses the equator.
    assert!(at(3, 20, 14, 46).declination_deg.abs() < 0.02);
    // At the June solstice it stands at the axial tilt north of it.
    assert!((at(6, 21, 8, 24).declination_deg - 23.44).abs() < 0.01);
    // The sun runs about 16.4 minutes ahead of the clock in early November,
    // and 14.2 minutes behind it in mid-February.
    let november = at(11, 3, 12, 0).equation_of_time_min;
    let february = at(2, 11, 12, 0).equation_of_time_min;
    assert!((november - 16.4).abs() < 0.2, "November {november}");
    assert!((february + 14.2).abs() < 0.2, "February {february}");
}

/// The minute of the day, UTC, at which the sun stands highest.
fn transit(site: Site, month: u32, day: u32) -> UtcTime {
    (0..1440)
        .map(|minute| UtcTime::new(2026, month, day, minute / 60, minute % 60))
        .max_by(|a, b| {
            let height = |t: &UtcTime| solar_position(site, *t).elevation_deg;
            height(a).total_cmp(&height(b))
        })
        .unwrap()
}

#[test]
fn the_noon_sun_is_south_in_munich_and_north_in_sydney() {
    let munich = solar_position(Site::MUNICH, transit(Site::MUNICH, 6, 21));
    assert!(
        (munich.azimuth_deg - 180.0).abs() < 1.0,
        "{}",
        munich.azimuth_deg
    );
    let morning = solar_position(Site::MUNICH, UtcTime::new(2026, 6, 21, 6, 0));
    let afternoon = solar_position(Site::MUNICH, UtcTime::new(2026, 6, 21, 15, 0));
    assert!(morning.azimuth_deg < 180.0 && afternoon.azimuth_deg > 180.0);

    let sydney = Site {
        latitude_deg: -33.87,
        longitude_deg: 151.21,
    };
    let noon = solar_position(sydney, transit(sydney, 12, 21));
    let from_north = noon.azimuth_deg.min(360.0 - noon.azimuth_deg);
    assert!(from_north < 1.0, "azimuth {}", noon.azimuth_deg);
}

#[test]
fn the_sun_light_shines_away_from_the_sun() {
    let sun = solar_position(Site::MUNICH, UtcTime::new(2026, 6, 21, 8, 30));
    let to_sun = direction_to_sun(&sun, Dir3::NEG_Z);
    assert!(to_sun.y > 0.0 && to_sun.is_normalized());
    let light = sun_transform(&sun, Dir3::NEG_Z);
    assert!(Vec3::from(light.forward()).abs_diff_eq(-to_sun, 1e-6));
    // Turn the hall: with north along +x, east is +z.
    let east = ch13_realistic_views::sun::SolarPosition {
        azimuth_deg: 90.0,
        elevation_deg: 0.0,
        ..sun
    };
    assert!(direction_to_sun(&east, Dir3::X).abs_diff_eq(Vec3::Z, 1e-6));
}
