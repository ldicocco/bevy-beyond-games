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

#[cfg(test)]
mod tests {
    use super::*;

    fn station(jitter_s: f32, stall_probability: f32, seed: u64) -> Station {
        Station {
            nominal_s: 40.0,
            jitter_s,
            stall_probability,
            stall_s: 30.0,
            history_len: 0,
            seed,
        }
    }

    #[test]
    fn statistics_of_a_known_sample() {
        // 101, 100, ..., 1: the job must not assume sorted input.
        let samples: Vec<f32> = (1..=101_u16).rev().map(f32::from).collect();
        let stats = compute_stats(samples);
        assert_eq!((stats.samples, stats.mean), (101, 51.0));
        // Sample variance of 1..=n is n (n + 1) / 12.
        assert_eq!(stats.std_dev, (101.0_f64 * 102.0 / 12.0).sqrt());
        assert_eq!((stats.p50, stats.p95, stats.p99), (51.0, 96.0, 100.0));
    }

    #[test]
    fn history_is_reproducible_and_stalls_are_rare() {
        let station = station(4.0, 0.01, 1);
        let history = generate_history(&station, 10_000);
        assert_eq!(history, generate_history(&station, 10_000));
        // Jitter alone stays within 40 +/- 4 s; a stall adds 30 s.
        let stalls = history.iter().filter(|&&t| t > 44.0).count();
        assert!(history.iter().all(|t| (36.0..=74.0).contains(t)));
        assert!((50..=150).contains(&stalls), "{stalls} stalls");
    }

    #[test]
    fn line_waits_for_the_slowest_station() {
        let fast = station(0.0, 0.0, 1);
        let slow = Station {
            nominal_s: 45.0,
            ..station(0.0, 0.0, 2)
        };
        let stations = [
            (Entity::PLACEHOLDER, fast, 40.0),
            (Entity::PLACEHOLDER, slow, 45.0),
        ];
        let (line_cycle_s, parts_per_hour) = monte_carlo_line_cycle(&stations);
        assert_eq!(line_cycle_s, 45.0);
        assert_eq!(parts_per_hour, 80.0);
    }
}
