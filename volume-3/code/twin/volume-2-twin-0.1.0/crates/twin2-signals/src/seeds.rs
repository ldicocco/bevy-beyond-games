//! Seeds keyed on names (Chapter 2): the stream of a simulated sensor
//! depends on the run seed, the sensor's tag and the purpose `noise`, and
//! on nothing else, so adding a sensor leaves every other stream alone.
//!
//! The function is Chapter 2's `stream_seed`, with the same pinned value; a
//! generic layer cannot depend on the chapter's crate or on `twin2-core`.

use bevy_rand::prelude::ChaCha8Rng;
use rand::SeedableRng;

/// The seed of one named stream: FNV-1a over the run seed, the owner's name
/// and the purpose. A fixed, documented hash, unlike `DefaultHasher`.
pub fn stream_seed(run_seed: u64, owner: &str, purpose: &str) -> u64 {
    // The separator below keeps ("Mill/a", "b") and ("Mill", "a/b") apart
    // only if owners' names never contain it.
    debug_assert!(!owner.contains('/'), "a stream owner's name contains '/'");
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_hash_is_chapter_2s() {
        assert_eq!(stream_seed(0, "", ""), 0xe604_a73a_2490_689e);
    }

    #[test]
    #[cfg(debug_assertions)]
    #[should_panic(expected = "contains '/'")]
    fn an_owner_name_with_the_separator_is_refused() {
        stream_seed(0, "line1/mill.spindle_temp", "noise");
    }
}
