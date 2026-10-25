//! Chapter 7's geometry, unchanged. The part both loaders share: from triangles in the file's numbers to a
//! Bevy `Mesh` in the frame the settings ask for, with merged corners and
//! normals that keep CAD edges sharp.

use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;

use crate::cad::CadSettings;

/// Triangles as the parsers deliver them, in the file's numbers.
#[derive(Debug, Default, Clone)]
pub struct Triangles {
    pub positions: Vec<Vec3>,
    pub indices: Vec<[u32; 3]>,
}

// ANCHOR: merge
/// Merges corners with equal coordinates into one position, and drops
/// triangles whose corners collapse. Equal means equal bits, after
/// turning -0.0 into 0.0 (they compare equal, but their bits differ).
pub fn merge_corners(
    corners: impl IntoIterator<Item = [Vec3; 3]>,
) -> (Triangles, usize) {
    let mut merged = Triangles::default();
    let mut index_of: HashMap<[u32; 3], u32> = HashMap::default();
    let mut degenerate = 0;
    for triangle in corners {
        let indices = triangle.map(|corner| {
            let key = (corner + Vec3::ZERO).to_array().map(f32::to_bits);
            *index_of.entry(key).or_insert_with(|| {
                merged.positions.push(corner);
                merged.positions.len() as u32 - 1
            })
        });
        let [a, b, c] = indices;
        if a == b || b == c || a == c {
            degenerate += 1;
        } else {
            merged.indices.push(indices);
        }
    }
    (merged, degenerate)
}
// ANCHOR_END: merge

/// A mesh built from one part, and what building it found.
pub struct BuiltMesh {
    pub mesh: Mesh,
    pub triangles: usize,
    pub positions: usize,
    pub vertices: usize,
    pub file_min: Vec3,
    pub file_max: Vec3,
    pub gpu_bytes: usize,
}

// ANCHOR: build_mesh
/// Builds the mesh of one part. `normals` are the file's own (OBJ `vn`),
/// one per position; without them, the normals come from the triangles.
pub fn build_mesh(
    triangles: &Triangles,
    normals: Option<&[Vec3]>,
    settings: &CadSettings,
) -> BuiltMesh {
    let (file_min, file_max) = bounds(&triangles.positions);
    // Into Bevy's frame, or not: the frame entity then does it.
    let frame = settings.to_bevy();
    let to_output = |p: Vec3| {
        if settings.convert {
            frame.transform_point(p)
        } else {
            p
        }
    };
    let positions: Vec<Vec3> =
        triangles.positions.iter().map(|&p| to_output(p)).collect();

    let (positions, normals, indices) = match normals {
        Some(normals) => {
            let rotate = |n: Vec3| {
                if settings.convert {
                    frame.rotation * n
                } else {
                    n
                }
            };
            let normals = normals.iter().map(|&n| rotate(n)).collect();
            (positions, normals, triangles.indices.concat())
        }
        None => {
            let cos_limit = settings.crease_angle_deg.to_radians().cos();
            crease_normals(&positions, &triangles.indices, cos_limit)
        }
    };

    let usage = if settings.keep_main_world {
        RenderAssetUsages::default()
    } else {
        RenderAssetUsages::RENDER_WORLD
    };
    let vertices = positions.len();
    let mut mesh = Mesh::new(PrimitiveTopology::TriangleList, usage)
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, to_arrays(positions))
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, to_arrays(normals))
        .with_inserted_indices(Indices::U32(indices));
    // 16-bit indices when there are few enough vertices.
    mesh.compress_indices();
    let index_bytes = mesh.get_index_buffer_bytes().map_or(0, <[u8]>::len);
    BuiltMesh {
        gpu_bytes: mesh.get_vertex_buffer_size() + index_bytes,
        mesh,
        triangles: triangles.indices.len(),
        positions: triangles.positions.len(),
        vertices,
        file_min,
        file_max,
    }
}
// ANCHOR_END: build_mesh

// ANCHOR: crease_normals
/// Per-corner normals: a corner averages the normals of the triangles
/// around its position that face within the crease angle of its own
/// triangle, weighted by area. Corners of one position that end up with
/// different normals become different vertices.
fn crease_normals(
    positions: &[Vec3],
    triangles: &[[u32; 3]],
    cos_limit: f32,
) -> (Vec<Vec3>, Vec<Vec3>, Vec<u32>) {
    // Twice the area, along the normal; and the unit normal.
    let area_normal: Vec<Vec3> = triangles
        .iter()
        .map(|t| {
            let [a, b, c] = t.map(|i| positions[i as usize]);
            (b - a).cross(c - a)
        })
        .collect();
    let unit: Vec<Vec3> = area_normal.iter().map(|n| n.normalize_or_zero()).collect();

    // The triangles around each position, as one flat list (CSR).
    let mut start = vec![0usize; positions.len() + 1];
    for &i in triangles.iter().flatten() {
        start[i as usize + 1] += 1;
    }
    for i in 0..positions.len() {
        start[i + 1] += start[i];
    }
    let mut fill = start.clone();
    let mut around = vec![0usize; triangles.len() * 3];
    for (t, triangle) in triangles.iter().enumerate() {
        for &i in triangle {
            around[fill[i as usize]] = t;
            fill[i as usize] += 1;
        }
    }

    let mut vertex_of: HashMap<(u32, [u32; 3]), u32> = HashMap::default();
    let (mut out_positions, mut out_normals) = (Vec::new(), Vec::new());
    let mut indices = Vec::with_capacity(triangles.len() * 3);
    for (t, triangle) in triangles.iter().enumerate() {
        for &i in triangle {
            let neighbors = &around[start[i as usize]..start[i as usize + 1]];
            let normal = neighbors
                .iter()
                .filter(|&&n| unit[n].dot(unit[t]) >= cos_limit)
                .map(|&n| area_normal[n])
                .sum::<Vec3>()
                .normalize_or(unit[t]);
            let key = (i, normal.to_array().map(f32::to_bits));
            let vertex = *vertex_of.entry(key).or_insert_with(|| {
                out_positions.push(positions[i as usize]);
                out_normals.push(normal);
                out_positions.len() as u32 - 1
            });
            indices.push(vertex);
        }
    }
    (out_positions, out_normals, indices)
}
// ANCHOR_END: crease_normals

pub fn bounds(points: &[Vec3]) -> (Vec3, Vec3) {
    if points.is_empty() {
        return (Vec3::ZERO, Vec3::ZERO);
    }
    points.iter().fold((Vec3::MAX, Vec3::MIN), |(lo, hi), &p| {
        (lo.min(p), hi.max(p))
    })
}

fn to_arrays(points: Vec<Vec3>) -> Vec<[f32; 3]> {
    points.iter().map(Vec3::to_array).collect()
}
