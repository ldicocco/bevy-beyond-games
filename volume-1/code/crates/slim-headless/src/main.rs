// harness: headless
//! A headless Bevy service built against a trimmed-down Bevy (Chapter 28).
//!
//! Compare `Cargo.toml` here with the course's workspace dependency: same
//! engine, a fraction of the crates. The program itself is in `server.rs`.
//!
//! Run with: `cargo run -p slim-headless --release`

mod server;

fn main() -> bevy::app::AppExit {
    server::run()
}
