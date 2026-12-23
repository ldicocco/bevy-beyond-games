//! Maps, grids and large worlds (Chapter 11).
//!
//! `precision` measures how far `f32` reaches and implements the remedies
//! that need no crate: a local origin with `f64` site coordinates, and the
//! cell-and-offset idea behind a floating origin. `epidemic` and `floor` are
//! plain Rust models, testable without Bevy's renderer; `tiles` puts them on
//! `bevy_ecs_tilemap` maps and turns a cursor position into a tile.
//! `site_map` places web map tiles around a local origin and asks a tile
//! server for them the way its usage policy wants.

pub mod epidemic;
pub mod floor;
pub mod precision;
pub mod site_map;
pub mod tiles;
