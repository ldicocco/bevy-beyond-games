//! A loaded model in the world: an entity names its model, and once the
//! model is loaded, its parts become children of that entity.

use avian3d::prelude::Collider;
use bevy::asset::AssetTrackingSystems;
use bevy::prelude::*;

use crate::collider::PartCollider;
use crate::model::CadModel;

// ANCHOR: root
/// Spawn this to place a model; its parts become children once the model
/// is loaded. The entity's own transform places the model in the world.
#[derive(Component, Debug, Clone)]
#[require(Transform, Visibility)]
pub struct CadModelRoot {
    pub model: Handle<CadModel>,
    /// For parts without a material of their own (every STL part).
    pub material: Option<Handle<StandardMaterial>>,
}

/// On a part: which part of the model it is (its index in `parts`).
#[derive(Component, Debug, Clone, Copy)]
pub struct CadPartIndex(pub usize);

/// Triggered on a root once its parts are spawned.
#[derive(EntityEvent, Debug, Clone, Copy)]
pub struct CadModelSpawned {
    pub entity: Entity,
}
// ANCHOR_END: root

/// Marks roots whose parts exist.
#[derive(Component)]
struct PartsSpawned;

pub struct CadSpawnPlugin;

impl Plugin for CadSpawnPlugin {
    fn build(&self, app: &mut App) {
        // In `PreUpdate`, right after the asset server has stored newly
        // loaded assets: the parts exist in the frame in which the model
        // arrives, before `Update` and before anything reaches the GPU.
        app.add_systems(PreUpdate, spawn_parts.after(AssetTrackingSystems));
    }
}

// ANCHOR: spawn_parts
/// Each part becomes a child with the model's frame as its transform, so
/// a model that kept the file's numbers is still drawn in meters, Y up.
/// A collider the loader built comes along.
fn spawn_parts(
    mut commands: Commands,
    roots: Query<(Entity, &CadModelRoot), Without<PartsSpawned>>,
    asset_server: Res<AssetServer>,
    models: Res<Assets<CadModel>>,
    colliders: Res<Assets<PartCollider>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut gray: Local<Option<Handle<StandardMaterial>>>,
) {
    for (entity, root) in &roots {
        if !asset_server.is_loaded_with_dependencies(&root.model) {
            continue;
        }
        let Some(model) = models.get(&root.model) else {
            continue;
        };
        let fallback = root.material.clone().unwrap_or_else(|| {
            gray.get_or_insert_with(|| {
                materials.add(StandardMaterial {
                    base_color: Color::srgb(0.72, 0.74, 0.76),
                    perceptual_roughness: 0.55,
                    ..default()
                })
            })
            .clone()
        });
        commands
            .entity(entity)
            .insert(PartsSpawned)
            .with_children(|parent| {
                for (index, part) in model.parts.iter().enumerate() {
                    let material =
                        part.material.clone().unwrap_or_else(|| fallback.clone());
                    let mut child = parent.spawn((
                        Name::new(part.name.clone()),
                        CadPartIndex(index),
                        Mesh3d(part.mesh.clone()),
                        MeshMaterial3d(material),
                        model.frame(),
                    ));
                    if let Some(collider) =
                        part.collider.as_ref().and_then(|c| colliders.get(c))
                    {
                        child.insert(Collider::clone(&collider.0));
                    }
                }
            });
        commands.trigger(CadModelSpawned { entity });
    }
}
// ANCHOR_END: spawn_parts
