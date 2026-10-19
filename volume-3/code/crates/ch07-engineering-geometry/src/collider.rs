//! Colliders from meshes: the three kinds Avian builds, as a loader
//! setting, and a collider as an asset, so that a loader can build it.

use avian3d::prelude::*;
use bevy::prelude::*;
use serde::{Deserialize, Serialize};

// ANCHOR: shape
/// Which collider to derive from a part's mesh.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub enum ColliderShape {
    /// The convex envelope: one convex polyhedron.
    ConvexHull,
    /// Convex pieces from V-HACD, with the parameters that matter most.
    ConvexDecomposition {
        /// Voxels along the longest side of the bounding box (Avian: 64).
        resolution: u32,
        /// Allowed concavity, as a fraction of the hull's volume (0.01).
        concavity: f32,
        /// At most this many pieces (1024).
        max_hulls: u32,
    },
    /// The triangles themselves: exact, hollow.
    Trimesh,
}
// ANCHOR_END: shape

impl ColliderShape {
    /// Avian's defaults for the decomposition.
    pub const DECOMPOSITION: ColliderShape = ColliderShape::ConvexDecomposition {
        resolution: 64,
        concavity: 0.01,
        max_hulls: 1024,
    };

    /// Builds the collider from a mesh whose data is still in the main
    /// world. `None` if Avian could not build it.
    pub fn build(self, mesh: &Mesh) -> Option<Collider> {
        match self {
            ColliderShape::ConvexHull => Collider::convex_hull_from_mesh(mesh),
            ColliderShape::Trimesh => Collider::trimesh_from_mesh(mesh),
            ColliderShape::ConvexDecomposition {
                resolution,
                concavity,
                max_hulls,
            } => {
                let parameters = VhacdParameters {
                    resolution,
                    concavity,
                    max_convex_hulls: max_hulls,
                    ..default()
                };
                Collider::convex_decomposition_from_mesh_with_config(mesh, &parameters)
            }
        }
    }

    /// The same choice, as the component Avian builds colliders from.
    pub fn constructor(self) -> ColliderConstructor {
        match self {
            ColliderShape::ConvexHull => ColliderConstructor::ConvexHullFromMesh,
            ColliderShape::Trimesh => ColliderConstructor::TrimeshFromMesh,
            ColliderShape::ConvexDecomposition {
                resolution,
                concavity,
                max_hulls,
            } => ColliderConstructor::ConvexDecompositionFromMeshWithConfig(
                VhacdParameters {
                    resolution,
                    concavity,
                    max_convex_hulls: max_hulls,
                    ..default()
                },
            ),
        }
    }
}

/// A collider built by a loader: a labeled sub-asset, `Collider/<part>`.
#[derive(Asset, TypePath, Clone, Debug)]
pub struct PartCollider(pub Collider);

// ANCHOR: describe
/// What a collider is made of, for the programs' reports.
pub fn describe(collider: &Collider) -> String {
    let shape = collider.shape();
    if let Some(compound) = shape.as_compound() {
        format!("{} convex pieces", compound.shapes().len())
    } else if let Some(hull) = shape.as_convex_polyhedron() {
        format!("1 hull of {} points", hull.points().len())
    } else if let Some(trimesh) = shape.as_trimesh() {
        format!("{} triangles", trimesh.indices().len())
    } else {
        format!("{:?}", shape.shape_type())
    }
}
// ANCHOR_END: describe
