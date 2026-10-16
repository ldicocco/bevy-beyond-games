//! The workbench's views: what kinds of content it can show.
//!
//! A view is an identifier. What it draws is a function of the world
//! (`views::show`); where it appears is the layout's business (`layout`).

use serde::{Deserialize, Serialize};

// ANCHOR: view
/// Every kind of content the workbench can show. The layout stores these
/// values, so they are small, copyable and serializable, and carry no data.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum View {
    /// The 3D view of the cell.
    Scene,
    /// The stations, with their state and latest readings.
    Stations,
    /// Long trends of the selected station's sensors.
    Trends,
    /// Alarms, newest first. Version 1 of the layout format called it
    /// `Events`.
    #[serde(alias = "Events")]
    Alarms,
    /// What the workbench itself did: files, layouts, languages.
    Log,
}

impl View {
    pub const ALL: [View; 5] = [
        View::Scene,
        View::Stations,
        View::Trends,
        View::Alarms,
        View::Log,
    ];

    /// The id of the view's title in the translation files.
    pub fn title_id(self) -> &'static str {
        match self {
            View::Scene => "view-scene",
            View::Stations => "view-stations",
            View::Trends => "view-trends",
            View::Alarms => "view-alarms",
            View::Log => "view-log",
        }
    }
}
// ANCHOR_END: view
