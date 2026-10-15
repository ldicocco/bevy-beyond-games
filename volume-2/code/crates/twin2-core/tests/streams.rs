//! The twin's random streams (Volume 2, Chapter 2): keyed on names, one per
//! purpose, reproducible under any schedule, and complete in a saved world.

use std::any::TypeId;

use bevy::asset::{AssetPath, LoadFromPath, UntypedHandle};
use bevy::ecs::schedule::{ScheduleBuildSettings, ScheduleLabel};
use bevy::prelude::*;
use bevy::state::app::StatesPlugin;
use bevy::time::TimeUpdateStrategy;
use bevy::world_serialization::{DynamicWorldBuilder, serde::WorldDeserializer};
use bevy_rand::prelude::{GlobalRng, RngSeed};
use rand::Rng;
use serde::de::DeserializeSeed;
use twin2_core::prelude::*;
use twin2_core::random::global_seed;

/// Fixed steps per `app.update()`: 600 x 0.5 s = 5 simulated minutes.
const STEPS_PER_UPDATE: u32 = 600;

fn test_app(config: LineConfig) -> App {
    let mut app = App::new();
    let core = TwinCorePlugin {
        config: Some(config),
    };
    app.add_plugins((MinimalPlugins, StatesPlugin, core))
        .insert_resource(TimeUpdateStrategy::FixedTimesteps(STEPS_PER_UPDATE));
    let step = app.world().resource::<Time<Fixed>>().timestep();
    app.world_mut()
        .resource_mut::<Time<Virtual>>()
        .set_max_delta(step * STEPS_PER_UPDATE);
    app
}

fn start(mut app: App) -> App {
    app.finish();
    app.cleanup();
    app
}

fn run_hours(app: &mut App, hours: f64) {
    let target = app.world().resource::<LineKpis>().sim_seconds + hours * 3600.0;
    // The first update only initializes the clocks, so loop on the result.
    while app.world().resource::<LineKpis>().sim_seconds < target - 1e-6 {
        app.update();
    }
}

/// The first number of each purpose stream of every station, by name.
fn first_draws(app: &mut App) -> Vec<(String, [u64; 4])> {
    let mut query =
        app.world_mut()
            .query::<(&Name, &CycleTimeRng, &QualityRng, &FailureRng, &RepairRng)>();
    let mut rows: Vec<_> = query
        .iter(app.world())
        .map(|(name, cycle, quality, failure, repair)| {
            let first = |rng: &ChaCha8Rng| rng.clone().next_u64();
            let draws = [first(cycle), first(quality), first(failure), first(repair)];
            (name.to_string(), draws)
        })
        .collect();
    rows.sort();
    rows
}

// ANCHOR: keyed_test
#[test]
fn streams_are_keyed_on_station_names() {
    let mut app = start(test_app(LineConfig::default()));
    app.update(); // `Ready` at the first update: the line is spawned
    let before = first_draws(&mut app);

    // Insert a station between Saw and Mill: a structural change, so the
    // line is rebuilt as a new run.
    {
        let mut config = app.world_mut().resource_mut::<LineConfig>();
        let mut deburr = StationConfig::new("Deburr", 38.0, 0.15, 4.0, 5.0, 0.0);
        deburr.position = Vec2::new(-10.5, 0.0);
        config.stations.insert(1, deburr);
        let belt = config.conveyors[0];
        config.conveyors.push(belt);
    }
    app.update();
    let after = first_draws(&mut app);

    assert_eq!(after.len(), before.len() + 1);
    for station in &before {
        assert!(after.contains(station), "{} kept its streams", station.0);
    }
}
// ANCHOR_END: keyed_test

/// The repair time of every failure, by station name, in order.
#[derive(Resource, Default)]
struct Repairs(Vec<(String, f32)>);

fn repairs_with_scrap_rate(mill_scrap_rate: f32) -> (Vec<f32>, u64) {
    let mut config = LineConfig::default();
    config.stations[1].params.scrap_rate = mill_scrap_rate;
    let mut app = test_app(config);
    app.init_resource::<Repairs>().add_observer(
        |failed: On<StationFailed>,
         names: Query<&Name>,
         mut repairs: ResMut<Repairs>| {
            let name = names.get(failed.entity).map_or("?", |n| n.as_str());
            repairs.0.push((name.to_string(), failed.repair_s));
        },
    );
    let mut app = start(app);
    run_hours(&mut app, 48.0);
    let mill: Vec<f32> = app
        .world()
        .resource::<Repairs>()
        .0
        .iter()
        .filter(|(name, _)| name == "Mill")
        .map(|(_, repair_s)| *repair_s)
        .collect();
    (mill, app.world().resource::<LineKpis>().completed)
}

// ANCHOR: crn_test
#[test]
fn a_new_scrap_rate_leaves_the_repair_times_alone() {
    let (low, completed_low) = repairs_with_scrap_rate(0.01);
    let (high, completed_high) = repairs_with_scrap_rate(0.05);
    // The two runs really differ...
    assert_ne!(completed_low, completed_high);
    // ...but the Mill's n-th repair takes exactly as long in both, because
    // repairs have a stream of their own.
    let common = low.len().min(high.len());
    assert!(common >= 10, "expected many failures, got {common}");
    assert_eq!(low[..common], high[..common]);
}
// ANCHOR_END: crn_test

#[test]
fn every_run_reseeds_the_global_generator() {
    let global_seed_of = |app: &mut App| {
        let mut query = app
            .world_mut()
            .query_filtered::<&RngSeed<ChaCha8Rng>, With<GlobalRng>>();
        query.single(app.world()).unwrap().clone()
    };
    let mut app = start(test_app(LineConfig {
        seed: 7,
        ..default()
    }));
    app.update();
    assert_eq!(*global_seed_of(&mut app), global_seed(7));

    // A new run seed is a structural change: a new run, a new global seed.
    app.world_mut().resource_mut::<LineConfig>().seed = 8;
    app.update();
    assert_eq!(*global_seed_of(&mut app), global_seed(8));
}

#[test]
fn same_results_under_shuffled_schedules() {
    let run = |shuffle_seed: Option<u64>| {
        let mut app = test_app(LineConfig::default());
        for label in [FixedUpdate.intern(), Update.intern(), PreUpdate.intern()] {
            app.edit_schedule(label, |schedule| {
                schedule.set_build_settings(ScheduleBuildSettings {
                    shuffle_seed,
                    ..default()
                });
            });
        }
        let mut app = start(app);
        run_hours(&mut app, 4.0);
        let k = app.world().resource::<LineKpis>().clone();
        (k.completed, k.scrapped, k.lead_time_sum_s.to_bits())
    };
    let reference = run(None);
    for shuffle_seed in 0..4 {
        assert_eq!(
            run(Some(shuffle_seed)),
            reference,
            "shuffle seed {shuffle_seed}"
        );
    }
}

/// The test world contains no asset handles.
struct NoAssets;

impl LoadFromPath for NoAssets {
    fn load_from_path_erased(
        &mut self,
        _: TypeId,
        _: AssetPath<'static>,
    ) -> UntypedHandle {
        unreachable!("no asset handles in this world")
    }
}

// ANCHOR: saving_test
#[test]
fn streams_continue_after_a_round_trip_through_a_saved_world() {
    let mut app = start(test_app(LineConfig::default()));
    run_hours(&mut app, 2.0);

    // Save the streams of every station as RON text, as a scenario would.
    let registry = app.world().resource::<AppTypeRegistry>().clone();
    let mut stations = app.world_mut().query_filtered::<Entity, With<Station>>();
    let stations: Vec<Entity> = stations.iter(app.world()).collect();
    let text = {
        let registry = registry.read();
        DynamicWorldBuilder::from_world(app.world(), &registry)
            .deny_all_components()
            .allow_component::<CycleTimeRng>()
            .allow_component::<QualityRng>()
            .allow_component::<FailureRng>()
            .allow_component::<RepairRng>()
            .extract_entities(stations.iter().copied())
            .build()
            .serialize(&registry)
            .unwrap()
    };

    // Load them into a fresh world that knows the twin's types.
    let mut loaded = World::new();
    loaded.insert_resource(registry.clone());
    let saved = {
        let registry = registry.read();
        let mut deserializer = ron::Deserializer::from_str(&text).unwrap();
        WorldDeserializer {
            type_registry: &registry,
            load_from_path: &mut NoAssets,
        }
        .deserialize(&mut deserializer)
        .unwrap()
    };
    let mut entity_map = Default::default();
    saved.write_to_world(&mut loaded, &mut entity_map).unwrap();

    // Every stream continues exactly where it was saved.
    for station in stations {
        let copy = entity_map[&station];
        let original = app.world().entity(station);
        let restored = loaded.entity(copy);
        assert_eq!(
            original.get::<CycleTimeRng>(),
            restored.get::<CycleTimeRng>()
        );
        assert_eq!(original.get::<QualityRng>(), restored.get::<QualityRng>());
        assert_eq!(original.get::<FailureRng>(), restored.get::<FailureRng>());
        assert_eq!(original.get::<RepairRng>(), restored.get::<RepairRng>());
    }
}
// ANCHOR_END: saving_test
