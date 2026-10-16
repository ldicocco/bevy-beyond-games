//! A docked workbench around a small production cell (Chapter 2).
//!
//! The views (`view`, `views`) are kept apart from the layout (`layout`):
//! views are functions that draw from the world, the layout is the user's
//! arrangement of them, saved between runs. `dock` shows the views with
//! `egui_dock`, `tiles` with `egui_tiles`. The 3D view is a Bevy camera
//! fitted to its tab (`scene`); trends reduce long histories to what the
//! plot can show (`trend`); `files` opens native dialogs with `rfd`;
//! `i18n` localizes the tool with Fluent.

pub mod cell;
pub mod dock;
pub mod files;
pub mod i18n;
pub mod layout;
pub mod scene;
pub mod tiles;
pub mod trend;
pub mod view;
pub mod views;
