//! The twin's random streams (Volume 2, Chapter 2).
//!
//! Every source of randomness has a stream of its own: each station draws
//! its cycle times, quality checks, failures and repairs from four separate
//! generators. A stream's seed depends only on the run seed of the line
//! configuration, the name of its owner (a station, a sensor tag) and its
//! purpose, so that adding a station to the line leaves the streams of every
//! other station unchanged, and a change at one source does not shift the
//! numbers of another (common random numbers).
//!
//! The generator is `bevy_prng`'s `ChaCha8Rng`: the algorithm of Volume 1,
//! as a component that derives `Reflect` and serializes its whole state, so a
//! saved scenario continues every stream where it was saved (Chapter 3).
//! None of these components carries a seed component (`RngSeed`): loading a
//! seed would rebuild its generator from the seed and restart the stream.

use bevy::prelude::*;
use rand::{RngExt, SeedableRng};

pub use bevy_rand::prelude::ChaCha8Rng;

// ANCHOR: stream_seed
/// The seed of one named stream: a function of the run seed, the owner's name
/// and the purpose of the stream, and of nothing else.
pub fn stream_seed(run_seed: u64, owner: &str, purpose: &str) -> u64 {
    // The separator below keeps ("Mill/a", "b") and ("Mill", "a/b") apart
    // only if owners' names never contain it.
    debug_assert!(!owner.contains('/'), "a stream owner's name contains '/'");
    // FNV-1a, 64 bit: a fixed, documented hash. `std`'s `DefaultHasher` is
    // not guaranteed to produce the same values in the next Rust release.
    const OFFSET_BASIS: u64 = 0xcbf2_9ce4_8422_2325;
    const PRIME: u64 = 0x0000_0100_0000_01b3;
    run_seed
        .to_le_bytes()
        .into_iter()
        .chain(owner.bytes())
        .chain("/".bytes())
        .chain(purpose.bytes())
        .fold(OFFSET_BASIS, |hash, byte| {
            (hash ^ u64::from(byte)).wrapping_mul(PRIME)
        })
}

/// A generator for one named stream.
pub fn stream_rng(run_seed: u64, owner: &str, purpose: &str) -> ChaCha8Rng {
    ChaCha8Rng::seed_from_u64(stream_seed(run_seed, owner, purpose))
}

/// The 32-byte seed of a run's global generator, expanded from the run seed.
pub fn global_seed(run_seed: u64) -> [u8; 32] {
    ChaCha8Rng::seed_from_u64(run_seed).random()
}
// ANCHOR_END: stream_seed

/// The purposes of the twin's streams, the last part of each stream's name.
pub mod purpose {
    pub const CYCLE_TIME: &str = "cycle_time";
    pub const QUALITY: &str = "quality";
    pub const FAILURE: &str = "failure";
    pub const REPAIR: &str = "repair";
    /// The measurement noise of a simulated sensor (Chapter 6).
    pub const NOISE: &str = "noise";
    /// The due dates of the parts a station releases (Chapter 4).
    pub const ORDERS: &str = "orders";
}

// ANCHOR: station_streams
/// A station's processing times.
#[derive(Component, Reflect, Clone, Debug, PartialEq, Deref, DerefMut)]
#[reflect(Component)]
#[type_path = "twin"]
pub struct CycleTimeRng(pub ChaCha8Rng);

/// A station's quality check: scrapped or good.
#[derive(Component, Reflect, Clone, Debug, PartialEq, Deref, DerefMut)]
#[reflect(Component)]
#[type_path = "twin"]
pub struct QualityRng(pub ChaCha8Rng);

/// A station's operating time between failures.
#[derive(Component, Reflect, Clone, Debug, PartialEq, Deref, DerefMut)]
#[reflect(Component)]
#[type_path = "twin"]
pub struct FailureRng(pub ChaCha8Rng);

/// A station's repair times.
#[derive(Component, Reflect, Clone, Debug, PartialEq, Deref, DerefMut)]
#[reflect(Component)]
#[type_path = "twin"]
pub struct RepairRng(pub ChaCha8Rng);

/// The due dates of the parts the first station releases (Volume 2,
/// Chapter 4). Drawn only when the line gives parts due dates, so a line
/// without them draws exactly the numbers it drew before.
#[derive(Component, Reflect, Clone, Debug, PartialEq, Deref, DerefMut)]
#[reflect(Component)]
#[type_path = "twin"]
pub struct OrdersRng(pub ChaCha8Rng);

/// The four streams of a station, keyed on the run seed and its name.
#[derive(Bundle, Clone, Debug)]
pub struct StationStreams {
    pub cycle_time: CycleTimeRng,
    pub quality: QualityRng,
    pub failure: FailureRng,
    pub repair: RepairRng,
}

impl StationStreams {
    /// The streams of the station named `station` in the run `run_seed`.
    pub fn new(run_seed: u64, station: &str) -> Self {
        let stream = |purpose| stream_rng(run_seed, station, purpose);
        Self {
            cycle_time: CycleTimeRng(stream(purpose::CYCLE_TIME)),
            quality: QualityRng(stream(purpose::QUALITY)),
            failure: FailureRng(stream(purpose::FAILURE)),
            repair: RepairRng(stream(purpose::REPAIR)),
        }
    }
}
// ANCHOR_END: station_streams

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_seed_hash_is_stable() {
        // Pinned values: if the hash ever changed, every stored result would
        // silently stop being reproducible. Chapter 2's `ch02-randomness`
        // crate defines the same function and pins the same value.
        assert_eq!(stream_seed(0, "", ""), 0xe604_a73a_2490_689e);
        assert_ne!(
            stream_seed(42, "Mill", purpose::CYCLE_TIME),
            stream_seed(42, "Mill", purpose::FAILURE)
        );
    }

    #[test]
    #[cfg(debug_assertions)]
    #[should_panic(expected = "contains '/'")]
    fn an_owner_name_with_the_separator_is_refused() {
        stream_seed(42, "Mill/a", "b");
    }
}
