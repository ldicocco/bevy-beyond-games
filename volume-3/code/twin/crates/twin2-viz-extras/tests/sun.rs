//! The presentation look's clock: times from the view configuration.

use twin2_viz_extras::sun::{Site, UtcTime, solar_position};

#[test]
fn times_parse_and_now_is_a_date() {
    let time = UtcTime::parse("2026-06-21T08:30Z").unwrap();
    assert_eq!(time, UtcTime::new(2026, 6, 21, 8, 30));
    for bad in [
        "2026-06-21 08:30",
        "2026-13-01T00:00Z",
        "noon",
        "2026-06-21T25:00Z",
    ] {
        assert!(UtcTime::parse(bad).is_err(), "{bad}");
    }
    let now = UtcTime::parse("now").unwrap();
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
