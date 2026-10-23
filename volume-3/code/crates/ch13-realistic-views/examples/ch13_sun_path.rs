// harness: headless
//! Where the sun stands over the hall: sunrise, noon and sunset in Munich on
//! three days of the year, and the sun's direction hour by hour on 21 June,
//! as a bearing and as the vector a `DirectionalLight` is turned to.
//!
//! Pure arithmetic: no app, no GPU.
//!
//! Run with: `cargo run -p ch13-realistic-views --example ch13_sun_path`

use bevy::prelude::*;
use ch13_realistic_views::sun::{Site, UtcTime, direction_to_sun, solar_position};

/// The sun's center at sunrise and sunset: refraction (34 arcminutes) and
/// the sun's radius (16) lift its upper edge over the horizon early.
const HORIZON_DEG: f64 = -0.833;

fn main() {
    let site = Site::MUNICH;
    println!(
        "Munich, {:.2} N {:.2} E. Times are local: CET (UTC+1) in winter, CEST (UTC+2) in summer.\n",
        site.latitude_deg, site.longitude_deg
    );

    // ANCHOR: days
    println!("Day          Sunrise  Noon   Sunset  Noon height  Daylight");
    for (label, month, day, utc_offset) in [
        ("20 March", 3, 20, 1),
        ("21 June", 6, 21, 2),
        ("23 September", 9, 23, 2),
        ("21 December", 12, 21, 1),
    ] {
        // One position per minute of the day, in UTC.
        let minutes: Vec<_> = (0..1440)
            .map(|m| {
                let time = UtcTime::new(2026, month, day, m / 60, m % 60);
                (m, solar_position(site, time))
            })
            .collect();
        let up: Vec<_> = minutes
            .iter()
            .filter(|(_, sun)| sun.elevation_deg > HORIZON_DEG)
            .collect();
        let (rise, set) = (up.first().unwrap().0, up.last().unwrap().0 + 1);
        let (noon, top) = minutes
            .iter()
            .max_by(|a, b| a.1.elevation_deg.total_cmp(&b.1.elevation_deg))
            .unwrap();
        let local = |m: u32| clock(m as i32 + 60 * utc_offset);
        println!(
            "{label:<12} {}    {}  {}   {:5.1} deg   {:2} h {:02} min",
            local(rise),
            local(*noon),
            local(set),
            top.elevation_deg,
            (set - rise) / 60,
            (set - rise) % 60,
        );
    }
    // ANCHOR_END: days

    // ANCHOR: hours
    println!("\n21 June, CEST   azimuth  elevation  direction to the sun (x, y, z)");
    for hour in (6..=21).step_by(3) {
        let time = UtcTime::new(2026, 6, 21, hour - 2, 0);
        let sun = solar_position(site, time);
        let to_sun = direction_to_sun(&sun, Dir3::NEG_Z);
        println!(
            "  {hour:02}:00         {:6.1}    {:6.1}    ({:5.2}, {:5.2}, {:5.2})",
            sun.azimuth_deg, sun.elevation_deg, to_sun.x, to_sun.y, to_sun.z
        );
    }
    // ANCHOR_END: hours
}

/// Minutes since midnight as a clock time.
fn clock(minutes: i32) -> String {
    let m = minutes.rem_euclid(1440);
    format!("{:02}:{:02}", m / 60, m % 60)
}
