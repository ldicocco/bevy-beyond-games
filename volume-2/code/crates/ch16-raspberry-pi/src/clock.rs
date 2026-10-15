//! A device's clock, mapped onto a local one.
//!
//! A node stamps its readings with its own clock (microseconds since it
//! booted). Whoever receives them learns the offset between that clock and
//! its own from the readings themselves, with the rule of Chapter 6's
//! `DeviceClock`: the smallest difference between arrival and device time
//! seen so far belongs to the reading that travelled fastest, and is the best
//! estimate of the offset. A device time that steps back means a restart,
//! and the offset is learned again.

// ANCHOR: device_clock
/// Maps device time onto local time, both in seconds.
#[derive(Clone, Debug, Default)]
pub struct DeviceClock {
    offset_s: Option<f64>,
    last_device_s: f64,
}

impl DeviceClock {
    /// The local time at which a reading stamped `device_s` was true, given
    /// that it arrived at `arrived_s`.
    pub fn map(&mut self, device_s: f64, arrived_s: f64) -> f64 {
        if device_s < self.last_device_s {
            self.offset_s = None; // the device restarted
        }
        self.last_device_s = device_s;
        let candidate = arrived_s - device_s;
        let offset = self.offset_s.map_or(candidate, |o| o.min(candidate));
        self.offset_s = Some(offset);
        (device_s + offset).min(arrived_s)
    }

    /// Forgets the offset, as after a node's `Hello`.
    pub fn reset(&mut self) {
        *self = DeviceClock::default();
    }

    /// Local time minus device time, once learned.
    pub fn offset_s(&self) -> Option<f64> {
        self.offset_s
    }

    /// The latest device time seen.
    pub fn last_device_s(&self) -> f64 {
        self.last_device_s
    }
}
// ANCHOR_END: device_clock

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_fastest_reading_sets_the_offset() {
        let mut clock = DeviceClock::default();
        // Sent at device time 1.0 and 2.0; the first took 30 ms, the second 10.
        assert_eq!(clock.map(1.0, 101.03), 101.03);
        assert!((clock.map(2.0, 102.01) - 102.01).abs() < 1e-9);
        assert!((clock.offset_s().unwrap() - 100.01).abs() < 1e-9);
        // A late reading is dated when it was true, not when it arrived.
        assert!((clock.map(3.0, 103.5) - 103.01).abs() < 1e-9);
        // A restart: device time steps back, and the offset is learned anew.
        assert!((clock.map(0.5, 104.0) - 104.0).abs() < 1e-9);
        assert!((clock.offset_s().unwrap() - 103.5).abs() < 1e-9);
    }
}
