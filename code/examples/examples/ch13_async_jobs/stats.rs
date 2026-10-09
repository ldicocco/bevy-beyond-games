//! Plain Rust "domain" code for `ch13_async_jobs`: generating cycle-time
//! histories and computing statistics. Nothing here knows about the ECS or about
//! tasks, which makes it easy to test and to run on any thread.

use bevy::prelude::Entity;
use chacha20::ChaCha8Rng;
use rand::{RngExt, SeedableRng};

use crate::{CycleStats, Station};

/// Draws one cycle time: nominal value, triangular jitter, and occasional stalls.
fn draw_cycle_time(station: &Station, rng: &mut ChaCha8Rng) -> f32 {
    let jitter = station.jitter_s * (rng.random::<f32>() + rng.random::<f32>() - 1.0);
    let stall = if rng.random::<f32>() < station.stall_probability {
        station.stall_s
    } else {
        0.0
    };
    station.nominal_s + jitter + stall
}

pub fn generate_history(station: &Station, len: usize) -> Vec<f32> {
    let mut rng = ChaCha8Rng::seed_from_u64(station.seed);
    (0..len)
        .map(|_| draw_cycle_time(station, &mut rng))
        .collect()
}

pub fn compute_stats(mut samples: Vec<f32>) -> CycleStats {
    let n = samples.len();
    let mean = samples.iter().map(|&x| f64::from(x)).sum::<f64>() / n as f64;
    let variance = samples
        .iter()
        .map(|&x| (f64::from(x) - mean).powi(2))
        .sum::<f64>()
        / (n - 1) as f64;
    // Sorting millions of values is what makes this job "heavy".
    samples.sort_unstable_by(f32::total_cmp);
    let percentile = |p: f64| samples[((n - 1) as f64 * p).round() as usize];
    CycleStats {
        samples: n,
        mean,
        std_dev: variance.sqrt(),
        p50: percentile(0.50),
        p95: percentile(0.95),
        p99: percentile(0.99),
    }
}

/// In a line without buffers every part waits for the slowest station of its
/// cycle, so the line's cycle time is the mean of the per-cycle maximum.
pub fn monte_carlo_line_cycle(stations: &[(Entity, Station, f64)]) -> (f64, f64) {
    let mut rngs: Vec<ChaCha8Rng> = stations
        .iter()
        .map(|(_, station, _)| ChaCha8Rng::seed_from_u64(station.seed + 1000))
        .collect();
    let cycles = 500_000;
    let mut sum = 0.0;
    for _ in 0..cycles {
        let slowest = stations
            .iter()
            .zip(rngs.iter_mut())
            .map(|((_, station, _), rng)| draw_cycle_time(station, rng))
            .fold(0.0_f32, f32::max);
        sum += f64::from(slowest);
    }
    let line_cycle_s = sum / f64::from(cycles);
    (line_cycle_s, 3600.0 / line_cycle_s)
}
