//! # ch01-data-formats: the shared code of Chapter 1's programs
//!
//! - [`files`]: the configuration files of a plant as Rust types (a line,
//!   its floor layout and its tag map), and the plugin that registers one
//!   generic `bevy_common_assets` loader per file type;
//! - [`plant`]: the checks that turn files that parse into a configuration
//!   that makes sense, and the comparison of two configurations that decides
//!   whether a change is patched in place or rebuilds the line.
//!
//! The programs are in `examples/`:
//! `cargo run -p ch01-data-formats --example ch01_line_formats` and
//! `cargo run -p ch01-data-formats --example ch01_loading_flow`.

pub mod files;
pub mod plant;
