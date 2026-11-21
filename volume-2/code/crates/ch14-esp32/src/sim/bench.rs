//! The simulated bench: parts passing a light barrier on a belt, a plate
//! heated through the relay, the air the sensor measures. And `SimIo`, the
//! node's I/O on that bench.

use ch14_node_logic::{Climate, NodeIo, SensorFault};
use rand::rngs::StdRng;
use rand::{RngExt, SeedableRng};
use sht4x::{Precision, Sht4x};

use super::sht40::{Air, NoWait, SimSht40};

/// How long a part covers the barrier, and how long its edges bounce.
const PART_S: f64 = 0.4;
const BOUNCE_S: f64 = 0.006;
/// Parts arrive at random, on average this often.
const MEAN_GAP_S: f64 = 2.5;
/// The plate settles toward these temperatures, with this time constant.
const HEATED_C: f64 = 50.0;
const AMBIENT_C: f64 = 22.0;
const TIME_CONSTANT_S: f64 = 8.0;

// ANCHOR: bench
/// The bench's physics, in seconds since the simulation started.
pub struct Bench {
    rng: StdRng,
    /// The current part covers the barrier from `.0` to `.1`.
    part: (f64, f64),
    pub plate_c: f64,
    /// The relay's contact, as the node drives it.
    pub relay: bool,
    /// Above `HEATED_C`: a thermostat that failed (to test the interlock).
    pub runaway: bool,
}

impl Bench {
    pub fn new(seed: u64) -> Self {
        let mut bench = Self {
            rng: StdRng::seed_from_u64(seed),
            part: (0.0, 0.0),
            plate_c: AMBIENT_C,
            relay: false,
            runaway: false,
        };
        bench.next_part(0.0);
        bench
    }

    fn next_part(&mut self, after_s: f64) {
        let gap = -MEAN_GAP_S * (1.0 - self.rng.random::<f64>()).ln();
        let start = after_s + 0.5 + gap;
        self.part = (start, start + PART_S);
    }

    /// Advances the plate by `dt_s` and the belt to `t_s`.
    pub fn step(&mut self, t_s: f64, dt_s: f64) {
        let target = match (self.relay, self.runaway) {
            (false, _) => AMBIENT_C,
            (true, false) => HEATED_C,
            (true, true) => 90.0,
        };
        self.plate_c += (target - self.plate_c) * (dt_s / TIME_CONSTANT_S).min(1.0);
        if t_s > self.part.1 + BOUNCE_S {
            self.next_part(t_s);
        }
    }

    /// The barrier's raw output at `t_s`: interrupted while a part covers it,
    /// and bouncing for a few milliseconds at each edge.
    pub fn barrier(&self, t_s: f64) -> bool {
        let (start, end) = self.part;
        let covered = t_s >= start && t_s < end;
        let since_edge = if t_s >= end { t_s - end } else { t_s - start };
        let bouncing = (0.0..BOUNCE_S).contains(&since_edge);
        if bouncing && ((since_edge * 1000.0) as u32) % 2 == 1 {
            !covered
        } else {
            covered
        }
    }

    /// Relative humidity falls as the air warms (a rough model).
    pub fn humidity_percent(&self) -> f64 {
        45.0 * (-(self.plate_c - AMBIENT_C) / 25.0).exp()
    }
}
// ANCHOR_END: bench

// ANCHOR: sim_io
/// The node's I/O on the simulated bench: the same trait the board
/// implements with pins, read through the same sensor driver.
pub struct SimIo {
    /// The world's time, and the world's time when the node booted: the
    /// node's clock is their difference.
    world_us: u64,
    boot_us: u64,
    pub bench: Bench,
    air: Air,
    sensor: Sht4x<SimSht40, NoWait>,
    next_measurement_us: u64,
    measured: Option<Result<Climate, SensorFault>>,
}

impl SimIo {
    pub fn new(seed: u64) -> Self {
        let air = Air::default();
        air.connected.set(true);
        Self {
            world_us: 0,
            boot_us: 0,
            bench: Bench::new(seed),
            sensor: Sht4x::new(SimSht40::new(air.clone())),
            air,
            next_measurement_us: 1_000_000,
            measured: None,
        }
    }

    /// Moves the bench to `world_us` (microseconds since the simulation
    /// started), and measures once a second, as the board's sensor task does.
    pub fn advance(&mut self, world_us: u64) {
        let dt_s = world_us.saturating_sub(self.world_us) as f64 / 1e6;
        self.world_us = world_us;
        self.bench.step(world_us as f64 / 1e6, dt_s);
        if world_us >= self.next_measurement_us {
            self.next_measurement_us = world_us + 1_000_000;
            self.air.celsius.set(self.bench.plate_c);
            self.air.percent.set(self.bench.humidity_percent());
            let measured = self.sensor.measure(Precision::High, &mut NoWait);
            self.measured = Some(
                measured
                    .map(|m| Climate {
                        milli_celsius: m.temperature_milli_celsius(),
                        milli_percent: m.humidity_milli_percent(),
                    })
                    .map_err(|_| SensorFault),
            );
        }
    }

    /// Connects or disconnects the simulated sensor's wires.
    pub fn set_sensor_connected(&mut self, connected: bool) {
        self.air.connected.set(connected);
    }

    /// The node restarted: its clock starts again at zero.
    pub fn restart_clock(&mut self) {
        self.boot_us = self.world_us;
    }
}

impl NodeIo for SimIo {
    fn now_us(&self) -> u64 {
        self.world_us - self.boot_us
    }

    fn barrier(&mut self) -> bool {
        self.bench.barrier(self.world_us as f64 / 1e6)
    }

    fn climate(&mut self) -> Option<Result<Climate, SensorFault>> {
        self.measured.take()
    }

    fn set_relay(&mut self, on: bool) {
        self.bench.relay = on;
    }
}
// ANCHOR_END: sim_io

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_barrier_bounces_at_both_edges() {
        let bench = Bench::new(14);
        let (start, end) = bench.part;
        assert!(!bench.barrier(start - 0.001));
        // In the first millisecond after an edge the level is the new one,
        // in the second the old one, and so on for six milliseconds.
        assert!(bench.barrier(start + 0.0005));
        assert!(!bench.barrier(start + 0.0015));
        assert!(bench.barrier(start + 0.0065));
        assert!(!bench.barrier(end + 0.0005));
        assert!(bench.barrier(end + 0.0015));
        assert!(!bench.barrier(end + 0.0065));
    }

    /// Every part the belt brings in 60 s, stepped by the millisecond.
    fn parts(seed: u64) -> Vec<(f64, f64)> {
        let mut bench = Bench::new(seed);
        let mut parts = vec![bench.part];
        for step in 1..=60_000 {
            bench.step(f64::from(step) * 0.001, 0.001);
            if parts.last() != Some(&bench.part) {
                parts.push(bench.part);
            }
        }
        parts
    }

    #[test]
    fn parts_come_one_after_another() {
        let seen = parts(14);
        assert!(seen.len() > 10, "{} parts in 60 s", seen.len());
        for pair in seen.windows(2) {
            let ((_, end), (next, next_end)) = (pair[0], pair[1]);
            assert!(next >= end + 0.5, "{pair:?}");
            assert!((next_end - next - PART_S).abs() < 1e-9);
        }
        // The same seed, the same parts.
        assert_eq!(seen, parts(14));
    }

    #[test]
    fn the_plate_follows_the_relay() {
        let mut bench = Bench::new(1);
        bench.relay = true;
        for step in 1..=60_000 {
            bench.step(f64::from(step) * 0.001, 0.001);
        }
        assert!((bench.plate_c - HEATED_C).abs() < 0.05, "{}", bench.plate_c);
        bench.runaway = true;
        for step in 60_001..=120_000 {
            bench.step(f64::from(step) * 0.001, 0.001);
        }
        assert!(bench.plate_c > 85.0, "{}", bench.plate_c);
        assert!(bench.humidity_percent() < 5.0);
    }

    #[test]
    fn the_sensor_measures_once_a_second() {
        let mut io = SimIo::new(14);
        io.advance(999_000);
        assert_eq!(io.climate(), None);
        io.advance(1_000_000);
        let climate = io.climate().expect("a measurement").expect("good");
        assert!((climate.milli_celsius - 22_000).abs() <= 2);
        assert!((climate.milli_percent - 45_000).abs() <= 2);
        assert_eq!(io.climate(), None, "taken once");
        io.set_sensor_connected(false);
        io.advance(2_000_000);
        assert_eq!(io.climate(), Some(Err(SensorFault)));
    }

    #[test]
    fn a_restart_sets_the_node_s_clock_back() {
        let mut io = SimIo::new(14);
        io.advance(3_000_000);
        assert_eq!(io.now_us(), 3_000_000);
        io.restart_clock();
        io.advance(3_500_000);
        assert_eq!(io.now_us(), 500_000);
    }
}
