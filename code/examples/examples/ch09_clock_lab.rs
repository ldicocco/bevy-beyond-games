// harness: headless
//! A laboratory for Bevy's three clocks: real, virtual and fixed.
//!
//! The app is stepped by hand, frame by frame. Every frame advances the
//! (mocked) wall clock by exactly 100 ms, while we pause the virtual clock or
//! change its speed between frames. A table shows how many fixed steps run in
//! each frame and what the fixed-timestep accumulator ("overstep") contains.
//!
//! Demonstrates: `Time<Real>`, `Time<Virtual>` (pause, relative speed,
//! max delta), `Time<Fixed>`, the generic `Time` inside `FixedUpdate`,
//! `TimeUpdateStrategy::ManualDuration`.
//!
//! Run with: `cargo run --example ch09_clock_lab`

use std::time::Duration;

use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;

/// Filled in by the fixed-step system, read and reset once per frame.
#[derive(Resource, Default)]
struct FixedProbe {
    steps_this_frame: u32,
    /// What `Res<Time>` reported *inside* `FixedUpdate`.
    generic_delta_in_fixed: Duration,
}

// ANCHOR: probes
fn count_fixed_step(time: Res<Time>, mut probe: ResMut<FixedProbe>) {
    // Inside FixedMain, the generic `Time` is a copy of `Time<Fixed>`.
    probe.steps_this_frame += 1;
    probe.generic_delta_in_fixed = time.delta();
}

fn print_frame(
    real: Res<Time<Real>>,
    virt: Res<Time<Virtual>>,
    fixed: Res<Time<Fixed>>,
    time: Res<Time>,
    mut probe: ResMut<FixedProbe>,
    mut frame: Local<u32>,
) {
    *frame += 1;
    // In Update, the generic `Time` is a copy of `Time<Virtual>`.
    assert_eq!(time.elapsed(), virt.elapsed());
    let fixed_delta = if probe.steps_this_frame > 0 {
        format!(
            "{:>4.0} ms",
            probe.generic_delta_in_fixed.as_secs_f64() * 1e3
        )
    } else {
        "     -".to_string()
    };
    println!(
        "{:>3}  {:>6.2}  {:>6.2}  {:>5.2}  {:>5.1}x  {:>5}  {}  {:>6.2}  {:>4.2}",
        *frame,
        real.elapsed_secs_f64(),
        virt.elapsed_secs_f64(),
        virt.delta_secs_f64(),
        virt.effective_speed_f64(),
        probe.steps_this_frame,
        fixed_delta,
        fixed.elapsed_secs_f64(),
        fixed.overstep_fraction_f64(),
    );
    probe.steps_this_frame = 0;
}
// ANCHOR_END: probes

const WALL_TIME_PER_FRAME: Duration = Duration::from_millis(100);

fn main() {
    // ANCHOR: setup
    let mut app = App::new();
    app.add_plugins(MinimalPlugins)
        // Fixed timestep: 250 ms (4 Hz) instead of the default 64 Hz.
        .insert_resource(Time::<Fixed>::from_seconds(0.25))
        // Every app.update() pretends that exactly 100 ms of wall time passed.
        .insert_resource(TimeUpdateStrategy::ManualDuration(WALL_TIME_PER_FRAME))
        .init_resource::<FixedProbe>()
        .add_systems(FixedUpdate, count_fixed_step)
        .add_systems(Update, print_frame);
    // ANCHOR_END: setup

    println!("frame  real   virtual  v.dt  speed  steps  Time in   fixed  over-");
    println!("        [s]     [s]     [s]           Fixed     [s]   step");

    // ANCHOR: script
    let run_frames = |app: &mut App, n: u32| {
        for _ in 0..n {
            app.update();
        }
    };
    run_frames(&mut app, 6);

    println!("-- virtual clock at 2x");
    let mut virt = app.world_mut().resource_mut::<Time<Virtual>>();
    virt.set_relative_speed(2.0);
    run_frames(&mut app, 3);

    println!("-- virtual clock at 3x (default max_delta = 250 ms)");
    let mut virt = app.world_mut().resource_mut::<Time<Virtual>>();
    virt.set_relative_speed(3.0);
    run_frames(&mut app, 2);

    println!("-- virtual clock paused");
    app.world_mut().resource_mut::<Time<Virtual>>().pause();
    run_frames(&mut app, 2);

    println!("-- unpaused at 50x, max_delta = 1 s");
    let mut virt = app.world_mut().resource_mut::<Time<Virtual>>();
    virt.unpause();
    virt.set_relative_speed(50.0);
    virt.set_max_delta(Duration::from_secs(1));
    run_frames(&mut app, 2);
    // ANCHOR_END: script
}
