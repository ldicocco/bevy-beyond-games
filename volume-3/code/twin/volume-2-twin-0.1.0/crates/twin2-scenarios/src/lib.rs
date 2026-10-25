//! # twin2-scenarios: where the twin's line comes from
//!
//! Version 2 of the twin reads its line, the line's floor layout and its tag
//! map from files (Volume 2, Chapter 1), instead of building the line in
//! code. This crate holds:
//! - [`config`]: the file types (TOML for the line and the layout, CSV for
//!   the tag map), the checks that turn them into the core's `LineConfig`,
//!   the loading state (`AppState::Loading` to `Ready` or `Failed`), and
//!   following the files while the twin runs.
//!
//! - [`scenario`]: saved what-if scenarios (Volume 2, Chapter 3): saving the
//!   twin's state, loading it back as a new run, and branching runs from it.
//!
//! Usage: add `TwinCorePlugin::default()` (which starts in
//! `AppState::Loading`) and then `TwinScenariosPlugin`. The asset folder must
//! contain `plants/<plant>.assets.ron`, which names the plant's three files;
//! `twin2-app/assets` has the plants of the book.

pub mod config;
pub mod scenario;

use bevy::prelude::*;

/// Everything a consumer of this crate usually needs.
pub mod prelude {
    pub use crate::TwinScenariosPlugin;
    pub use crate::config::{LoadErrors, PlantChoice, PlantReloaded, Problems, TagMap};
    pub use crate::scenario::{
        FORMAT, ScenarioError, ScenarioFolder, ScenarioInfo, ScenarioPlugin, branch,
        load_scenario, newest_scenario, read_scenario, save_scenario, scenario_path,
    };
}

// ANCHOR: plugin
/// Loads the plant named `plant` and keeps the twin in step with its files,
/// and saves and loads scenarios (`ScenarioPlugin`). Requires
/// `TwinCorePlugin::default()` (added before this plugin), an `AssetPlugin`
/// and a `StatesPlugin`.
pub struct TwinScenariosPlugin {
    /// The plant's files are listed in `plants/<plant>.assets.ron`.
    pub plant: String,
    /// Replaces the seed of the line file, if set.
    pub seed: Option<u64>,
}

impl Plugin for TwinScenariosPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(config::ConfigPlugin {
            choice: config::PlantChoice {
                plant: self.plant.clone(),
                seed: self.seed,
            },
        })
        .add_plugins(scenario::ScenarioPlugin);
    }
}
// ANCHOR_END: plugin
