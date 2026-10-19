//! What the STL and OBJ loaders share: their error type, and the step from
//! parsed parts to a `CadModel` with labeled sub-assets.

use std::time::Instant;

use bevy::asset::{LoadContext, ParseAssetPathError};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;

use crate::collider::{ColliderShape, PartCollider};
use crate::geometry::{Triangles, bounds, build_mesh};
use crate::model::{CadModel, CadPart, CadSettings, ModelStats};

// ANCHOR: error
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
    #[error("Avian could not build a {shape:?} collider for `{part}`")]
    Collider { part: String, shape: ColliderShape },
}
// ANCHOR_END: error

/// One object as a parser delivered it.
pub struct ParsedPart {
    pub name: String,
    pub triangles: Triangles,
    /// The file's own normals, one per position (OBJ `vn`), if complete.
    pub normals: Option<Vec<Vec3>>,
    pub material: Option<Handle<StandardMaterial>>,
}

// ANCHOR: finish_model
/// Builds every part's mesh (and collider) as a labeled sub-asset,
/// `Mesh/<part>` and `Collider/<part>`, and collects the statistics.
pub fn finish_model(
    parts: Vec<ParsedPart>,
    settings: &CadSettings,
    load_context: &mut LoadContext<'_>,
    format: &'static str,
) -> Result<CadModel, CadLoadError> {
    let started = Instant::now();
    let mut stats = ModelStats {
        format,
        ..default()
    };
    let mut model_parts = Vec::new();
    let mut seen: HashMap<String, usize> = HashMap::default();
    let mut corners_file = Vec::new();
    for part in parts
        .into_iter()
        .filter(|p| !p.triangles.indices.is_empty())
    {
        // Object names may repeat (one OBJ object with two materials).
        let count = seen.entry(part.name.clone()).or_default();
        *count += 1;
        let name = match *count {
            1 => part.name,
            n => format!("{}-{n}", part.name),
        };
        let built = build_mesh(&part.triangles, part.normals.as_deref(), settings);
        stats.triangles += built.triangles;
        stats.corners += 3 * built.triangles;
        stats.positions += built.positions;
        stats.vertices += built.vertices;
        stats.gpu_bytes += built.gpu_bytes;
        corners_file.extend([built.file_min, built.file_max]);

        let collider = match settings.collider {
            Some(shape) => {
                let collider_started = Instant::now();
                let collider =
                    shape.build(&built.mesh).ok_or(CadLoadError::Collider {
                        part: name.clone(),
                        shape,
                    })?;
                stats.collider_ms += collider_started.elapsed().as_secs_f64() * 1e3;
                let label = format!("Collider/{name}");
                Some(load_context.add_labeled_asset(label, PartCollider(collider)))
            }
            None => None,
        };
        model_parts.push(CadPart {
            mesh: load_context.add_labeled_asset(format!("Mesh/{name}"), built.mesh),
            material: part.material,
            collider,
            triangles: built.triangles,
            name,
        });
    }
    if model_parts.is_empty() {
        return Err(CadLoadError::Empty);
    }
    (stats.file_min, stats.file_max) = bounds(&corners_file);
    stats.size_m = size_in_meters(stats.file_min, stats.file_max, settings);
    stats.build_ms = started.elapsed().as_secs_f64() * 1e3;
    log_model(load_context, &stats, settings);
    Ok(CadModel {
        parts: model_parts,
        stats,
        settings: settings.clone(),
    })
}
// ANCHOR_END: finish_model

/// The file's bounding box, in Bevy's frame, in meters.
fn size_in_meters(min: Vec3, max: Vec3, settings: &CadSettings) -> Vec3 {
    let to_bevy = settings.to_bevy();
    let corners: Vec<Vec3> = (0..8)
        .map(|i| {
            let pick =
                |bit: usize, lo: f32, hi: f32| if i & bit == 0 { lo } else { hi };
            let corner = Vec3::new(
                pick(1, min.x, max.x),
                pick(2, min.y, max.y),
                pick(4, min.z, max.z),
            );
            to_bevy.transform_point(corner)
        })
        .collect();
    let (lo, hi) = bounds(&corners);
    hi - lo
}

// ANCHOR: log_model
/// One line per model, and a warning when its size is implausible for
/// plant equipment: the cheapest check that the unit is right.
fn log_model(
    load_context: &LoadContext<'_>,
    stats: &ModelStats,
    settings: &CadSettings,
) {
    let size = stats.size_m;
    let path = load_context.path();
    info!(
        "{path}: {} triangles, {:.3} x {:.3} x {:.3} m",
        stats.triangles, size.x, size.y, size.z
    );
    let largest = size.max_element();
    if !(0.005..=50.0).contains(&largest) {
        warn!(
            "{path} is {largest} m across: is its unit really {:?}?",
            settings.unit
        );
    }
}
// ANCHOR_END: log_model
