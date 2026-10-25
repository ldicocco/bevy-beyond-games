//! Shared code of Chapter 3's programs and tests.
//!
//! - [`line`]: a three-station line whose whole state can be saved: the
//!   model, its clock and its random streams.
//! - [`view`]: stack lights derived from the model, never saved.
//! - [`scenario`]: scenario files with a header, checked before anything is
//!   unloaded, and upgraded from older formats.

pub mod line;
pub mod scenario;
pub mod view;
