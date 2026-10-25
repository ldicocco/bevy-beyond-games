//! The line's watch: stations as bodies, lasers at the belts' entries, and
//! jams found and explained.

use std::time::Duration;

use avian3d::prelude::*;
use bevy::ecs::system::RunSystemOnce;
use bevy::prelude::*;
use bevy::state::app::StatesPlugin;
use bevy::time::TimeUpdateStrategy;
use twin2_core::prelude::*;
use twin2_physics::flow::FlowLayer;
use twin2_physics::transport::{PhysicalBelt, TransportStats};
use twin2_physics::watch::{BodyOf, QueueLaser, StationBody, drop_obstacle};
use twin2_physics::{
    LineWatchPlugin, PHYSICS_STEP_S, PhysicalTransportPlugin, TwinPhysicsPlugin,
};
use twin2_signals::prelude::*;

const MINUTE: Duration = Duration::from_secs(60);

fn twin(seed: u64) -> App {
    twin_of(LineConfig { seed, ..default() })
}

fn twin_of(config: LineConfig) -> App {
    let core = TwinCorePlugin {
        config: Some(LineConfig {
            step_s: PHYSICS_STEP_S,
            ..config
        }),
        ..default()
    };
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, StatesPlugin, core))
        .add_plugins((TwinPhysicsPlugin, PhysicalTransportPlugin, LineWatchPlugin));
    let steps = (60.0 / PHYSICS_STEP_S).round() as u32;
    app.insert_resource(TimeUpdateStrategy::FixedTimesteps(steps))
        .insert_resource(Time::<Virtual>::from_max_delta(MINUTE * 2));
    app.finish();
    app.cleanup();
    app
}

fn run_minutes(app: &mut App, minutes: f64) {
    let target = run_time_s(app.world()) + minutes * 60.0;
    while run_time_s(app.world()) < target - 1e-6 {
        app.update();
    }
}

fn jam_alarms(app: &App) -> Vec<String> {
    line_state::<AlarmLog>(app.world())
        .recent
        .iter()
        .filter(|alarm| alarm.text.contains("jammed"))
        .map(|alarm| format!("{}: {}", alarm.station, alarm.text))
        .collect()
}

// ANCHOR: bodies_test
#[test]
fn stations_are_bodies_that_queries_see_and_parts_never_touch() {
    let mut app = twin(7);
    run_minutes(&mut app, 10.0);
    let world = app.world_mut();
    let mut stations =
        world.query_filtered::<(&Placement, &StationBody), With<Station>>();
    let stations: Vec<_> = stations
        .iter(world)
        .map(|(placement, body)| (*placement, body.body()))
        .collect();
    assert_eq!(stations.len(), 5);
    for (placement, body) in stations {
        // A ray straight down onto the station's middle hits its body.
        let above = placement.floor + Vec3::Y * (placement.size.y + 1.0);
        let hit = world
            .run_system_once(move |spatial: SpatialQuery| {
                let sees = SpatialQueryFilter::from_mask(FlowLayer::Station);
                spatial.cast_ray(above, Dir3::NEG_Y, 5.0, true, &sees)
            })
            .unwrap()
            .expect("the station's body");
        assert_eq!(hit.entity, body);
        // No part has ever touched it.
        let touching = world
            .run_system_once(move |collisions: Collisions| {
                collisions.entities_colliding_with(body).count()
            })
            .unwrap();
        assert_eq!(touching, 0);
    }
    let mut bodies = world.query::<&BodyOf>();
    assert_eq!(bodies.iter(world).count(), 5);
}
// ANCHOR_END: bodies_test

// ANCHOR: jam_test
#[test]
fn an_obstacle_jams_a_belt_and_the_alarm_says_by_what() {
    let mut app = twin(7);
    run_minutes(&mut app, 5.0);
    assert!(jam_alarms(&app).is_empty());
    // Across the belt into Mill, 1.6 m before its stop.
    let world = app.world_mut();
    let mut belts = world.query::<(Entity, &PhysicalBelt, &ToStation)>();
    let mut names = world.query::<&Name>();
    let (conveyor, belt) = belts
        .iter(world)
        .find(|(_, _, to)| names.get(world, to.0).is_ok_and(|n| n.as_str() == "Mill"))
        .map(|(entity, belt, _)| (entity, *belt))
        .expect("a belt into Mill");
    let mut commands = world.commands();
    drop_obstacle(&mut commands, conveyor, &belt, 1.6);
    world.flush();
    let mill_starved = |app: &mut App| {
        let world = app.world_mut();
        let mut stations = world.query::<(&Name, &StationStats)>();
        stations
            .iter(world)
            .find(|(name, _)| name.as_str() == "Mill")
            .map_or(0.0, |(_, stats)| stats.starved_s)
    };
    let starved_before = mill_starved(&mut app);
    run_minutes(&mut app, 10.0);
    let alarms = jam_alarms(&app);
    assert_eq!(alarms.len(), 1, "{alarms:?}");
    assert!(alarms[0].starts_with("Mill: part"), "{alarms:?}");
    assert!(alarms[0].ends_with("held by obstacle"), "{alarms:?}");
    assert_eq!(app.world().resource::<TransportStats>().jams, 1);
    // Nothing reaches Mill any more: it starves.
    assert!(mill_starved(&mut app) - starved_before > 6.0 * 60.0);
}
// ANCHOR_END: jam_test

// ANCHOR: quiet_test
#[test]
fn an_hour_without_obstacles_raises_no_jam_and_the_lasers_see_the_queues() {
    let mut app = twin(42);
    let mut shortest = f64::MAX;
    for _ in 0..60 {
        run_minutes(&mut app, 1.0);
        let world = app.world_mut();
        let mut lasers = world.query::<(&QueueLaser, &PhysicalBelt)>();
        let lasers: Vec<_> = lasers.iter(world).map(|(l, b)| (*l, *b)).collect();
        assert_eq!(lasers.len(), 4);
        for (laser, belt) in lasers {
            let reading = world.get::<Reading>(laser.signal).unwrap();
            let distance = reading.value.to_f64();
            // Between the entry and the stop, give or take the noise.
            assert!(distance > -0.01, "{distance}");
            assert!(
                distance < f64::from(belt.path.length()) + 0.01,
                "{distance}"
            );
            shortest = shortest.min(distance);
        }
    }
    assert!(jam_alarms(&app).is_empty(), "{:?}", jam_alarms(&app));
    assert_eq!(app.world().resource::<TransportStats>().jams, 0);
    // A part on its way, or the end of a queue, came within a meter of an
    // entry at least once.
    assert!(shortest < 1.0, "{shortest}");
}
// ANCHOR_END: quiet_test

/// Parts that queued on one belt carry nothing of it onto the next: on a
/// line as fast as `line1-fast`, where queues form at every belt, the
/// watch may look at a part in the very tick a station sets it down.
#[test]
fn a_part_set_on_the_next_belt_is_not_jammed_by_its_last_queue() {
    let fast = LineConfig::default();
    let mut app = twin_of(LineConfig {
        // `line1-fast`'s stations and belts, without its robot cell.
        stations: fast
            .stations
            .into_iter()
            .zip([3.2, 3.6, 3.4, 2.9, 2.5])
            .map(|(mut station, cycle_s)| {
                station.params.mean_cycle_s = cycle_s;
                station.params.ideal_cycle_s = 0.9 * cycle_s;
                station
            })
            .collect(),
        conveyors: vec![
            ConveyorConfig {
                capacity: 6,
                transit_s: 6.0,
            };
            4
        ],
        ..fast
    });
    run_minutes(&mut app, 20.0);
    assert!(jam_alarms(&app).is_empty(), "{:?}", jam_alarms(&app));
    assert_eq!(app.world().resource::<TransportStats>().jams, 0);
}
