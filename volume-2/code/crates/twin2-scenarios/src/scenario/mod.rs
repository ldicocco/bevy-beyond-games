//! Saved what-if scenarios (Volume 2, Chapter 3): saving the twin's state,
//! loading it back as a new run, and branching many runs from it.

mod branch;
mod file;
mod requests;

pub use branch::branch;
pub use file::{
    Document, DocumentEntity, FORMAT, OLDEST_FORMAT, ScenarioError, ScenarioInfo,
    load_scenario, read_scenario, save_scenario, structure_hash,
};
pub use requests::{ScenarioFolder, newest_scenario, scenario_path};

use bevy::prelude::*;
use moonshine_save::prelude::*;
use twin2_core::prelude::*;

// ANCHOR: scenario_plugin
/// Saving and loading scenarios. Works with `TwinCorePlugin`, or with
/// `TwinModelPlugin` alone (a tool that only inspects scenarios), and needs
/// an `AssetPlugin`: `moonshine-save`'s load asks for the `AssetServer`.
pub struct ScenarioPlugin;

impl Plugin for ScenarioPlugin {
    fn build(&self, app: &mut App) {
        // The model's entities are saved because of what they are. The core
        // does not know `moonshine-save`: `Save` is required from here.
        app.register_required_components::<ProductionLine, Save>()
            .register_required_components::<Station, Save>()
            .register_required_components::<Conveyor, Save>()
            .register_required_components::<Part, Save>()
            .register_type::<ScenarioInfo>()
            .init_resource::<ScenarioFolder>()
            // moonshine-save's own observers, exactly one of each.
            .add_observer(save_on_default_event)
            .add_observer(load_on_default_event)
            // The twin's requests, from buttons, keys, scripts and BRP.
            .add_observer(requests::perform_save)
            .add_observer(requests::perform_load);
    }
}
// ANCHOR_END: scenario_plugin
