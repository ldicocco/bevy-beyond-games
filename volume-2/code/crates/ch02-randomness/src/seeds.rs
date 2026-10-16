//! Seeds that depend on names, not on the order in which streams are created.

use bevy_rand::prelude::ChaCha8Rng;
use rand::{RngExt, SeedableRng};

// ANCHOR: stream_seed
/// The seed of one named stream: a function of the run seed, the owner's name
/// (a station, a sensor tag) and the purpose of the stream, and of nothing else.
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
// ANCHOR_END: stream_seed

// ANCHOR: global_seed
/// The 32-byte seed of a run's global generator, expanded from the run seed.
pub fn global_seed(run_seed: u64) -> [u8; 32] {
    ChaCha8Rng::seed_from_u64(run_seed).random()
}
// ANCHOR_END: global_seed

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seeds_depend_on_every_part_of_the_name() {
        let base = stream_seed(42, "Mill", "cycle_time");
        assert_eq!(base, stream_seed(42, "Mill", "cycle_time"));
        assert_ne!(base, stream_seed(43, "Mill", "cycle_time"));
        assert_ne!(base, stream_seed(42, "Drill", "cycle_time"));
        assert_ne!(base, stream_seed(42, "Mill", "failure"));
    }

    #[test]
    fn the_hash_is_stable() {
        // Pinned values: if the hash ever changed, every stored result would
        // silently stop being reproducible.
        assert_eq!(stream_seed(0, "", ""), 0xe604_a73a_2490_689e);
    }
}
