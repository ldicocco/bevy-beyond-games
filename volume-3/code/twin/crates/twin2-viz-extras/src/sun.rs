//! Where the sun is (Chapter 13's module, with a clock for "now"): azimuth
//! and elevation for a site and a moment, and the direction a
//! `DirectionalLight` must shine from.
//!
//! The formulas are NOAA's solar calculator (after Jean Meeus, *Astronomical
//! Algorithms*), accurate to a few hundredths of a degree between 1900 and
//! 2100. That is far more than a picture needs; the point of computing it is
//! that the light in the view matches a real site, date and time, not that it
//! is a reference for solar engineering.

use std::str::FromStr;

use bevy::prelude::*;

/// A place on Earth, in degrees: north and east are positive.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Site {
    pub latitude_deg: f64,
    pub longitude_deg: f64,
}

impl Site {
    /// The site of Chapter 11's maps: the center of Munich.
    pub const MUNICH: Site = Site {
        latitude_deg: 48.14,
        longitude_deg: 11.58,
    };
}

/// A moment in Coordinated Universal Time (UTC). Local clock times differ by
/// the time zone and daylight saving time, which this module leaves to the
/// caller: in Munich, add 1 hour in winter (CET) and 2 in summer (CEST).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UtcTime {
    pub year: i32,
    pub month: u32,
    pub day: u32,
    pub hour: u32,
    pub minute: u32,
    pub second: f64,
}

impl UtcTime {
    pub fn new(year: i32, month: u32, day: u32, hour: u32, minute: u32) -> Self {
        Self {
            year,
            month,
            day,
            hour,
            minute,
            second: 0.0,
        }
    }

    /// Fraction of the day since midnight, UTC.
    fn day_fraction(&self) -> f64 {
        (f64::from(self.hour) + f64::from(self.minute) / 60.0 + self.second / 3600.0)
            / 24.0
    }

    /// The Julian day: days since noon of 1 January 4713 BC, the continuous
    /// day count astronomers use (Meeus, chapter 7).
    pub fn julian_day(&self) -> f64 {
        let (mut y, mut m) = (f64::from(self.year), f64::from(self.month));
        if m <= 2.0 {
            y -= 1.0;
            m += 12.0;
        }
        let a = (y / 100.0).floor();
        let b = 2.0 - a + (a / 4.0).floor();
        (365.25 * (y + 4716.0)).floor()
            + (30.6001 * (m + 1.0)).floor()
            + f64::from(self.day)
            + b
            - 1524.5
            + self.day_fraction()
    }
}

// ANCHOR: solar_position
/// The sun as seen from a site: compass bearing and height above the horizon.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SolarPosition {
    /// Degrees clockwise from north: 90 is east, 180 south, 270 west.
    pub azimuth_deg: f64,
    /// Degrees above the horizon, without atmospheric refraction.
    pub elevation_deg: f64,
    /// The sun's declination: how far north of the equator it stands today.
    pub declination_deg: f64,
    /// The equation of time, in minutes: how far the sun runs ahead of a
    /// clock that assumes it crosses the meridian at 12:00 every day.
    pub equation_of_time_min: f64,
}

/// NOAA's solar position algorithm for one site and one moment.
pub fn solar_position(site: Site, time: UtcTime) -> SolarPosition {
    // Julian centuries since the epoch J2000.0 (1 January 2000, 12:00 TT).
    let t = (time.julian_day() - 2451545.0) / 36525.0;

    // The sun's mean longitude and mean anomaly, and the orbit's eccentricity.
    let l0 = (280.46646 + t * (36000.76983 + t * 0.0003032)).rem_euclid(360.0);
    let m = 357.52911 + t * (35999.05029 - 0.0001537 * t);
    let e = 0.016708634 - t * (0.000042037 + 0.0000001267 * t);

    // Equation of center: from the mean to the true position on the ellipse.
    let c = sin_d(m) * (1.914602 - t * (0.004817 + 0.000014 * t))
        + sin_d(2.0 * m) * (0.019993 - 0.000101 * t)
        + sin_d(3.0 * m) * 0.000289;
    let omega = 125.04 - 1934.136 * t;
    let apparent_longitude = l0 + c - 0.00569 - 0.00478 * sin_d(omega);

    // The tilt of Earth's axis, and the sun's declination.
    let mean_obliquity = 23.0
        + (26.0 + (21.448 - t * (46.815 + t * (0.00059 - t * 0.001813))) / 60.0) / 60.0;
    let obliquity = mean_obliquity + 0.00256 * cos_d(omega);
    let declination = asin_d(sin_d(obliquity) * sin_d(apparent_longitude));

    // Equation of time, in minutes.
    let y = tan_d(obliquity / 2.0).powi(2);
    let equation_of_time = 4.0
        * (y * sin_d(2.0 * l0) - 2.0 * e * sin_d(m)
            + 4.0 * e * y * sin_d(m) * cos_d(2.0 * l0)
            - 0.5 * y * y * sin_d(4.0 * l0)
            - 1.25 * e * e * sin_d(2.0 * m))
        .to_degrees();

    // True solar time at the site, and the hour angle: 0 at local solar noon,
    // 15 degrees per hour, negative in the morning.
    let minutes_utc = time.day_fraction() * 1440.0;
    let solar_minutes =
        (minutes_utc + equation_of_time + 4.0 * site.longitude_deg).rem_euclid(1440.0);
    let hour_angle = solar_minutes / 4.0 - 180.0;

    // From the equatorial frame to the horizon: zenith angle and azimuth.
    let lat = site.latitude_deg;
    let cos_zenith = (sin_d(lat) * sin_d(declination)
        + cos_d(lat) * cos_d(declination) * cos_d(hour_angle))
    .clamp(-1.0, 1.0);
    let zenith = cos_zenith.acos().to_degrees();
    let cos_azimuth = ((sin_d(lat) * cos_zenith - sin_d(declination))
        / (cos_d(lat) * sin_d(zenith)))
    .clamp(-1.0, 1.0);
    let from_south = cos_azimuth.acos().to_degrees();
    let azimuth = if hour_angle > 0.0 {
        (from_south + 180.0).rem_euclid(360.0)
    } else {
        (540.0 - from_south).rem_euclid(360.0)
    };

    SolarPosition {
        azimuth_deg: azimuth,
        elevation_deg: 90.0 - zenith,
        declination_deg: declination,
        equation_of_time_min: equation_of_time,
    }
}
// ANCHOR_END: solar_position

/// The apparent elevation: the atmosphere bends sunlight down, so the sun
/// looks higher than it is, by about half a degree at the horizon and almost
/// nothing above 30 degrees (NOAA's approximation, in degrees).
pub fn refracted_elevation(elevation_deg: f64) -> f64 {
    let h = elevation_deg;
    let correction_arcsec = if h > 85.0 {
        0.0
    } else if h > 5.0 {
        58.1 / tan_d(h) - 0.07 / tan_d(h).powi(3) + 0.000086 / tan_d(h).powi(5)
    } else if h > -0.575 {
        1735.0 + h * (-518.2 + h * (103.4 + h * (-12.79 + h * 0.711)))
    } else {
        -20.772 / tan_d(h)
    };
    h + correction_arcsec / 3600.0
}

// ANCHOR: sun_direction
/// The unit vector from the scene toward the sun, in a world where `north`
/// is the direction of geographic north on the floor and Y is up. East is
/// `north` turned 90 degrees clockwise seen from above.
pub fn direction_to_sun(position: &SolarPosition, north: Dir3) -> Vec3 {
    let north = Vec3::from(north);
    let east = north.cross(Vec3::Y);
    let (azimuth, elevation) = (
        (position.azimuth_deg as f32).to_radians(),
        (position.elevation_deg as f32).to_radians(),
    );
    let horizontal = north * azimuth.cos() + east * azimuth.sin();
    (horizontal * elevation.cos() + Vec3::Y * elevation.sin()).normalize()
}

/// The transform of a `DirectionalLight` standing for the sun. A directional
/// light shines along its local -Z, so it looks away from the sun.
pub fn sun_transform(position: &SolarPosition, north: Dir3) -> Transform {
    let to_sun = direction_to_sun(position, north);
    Transform::IDENTITY.looking_to(-to_sun, Vec3::Y)
}
// ANCHOR_END: sun_direction

fn sin_d(degrees: f64) -> f64 {
    degrees.to_radians().sin()
}

fn cos_d(degrees: f64) -> f64 {
    degrees.to_radians().cos()
}

fn tan_d(degrees: f64) -> f64 {
    degrees.to_radians().tan()
}

fn asin_d(x: f64) -> f64 {
    x.asin().to_degrees()
}

// ANCHOR: parse_time
/// `2026-06-21T08:30Z`, or `now`: the system clock's time, in UTC.
impl FromStr for UtcTime {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, String> {
        if text.trim() == "now" {
            return Ok(Self::now());
        }
        let invalid = || format!("{text}: a time like 2026-06-21T08:30Z, or now");
        let (date, clock) = text.trim().split_once('T').ok_or_else(invalid)?;
        let clock = clock.strip_suffix('Z').ok_or_else(invalid)?;
        let date: Vec<&str> = date.split('-').collect();
        let clock: Vec<&str> = clock.split(':').collect();
        let [year, month, day] = date[..] else {
            return Err(invalid());
        };
        let [hour, minute] = clock[..] else {
            return Err(invalid());
        };
        let number = |s: &str| s.parse::<u32>().map_err(|_| invalid());
        let time = UtcTime::new(
            year.parse().map_err(|_| invalid())?,
            number(month)?,
            number(day)?,
            number(hour)?,
            number(minute)?,
        );
        let valid = (1..=12).contains(&time.month)
            && (1..=31).contains(&time.day)
            && time.hour < 24
            && time.minute < 60;
        valid.then_some(time).ok_or_else(invalid)
    }
}

impl UtcTime {
    /// The system clock's time, in UTC.
    pub fn now() -> Self {
        let seconds = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs()) as i64;
        Self::from_unix_seconds(seconds)
    }

    /// Seconds since 1970 in UTC: days since 1970 turned into a date with
    /// Howard Hinnant's `civil_from_days`.
    fn from_unix_seconds(seconds: i64) -> Self {
        let (days, rest) = (seconds.div_euclid(86_400), seconds.rem_euclid(86_400));
        let z = days + 719_468;
        let era = z.div_euclid(146_097);
        let doe = z - era * 146_097;
        let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
        let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
        let year = (yoe + era * 400 + i64::from(month <= 2)) as i32;
        Self {
            year,
            month,
            day,
            hour: (rest / 3600) as u32,
            minute: (rest / 60 % 60) as u32,
            second: (rest % 60) as f64,
        }
    }
}
// ANCHOR_END: parse_time

#[cfg(test)]
mod tests {
    use super::*;

    fn at(seconds: i64) -> (i32, u32, u32, u32, u32, f64) {
        let t = UtcTime::from_unix_seconds(seconds);
        (t.year, t.month, t.day, t.hour, t.minute, t.second)
    }

    #[test]
    fn unix_seconds_become_dates() {
        assert_eq!(at(0), (1970, 1, 1, 0, 0, 0.0));
        assert_eq!(at(-1), (1969, 12, 31, 23, 59, 59.0));
        assert_eq!(at(951_825_600), (2000, 2, 29, 12, 0, 0.0));
        assert_eq!(at(1_782_030_600), (2026, 6, 21, 8, 30, 0.0));
        // 2100 is no leap year: 28 February is followed by 1 March.
        assert_eq!(at(4_107_542_459), (2100, 3, 1, 0, 0, 59.0));
    }

    /// The date and the Julian day agree: the Unix epoch is Julian day
    /// 2440587.5, and both count the same days after it.
    #[test]
    fn dates_and_julian_days_count_the_same_days() {
        for seconds in (-3_000_000_000_i64..5_000_000_000).step_by(86_400 * 997 + 3_607)
        {
            let julian = UtcTime::from_unix_seconds(seconds).julian_day();
            let expected = 2_440_587.5 + seconds as f64 / 86_400.0;
            assert!((julian - expected).abs() < 1e-6, "{seconds}: {julian}");
        }
    }
}
