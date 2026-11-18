//! Shared code of Chapter 4's programs and tests.
//!
//! - [`control`]: the interface between a plant and its control: questions,
//!   decisions, controllers, and the built-in rules.
//! - [`host`]: rules in Lua and Rune as controllers, behind a narrow door.
//! - [`shop`]: three mills and a shared CMM, for dispatching rules.
//! - [`fleet`]: machines that wear out, for maintenance rules.
//! - [`batch`]: one app per run, runs on worker threads.

pub mod batch;
pub mod control;
pub mod fleet;
pub mod host;
pub mod shop;
