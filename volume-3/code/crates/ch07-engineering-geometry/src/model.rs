//! What the loaders produce: a `CadModel` asset with named parts, the
//! settings that say what a file's numbers mean, and load statistics.

use std::f32::consts::FRAC_PI_2;

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use crate::collider::{ColliderShape, PartCollider};

// ANCHOR: units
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
    /// One unit of the file, in meters.
    pub fn meters(self) -> f32 {
        match self {
            LengthUnit::Meter => 1.0,
            LengthUnit::Centimeter => 0.01,
            LengthUnit::Millimeter => 0.001,
            LengthUnit::Inch => 0.0254,
        }
    }

    pub fn symbol(self) -> &'static str {
        match self {
            LengthUnit::Meter => "m",
            LengthUnit::Centimeter => "cm",
            LengthUnit::Millimeter => "mm",
            LengthUnit::Inch => "in",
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
// ANCHOR_END: units

// ANCHOR: settings
/// How to read one model file. The defaults take the numbers as Bevy's
/// (meters, Y up); a `.meta` file next to the model says otherwise.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct CadSettings {
    /// The unit of the file's coordinates.
    pub unit: LengthUnit,
    /// The file's up axis.
    pub up: UpAxis,
    /// Convert to Bevy's frame (meters, Y up) while loading. Without it,
    /// the meshes keep the file's numbers, and `CadModel::frame` is the
    /// transform that maps them into the world.
    pub convert: bool,
    /// Faces meeting at a sharper angle than this keep a hard edge;
    /// across gentler edges the normals are smoothed.
    pub crease_angle_deg: f32,
    /// Keep the vertex data in the main world after it is sent to the GPU.
    /// Mesh picking and Avian's mesh colliders read it there.
    pub keep_main_world: bool,
    /// Build a collider for every part, on the loader's thread.
    pub collider: Option<ColliderShape>,
}

impl Default for CadSettings {
    fn default() -> Self {
        Self {
            unit: LengthUnit::Meter,
            up: UpAxis::Y,
            convert: true,
            crease_angle_deg: 30.0,
            keep_main_world: true,
            collider: None,
        }
    }
}
// ANCHOR_END: settings

// ANCHOR: frame
impl CadSettings {
    /// The transform from the file's coordinates to Bevy's: a scale to
    /// meters and, for Z up, -90 degrees about X, which takes the file's Z
    /// to Bevy's Y and the file's Y (away from a viewer in front) to -Z.
    pub fn to_bevy(&self) -> Transform {
        let rotation = match self.up {
            UpAxis::Y => Quat::IDENTITY,
            UpAxis::Z => Quat::from_rotation_x(-FRAC_PI_2),
        };
        Transform::from_rotation(rotation).with_scale(Vec3::splat(self.unit.meters()))
    }
}
// ANCHOR_END: frame

// ANCHOR: model
/// A model file, loaded: its parts, and what the load found.
#[derive(Asset, TypePath, Debug)]
pub struct CadModel {
    pub parts: Vec<CadPart>,
    pub stats: ModelStats,
    /// The settings the model was loaded with.
    pub settings: CadSettings,
}

/// One object of the file (an OBJ `o` or `g`, or a whole STL file), with
/// handles to its labeled sub-assets.
#[derive(Debug, Clone)]
pub struct CadPart {
    pub name: String,
    pub mesh: Handle<Mesh>,
    pub material: Option<Handle<StandardMaterial>>,
    pub collider: Option<Handle<PartCollider>>,
    pub triangles: usize,
}

impl CadModel {
    /// The transform for the entity that holds the parts: identity when
    /// the loader converted the coordinates, `to_bevy` otherwise.
    pub fn frame(&self) -> Transform {
        if self.settings.convert {
            Transform::IDENTITY
        } else {
            self.settings.to_bevy()
        }
    }
}
// ANCHOR_END: model

// ANCHOR: stats
/// What a load found and cost, for the loader's log line and the programs.
#[derive(Debug, Clone, Default)]
pub struct ModelStats {
    /// "binary STL", "ASCII STL" or "OBJ".
    pub format: &'static str,
    pub file_bytes: usize,
    pub triangles: usize,
    /// Triangle corners: the vertices of a mesh without sharing.
    pub corners: usize,
    /// Distinct positions after merging equal corners.
    pub positions: usize,
    /// Vertices of the meshes: positions, split where a crease needs two
    /// normals.
    pub vertices: usize,
    /// Triangles dropped because two of their corners coincide.
    pub degenerate: usize,
    /// The bounding box in the file's own numbers.
    pub file_min: Vec3,
    pub file_max: Vec3,
    /// The model's size in Bevy's frame, in meters.
    pub size_m: Vec3,
    /// Bytes of vertex and index data the GPU receives.
    pub gpu_bytes: usize,
    /// Parsing, then building meshes and colliders, in milliseconds; the
    /// colliders' share of building, on its own.
    pub parse_ms: f64,
    pub build_ms: f64,
    pub collider_ms: f64,
}
// ANCHOR_END: stats
