// harness: headless
//! Volume 1, Chapter 9's clock laboratory, with a physics step added.
//!
//! The app is stepped by hand. Every frame advances the (mocked) wall clock
//! by one display frame: first at 144 Hz, then at 30 Hz. One part falls
//! freely from 2 m, with transform interpolation. Each row shows how many
//! fixed steps, physics steps and substeps ran in that frame, the fixed and
//! physics clocks, the overstep, and the part's height twice: as the physics
//! state (`Position`) and as the rendered `Transform` read in `Update`.
//! Then the physics clock is paused, slowed down, and the virtual clock
//! speeds up.
//!
//! Demonstrates: `PhysicsPlugins` under `MinimalPlugins`, `Time<Physics>`
//! (pause, relative speed), `Time<Substeps>` and `SubstepCount`, the generic
//! `Time` inside the physics and substep schedules, `TransformInterpolation`.
//!
//! Run with: `cargo run -p ch07-physics --example ch07_clock_lab`

use std::time::Duration;

use avian3d::prelude::*;
use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use ch07_physics::headless_physics_app;

/// Counts what ran during one frame. Filled in by the probes in the fixed,
/// physics and substep schedules; printed and reset in `Update`.
#[derive(Resource, Default)]
struct FrameProbe {
    fixed_steps: u32,
    physics_steps: u32,
    substeps: u32,
    /// What the generic `Time` said inside each schedule, the last time it ran.
    fixed_delta: Duration,
    physics_delta: Duration,
    substep_delta: Duration,
}

#[derive(Component)]
struct FallingPart;

// ANCHOR: probes
fn probe_fixed(time: Res<Time>, mut probe: ResMut<FrameProbe>) {
    // In FixedUpdate, the generic `Time` is a copy of `Time<Fixed>`.
    probe.fixed_steps += 1;
    probe.fixed_delta = time.delta();
}

fn probe_physics(time: Res<Time>, mut probe: ResMut<FrameProbe>) {
    // In the PhysicsSchedule, it is a copy of `Time<Physics>`.
    probe.physics_steps += 1;
    probe.physics_delta = time.delta();
}

fn probe_substep(time: Res<Time>, mut probe: ResMut<FrameProbe>) {
    // In the SubstepSchedule, it is a copy of `Time<Substeps>`.
    probe.substeps += 1;
    probe.substep_delta = time.delta();
}
// ANCHOR_END: probes

// ANCHOR: print_frame
fn print_frame(
    real: Res<Time<Real>>,
    fixed: Res<Time<Fixed>>,
    physics: Res<Time<Physics>>,
    part: Single<(&Position, &Transform), With<FallingPart>>,
    mut probe: ResMut<FrameProbe>,
    mut frame: Local<u32>,
) {
    *frame += 1;
    let (position, transform) = *part;
    let ms = |d: Duration| d.as_secs_f64() * 1e3;
    println!(
        "{:>3} {:>5.1} {:>3} {:>3} {:>4}  {:>5.1} {:>4.1}  {:>6.3} {:>6.3} {:>5.2}  {:>6.3} {:>6.3}",
        *frame,
        ms(real.delta()),
        probe.fixed_steps,
        probe.physics_steps,
        probe.substeps,
        ms(probe.physics_delta),
        ms(probe.substep_delta),
        fixed.elapsed_secs_f64(),
        physics.elapsed_secs_f64(),
        fixed.overstep_fraction_f64(),
        position.y,
        transform.translation.y,
    );
    *probe = FrameProbe::default();
}
// ANCHOR_END: print_frame

fn spawn_part(mut commands: Commands) {
    // ANCHOR: spawn_part
    commands.spawn((
        FallingPart,
        RigidBody::Dynamic,
        Collider::cuboid(0.12, 0.08, 0.10),
        Transform::from_xyz(0.0, 2.0, 0.0),
        // Ease the rendered transform between the last two physics steps.
        TransformInterpolation,
    ));
    // ANCHOR_END: spawn_part
}

fn main() {
    // ANCHOR: setup
    let mut app = headless_physics_app();
    app.init_resource::<FrameProbe>()
        .insert_resource(display_rate(144.0))
        .add_systems(Startup, spawn_part)
        .add_systems(FixedUpdate, probe_fixed)
        .add_systems(
            PhysicsSchedule,
            probe_physics.in_set(PhysicsStepSystems::First),
        )
        .add_systems(SubstepSchedule, probe_substep)
        .add_systems(Update, print_frame);
    // `app.run()` would do this; an app updated by hand must do it itself.
    // Avian creates its diagnostics resources in `Plugin::finish`.
    app.finish();
    app.cleanup();
    // ANCHOR_END: setup

    println!("            steps     delta [ms]      clocks [s]     over-     y [m]");
    println!(
        "frm  dt  fix phy sub   phys  sub    fixed physics  step    Position Transf."
    );

    // ANCHOR: script
    let run_frames = |app: &mut App, n: u32| {
        for _ in 0..n {
            app.update();
        }
    };
    println!("-- display at 144 Hz, fixed step 64 Hz, 6 substeps");
    run_frames(&mut app, 7);

    println!("-- display at 30 Hz");
    app.insert_resource(display_rate(30.0));
    run_frames(&mut app, 3);

    println!("-- Time<Physics> paused");
    app.world_mut().resource_mut::<Time<Physics>>().pause();
    run_frames(&mut app, 2);

    println!("-- Time<Physics> resumed at relative speed 0.5");
    let mut physics = app.world_mut().resource_mut::<Time<Physics>>();
    physics.unpause();
    physics.set_relative_speed(0.5);
    run_frames(&mut app, 2);

    println!("-- physics at 1.0, Time<Virtual> at 4x (max_delta raised)");
    app.world_mut()
        .resource_mut::<Time<Physics>>()
        .set_relative_speed(1.0);
    let mut virt = app.world_mut().resource_mut::<Time<Virtual>>();
    virt.set_relative_speed(4.0);
    virt.set_max_delta(Duration::from_secs(1));
    run_frames(&mut app, 2);
    // ANCHOR_END: script
}

/// Every `app.update()` pretends that one display frame of wall time passed.
fn display_rate(hz: f64) -> TimeUpdateStrategy {
    TimeUpdateStrategy::ManualDuration(Duration::from_secs_f64(1.0 / hz))
}
