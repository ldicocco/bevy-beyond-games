//! Station models from CAD files: Chapter 7's loaders, for the twin.
//!
//! STL and OBJ files become a `CadModel` asset with one part per object,
//! converted to meters and Y up from the settings in the file's `.meta`
//! file. For the twin, the loader also builds a triangle-mesh collider for
//! every part, on its own thread, so that no collider is built in a frame
//! and picking finds the stations by their real shape (Chapter 10).
//! Chapter 7 compares the other collider shapes; the twin needs only this
//! one, since its colliders are for picking, never for contacts.

use std::f32::consts::FRAC_PI_2;

use avian3d::prelude::Collider;
use bevy::asset::{LoadContext, ParseAssetPathError};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use serde::{Deserialize, Serialize};

pub mod geometry;
pub mod obj;
pub mod stl;

use geometry::{Triangles, build_mesh};

/// The model asset and both loaders.
pub struct CadPlugin;

impl Plugin for CadPlugin {
    fn build(&self, app: &mut App) {
        app.init_asset::<CadModel>()
            .init_asset::<PartCollider>()
            .init_asset_loader::<stl::StlLoader>()
            .init_asset_loader::<obj::ObjLoader>();
    }
}

/// The length unit of a file's coordinates. Neither STL nor OBJ states it.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LengthUnit {
    #[default]
    Meter,
    Centimeter,
    Millimeter,
    Inch,
}

impl LengthUnit {
    pub fn meters(self) -> f32 {
        match self {
            LengthUnit::Meter => 1.0,
            LengthUnit::Centimeter => 0.01,
            LengthUnit::Millimeter => 0.001,
            LengthUnit::Inch => 0.0254,
        }
    }
}

/// The file's axis that points up. Bevy's is Y; many CAD tools use Z.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum UpAxis {
    #[default]
    Y,
    Z,
}

// ANCHOR: settings
/// How to read one model file; a `.meta` file next to the model says it.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct CadSettings {
    pub unit: LengthUnit,
    pub up: UpAxis,
    /// Convert to Bevy's frame (meters, Y up) while loading.
    pub convert: bool,
    /// Faces meeting at a sharper angle keep a hard edge.
    pub crease_angle_deg: f32,
    /// Keep the vertex data in the main world: picking by meshes and the
    /// camera's anchors read it there.
    pub keep_main_world: bool,
    /// Build a triangle-mesh collider for every part, on the loader's
    /// thread.
    pub collider: bool,
}

impl Default for CadSettings {
    fn default() -> Self {
        Self {
            unit: LengthUnit::Meter,
            up: UpAxis::Y,
            convert: true,
            crease_angle_deg: 30.0,
            keep_main_world: true,
            collider: true,
        }
    }
}
// ANCHOR_END: settings

impl CadSettings {
    /// The transform from the file's coordinates to Bevy's.
    pub fn to_bevy(&self) -> Transform {
        let rotation = match self.up {
            UpAxis::Y => Quat::IDENTITY,
            UpAxis::Z => Quat::from_rotation_x(-FRAC_PI_2),
        };
        Transform::from_rotation(rotation).with_scale(Vec3::splat(self.unit.meters()))
    }
}

/// A model file, loaded.
#[derive(Asset, TypePath, Debug)]
pub struct CadModel {
    pub parts: Vec<CadPart>,
    pub settings: CadSettings,
    /// The model's bounds in Bevy's frame, in meters.
    pub min: Vec3,
    pub max: Vec3,
}

/// One object of the file, with handles to its labeled sub-assets.
#[derive(Debug, Clone)]
pub struct CadPart {
    pub name: String,
    pub mesh: Handle<Mesh>,
    pub material: Option<Handle<StandardMaterial>>,
    /// The name of the part's material in the file, if it has one.
    pub material_name: Option<String>,
    pub collider: Option<Handle<PartCollider>>,
}

impl CadModel {
    /// The transform for the entity that holds the parts.
    pub fn frame(&self) -> Transform {
        if self.settings.convert {
            Transform::IDENTITY
        } else {
            self.settings.to_bevy()
        }
    }
}

/// A collider built by the loader: a labeled sub-asset, `Collider/<part>`.
#[derive(Asset, TypePath, Clone, Debug)]
pub struct PartCollider(pub Collider);

/// Why a model did not load.
#[derive(Debug, thiserror::Error)]
pub enum CadLoadError {
    #[error("could not read the file: {0}")]
    Io(#[from] std::io::Error),
    #[error("{0} bytes is too short for an STL file")]
    TooShort(usize),
    #[error(
        "binary STL header says {triangles} triangles ({expected} bytes), \
         the file has {actual} bytes"
    )]
    StlSize {
        triangles: u32,
        expected: usize,
        actual: usize,
    },
    #[error("invalid STL: {0}")]
    Stl(std::io::Error),
    #[error("invalid OBJ: {0}")]
    Obj(#[from] tobj::LoadError),
    #[error("invalid path in the file: {0}")]
    Path(#[from] ParseAssetPathError),
    #[error("the file contains no triangles")]
    Empty,
    #[error("Avian could not build a collider for `{0}`")]
    Collider(String),
}

/// One object as a parser delivered it.
pub struct ParsedPart {
    pub name: String,
    pub triangles: Triangles,
    pub normals: Option<Vec<Vec3>>,
    pub material: Option<Handle<StandardMaterial>>,
    pub material_name: Option<String>,
}

// ANCHOR: finish_model
/// Builds every part's mesh and collider as labeled sub-assets,
/// `Mesh/<part>` and `Collider/<part>` (Chapter 7's `finish_model`).
pub fn finish_model(
    parts: Vec<ParsedPart>,
    settings: &CadSettings,
    load_context: &mut LoadContext<'_>,
) -> Result<CadModel, CadLoadError> {
    let mut model_parts = Vec::new();
    let mut seen: HashMap<String, usize> = HashMap::default();
    let mut corners = Vec::new();
    for part in parts
        .into_iter()
        .filter(|p| !p.triangles.indices.is_empty())
    {
        let count = seen.entry(part.name.clone()).or_default();
        *count += 1;
        let name = match *count {
            1 => part.name,
            n => format!("{}-{n}", part.name),
        };
        let built = build_mesh(&part.triangles, part.normals.as_deref(), settings);
        let to_bevy = settings.to_bevy();
        corners.push(to_bevy.transform_point(built.file_min));
        corners.push(to_bevy.transform_point(built.file_max));
        let collider = if settings.collider {
            let collider = Collider::trimesh_from_mesh(&built.mesh)
                .ok_or_else(|| CadLoadError::Collider(name.clone()))?;
            let label = format!("Collider/{name}");
            Some(load_context.add_labeled_asset(label, PartCollider(collider)))
        } else {
            None
        };
        model_parts.push(CadPart {
            mesh: load_context.add_labeled_asset(format!("Mesh/{name}"), built.mesh),
            material: part.material,
            material_name: part.material_name,
            collider,
            name,
        });
    }
    if model_parts.is_empty() {
        return Err(CadLoadError::Empty);
    }
    let (min, max) = geometry::bounds(&corners);
    Ok(CadModel {
        parts: model_parts,
        settings: settings.clone(),
        min,
        max,
    })
}
// ANCHOR_END: finish_model
