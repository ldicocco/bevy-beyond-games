// harness: headless
//! The `slim-headless` service compiled against the course's *full* Bevy.
//!
//! The source is literally the same file as `code/crates/slim-headless/src/server.rs`
//! (pulled in with `#[path]`). Only the Cargo features differ, which makes this
//! example the fair baseline for the build-time and binary-size comparison in
//! Chapter 28.
//!
//! Run with: `cargo run --example ch28_slim_full`

#[path = "../../crates/slim-headless/src/server.rs"]
mod server;

fn main() -> bevy::app::AppExit {
    server::run()
}
