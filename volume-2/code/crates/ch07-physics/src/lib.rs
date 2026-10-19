//! The physics step (Chapter 7): what the chapter's programs share.
//!
//! - `headless_physics_app`: Avian without a window.
//! - `chute`: a gravity chute between two levels of a line, as a plugin
//!   without any rendering, used by the windowed `ch07_chute` and the
//!   headless `ch07_chute_batch`.

use avian3d::prelude::*;
use bevy::prelude::*;

pub mod chute;

// ANCHOR: length_unit
/// Avian's tolerances are tuned for moving bodies about one length unit in
/// size. The parts of this chapter are about ten centimeters long, and the
/// world is in meters.
pub const LENGTH_UNIT: f32 = 0.1;
// ANCHOR_END: length_unit

// ANCHOR: headless_app
/// An app that steps physics without a window or a renderer.
///
/// Avian needs the transform plugin (it reads and writes `Transform` and
/// `GlobalTransform`), and with its default features the asset, mesh and
/// scene plugins too: the collider cache of `collider-from-mesh` keeps
/// colliders built from `Mesh` assets, and the `bevy_scene` feature builds
/// colliders for loaded scenes.
pub fn headless_physics_app() -> App {
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        TransformPlugin,
        AssetPlugin::default(),
        bevy::mesh::MeshPlugin,
        bevy::scene::ScenePlugin,
        PhysicsPlugins::default().with_length_unit(LENGTH_UNIT),
    ));
    app
}
// ANCHOR_END: headless_app
