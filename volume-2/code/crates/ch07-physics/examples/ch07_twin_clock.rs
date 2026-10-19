// harness: headless timeout=120
//! The twin's model for a quarter of a simulated hour, at the discrete
//! mode's tick of half a second and at the physical mode's 64 Hz.
//!
//! Four runs: the discrete mode; the same model ticking at 64 Hz; the
//! physical mode, which adds Avian's step to every tick (no bodies yet:
//! Chapter 8 adds them); and the physical mode again with Bevy's default,
//! multithreaded executor in the fixed schedules that `TwinPhysicsPlugin`
//! puts on the single-threaded one. Each prints what it cost and what the
//! line produced.
//!
//! Demonstrates: one clock for the model and physics, `TwinPhysicsPlugin`,
//! the cost of a tick at 64 Hz, the single-threaded executor.
//!
//! Run with: `cargo run -p ch07-physics --example ch07_twin_clock`

use std::time::{Duration, Instant};

use avian3d::prelude::*;
use bevy::ecs::schedule::{MultiThreadedExecutor, ScheduleLabel};
use bevy::prelude::*;
use bevy::state::app::StatesPlugin;
use bevy::time::TimeUpdateStrategy;
use twin2_core::prelude::*;
use twin2_physics::{PHYSICS_STEP_S, TwinPhysicsPlugin};

/// Simulated time per run.
const RUN: Duration = Duration::from_secs(900);

// ANCHOR: modes
#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Discrete,
    Ticks64Hz,
    Physical,
    PhysicalMultiThreaded,
}

fn twin_app(mode: Mode) -> App {
    let step_s = if mode == Mode::Discrete {
        0.5
    } else {
        PHYSICS_STEP_S
    };
    let core = TwinCorePlugin {
        config: Some(LineConfig {
            step_s,
            ..default()
        }),
    };
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, StatesPlugin, core));
    if matches!(mode, Mode::Physical | Mode::PhysicalMultiThreaded) {
        // `twin2-physics` asks for Avian without `collider-from-mesh` and
        // `bevy_scene`, but this crate enables Avian's default features, and
        // Cargo builds one Avian for both: the app needs their plugins.
        app.add_plugins((
            AssetPlugin::default(),
            bevy::mesh::MeshPlugin,
            bevy::scene::ScenePlugin,
            TwinPhysicsPlugin,
        ));
    }
    // One simulated minute per update, whatever the step.
    let steps_per_update = (60.0 / step_s) as u32;
    app.insert_resource(TimeUpdateStrategy::FixedTimesteps(steps_per_update))
        .insert_resource(Time::<Virtual>::from_max_delta(Duration::from_secs(60)));
    app.finish();
    app.cleanup();
    if mode == Mode::PhysicalMultiThreaded {
        // Undo the plugin's choice: Bevy's default executor.
        for label in [
            FixedFirst.intern(),
            FixedPreUpdate.intern(),
            FixedPostUpdate.intern(),
            FixedLast.intern(),
        ] {
            app.edit_schedule(label, |schedule| {
                schedule.set_executor(MultiThreadedExecutor::new());
            });
        }
    }
    app
}
// ANCHOR_END: modes

fn main() {
    println!(
        "mode                       step     ticks   wall [s]  real-time  parts  lead time"
    );
    println!(
        "                           [ms]                       factor     made   [min]"
    );
    for (name, mode) in [
        ("discrete", Mode::Discrete),
        ("64 Hz, no physics", Mode::Ticks64Hz),
        ("physical", Mode::Physical),
        ("physical, multithreaded", Mode::PhysicalMultiThreaded),
    ] {
        let mut app = twin_app(mode);
        let started = Instant::now();
        while app.world().resource::<LineKpis>().sim_seconds < RUN.as_secs_f64() {
            app.update();
        }
        let wall = started.elapsed().as_secs_f64();
        let fixed = app.world().resource::<Time<Fixed>>();
        let ticks = (fixed.elapsed_secs_f64() / fixed.timestep().as_secs_f64()).round();
        let kpis = app.world().resource::<LineKpis>();
        let physics = app.world().get_resource::<Time<Physics>>();
        assert!(physics.is_none_or(|p| p.elapsed() == fixed.elapsed()));
        println!(
            "{:<25} {:>6.2} {:>8} {:>9.3} {:>9.0}x {:>6} {:>9.2}",
            name,
            fixed.timestep().as_secs_f64() * 1e3,
            ticks,
            wall,
            RUN.as_secs_f64() / wall,
            kpis.completed,
            kpis.avg_lead_time_min,
        );
    }
}
