//! The loading state of the twin (Volume 2, Chapter 1): which files make up
//! the plant, waiting for them, checking them, and moving the app on to
//! `AppState::Ready` or `AppState::Failed`.

use bevy::asset::io::AssetReaderError;
use bevy::asset::{AssetLoadError, UntypedAssetLoadFailedEvent};
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use bevy_asset_loader::prelude::*;
use bevy_common_assets::csv::LoadedCsv;
use iyes_progress::prelude::*;
use twin2_core::prelude::*;

use super::check::{Plant, Problems, check_plant};
use super::files::{LayoutFile, LineFile, TagRow};

// ANCHOR: collection
/// The files of one plant. The keys are resolved through the plant's
/// `.assets.ron` file (`plants/<plant>.assets.ron` in the asset folder).
/// They are `optional` because `bevy_asset_loader` 0.28 panics on a
/// required key that no file defines, which is what a misspelled plant name
/// would cause; optional keys let `check_plant_files` report it instead.
#[derive(AssetCollection, Resource)]
pub struct PlantFiles {
    #[asset(key = "line", optional)]
    pub line: Option<Handle<LineFile>>,
    #[asset(key = "layout", optional)]
    pub layout: Option<Handle<LayoutFile>>,
    #[asset(key = "tags", optional)]
    pub tags: Option<Handle<LoadedCsv<TagRow>>>,
}
// ANCHOR_END: collection

/// Settings of the loading flow, chosen by the application.
#[derive(Resource, Debug, Clone)]
pub struct PlantChoice {
    /// The plant's name: its files are listed in `plants/<plant>.assets.ron`.
    pub plant: String,
    /// Replaces the seed of the line file (a command-line option, say).
    pub seed: Option<u64>,
}

/// The asset storages that hold a plant's files, as one system parameter.
#[derive(SystemParam)]
pub struct PlantAssets<'w> {
    lines: Res<'w, Assets<LineFile>>,
    layouts: Res<'w, Assets<LayoutFile>>,
    tag_maps: Res<'w, Assets<LoadedCsv<TagRow>>>,
    choice: Res<'w, PlantChoice>,
}

impl PlantAssets<'_> {
    /// Checks the plant as its files are now. The handles in `PlantFiles`
    /// are strong and their assets loaded, so every file named is there.
    pub fn check(&self, files: &PlantFiles) -> Result<Plant, Problems> {
        let line = files.line.as_ref().and_then(|h| self.lines.get(h));
        let layout = files.layout.as_ref().and_then(|h| self.layouts.get(h));
        let tags = files.tags.as_ref().and_then(|h| self.tag_maps.get(h));
        let (Some(line), Some(layout), Some(tags)) = (line, layout, tags) else {
            let plant = &self.choice.plant;
            return Err(Problems(vec![format!(
                "plants/{plant}.assets.ron must name a `line`, a `layout` and a \
                 `tags` file"
            )]));
        };
        let mut plant = check_plant(line, layout, &tags.rows)?;
        if let Some(seed) = self.choice.seed {
            plant.line.seed = seed;
        }
        Ok(plant)
    }
}

/// What went wrong while loading, for the application to report when it
/// enters `AppState::Failed`.
#[derive(Resource, Debug, Default, Clone)]
pub struct LoadErrors(pub Vec<String>);

// ANCHOR: loading_state
pub(crate) fn add_loading_flow(app: &mut App, plant: &str) {
    app.add_loading_state(
        LoadingState::new(AppState::Loading)
            .on_failure_continue_to_state(AppState::Failed)
            .with_dynamic_assets_file::<StandardDynamicAssetCollection>(&format!(
                "plants/{plant}.assets.ron"
            ))
            .load_collection::<PlantFiles>(),
    )
    // `Ready` once every tracked task is done: the loading state's own, and
    // `check_plant`, which also decides between `Ready` and `Failed`.
    .add_plugins(
        ProgressPlugin::<AppState>::new()
            .with_state_transition(AppState::Loading, AppState::Ready),
    )
    .init_resource::<LoadErrors>()
    .add_systems(
        Update,
        (
            check_plant_files
                .track_progress_and_stop::<AppState>()
                .after(LoadingStateSystems(AppState::Loading)),
            collect_load_errors,
        )
            .run_if(in_state(AppState::Loading)),
    );
}

/// The last loading task: the files are in, but do they make sense
/// together? Done once the plant passed every check, when the core's
/// `LineConfig` is in place for `OnEnter(AppState::Ready)` to build.
fn check_plant_files(
    files: Option<Res<PlantFiles>>,
    assets: PlantAssets,
    mut errors: ResMut<LoadErrors>,
    mut next: ResMut<NextState<AppState>>,
    mut commands: Commands,
) -> Progress {
    let Some(files) = files else {
        return false.into();
    };
    match assets.check(&files) {
        Ok(plant) => {
            commands.insert_resource(plant.line);
            commands.insert_resource(plant.tags);
            true.into()
        }
        Err(problems) => {
            errors.0.extend(problems.0);
            next.set(AppState::Failed);
            false.into()
        }
    }
}
// ANCHOR_END: loading_state

/// `bevy_asset_loader` only says *that* a file failed; Bevy's failure
/// messages say which one and why.
fn collect_load_errors(
    mut failures: MessageReader<UntypedAssetLoadFailedEvent>,
    mut errors: ResMut<LoadErrors>,
) {
    for failure in failures.read() {
        let reason = match &failure.error {
            AssetLoadError::AssetReaderError(AssetReaderError::NotFound(_)) => {
                "file not found".to_string()
            }
            other => other.to_string(),
        };
        let error = format!("{}: {reason}", failure.path);
        // A missing file fails its own load and the loads that wait for it.
        if !errors.0.contains(&error) {
            errors.0.push(error);
        }
    }
}
