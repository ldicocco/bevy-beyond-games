//! The workbench's views: what kinds of content it can show (Chapter 2).

use serde::{Deserialize, Serialize};

// ANCHOR: view
/// Every kind of content the workbench can show. The layout stores these
/// values, so they carry no data.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum View {
    /// The 3D view of the line.
    Scene,
    /// The stations, with their status and figures.
    Stations,
    /// Throughput, work in progress and the belts' loads over time.
    Trends,
    /// The stations' alarms, and the line's alarm log.
    Alarms,
    /// The selected station's components (Chapter 1).
    Inspector,
    /// The selected station's sensors and actuators, with their quality.
    Signals,
    /// The commands this workbench sent, and what came of them.
    Desk,
    /// The whole world, for developers (feature `dev-tools`).
    Developer,
    /// A recording of the signals on a timeline (Chapter 16).
    Recording,
    /// The line as a 2D drawing (feature `schematic`, Chapters 8 and 9).
    Schematic,
}

impl View {
    pub const ALL: [View; 10] = [
        View::Scene,
        View::Schematic,
        View::Stations,
        View::Trends,
        View::Alarms,
        View::Inspector,
        View::Signals,
        View::Desk,
        View::Recording,
        View::Developer,
    ];

    /// The id of the view's title in the translation files.
    pub fn title_id(self) -> &'static str {
        match self {
            View::Scene => "view-scene",
            View::Stations => "view-stations",
            View::Trends => "view-trends",
            View::Alarms => "view-alarms",
            View::Inspector => "view-inspector",
            View::Signals => "view-signals",
            View::Desk => "view-desk",
            View::Developer => "view-developer",
            View::Recording => "view-recording",
            View::Schematic => "view-schematic",
        }
    }

    /// Whether this build has the view.
    pub fn available(self) -> bool {
        (self != View::Developer || cfg!(feature = "dev-tools"))
            && (self != View::Schematic || cfg!(feature = "schematic"))
    }
}
// ANCHOR_END: view
