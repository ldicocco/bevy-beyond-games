//! The loading flow: the application states, the asset collection, the
//! loading state and its last task, which checks the files.

use bevy::asset::AssetLoadError;
use bevy::asset::UntypedAssetLoadFailedEvent;
use bevy::asset::io::AssetReaderError;
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use bevy_asset_loader::prelude::*;
use bevy_common_assets::csv::LoadedCsv;
use ch01_data_formats::files::{LayoutFile, LineFile, PlantFilesPlugin, TagRow};
use ch01_data_formats::plant::{PlantConfig, Problems};
use iyes_progress::prelude::*;

// ANCHOR: app_state
/// What the application is doing about its configuration. This belongs to
/// the process: it is never saved, and never shared with other processes.
#[derive(States, Default, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AppState {
    #[default]
    Loading,
    Ready,
    Failed,
}
// ANCHOR_END: app_state

// ANCHOR: collection
/// The files of one plant. The keys are resolved through a `.assets.ron`
/// file, so the same program can load another plant.
#[derive(AssetCollection, Resource)]
pub struct PlantFiles {
    #[asset(key = "line")]
    pub line: Handle<LineFile>,
    #[asset(key = "layout")]
    pub layout: Handle<LayoutFile>,
    #[asset(key = "tags")]
    pub tags: Handle<LoadedCsv<TagRow>>,
}
// ANCHOR_END: collection

/// The configuration the line runs with: the last one that passed the
/// checks. Everything after loading reads this, never the files.
#[derive(Resource)]
pub struct CurrentPlant(pub PlantConfig);

/// The asset storages that hold a plant's files, as one system parameter.
#[derive(SystemParam)]
pub struct PlantAssets<'w> {
    lines: Res<'w, Assets<LineFile>>,
    layouts: Res<'w, Assets<LayoutFile>>,
    tag_maps: Res<'w, Assets<LoadedCsv<TagRow>>>,
}

impl PlantAssets<'_> {
    /// Checks the plant as its files are now. The handles in `PlantFiles`
    /// are strong and their assets loaded, so every file is there.
    pub fn check(&self, files: &PlantFiles) -> Result<PlantConfig, Problems> {
        let line = self.lines.get(&files.line).unwrap();
        let layout = self.layouts.get(&files.layout).unwrap();
        let tags = &self.tag_maps.get(&files.tags).unwrap().rows;
        PlantConfig::check(line, layout, tags)
    }
}

/// What went wrong while loading, for the `Failed` state to report.
#[derive(Resource, Default)]
struct LoadErrors(Vec<String>);

pub struct LoadingFlowPlugin {
    /// The `.assets.ron` file that names the plant's files.
    pub plant_file: String,
}

// ANCHOR: loading_state
impl Plugin for LoadingFlowPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(PlantFilesPlugin)
            .init_state::<AppState>()
            .add_loading_state(
                LoadingState::new(AppState::Loading)
                    // A file that cannot be read or parsed ends here.
                    .on_failure_continue_to_state(AppState::Failed)
                    // Where the keys of `PlantFiles` point to.
                    .with_dynamic_assets_file::<StandardDynamicAssetCollection>(
                        &self.plant_file,
                    )
                    .load_collection::<PlantFiles>(),
            )
            // No `continue_to_state`: `iyes_progress` moves on to `Ready` once
            // every tracked task is done, the loading state's and our own.
            .add_plugins(
                ProgressPlugin::<AppState>::new()
                    .with_state_transition(AppState::Loading, AppState::Ready),
            )
            .add_systems(
                Update,
                (
                    check_plant.track_progress_and_stop::<AppState>(),
                    print_progress,
                )
                    .chain()
                    .after(LoadingStateSystems(AppState::Loading))
                    .run_if(in_state(AppState::Loading)),
            )
            .init_resource::<LoadErrors>()
            .add_systems(
                Update,
                collect_load_errors.run_if(in_state(AppState::Loading)),
            )
            .add_systems(OnEnter(AppState::Failed), report_failure);
    }
}
// ANCHOR_END: loading_state

// ANCHOR: check_plant
/// The last loading task: the files are in, but do they make sense
/// together? Its progress is done once the plant has passed every check.
fn check_plant(
    files: Option<Res<PlantFiles>>,
    assets: PlantAssets,
    mut errors: ResMut<LoadErrors>,
    mut next: ResMut<NextState<AppState>>,
    mut commands: Commands,
) -> Progress {
    // `bevy_asset_loader` inserts the collection once all its files are in.
    let Some(files) = files else {
        return false.into();
    };
    match assets.check(&files) {
        Ok(plant) => {
            commands.insert_resource(CurrentPlant(plant));
            true.into()
        }
        Err(problems) => {
            errors.0.extend(problems.0);
            next.set(AppState::Failed);
            false.into()
        }
    }
}
// ANCHOR_END: check_plant

/// Prints the loading progress whenever it changes.
fn print_progress(tracker: Res<ProgressTracker<AppState>>, mut last: Local<Progress>) {
    let progress = tracker.get_global_progress();
    if progress != *last {
        println!("loading: {} of {} done", progress.done, progress.total);
        *last = progress;
    }
}

// ANCHOR: failure
/// `bevy_asset_loader` only says *that* a file failed; Bevy's failure
/// messages say which one and why.
fn collect_load_errors(
    mut failures: MessageReader<UntypedAssetLoadFailedEvent>,
    mut errors: ResMut<LoadErrors>,
) {
    for failure in failures.read() {
        let reason = match &failure.error {
            // The full message would print the absolute path on this machine.
            AssetLoadError::AssetReaderError(AssetReaderError::NotFound(_)) => {
                "file not found".to_string()
            }
            other => other.to_string(),
        };
        let error = format!("{}: {reason}", failure.path);
        // A missing file fails both its own load and the loads that wait
        // for it, so the same message can arrive more than once.
        if !errors.0.contains(&error) {
            errors.0.push(error);
        }
    }
}

fn report_failure(errors: Res<LoadErrors>, mut exit: MessageWriter<AppExit>) {
    println!("failed: the plant cannot be loaded");
    for error in &errors.0 {
        println!("  {error}");
    }
    exit.write(AppExit::error());
}
// ANCHOR_END: failure
