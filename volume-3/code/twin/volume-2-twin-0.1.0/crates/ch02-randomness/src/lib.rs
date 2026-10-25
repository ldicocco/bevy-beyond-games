//! Shared code of Chapter 2's programs and tests.
//!
//! - [`seeds`]: seeds derived from a run seed and a stream's name.
//! - [`line`]: a small production line whose stations draw from one random
//!   stream per purpose, built with `bevy_rand`.
//! - [`stats`]: the statistics for comparing stochastic models (confidence
//!   intervals, Welch's interval for a difference, an equivalence test).

pub mod line;
pub mod seeds;
pub mod stats;
