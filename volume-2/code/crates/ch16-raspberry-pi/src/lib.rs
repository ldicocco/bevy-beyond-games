//! Chapter 16, Raspberry Pi at the Edge: the code the chapter's programs
//! share.
//!
//! - [`tags`]: the columns of Chapter 6's tag map that a gateway needs;
//! - [`clock`]: a device's clock mapped onto the local one (Chapter 6's rule);
//! - [`json`]: Chapter 13's JSON value messages;
//! - [`node`]: what a publication of one of Chapter 14's nodes means;
//! - [`gateway`]: the gateway's translation from node messages to JSON;
//! - [`shadow`]: the edge twin's model of the bench, and its drift alarm;
//! - [`can`]: CAN addresses in the tag map, and decoding frames by them;
//! - [`sim`]: for readers without boards: a simulated node running Chapter
//!   14's logic and MQTT session, a stand-in for its operator panel, a
//!   simulated SHT40, and a broker in the process.
//!
//! The crate builds a slim Bevy (see `Cargo.toml`), so it does not depend on
//! the twin's crates or on Chapter 14's, which use the workspace's full Bevy.

pub mod can;
pub mod clock;
pub mod gateway;
pub mod json;
pub mod node;
pub mod shadow;
pub mod sim;
pub mod tags;

/// The tag map of Chapter 14's bench, also in `assets/bench.tags.csv`.
pub const BENCH_TAGS: &str = include_str!("../assets/bench.tags.csv");

/// Seconds since the Unix epoch, from the system's real-time clock.
pub fn unix_now_s() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("the clock is after 1970")
        .as_secs_f64()
}
