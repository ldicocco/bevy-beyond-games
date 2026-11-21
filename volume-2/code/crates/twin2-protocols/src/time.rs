//! Wall-clock times as the protocols carry them.

use std::time::{Duration, SystemTime};

/// Seconds since the Unix epoch, as a device time for `DeviceUpdate`.
pub fn unix_seconds(time: SystemTime) -> f64 {
    match time.duration_since(SystemTime::UNIX_EPOCH) {
        Ok(after) => after.as_secs_f64(),
        Err(before) => -before.duration().as_secs_f64(),
    }
}

/// The inverse of [`unix_seconds`].
pub fn system_time(unix_s: f64) -> SystemTime {
    if unix_s >= 0.0 {
        SystemTime::UNIX_EPOCH + Duration::from_secs_f64(unix_s)
    } else {
        SystemTime::UNIX_EPOCH - Duration::from_secs_f64(-unix_s)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_before_the_epoch_are_negative() {
        let before = SystemTime::UNIX_EPOCH - Duration::from_millis(1_500);
        assert_eq!(unix_seconds(before), -1.5);
        assert_eq!(system_time(-1.5), before);
        assert_eq!(
            system_time(unix_seconds(SystemTime::UNIX_EPOCH)),
            SystemTime::UNIX_EPOCH
        );
    }
}
