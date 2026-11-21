//! Run control: the simulation's mode (a Bevy state) and its speed.
//!
//! Both are plain ECS data, so a UI button, a keyboard shortcut, a test or
//! a remote client (via BRP) all control the twin the same way: by writing
//! `NextState<SimState>` or the `SimSpeed` resource.

use std::time::Duration;

use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;

// ANCHOR: sim_state
/// Whether the simulation advances.
#[derive(States, Reflect, Debug, Default, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SimState {
    #[default]
    Running,
    Paused,
}

/// Simulated seconds per real second (1.0 = real time).
#[derive(Resource, Reflect, Debug, Clone, Copy, PartialEq)]
#[reflect(Resource)]
pub struct SimSpeed(pub f64);

impl Default for SimSpeed {
    fn default() -> Self {
        Self(1.0)
    }
}

/// Entering `Paused` stops the virtual clock, so no fixed steps accumulate
/// and the elapsed simulated time (the basis of every KPI) stands still.
pub(crate) fn pause_clock(mut time: ResMut<Time<Virtual>>) {
    time.pause();
}

pub(crate) fn resume_clock(mut time: ResMut<Time<Virtual>>) {
    time.unpause();
}
// ANCHOR_END: sim_state

// ANCHOR: apply_speed
/// Applies `SimSpeed` to the virtual clock whenever it changes.
pub(crate) fn apply_speed(
    speed: Res<SimSpeed>,
    strategy: Res<TimeUpdateStrategy>,
    mut time: ResMut<Time<Virtual>>,
) {
    time.set_relative_speed_f64(speed.0);
    // `Time<Virtual>` clamps every frame's *scaled* delta to `max_delta`
    // (250 ms by default). At 60 fps that silently caps the speed at about
    // 15x, so the cap has to grow with the speed. When time is driven
    // manually (tests, batch runs), the driver owns `max_delta` instead.
    if matches!(*strategy, TimeUpdateStrategy::Automatic) {
        time.set_max_delta(Duration::from_secs_f64(0.25 * speed.0.max(1.0)));
    }
}
// ANCHOR_END: apply_speed

#[cfg(test)]
mod tests {
    use bevy::state::app::StatesPlugin;

    use super::*;
    use crate::TwinCorePlugin;

    fn app_at_speed(speed: f64, strategy: TimeUpdateStrategy) -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin, TwinCorePlugin::default()))
            .insert_resource(strategy)
            .insert_resource(SimSpeed(speed));
        app.finish();
        app.cleanup();
        app.update();
        app
    }

    #[test]
    fn speed_scales_the_virtual_clock_and_its_frame_limit() {
        let app = app_at_speed(60.0, TimeUpdateStrategy::Automatic);
        let time = app.world().resource::<Time<Virtual>>();
        assert_eq!(time.relative_speed_f64(), 60.0);
        assert_eq!(time.max_delta(), Duration::from_secs(15));
    }

    #[test]
    fn a_manual_clock_keeps_its_own_frame_limit() {
        let app = app_at_speed(60.0, TimeUpdateStrategy::FixedTimesteps(10));
        let time = app.world().resource::<Time<Virtual>>();
        assert_eq!(time.relative_speed_f64(), 60.0);
        assert_eq!(time.max_delta(), Time::<Virtual>::default().max_delta());
    }
}
