//! What stands for each station: its CAD model (Chapter 7), twice, once for
//! each look (Chapter 13), in place of Volume 2's boxes.
//!
//! Volume 2's view places every station entity at its footprint, unscaled;
//! this module puts a model below it, centered on the footprint and
//! standing on the floor. Each part of the model is drawn twice: on the
//! engineering layer in the station's status color, and on the presentation
//! layer in its own material, with a stack lamp on top that shows the
//! status. The engineering parts carry the colliders the loader built, by
//! which the stations are picked (Chapter 10). A station without a model,
//! or whose model is still loading, gets boxes instead.

use avian3d::prelude::*;
use bevy::camera::visibility::RenderLayers;
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use twin2_core::prelude::*;

use crate::cad::{CadModel, PartCollider};
use crate::config::{TwinView, TwinViewConfig};
use crate::highlight::status_color;

// ANCHOR: layers
/// The layer of the engineering look: models in status colors. Volume 2's
/// scene (floor, belts, parts) stays on layer 0, which both looks show.
pub const ENGINEERING: usize = 1;
/// The layer of the presentation look: models in their own materials.
pub const PRESENTATION: usize = 2;

/// The collision layer of the models' colliders. Picking tests every
/// collider; Volume 2's physics and queries test only its own layers, and
/// these colliders filter none, so they never touch a part.
pub const MODEL_COLLIDERS: LayerMask = LayerMask(1 << 20);
// ANCHOR_END: layers

/// On a station: its own material, whose color shows its status, and the
/// material of its stack lamp. No other station holds these handles
/// (Chapter 10's `own_material`).
#[derive(Component, Clone, Debug)]
pub struct StationMaterials {
    pub status: Handle<StandardMaterial>,
    pub lamp: Handle<StandardMaterial>,
}

/// On a station: what stands for it now, the model or boxes.
#[derive(Component, Clone, Debug, PartialEq)]
pub struct Dressed {
    pub model: Option<AssetId<CadModel>>,
    pub size: Vec3,
}

/// The entities this module put below a station; they go when it is
/// dressed again.
#[derive(Component, Debug)]
pub struct StationLook;

/// The engineering part that carries a collider.
#[derive(Component, Debug)]
pub struct PickedPart;

#[derive(Component, Debug)]
pub struct StackLamp;

/// Shared meshes and materials of the boxes and lamps.
#[derive(Resource)]
struct LookAssets {
    unit_box: Handle<Mesh>,
    lamp: Handle<Mesh>,
    machine: Handle<StandardMaterial>,
}

impl FromWorld for LookAssets {
    fn from_world(world: &mut World) -> Self {
        let mut meshes = world.resource_mut::<Assets<Mesh>>();
        let unit_box = meshes.add(Cuboid::from_length(1.0));
        let lamp = meshes.add(Cylinder::new(0.07, 0.28));
        let mut materials = world.resource_mut::<Assets<StandardMaterial>>();
        let machine = materials.add(StandardMaterial {
            base_color: Color::srgb(0.78, 0.80, 0.82),
            perceptual_roughness: 0.5,
            ..default()
        });
        Self {
            unit_box,
            lamp,
            machine,
        }
    }
}

/// The systems that dress the stations, in `Update`.
#[derive(SystemSet, Clone, Debug, PartialEq, Eq, Hash)]
pub struct DressSystems;

pub struct StationModelsPlugin;

impl Plugin for StationModelsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<LookAssets>().add_systems(
            Update,
            (give_materials, dress_stations)
                .chain()
                .in_set(DressSystems)
                .run_if(in_state(AppState::Ready)),
        );
    }
}

/// A station without materials of its own yet.
type WithoutMaterials = (With<Station>, Without<StationMaterials>);

/// Every new station gets its own status and lamp materials.
fn give_materials(
    stations: Query<(Entity, &StationStatus), WithoutMaterials>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut commands: Commands,
) {
    for (station, status) in &stations {
        let status = status_color(*status);
        commands.entity(station).insert(StationMaterials {
            status: materials.add(StandardMaterial {
                base_color: status,
                perceptual_roughness: 0.6,
                ..default()
            }),
            lamp: materials.add(StandardMaterial {
                base_color: status,
                emissive: LinearRgba::from(status) * 8.0,
                ..default()
            }),
        });
    }
}

/// Where a station's look comes from: the view configuration, the models
/// and their colliders, the asset server that loads them, and the shared
/// meshes and materials.
#[derive(SystemParam)]
struct LookSources<'w> {
    view: Option<Res<'w, TwinView>>,
    configs: Res<'w, Assets<TwinViewConfig>>,
    models: Res<'w, Assets<CadModel>>,
    colliders: Res<'w, Assets<PartCollider>>,
    asset_server: Res<'w, AssetServer>,
    assets: Res<'w, LookAssets>,
}

/// A station, its materials, how it is dressed and its children (among
/// them its look).
type StationToDress = (
    Entity,
    &'static Name,
    &'static Placement,
    &'static StationMaterials,
    Option<&'static Dressed>,
    Option<&'static Children>,
);

// ANCHOR: dress
/// Puts the right look below every station: its model once the model and
/// the view configuration are loaded, boxes until then, and again when the
/// station's size or model changes.
fn dress_stations(
    mut commands: Commands,
    sources: LookSources,
    stations: Query<StationToDress>,
    looks: Query<(), With<StationLook>>,
) {
    let LookSources {
        view,
        configs,
        models,
        colliders,
        asset_server,
        assets,
    } = sources;
    let config = view.as_ref().and_then(|view| configs.get(&view.0));
    for (station, name, placement, materials, dressed, children) in &stations {
        let model = config
            .and_then(|config| config.model_of(name))
            .filter(|handle| asset_server.is_loaded_with_dependencies(*handle))
            .and_then(|handle| models.get(handle).map(|model| (handle.id(), model)));
        let wanted = Dressed {
            model: model.map(|(id, _)| id),
            size: placement.size,
        };
        if dressed == Some(&wanted) {
            continue;
        }
        for child in children.into_iter().flatten() {
            if looks.contains(*child) {
                commands.entity(*child).despawn();
            }
        }
        let root = commands
            .spawn((
                Name::new("look"),
                StationLook,
                Transform::default(),
                Visibility::default(),
                RigidBody::Static,
                ChildOf(station),
            ))
            .id();
        let top = match model {
            Some((_, model)) => {
                let material = config.and_then(|config| config.material_of(name));
                spawn_model(
                    &mut commands,
                    root,
                    model,
                    material,
                    materials,
                    &assets,
                    &colliders,
                )
            }
            None => {
                spawn_boxes(&mut commands, root, placement.size, materials, &assets)
            }
        };
        commands.spawn((
            StackLamp,
            Mesh3d(assets.lamp.clone()),
            MeshMaterial3d(materials.lamp.clone()),
            Transform::from_xyz(0.0, top + 0.14, 0.0),
            RenderLayers::layer(PRESENTATION),
            ChildOf(root),
        ));
        commands.entity(station).insert(wanted);
    }
}
// ANCHOR_END: dress

// ANCHOR: spawn_model
/// The model's parts, twice, centered on the footprint and standing on the
/// floor. Returns the height of the model's top.
fn spawn_model(
    commands: &mut Commands,
    root: Entity,
    model: &CadModel,
    material: Option<&Handle<StandardMaterial>>,
    materials: &StationMaterials,
    assets: &LookAssets,
    colliders: &Assets<PartCollider>,
) -> f32 {
    let frame = Transform::from_translation(standing_offset(model)) * model.frame();
    for part in &model.parts {
        let mut engineering = commands.spawn((
            Name::new(part.name.clone()),
            PickedPart,
            Mesh3d(part.mesh.clone()),
            MeshMaterial3d(materials.status.clone()),
            frame,
            RenderLayers::layer(ENGINEERING),
            ChildOf(root),
        ));
        if let Some(collider) = part.collider.as_ref().and_then(|c| colliders.get(c)) {
            engineering.insert((
                Collider::clone(&collider.0),
                CollisionLayers::new(MODEL_COLLIDERS, LayerMask::NONE),
            ));
        }
        let presentation = part
            .material
            .clone()
            .or_else(|| material.cloned())
            .unwrap_or_else(|| assets.machine.clone());
        commands.spawn((
            Name::new(part.name.clone()),
            Mesh3d(part.mesh.clone()),
            MeshMaterial3d(presentation),
            frame,
            RenderLayers::layer(PRESENTATION),
            ChildOf(root),
        ));
    }
    model.max.y - model.min.y
}

/// Where the model's origin goes below a station, so that the model stands
/// on the floor, centered on the footprint.
pub fn standing_offset(model: &CadModel) -> Vec3 {
    let center = (model.min + model.max) / 2.0;
    Vec3::new(-center.x, -model.min.y, -center.z)
}
// ANCHOR_END: spawn_model

/// A box on each layer, of the station's size, and a box collider.
fn spawn_boxes(
    commands: &mut Commands,
    root: Entity,
    size: Vec3,
    materials: &StationMaterials,
    assets: &LookAssets,
) -> f32 {
    let transform =
        Transform::from_translation(Vec3::Y * size.y / 2.0).with_scale(size);
    commands.spawn((
        Name::new("box"),
        PickedPart,
        Mesh3d(assets.unit_box.clone()),
        MeshMaterial3d(materials.status.clone()),
        transform,
        RenderLayers::layer(ENGINEERING),
        // The unit cube's collider, scaled with the box.
        Collider::cuboid(1.0, 1.0, 1.0),
        CollisionLayers::new(MODEL_COLLIDERS, LayerMask::NONE),
        ChildOf(root),
    ));
    commands.spawn((
        Name::new("box"),
        Mesh3d(assets.unit_box.clone()),
        MeshMaterial3d(assets.machine.clone()),
        transform,
        RenderLayers::layer(PRESENTATION),
        ChildOf(root),
    ));
    size.y
}
