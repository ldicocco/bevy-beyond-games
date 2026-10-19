//! Inspectors generated from reflection, around a small production cell
//! (Chapter 1).
//!
//! `cell` is the model and its simulation, `view` draws it in 3D. Neither
//! knows about the inspector. With the `inspector` feature (on by default),
//! `registration` teaches `bevy-inspector-egui` about the cell's types,
//! `widgets` adds widgets of our own, `panel` builds a station panel from
//! the crate's pieces, and `dev` adds the development windows.

pub mod cell;
pub mod view;

#[cfg(feature = "inspector")]
pub mod dev;
#[cfg(feature = "inspector")]
pub mod panel;
#[cfg(feature = "inspector")]
pub mod registration;
#[cfg(feature = "inspector")]
pub mod widgets;
