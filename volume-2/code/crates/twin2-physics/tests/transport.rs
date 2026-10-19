//! The physical transport: the core's conveyors as belts in Avian.

use std::time::Duration;

use avian3d::prelude::*;
use bevy::prelude::*;
use bevy::state::app::StatesPlugin;
use bevy::time::TimeUpdateStrategy;
use twin2_core::prelude::*;
use twin2_physics::transport::{OnBelt, PART_SIZE, PhysicalBelt, TransportStats};
use twin2_physics::{PHYSICS_STEP_S, PhysicalTransportPlugin, TwinPhysicsPlugin};

/// One simulated minute per `app.update()`.
const MINUTE: Duration = Duration::from_secs(60);

fn twin(physical: bool, seed: u64) -> App {
    let step_s = if physical { PHYSICS_STEP_S } else { 0.5 };
    let core = TwinCorePlugin {
        config: Some(LineConfig {
            seed,
            step_s,
            ..default()
        }),
    };
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, StatesPlugin, core));
    if physical {
        app.add_plugins((TwinPhysicsPlugin, PhysicalTransportPlugin));
    }
    let steps = (60.0 / step_s).round() as u32;
    app.insert_resource(TimeUpdateStrategy::FixedTimesteps(steps))
        .insert_resource(Time::<Virtual>::from_max_delta(MINUTE * 2));
    app.finish();
    app.cleanup();
    app
}

fn run_minutes(app: &mut App, minutes: f64) {
    let target = app.world().resource::<LineKpis>().sim_seconds + minutes * 60.0;
    while app.world().resource::<LineKpis>().sim_seconds < target - 1e-6 {
        app.update();
    }
}

fn kpis(app: &App) -> LineKpis {
    app.world().resource::<LineKpis>().clone()
}

fn lost(app: &App) -> u32 {
    app.world().resource::<TransportStats>().lost
}

// ANCHOR: bodies_test
#[test]
fn parts_on_belts_are_bodies_and_only_the_front_one_has_arrived() {
    let mut app = twin(true, 7);
    run_minutes(&mut app, 10.0);
    let world = app.world_mut();
    let mut belts = world.query::<(Entity, &Conveyor, &PhysicalBelt)>();
    let belts: Vec<_> = belts
        .iter(world)
        .map(|(e, c, p)| (e, c.clone(), *p))
        .collect();
    assert_eq!(belts.len(), 4);
    for (entity, conveyor, physical) in belts {
        let path = physical.path;
        for (k, carried) in conveyor.load.iter().enumerate() {
            let part = world.entity(carried.part);
            assert_eq!(part.get::<OnBelt>(), Some(&OnBelt(entity)));
            assert!(!part.contains::<RigidBodyDisabled>());
            let position = part.get::<Position>().expect("a body").0;
            // On top of the belt, between its ends.
            let along = (position - path.start).dot(path.direction());
            assert!((0.0..=path.length()).contains(&along), "{along}");
            assert!((position.y - path.start.y - PART_SIZE.y / 2.0).abs() < 0.01);
            if carried.arrived_at.is_some() {
                // Only a part at the stop: the first in the queue.
                assert_eq!(k, 0);
                assert!(path.length() - along < PART_SIZE.x);
            }
        }
    }
    // Parts inside stations are out of the simulation.
    let mut stations = world.query::<&WorkSlot>();
    let held: Vec<Entity> = stations.iter(world).filter_map(|s| s.part).collect();
    for part in held {
        let part = world.entity(part);
        assert!(part.get::<OnBelt>().is_none());
        assert!(!part.contains::<RigidBody>() || part.contains::<RigidBodyDisabled>());
    }
    assert_eq!(lost(&app), 0);
}
// ANCHOR_END: bodies_test

// ANCHOR: modes_test
#[test]
fn both_modes_make_the_same_line() {
    let mut discrete = twin(false, 7);
    let mut physical = twin(true, 7);
    run_minutes(&mut discrete, 60.0);
    run_minutes(&mut physical, 60.0);
    let (d, p) = (kpis(&discrete), kpis(&physical));
    // The same streams, the same transit times: the same parts, give or
    // take one that the tick of the discrete mode makes a little later.
    assert!(d.completed.abs_diff(p.completed) <= 2, "{d:?}\n{p:?}");
    assert_eq!(d.scrapped, p.scrapped);
    let released = physical.world().resource::<PartSerials>().released;
    assert_eq!(released, p.completed + p.scrapped + p.wip as u64);
    assert_eq!(lost(&physical), 0);
}
// ANCHOR_END: modes_test

// ANCHOR: fallen_test
#[test]
fn a_part_that_falls_off_raises_an_alarm() {
    let mut app = twin(true, 7);
    run_minutes(&mut app, 1.0);
    // Throw a part on a belt over its guide, as a jam would.
    let world = app.world_mut();
    let mut riding = world.query_filtered::<(Entity, &Part), With<OnBelt>>();
    let (part, serial) = riding
        .iter(world)
        .map(|(e, p)| (e, p.serial))
        .next()
        .expect("a part on a belt");
    world
        .entity_mut(part)
        .insert(LinearVelocity(Vec3::new(0.0, 2.0, 1.5)));
    run_minutes(&mut app, 1.0);
    assert_eq!(lost(&app), 1);
    assert!(app.world().get_entity(part).is_err(), "taken off the line");
    let alarms = app.world().resource::<AlarmLog>();
    let text = format!("part {serial} fell off");
    assert!(alarms.recent.iter().any(|alarm| alarm.text.contains(&text)));
    // The loss shows in the balance of parts.
    let k = kpis(&app);
    let released = app.world().resource::<PartSerials>().released;
    assert_eq!(released, k.completed + k.scrapped + k.wip as u64 + 1);
}
// ANCHOR_END: fallen_test
