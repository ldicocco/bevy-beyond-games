//! Random streams in a scenario: resuming continues them, a saved `RngSeed`
//! restarts them, and the global generator is neither saved nor unloaded.

use std::path::PathBuf;

use bevy::prelude::*;
use bevy_rand::prelude::*;
use ch02_randomness::seeds::global_seed;
use ch03_scenarios::line::*;
use ch03_scenarios::scenario::{load_scenario, save_scenario};
use moonshine_save::prelude::*;
use rand::{Rng, SeedableRng};

fn temp_file(name: &str) -> PathBuf {
    std::env::temp_dir()
        .join("ch03_scenarios_tests")
        .join(format!("{name}.scn.ron"))
}

// ANCHOR: resume_test
#[test]
fn a_resumed_run_matches_an_uninterrupted_one() {
    let path = temp_file("resume");
    let mut first = build_app(demo_setup());
    spawn_line(first.world_mut());
    run_until(&mut first, 2.0);
    save_scenario(first.world_mut(), &path, "resume", "");

    let mut resumed = build_app(demo_setup());
    load_scenario(resumed.world_mut(), &path).unwrap();
    run_until(&mut resumed, 3.0);

    let mut straight = build_app(demo_setup());
    spawn_line(straight.world_mut());
    run_until(&mut straight, 3.0);
    assert_eq!(
        snapshot(resumed.world_mut()),
        snapshot(straight.world_mut())
    );
}
// ANCHOR_END: resume_test

#[test]
fn branches_differ_from_each_other_and_from_the_resumed_run() {
    let path = temp_file("branches");
    let mut first = build_app(demo_setup());
    spawn_line(first.world_mut());
    run_until(&mut first, 2.0);
    save_scenario(first.world_mut(), &path, "branches", "");
    let run = |start: Option<u64>| {
        let mut app = build_app(demo_setup());
        load_scenario(app.world_mut(), &path).unwrap();
        if let Some(seed) = start {
            branch(app.world_mut(), seed);
        }
        run_until(&mut app, 3.0);
        snapshot(app.world_mut())
    };
    let (resumed, a, b, a_again) =
        (run(None), run(Some(1)), run(Some(2)), run(Some(1)));
    assert_ne!(a, resumed);
    assert_ne!(a, b);
    // A branch is reproducible from its seed.
    assert_eq!(a, a_again);
}

/// A station with a seeded generator, as `bevy_rand`'s own components make it.
#[derive(Component, Reflect)]
#[reflect(Component)]
#[require(Save)]
struct Seeded;

fn seeded_app() -> App {
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        AssetPlugin::default(),
        EntropyPlugin::<ChaCha8Rng>::with_seed(global_seed(1)),
    ))
    .add_observer(save_on_default_event)
    .add_observer(load_on_default_event);
    app
}

/// Saves an entity with an `RngSeed` and its generator, 10 draws into the
/// stream; loads it; returns the generator before saving and after loading.
fn round_trip(name: &str, exclude_seed: bool) -> (ChaCha8Rng, ChaCha8Rng) {
    let path = temp_file(name);
    let mut source = seeded_app();
    let world = source.world_mut();
    let entity = world
        .spawn((Seeded, RngSeed::<ChaCha8Rng>::from_seed([3; 32])))
        .id();
    world.flush(); // the seed's hook inserts the generator
    let mut rng = world.get_mut::<ChaCha8Rng>(entity).unwrap();
    for _ in 0..10 {
        rng.next_u64();
    }
    let before = rng.clone();
    // ANCHOR: exclude_seed
    let mut save = SaveWorld::default_into_file(&path);
    if exclude_seed {
        save = save.exclude_component::<RngSeed<ChaCha8Rng>>();
    }
    world.trigger_save(save);
    // ANCHOR_END: exclude_seed
    world.flush();

    let mut target = seeded_app();
    let world = target.world_mut();
    world.trigger_load(LoadWorld::default_from_file(&path));
    world.flush();
    let after = world
        .query_filtered::<&ChaCha8Rng, With<Seeded>>()
        .single(world)
        .unwrap()
        .clone();
    (before, after)
}

#[test]
fn a_saved_seed_restarts_its_generator() {
    let (before, after) = round_trip("with_seed", false);
    assert_ne!(after, before);
    assert_eq!(after, ChaCha8Rng::from_seed([3; 32]));
}

#[test]
fn without_its_seed_a_generator_continues() {
    let (before, after) = round_trip("without_seed", true);
    assert_eq!(after, before);
}

#[test]
fn the_global_generator_is_neither_saved_nor_unloaded() {
    let path = temp_file("global");
    let mut source = seeded_app();
    let world = source.world_mut();
    world.spawn(Seeded);
    world.trigger_save(SaveWorld::default_into_file(&path));
    world.flush();
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(!text.contains("GlobalRng"));

    let mut target = seeded_app();
    let world = target.world_mut();
    let global = world
        .query_filtered::<Entity, With<GlobalRng>>()
        .single(world)
        .unwrap();
    world.trigger_load(LoadWorld::default_from_file(&path));
    world.flush();
    assert!(world.get_entity(global).is_ok());
}
