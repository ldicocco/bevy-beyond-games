//! # twin2-physics: the physical mode of the twin
//!
//! Version 2 of the twin runs in one of two modes, chosen at startup
//! (Volume 2, Chapter 7). The discrete mode is Volume 1's model: conveyors
//! are queues with a transit time, and a tick is half a second. The physical
//! mode adds this crate's plugin: parts and belts become rigid bodies, and
//! Avian steps them once per tick.
//!
//! Chapter 7 starts the crate with the clock. There is one: the twin owns
//! `Time<Fixed>` and sets it from the line's `step_s`; Avian steps in
//! `FixedPostUpdate`, right after the twin's tick in `FixedUpdate`, so every
//! tick is a physics step. The physical mode only has to make the tick short
//! enough for physics: a line file sets it with `step_s = 0.015625`, and the
//! plugin replaces a longer step.
//!
//! Chapter 8 adds material flow: belts that carry parts and barriers that
//! see them ([`flow`], building blocks that know nothing about the twin),
//! and the physical transport ([`transport`]), whose plugin turns every
//! conveyor of the line into a belt and every part on it into a body. The
//! binaries add both plugins behind a command-line option, `--physical`.
//! Chapter 9 adds mechanisms ([`mechanisms`]: cylinders, vacuum cups, a
//! SCARA arm), a pick-and-place cell built from them ([`cell`]), and the
//! twin's robot cell after the line ([`robot_cell`]), which packs the
//! finished parts. Chapter 10 adds sensors made of spatial queries
//! ([`sensing`]: rays as barriers, distance sensors, light curtains and
//! scanners; free spots and what lies ahead), and the line's watch
//! ([`watch`]): stations as bodies, a laser at every belt's entry, and a
//! watch for jams. Chapter 12 adds vehicles ([`vehicles`]: a drive, a track
//! network with routing, traffic by reservations, scanner fields and tote
//! jobs, on Avian bodies) and the twin's tote carriers ([`delivery`]).
//!
//! Required: `TwinCorePlugin` (or the model and simulation plugins).
//! `TwinPhysicsPlugin` alone steps Avian at the twin's tick, with the
//! discrete transport; `PhysicalTransportPlugin` next to it moves the
//! parts physically, `RobotCellPlugin` packs what the line finishes,
//! `LineWatchPlugin` watches the belts, and `DeliveryPlugin` carries the
//! totes away for a line with `[vehicles]`.

use avian3d::prelude::*;
use bevy::ecs::schedule::{ScheduleLabel, SingleThreadedExecutor};
use bevy::prelude::*;
use twin2_core::prelude::*;

/// The physics engine of the physical mode, for code that needs its types
/// without depending on it itself (the calibration binary of `twin2-app`).
pub use avian3d;

pub mod cell;
pub mod cell_io;
pub mod delivery;
pub mod flow;
pub mod mechanisms;
pub mod robot_cell;
pub mod sensing;
pub mod transport;
pub mod vehicles;
pub mod watch;

pub use delivery::DeliveryPlugin;
use flow::{BeltHooks, FlowPlugin};
pub use robot_cell::RobotCellPlugin;
pub use transport::PhysicalTransportPlugin;
pub use watch::LineWatchPlugin;

// ANCHOR: constants
/// The physical mode's tick: 64 Hz, Bevy's default fixed step. A power of
/// two, so it is exact in `f32` and `f64`, and so are the twin's countdowns
/// decremented by it.
pub const PHYSICS_STEP_S: f64 = 1.0 / 64.0;
/// The longest tick the physical mode accepts. A line file with a longer
/// step (the discrete mode's half second) gets `PHYSICS_STEP_S` instead.
pub const MAX_PHYSICS_STEP_S: f64 = 1.0 / 30.0;
/// Avian's tolerances are tuned for moving bodies about one length unit in
/// size. The twin's parts are pump housings about ten centimeters long.
pub const LENGTH_UNIT: f32 = 0.1;
/// Solver substeps per tick: Avian's default.
pub const SUBSTEPS: u32 = 6;
/// The fastest the physical mode runs, as a multiple of real time. A window
/// at 60 frames per second then runs up to about 17 ticks per frame.
pub const MAX_SPEED: f64 = 16.0;
// ANCHOR_END: constants

// ANCHOR: plugin
/// The physical mode. Add it next to `TwinCorePlugin`.
pub struct TwinPhysicsPlugin;

impl Plugin for TwinPhysicsPlugin {
    fn build(&self, app: &mut App) {
        // Avian reads and writes transforms; `MinimalPlugins` has none.
        if !app.is_plugin_added::<TransformPlugin>() {
            app.add_plugins(TransformPlugin);
        }
        // The step runs in `FixedPostUpdate` (Avian's default), after the
        // twin's tick and its signals in `FixedUpdate`: actuator commands
        // written in the tick act in the same step, and sensors read in the
        // next tick see its result. Since Chapter 8, belts move their
        // surfaces through collision hooks (`PhysicalTransportPlugin`
        // builds them).
        let physics = PhysicsPlugins::default()
            .with_length_unit(LENGTH_UNIT)
            .with_collision_hooks::<BeltHooks>();
        app.add_plugins((physics, FlowPlugin))
            .insert_resource(SubstepCount(SUBSTEPS))
            .add_systems(
                OnEnter(AppState::Ready),
                keep_physics_step.before(TwinStartup),
            )
            .add_systems(
                PreUpdate,
                keep_physics_step.run_if(
                    in_state(AppState::Ready).and_then(resource_changed::<LineConfig>),
                ),
            )
            .add_systems(First, cap_speed);

        // Every fixed schedule on the single-threaded executor, as the core
        // does for `FixedUpdate`. Avian's own schedules already use it, and
        // its parallel work happens inside its systems; around them, handing
        // a few small systems to other threads 64 times a second costs more
        // than it saves (Volume 2, Chapter 7 measures it).
        for schedule in [
            FixedFirst.intern(),
            FixedPreUpdate.intern(),
            FixedPostUpdate.intern(),
            FixedLast.intern(),
        ] {
            app.edit_schedule(schedule, |schedule| {
                schedule.set_executor(SingleThreadedExecutor::new());
            });
        }
    }
}
// ANCHOR_END: plugin

// ANCHOR: keep_physics_step
/// Makes sure the line ticks fast enough for physics. Runs before the line
/// is built, and whenever its configuration changes: a line file without
/// `step_s` would otherwise bring back the discrete mode's half second.
fn keep_physics_step(mut config: ResMut<LineConfig>) {
    if config.step_s > MAX_PHYSICS_STEP_S {
        warn!(
            "the physical mode needs a short step: {} s instead of {} s",
            PHYSICS_STEP_S, config.step_s
        );
        config.step_s = PHYSICS_STEP_S;
    }
}
// ANCHOR_END: keep_physics_step

// ANCHOR: cap_speed
/// Caps the speed in the physical mode. Runs in `First`, before the core
/// applies the line's `SimSpeed` to the virtual clock in `PreUpdate`, and
/// only looks at a speed that changed.
fn cap_speed(mut speeds: Query<&mut SimSpeed, Changed<SimSpeed>>) {
    for mut speed in &mut speeds {
        if speed.0 > MAX_SPEED {
            speed.0 = MAX_SPEED;
        }
    }
}
// ANCHOR_END: cap_speed
