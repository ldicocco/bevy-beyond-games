//! The plant's configuration files (Volume 2, Chapter 1): their types, the
//! checks, the loading state, and following the files while the twin runs.

mod check;
mod files;
mod loading;
mod reload;

pub use check::{Plant, Problems, TagMap, check_plant};
pub use files::{
    ConveyorFile, FloorPosition, LayoutFile, LineFile, PlantFilesPlugin, SignalKind,
    StationFile, TagRow,
};
pub use loading::{LoadErrors, PlantAssets, PlantChoice, PlantFiles};
pub use reload::PlantReloaded;

use bevy::prelude::*;
use twin2_core::prelude::AppState;

/// Loads the plant's configuration in `AppState::Loading` and follows its
/// files in `AppState::Ready`.
pub struct ConfigPlugin {
    pub choice: PlantChoice,
}

impl Plugin for ConfigPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(PlantFilesPlugin)
            .insert_resource(self.choice.clone())
            .add_message::<PlantReloaded>()
            .add_systems(
                Update,
                reload::follow_plant_files.run_if(in_state(AppState::Ready)),
            );
        loading::add_loading_flow(app, &self.choice.plant);
    }
}
