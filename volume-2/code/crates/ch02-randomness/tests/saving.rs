//! Generators in a saved world: what survives a round trip through Bevy's
//! world serialization (RON), the mechanism `moonshine-save` builds on
//! (Chapter 3).

use std::any::TypeId;

use bevy::asset::{AssetPath, LoadFromPath, UntypedHandle};
use bevy::prelude::*;
use bevy::world_serialization::{DynamicWorldBuilder, serde::WorldDeserializer};
use bevy_rand::prelude::*;
use ch02_randomness::line::CycleTimeRng;
use ch02_randomness::seeds::{global_seed, stream_rng};
use rand::{Rng, SeedableRng};
use serde::de::DeserializeSeed;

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

fn app() -> App {
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        EntropyPlugin::<ChaCha8Rng>::with_seed(global_seed(1)),
    ));
    app.register_type::<CycleTimeRng>();
    app
}

/// Saves one entity as RON text, optionally without its `RngSeed`, loads it
/// into a fresh app and returns that app and the loaded entity.
fn round_trip(source: &World, entity: Entity, keep_seed: bool) -> (App, Entity) {
    let registry = source.resource::<AppTypeRegistry>().clone();
    let text = {
        let registry = registry.read();
        let mut builder = DynamicWorldBuilder::from_world(source, &registry);
        if !keep_seed {
            builder = builder.deny_component::<RngSeed<ChaCha8Rng>>();
        }
        builder
            .extract_entity(entity)
            .build()
            .serialize(&registry)
            .unwrap()
    };

    let mut target = app();
    let loaded = {
        let registry = target.world().resource::<AppTypeRegistry>().clone();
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
    loaded
        .write_to_world(target.world_mut(), &mut entity_map)
        .unwrap();
    target.world_mut().flush();
    let copy = entity_map[&entity];
    (target, copy)
}

// ANCHOR: saving_test
#[test]
fn generators_continue_where_they_were_saved() {
    let mut source = app();
    let station = source
        .world_mut()
        .spawn((
            RngSeed::<ChaCha8Rng>::from_seed([3; 32]),
            CycleTimeRng(stream_rng(1, "Mill", "cycle_time")),
        ))
        .id();
    source.world_mut().flush(); // the seed's hook inserts the ChaCha8Rng
    let mut entity = source.world_mut().entity_mut(station);
    for _ in 0..10 {
        entity.get_mut::<ChaCha8Rng>().unwrap().next_u64();
        entity.get_mut::<CycleTimeRng>().unwrap().next_u64();
    }
    let world = source.world();
    let generator = world.get::<ChaCha8Rng>(station).unwrap();
    let purpose_stream = world.get::<CycleTimeRng>(station).unwrap();

    // With its seed, the generator is rebuilt from the seed when it is loaded:
    // the stream starts over.
    let (loaded, copy) = round_trip(world, station, true);
    let restarted = ChaCha8Rng::from_seed([3; 32]);
    assert_eq!(loaded.world().get::<ChaCha8Rng>(copy), Some(&restarted));
    // A purpose stream has no seed component, and continues where it was.
    assert_eq!(
        loaded.world().get::<CycleTimeRng>(copy).unwrap().0,
        purpose_stream.0
    );

    // Without its seed, the generator continues where it was, too.
    let (loaded, copy) = round_trip(world, station, false);
    assert_eq!(loaded.world().get::<ChaCha8Rng>(copy), Some(generator));
}
// ANCHOR_END: saving_test

#[test]
fn chacha_state_needs_a_format_with_byte_strings() {
    let mut rng = ChaCha8Rng::seed_from_u64(5);
    rng.next_u64();
    // RON and postcard round-trip the 49-byte state (seed, stream, position).
    let ron_text = ron::to_string(&rng).unwrap();
    assert_eq!(ron::from_str::<ChaCha8Rng>(&ron_text).unwrap(), rng);
    let bytes = postcard::to_stdvec(&rng).unwrap();
    assert_eq!(postcard::from_bytes::<ChaCha8Rng>(&bytes).unwrap(), rng);
    // serde_json writes the bytes as an array of numbers and cannot read it back.
    let json = serde_json::to_string(&rng).unwrap();
    assert!(serde_json::from_str::<ChaCha8Rng>(&json).is_err());
}
