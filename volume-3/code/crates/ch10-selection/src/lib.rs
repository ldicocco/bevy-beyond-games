//! Selection and highlighting (Chapter 10).
//!
//! A machine's state, hover, selection, alarm and status, and the
//! highlight derived from it (`highlight`); the channels that draw it
//! without outlines (`channels`), and with them (`outlines`); the box
//! around a machine made of parts (`bounds`); click and box selection
//! (`select`); mesh or collider picking, and what each costs (`picking`);
//! the machines of the chapter's programs, built in memory from Chapter
//! 7's samples (`models`).

pub mod bounds;
pub mod channels;
pub mod highlight;
pub mod models;
pub mod outlines;
pub mod picking;
pub mod select;

pub use channels::{ChannelsPlugin, HoverStyle, MachineMaterial};
pub use highlight::{
    Alarm, AlarmMark, Highlight, HighlightPlugin, Level, Machine, Selected, Status,
};
pub use outlines::OutlinesPlugin;
pub use picking::{
    PickingCost, PickingCostPlugin, PickingMode, TimedMeshPickingPlugin,
};
pub use select::{SelectPlugin, SelectionBox};
