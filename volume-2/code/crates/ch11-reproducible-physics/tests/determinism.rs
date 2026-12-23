//! The belt scene is reproducible on one machine: twice the same, whatever
//! the slicing of steps into updates, and only a shared stream changes it;
//! and it loses no part.

use avian3d::prelude::Position;
use bevy::prelude::*;
use ch11_reproducible_physics::{
    BELT_TOP, BeltScene, Feeder, SensorStream, Serial, Station, Variant, headless_app,
    run_for, state_hash,
};

fn scene() -> App {
    scene_with(Variant::default())
}

fn scene_with(variant: Variant) -> App {
    let mut app = headless_app();
    app.add_plugins(BeltScene(variant));
    app.finish();
    app.cleanup();
    app
}

// ANCHOR: twice_test
#[test]
fn twice_the_same_whatever_the_slicing() {
    let mut hashes = Vec::new();
    for steps_per_update in [1, 1, 7, 64] {
        let mut app = scene();
        run_for(&mut app, 20.0, steps_per_update);
        hashes.push(state_hash(app.world_mut()));
    }
    assert!(hashes.iter().all(|h| *h == hashes[0]), "{hashes:x?}");
}
// ANCHOR_END: twice_test

// ANCHOR: invariants_test
#[test]
fn no_part_is_lost_and_none_leaves_the_belt() {
    let mut app = scene();
    for second in 1..=60 {
        run_for(&mut app, f64::from(second), 1);
        let world = app.world_mut();
        let released = world.resource::<Feeder>().released;
        let taken = world.resource::<Station>().taken;
        let mut parts = world.query_filtered::<&Position, With<Serial>>();
        let on_belt: Vec<Vec3> = parts.iter(world).map(|p| p.0).collect();
        // Conservation: every part released is on the belt or taken.
        assert_eq!(released, taken + on_belt.len() as u32);
        for p in on_belt {
            // On the belt, between its guides, and not sunk into it.
            assert!(p.y > BELT_TOP + 0.035 && p.y < BELT_TOP + 0.05, "{p}");
            assert!(p.z.abs() < 0.08, "{p}");
        }
    }
}
// ANCHOR_END: invariants_test

/// What `ch11_twice` found, kept checked: the static scene spawned in
/// reverse order and a sensor with a stream of its own leave the state
/// alone; a sensor that draws from the feeder's stream does not.
#[test]
fn only_a_shared_stream_changes_the_state() {
    let hash = |variant: Variant| {
        let mut app = scene_with(variant);
        run_for(&mut app, 20.0, 1);
        state_hash(app.world_mut())
    };
    let base = hash(Variant::default());
    let reversed = Variant {
        reversed: true,
        ..Variant::default()
    };
    assert_eq!(hash(reversed), base, "the static scene in reverse order");
    let sensor = |stream| Variant {
        sensor: Some(stream),
        ..Variant::default()
    };
    assert_eq!(
        hash(sensor(SensorStream::Own)),
        base,
        "a sensor's own stream"
    );
    assert_ne!(
        hash(sensor(SensorStream::Feeders)),
        base,
        "the feeder's stream"
    );
}
