//! The tools the chapter's comparisons rest on: the state hash, stopping at
//! the same step, and a snapshot that loads what it saved.

use avian3d::prelude::*;
use bevy::prelude::*;
use ch11_reproducible_physics::snapshot::{
    Keep, positions, restore, save_state, snapshot_app, still_held,
};
use ch11_reproducible_physics::{Serial, headless_app, run_for, state_hash};

/// A part's state, as the hash reads it.
fn part(serial: u32, x: f32, vx: f32) -> impl Bundle {
    (
        Serial(serial),
        Position(Vec3::new(x, 0.7, 0.0)),
        Rotation::default(),
        LinearVelocity(Vec3::new(vx, 0.0, 0.0)),
        AngularVelocity(Vec3::ZERO),
    )
}

#[test]
fn the_hash_of_no_parts_is_fnv_1a_of_nothing() {
    assert_eq!(state_hash(&mut World::new()), 0xcbf2_9ce4_8422_2325);
}

#[test]
fn the_hash_follows_serial_numbers_not_entities() {
    let mut forward = World::new();
    forward.spawn(part(1, 0.5, 0.3));
    forward.spawn(part(2, 1.0, 0.3));
    let mut backward = World::new();
    backward.spawn(part(2, 1.0, 0.3));
    backward.spawn(part(1, 0.5, 0.3));
    assert_eq!(state_hash(&mut forward), state_hash(&mut backward));
    // The same values on other parts are another state.
    let mut swapped = World::new();
    swapped.spawn(part(2, 0.5, 0.3));
    swapped.spawn(part(1, 1.0, 0.3));
    assert_ne!(state_hash(&mut forward), state_hash(&mut swapped));
}

#[test]
fn the_hash_sees_the_last_bit() {
    let mut world = World::new();
    world.spawn(part(1, 0.5, 0.3));
    let before = state_hash(&mut world);
    let mut velocity = world.query::<&mut LinearVelocity>();
    let mut velocity = velocity.single_mut(&mut world).unwrap();
    velocity.x = f32::from_bits(velocity.x.to_bits() + 1);
    assert_ne!(state_hash(&mut world), before);
}

#[derive(Resource, Default)]
struct Steps(u32);

#[test]
fn run_for_stops_at_the_same_step_whatever_the_slicing() {
    for steps_per_update in [1, 7, 64, 100] {
        let mut app = headless_app();
        app.init_resource::<Steps>()
            .add_systems(FixedUpdate, |mut steps: ResMut<Steps>| steps.0 += 1);
        app.finish();
        app.cleanup();
        run_for(&mut app, 1.0, steps_per_update);
        assert_eq!(app.world().resource::<Steps>().0, 64, "{steps_per_update}");
        // Already there: nothing more runs.
        run_for(&mut app, 1.0, steps_per_update);
        assert_eq!(app.world().resource::<Steps>().0, 64, "{steps_per_update}");
    }
}

#[test]
fn a_snapshot_loads_every_housing_where_it_was_saved() {
    let mut original = snapshot_app(true);
    run_for(&mut original, 1.0, 8);
    let path = std::env::temp_dir()
        .join(format!("ch11_state_test_{}.ron", std::process::id()));
    save_state(original.world_mut(), &path, Keep::PosesAndVelocities);
    let mut restored = restore(&path);
    let _ = std::fs::remove_file(&path);
    let saved = positions(original.world_mut());
    assert_eq!(saved.len(), 9);
    // Before the first step: to the last bit.
    assert_eq!(positions(restored.world_mut()), saved);
    // The colliders and the grip's joint are rebuilt before it.
    assert!(still_held(restored.world_mut()));
}
