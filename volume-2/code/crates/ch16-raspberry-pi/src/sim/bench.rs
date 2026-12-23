//! The simulated bench: parts passing a light barrier on a belt, a plate
//! heated through the relay, the air the sensor measures. And `SimIo`, the
//! node's I/O on that bench.
//!
//! A copy of Chapter 14's `ch14-esp32/src/sim/bench.rs` (see `sht40.rs` for
//! why), with the plate's constants public: the edge twin's model is built
//! from the same numbers.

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
pub const HEATED_C: f64 = 50.0;
pub const AMBIENT_C: f64 = 22.0;
pub const TIME_CONSTANT_S: f64 = 8.0;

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_barrier_bounces_at_both_edges() {
        let bench = Bench::new(16);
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

    #[test]
    fn the_sensor_measures_the_plate_once_a_second() {
        let mut io = SimIo::new(16);
        io.bench.relay = true;
        io.advance(999_000);
        assert_eq!(io.climate(), None);
        io.advance(1_000_000);
        let climate = io.climate().expect("a measurement").expect("good");
        // The plate, warmed for a second, to within a tick of the sensor's
        // 16-bit reading (2.7 thousandths of a degree).
        let plate_mc = (io.bench.plate_c * 1000.0).round() as i32;
        assert!(plate_mc > 22_500, "{plate_mc}");
        assert!((climate.milli_celsius - plate_mc).abs() <= 3, "{climate:?}");
        assert_eq!(io.climate(), None, "taken once");
        io.set_sensor_connected(false);
        io.advance(2_000_000);
        assert_eq!(io.climate(), Some(Err(SensorFault)));
    }

    #[test]
    fn a_restart_sets_the_node_s_clock_back() {
        let mut io = SimIo::new(16);
        io.advance(3_000_000);
        assert_eq!(io.now_us(), 3_000_000);
        io.restart_clock();
        io.advance(3_500_000);
        assert_eq!(io.now_us(), 500_000);
    }
}
