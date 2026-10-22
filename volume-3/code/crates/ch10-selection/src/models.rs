//! The machines of the chapter's programs, built in memory from Chapter 7's
//! samples, in meters with Y up: the station housing at a chosen level of
//! detail, and the shaft fixture's six parts.

use bevy::prelude::*;
use ch07_engineering_geometry::geometry::{build_mesh, merge_corners};
use ch07_engineering_geometry::samples::{fixture, heavy_housing, triangulate};
use ch07_engineering_geometry::{CadSettings, LengthUnit, UpAxis};

/// The samples are written as CAD tools export: millimeters, Z up.
pub fn sample_settings() -> CadSettings {
    CadSettings {
        unit: LengthUnit::Millimeter,
        up: UpAxis::Z,
        convert: true,
        ..default()
    }
}

/// One part of a model, ready to spawn.
pub struct Part {
    pub name: &'static str,
    pub material: &'static str,
    pub mesh: Mesh,
    pub triangles: usize,
}

fn part(name: &'static str, material: &'static str, corners: Vec<[Vec3; 3]>) -> Part {
    let (triangles, _) = merge_corners(corners);
    let built = build_mesh(&triangles, None, &sample_settings());
    Part {
        name,
        material,
        triangles: built.triangles,
        mesh: built.mesh,
    }
}

/// The housing, 0.6 x 0.62 x 0.4 m, open at the front (+Z), with every face
/// of its shell split into `k` x `k` pairs of triangles. Its corner is at
/// the origin; `HOUSING_OFFSET` centers its footprint.
pub fn housing(k: usize) -> Part {
    part("housing", "body", heavy_housing(k))
}

/// Where the housing goes in a machine whose origin is the center of its
/// footprint, on the floor.
pub const HOUSING_OFFSET: Vec3 = Vec3::new(-0.3, 0.0, 0.2);

/// Where the fixture stands in the machine: on the housing's base plate,
/// 20 mm thick.
pub const FIXTURE_OFFSET: Vec3 = Vec3::new(0.0, 0.02, 0.0);

/// The fixture's base plate, V-blocks, end stop and pins, 0.3 x 0.095 x
/// 0.12 m, centered on its base.
pub fn fixture_parts() -> Vec<Part> {
    fixture()
        .into_iter()
        .map(|(name, material, faces)| part(name, material, triangulate(&faces)))
        .collect()
}
