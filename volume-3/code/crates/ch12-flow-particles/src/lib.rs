//! Flow visualization with GPU particles (Chapter 12).
//!
//! The models (`cylinder`, `room`) and the field formula (`field`) are plain
//! Rust, testable without a GPU. `effects` builds Hanabi effects from them;
//! `colormap` gives the particles, the arrows and the legends one color map.

pub mod colormap;
pub mod cylinder;
pub mod effects;
pub mod field;
pub mod room;
