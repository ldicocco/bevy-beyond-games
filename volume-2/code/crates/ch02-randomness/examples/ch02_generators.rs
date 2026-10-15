// harness: headless
//! A tour of `bevy_rand`: the global generator as an entity, generators and
//! seeds as components, forking, reseeding and linked generators; then the
//! algorithms of `bevy_prng` side by side.
//!
//! Demonstrates: EntropyPlugin, GlobalRng, RngSeed, ForkableSeed, RngEntity,
//! RngEntityCommandsExt (reseed, link_target_rngs, reseed_linked), and the
//! state size and serialization of each algorithm.
//!
//! Run with: `cargo run -p ch02-randomness --example ch02_generators`

use bevy::ecs::system::RunSystemOnce;
use bevy::prelude::*;
use bevy_prng::EntropySource;
use bevy_rand::prelude::*;
use ch02_randomness::seeds::global_seed;
use rand::RngExt;

/// Marks the stations of this tour.
#[derive(Component)]
struct Station;

fn main() {
    // ANCHOR: app
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        // Registers the algorithm and spawns the global generator, seeded
        // from run seed 42. Without `with_seed`, every run gets a random seed.
        EntropyPlugin::<ChaCha8Rng>::with_seed(global_seed(42)),
    ));
    // ANCHOR_END: app
    let world = app.world_mut();

    println!("== the global generator ==");
    world.run_system_once(draw_from_global).unwrap();

    println!("\n== stations with forked seeds ==");
    world.run_system_once(spawn_stations).unwrap();
    world.run_system_once(show_stations).unwrap();

    println!("\n== reseeding replays a stream ==");
    world.run_system_once(draw_from_mill).unwrap();
    world.run_system_once(reseed_mill).unwrap();
    world.run_system_once(draw_from_mill).unwrap();

    println!("\n== linked generators: one new run seed reseeds every station ==");
    world.run_system_once(link_stations).unwrap();
    world.run_system_once(show_stations).unwrap();
    world.run_system_once(next_replication).unwrap();
    world.run_system_once(show_stations).unwrap();

    println!("\n== the algorithms ==");
    println!(
        "{:<20} {:>6} {:>6} {:>9}  {:<4} JSON",
        "algorithm", "state", "seed", "postcard", "RON"
    );
    describe::<ChaCha8Rng>("ChaCha8Rng");
    describe::<WyRand>("WyRand");
    describe::<Xoshiro256PlusPlus>("Xoshiro256PlusPlus");
    describe::<Pcg64>("Pcg64");
}

// ANCHOR: global
/// The global generator is an entity: reach it with `Single` and a filter.
fn draw_from_global(mut global: Single<&mut ChaCha8Rng, With<GlobalRng>>) {
    let draws: Vec<String> = (0..3)
        .map(|_| format!("{:.4}", global.random::<f64>()))
        .collect();
    println!(
        "three numbers from the global generator: {}",
        draws.join(", ")
    );
}
// ANCHOR_END: global

// ANCHOR: spawn_stations
/// Each station receives a seed drawn from the global generator. Inserting an
/// `RngSeed` makes its hook insert the generator itself.
fn spawn_stations(
    mut commands: Commands,
    mut global: Single<&mut ChaCha8Rng, With<GlobalRng>>,
) {
    for name in ["Saw", "Mill", "Drill"] {
        commands.spawn((Name::new(name), Station, global.fork_seed()));
    }
}
// ANCHOR_END: spawn_stations

// ANCHOR: show_stations
/// Seeds are data you can print and save; a generator's state is not shown.
fn show_stations(
    stations: Query<(&Name, &RngSeed<ChaCha8Rng>, &ChaCha8Rng), With<Station>>,
) {
    for (name, seed, rng) in &stations {
        println!("{name:<6} seed {}  {rng:?}", short(seed));
    }
}
// ANCHOR_END: show_stations

/// The first eight bytes of a seed, in hexadecimal.
fn short(seed: &RngSeed<ChaCha8Rng>) -> String {
    let bytes: Vec<String> = seed[..8].iter().map(|b| format!("{b:02x}")).collect();
    format!("{}...", bytes.concat())
}

// ANCHOR: replay
fn draw_from_mill(mut stations: Query<(&Name, &mut ChaCha8Rng), With<Station>>) {
    for (name, mut rng) in &mut stations {
        if name.as_str() == "Mill" {
            let draws: [u32; 3] = rng.random();
            println!("Mill draws {draws:?}");
        }
    }
}

/// Reinserting a seed restarts the generator from that seed.
fn reseed_mill(
    mut commands: Commands,
    stations: Query<(&Name, RngEntity<ChaCha8Rng>), With<Station>>,
) {
    for (name, entity) in &stations {
        if name.as_str() == "Mill" {
            commands.rng_entity(&entity).reseed(entity.clone_seed());
            println!("Mill reseeded with its own seed");
        }
    }
}
// ANCHOR_END: replay

// ANCHOR: links
/// Makes the global generator the source of every station's seed, and pushes
/// a fresh seed to each station, in the order of the links.
fn link_stations(
    mut global: GlobalRngEntity<ChaCha8Rng>,
    stations: Query<Entity, With<Station>>,
) {
    let stations: Vec<Entity> = stations.iter().collect();
    global
        .rng_commands()
        .link_target_rngs(&stations)
        .reseed_linked();
    println!("after linking the stations to the global generator:");
}

/// A new run seed for the global generator. Its generator is reinserted, an
/// observer notices the links and reseeds every linked station.
fn next_replication(mut global: GlobalRngEntity<ChaCha8Rng>) {
    global.rng_commands().reseed(global_seed(43));
    println!("after reseeding the global generator with run seed 43:");
}
// ANCHOR_END: links

// ANCHOR: describe
/// Size of the state and of the seed, and whether the generator survives a
/// round trip through three serialization formats in the middle of a stream.
fn describe<R>(name: &str)
where
    R: EntropySource + serde::Serialize + serde::de::DeserializeOwned,
{
    let mut rng = R::seed_from_u64(1);
    let _: [u64; 5] = rng.random();
    let postcard = postcard::to_stdvec(&rng).expect("postcard");
    let ron_ok = ron::to_string(&rng)
        .ok()
        .and_then(|text| ron::from_str::<R>(&text).ok())
        .is_some_and(|back| back == rng);
    let json_ok = serde_json::to_string(&rng)
        .ok()
        .and_then(|text| serde_json::from_str::<R>(&text).ok())
        .is_some_and(|back| back == rng);
    let yes_no = |ok: bool| if ok { "yes" } else { "no" };
    println!(
        "{name:<20} {:>4} B {:>4} B {:>7} B  {:<4} {}",
        size_of::<R>(),
        size_of::<R::Seed>(),
        postcard.len(),
        yes_no(ron_ok),
        yes_no(json_ok),
    );
}
// ANCHOR_END: describe
