//! The Sparkplug example's session rules, without a broker: its topics and
//! payloads (`spb.rs`) and its host's handling of births and data
//! (`host.rs`). The tests are in those files, which this crate compiles as
//! its own modules, so that `cargo test` runs them, not only
//! `cargo test --examples`.

#[path = "../examples/ch13_sparkplug/spb.rs"]
mod spb;

#[path = "../examples/ch13_sparkplug/host.rs"]
mod host;
