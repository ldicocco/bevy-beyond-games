//! Following the plant's files while the twin runs (refactoring 6).
//!
//! The division of work: this module turns edited files into a new, checked
//! `LineConfig` (and `TagMap`); the core turns a new `LineConfig` into a
//! patched or rebuilt line. A loaded scenario (Chapter 3) writes the same
//! resource and takes the same path through the core.

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use bevy_common_assets::csv::LoadedCsv;
use twin2_core::prelude::*;

use super::check::{Problems, TagMap};
use super::files::{LayoutFile, LineFile, TagRow};
use super::loading::{PlantAssets, PlantFiles};

/// Written whenever one of the plant's files changed while the twin was
/// ready, with what came of it.
#[derive(Message, Debug, Clone)]
pub struct PlantReloaded {
    /// The changed files, as asset paths.
    pub files: Vec<String>,
    /// `Ok`: the configuration was checked and handed to the core, which
    /// patches or rebuilds the line (see `LineReconfigured`). `Err`: the
    /// problems; the line runs on with its last valid configuration.
    pub outcome: Result<(), Problems>,
}

/// The asset events of a plant's three files, as one system parameter.
#[derive(SystemParam)]
pub(crate) struct PlantFileEvents<'w, 's> {
    lines: MessageReader<'w, 's, AssetEvent<LineFile>>,
    layouts: MessageReader<'w, 's, AssetEvent<LayoutFile>>,
    tag_maps: MessageReader<'w, 's, AssetEvent<LoadedCsv<TagRow>>>,
}

// ANCHOR: follow_files
/// Re-checks the whole plant whenever one of its files was reloaded. An
/// invalid edit changes nothing; a valid one becomes the new `LineConfig`.
pub(crate) fn follow_plant_files(
    mut events: PlantFileEvents,
    files: Res<PlantFiles>,
    assets: PlantAssets,
    asset_server: Res<AssetServer>,
    mut line_config: ResMut<LineConfig>,
    mut tag_map: ResMut<TagMap>,
    mut reloaded: MessageWriter<PlantReloaded>,
) {
    // In `Ready`, the three handles exist: the check made sure of it.
    let (Some(line), Some(layout), Some(tags)) =
        (&files.line, &files.layout, &files.tags)
    else {
        return;
    };
    let mut modified = Vec::new();
    if events.lines.read().any(|e| e.is_modified(line)) {
        modified.push(line.id().untyped());
    }
    if events.layouts.read().any(|e| e.is_modified(layout)) {
        modified.push(layout.id().untyped());
    }
    if events.tag_maps.read().any(|e| e.is_modified(tags)) {
        modified.push(tags.id().untyped());
    }
    if modified.is_empty() {
        return;
    }
    let files_changed = modified
        .iter()
        .filter_map(|&id| asset_server.get_path(id))
        .map(|path| path.to_string())
        .collect();
    let outcome = match assets.check(&files) {
        Ok(plant) => {
            // Written only if different, so that an edit that changes
            // nothing (a comment) does not look like a change to the core.
            line_config.set_if_neq(plant.line);
            tag_map.set_if_neq(plant.tags);
            Ok(())
        }
        Err(problems) => {
            warn!("plant files rejected, the line runs on unchanged:\n{problems}");
            Err(problems)
        }
    };
    reloaded.write(PlantReloaded {
        files: files_changed,
        outcome,
    });
}
// ANCHOR_END: follow_files
