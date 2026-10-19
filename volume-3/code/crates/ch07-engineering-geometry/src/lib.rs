//! Engineering geometry (Chapter 7): CAD models from STL and OBJ files.
//!
//! The loaders (`stl`, `obj`) parse with `stl_io` and `tobj` and share the
//! conversion in `geometry` and `loader`: units and up axis from the
//! settings in `model`, merged corners, normals with sharp edges, labeled
//! sub-assets, optional colliders (`collider`). `spawn` puts a loaded model
//! into the world; `samples` makes the chapter's models.

pub mod collider;
pub mod geometry;
pub mod loader;
pub mod model;
pub mod obj;
pub mod samples;
pub mod spawn;
pub mod stl;

use bevy::prelude::*;

pub use collider::{ColliderShape, PartCollider};
pub use loader::CadLoadError;
pub use model::{CadModel, CadPart, CadSettings, LengthUnit, ModelStats, UpAxis};
pub use spawn::{CadModelRoot, CadModelSpawned, CadPartIndex};

// ANCHOR: plugin
/// The model asset, both loaders, and the spawning of loaded models.
/// Needs `AssetPlugin` and Bevy's mesh and material assets.
pub struct CadPlugin;

impl Plugin for CadPlugin {
    fn build(&self, app: &mut App) {
        app.init_asset::<CadModel>()
            .init_asset::<PartCollider>()
            .init_asset_loader::<stl::StlLoader>()
            .init_asset_loader::<obj::ObjLoader>()
            .add_plugins(spawn::CadSpawnPlugin);
    }
}
// ANCHOR_END: plugin
