//! The physical mode's clock: one twin tick, one physics step.

use std::time::Duration;

use avian3d::prelude::*;
use bevy::prelude::*;
use bevy::state::app::StatesPlugin;
use bevy::time::TimeUpdateStrategy;
use twin2_core::prelude::*;
use twin2_physics::{MAX_SPEED, PHYSICS_STEP_S, TwinPhysicsPlugin};

/// Fixed steps per `app.update()`: one simulated minute at 64 Hz.
const STEPS_PER_UPDATE: u32 = 3840;

#[derive(Resource, Default)]
struct PhysicsSteps(u64);

fn count_physics_steps(mut steps: ResMut<PhysicsSteps>) {
    steps.0 += 1;
}

fn physical_app(step_s: f64) -> App {
    let mut app = App::new();
    let core = TwinCorePlugin {
        config: Some(LineConfig {
            step_s,
            ..default()
        }),
        ..default()
    };
    app.add_plugins((MinimalPlugins, StatesPlugin, core, TwinPhysicsPlugin))
        .init_resource::<PhysicsSteps>()
        .add_systems(
            PhysicsSchedule,
            count_physics_steps.in_set(PhysicsStepSystems::First),
        )
        .insert_resource(TimeUpdateStrategy::FixedTimesteps(STEPS_PER_UPDATE))
        .insert_resource(Time::<Virtual>::from_max_delta(Duration::from_secs(120)));
    app.finish();
    app.cleanup();
    app
}

fn ticks(app: &App) -> u64 {
    let clock = app.world().resource::<Time<Fixed>>();
    (clock.elapsed_secs_f64() / clock.timestep().as_secs_f64()).round() as u64
}

#[test]
fn physics_steps_once_per_tick() {
    let mut app = physical_app(PHYSICS_STEP_S);
    for _ in 0..10 {
        app.update();
    }
    let steps = app.world().resource::<PhysicsSteps>().0;
    assert!(steps > 0);
    assert_eq!(steps, ticks(&app));
    let physics = app.world().resource::<Time<Physics>>().elapsed();
    assert_eq!(physics, app.world().resource::<Time<Fixed>>().elapsed());
    assert_eq!(run_time_s(app.world()), physics.as_secs_f64());

    // A paused line stops the virtual clock: no ticks, and no physics.
    let line = app
        .world_mut()
        .query_filtered::<Entity, With<ProductionLine>>()
        .single(app.world())
        .unwrap();
    app.world_mut().entity_mut(line).insert(RunState::Paused);
    for _ in 0..3 {
        app.update();
    }
    let paused_at = app.world().resource::<PhysicsSteps>().0;
    for _ in 0..3 {
        app.update();
    }
    assert_eq!(app.world().resource::<PhysicsSteps>().0, paused_at);
}

#[test]
fn a_discrete_step_is_replaced() {
    let mut app = physical_app(0.5);
    app.update();
    assert_eq!(app.world().resource::<LineConfig>().step_s, PHYSICS_STEP_S);
    let step = app.world().resource::<Time<Fixed>>().timestep();
    assert_eq!(step.as_secs_f64(), PHYSICS_STEP_S);
}

#[test]
fn speed_is_capped() {
    let mut app = physical_app(PHYSICS_STEP_S);
    app.update();
    *line_state_mut::<SimSpeed>(app.world_mut()) = SimSpeed(100.0);
    app.update();
    assert_eq!(line_state::<SimSpeed>(app.world()).0, MAX_SPEED);
    let virt = app.world().resource::<Time<Virtual>>();
    assert_eq!(virt.relative_speed_f64(), MAX_SPEED);
}
