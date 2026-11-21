// harness: headless timeout=120
//! Particle benchmarks: memory layout, structural changes, iteration
//! strategies, summary ticks and run-time diagnostics.
//!
//! Demonstrates: archetype tables as struct-of-arrays, table vs sparse-set
//! storage and archetype churn, `spawn_batch`, `par_iter_mut` and
//! `BatchingStrategy`, `ComputeTaskPool::scope`, `contiguous_iter_mut` and
//! `contiguous_par_iter_mut`, `#[component(summary_tick)]`, custom
//! diagnostics with `DiagnosticsStore`.
//!
//! Timings depend on your machine and on the build profile. Compare
//! `cargo run --example ch12_particles_benchmark` with
//! `cargo run --release --example ch12_particles_benchmark`.

mod change_ticks;
mod diagnostics;
mod iteration;
mod layout;
mod structure;

use std::time::{Duration, Instant};

use bevy::{
    app::{TaskPoolOptions, TaskPoolThreadAssignmentPolicy},
    prelude::*,
    tasks::ComputeTaskPool,
};

/// Number of particles in every benchmark.
pub const PARTICLES: usize = 1_000_000;
/// Each timing is the median of this many runs.
const SAMPLES: usize = 21;

// ANCHOR: particle
#[derive(Component, Clone, Copy)]
pub struct Position(pub Vec3);

#[derive(Component, Clone, Copy)]
pub struct Velocity(pub Vec3);

pub const DT: f32 = 1.0 / 60.0;

/// A deterministic initial state for particle `i` (no RNG needed).
pub fn particle(i: usize) -> (Position, Velocity) {
    let f = i as f32;
    (
        Position(Vec3::new(f % 100.0, 1.0 + (f * 0.01) % 50.0, f * 1e-4)),
        Velocity(Vec3::new(
            (f * 0.37).sin(),
            (f * 0.11).cos(),
            (f * 0.73).sin(),
        )),
    )
}

/// The physics every variant runs: gravity, linear drag, and a bounce on
/// the floor. Cheap arithmetic, so memory access dominates the cost.
#[inline(always)]
pub fn step(pos: &mut Vec3, vel: &mut Vec3) {
    *vel += Vec3::new(0.0, -9.81, 0.0) * DT;
    *vel *= 0.999;
    *pos += *vel * DT;
    if pos.y < 0.0 {
        pos.y = -pos.y;
        vel.y = -vel.y;
    }
}
// ANCHOR_END: particle

// ANCHOR: harness
/// Measures one call of `f`. Whatever `f` returns is dropped *after* the
/// clock stops, so freeing memory is not part of the measurement.
pub fn time<T>(f: impl FnOnce() -> T) -> Duration {
    let start = Instant::now();
    let output = f();
    let elapsed = start.elapsed();
    drop(output);
    elapsed
}

/// Takes one warm-up sample (caches, lazily initialized query state, page
/// faults), then returns the median of `SAMPLES` samples in milliseconds.
/// The median ignores the occasional outlier caused by the OS.
pub fn median_ms(mut sample: impl FnMut() -> Duration) -> f64 {
    sample();
    let mut ms: Vec<f64> = (0..SAMPLES)
        .map(|_| sample().as_secs_f64() * 1000.0)
        .collect();
    ms.sort_by(f64::total_cmp);
    ms[SAMPLES / 2]
}

/// Convenience: register `system` in `world` and time one run of it.
pub fn median_system_ms<M>(
    world: &mut World,
    system: impl IntoSystem<(), (), M> + 'static,
) -> f64 {
    let id = world.register_system(system);
    median_ms(|| time(|| world.run_system(id).expect("benchmark system runs")))
}

pub fn row(label: &str, ms: f64) {
    println!("  {label:<46} {ms:>8.3} ms");
}
// ANCHOR_END: harness

// ANCHOR: task_pools
/// A headless number cruncher does almost no I/O and no async work, so give
/// the compute pool (used by the scheduler and `par_iter`) all but two
/// threads. By default it only gets what is left after the I/O and async
/// compute pools took up to a quarter of the cores each.
fn init_task_pools() {
    let one_thread = || TaskPoolThreadAssignmentPolicy {
        min_threads: 1,
        max_threads: 1,
        percent: 0.0,
        on_thread_spawn: None,
        on_thread_destroy: None,
    };
    TaskPoolOptions {
        io: one_thread(),
        async_compute: one_thread(),
        ..default()
    }
    .create_default_pools();
}
// ANCHOR_END: task_pools

fn main() {
    init_task_pools();
    let profile = if cfg!(debug_assertions) {
        "dev profile"
    } else {
        "release profile"
    };
    println!(
        "{PARTICLES} particles, {profile}, compute pool: {} threads, \
         median of {SAMPLES} runs",
        ComputeTaskPool::get().thread_num()
    );
    layout::run();
    structure::run();
    iteration::run();
    change_ticks::run();
    diagnostics::run();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn particle_bounces_off_the_floor() {
        let mut position = Vec3::new(0.0, 0.01, 0.0);
        let mut velocity = Vec3::new(0.0, -6.0, 0.0);
        step(&mut position, &mut velocity);
        assert!(position.y > 0.0, "{position}");
        assert!(velocity.y > 0.0, "{velocity}");
    }

    #[test]
    fn median_skips_the_warm_up_and_ignores_an_outlier() {
        // Call 1 is the warm-up (1 s), call 2 an outlier (500 ms), then 1..=20 ms.
        let mut calls = 0;
        let ms = median_ms(|| {
            calls += 1;
            Duration::from_millis(match calls {
                1 => 1000,
                2 => 500,
                n => n - 2,
            })
        });
        assert_eq!(calls, SAMPLES as u64 + 1);
        assert!((ms - 11.0).abs() < 1e-9, "{ms}");
    }
}
