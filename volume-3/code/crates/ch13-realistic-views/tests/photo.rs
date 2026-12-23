//! Photo mode's helpers: classifying a GPU and preparing meshes for Solari.

use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, PrimitiveTopology, VertexAttributeValues};
use bevy::prelude::*;
use bevy::render::render_resource::WgpuFeatures;
use bevy::solari::prelude::SolariPlugins;
use ch13_realistic_views::photo::{
    RayTracingSupport, is_ready_for_rays, make_ready_for_rays,
};

// ANCHOR: classify_test
#[test]
fn classifies_adapters() {
    let all = SolariPlugins::required_wgpu_features();
    assert!(matches!(
        RayTracingSupport::classify(WgpuFeatures::empty(), "Intel(R) UHD Graphics 620"),
        RayTracingSupport::MissingFeatures { .. }
    ));
    assert!(matches!(
        RayTracingSupport::classify(all, "Apple M2 Max"),
        RayTracingSupport::KnownToFail { .. }
    ));
    assert!(RayTracingSupport::classify(all, "Apple M4 Pro").is_supported());
    assert!(RayTracingSupport::classify(all, "NVIDIA GeForce RTX 4070").is_supported());
}
// ANCHOR_END: classify_test

/// A triangle as a CAD loader might produce it: positions and normals only,
/// with 16-bit indices and vertex colors.
fn bare_triangle() -> Mesh {
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_attribute(
        Mesh::ATTRIBUTE_POSITION,
        vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0, 0.0, 1.0]; 3])
    .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, vec![[1.0, 0.0, 0.0, 1.0]; 3])
    .with_inserted_indices(Indices::U16(vec![0, 1, 2]))
}

#[test]
fn prepares_a_bare_mesh() {
    let mut mesh = bare_triangle();
    assert!(!is_ready_for_rays(&mesh));
    let changed = make_ready_for_rays(&mut mesh);
    assert_eq!(
        changed,
        ["uvs", "tangents", "extra attributes", "u32 indices"]
    );
    assert!(is_ready_for_rays(&mesh));
    // A second pass has nothing left to do.
    assert!(make_ready_for_rays(&mut mesh).is_empty());
}

#[test]
fn reports_extra_attributes_once() {
    let mut mesh = bare_triangle()
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_1, vec![[0.0_f32, 0.0]; 3]);
    assert_eq!(
        make_ready_for_rays(&mut mesh),
        ["uvs", "tangents", "extra attributes", "u32 indices"]
    );
    assert!(!mesh.contains_attribute(Mesh::ATTRIBUTE_UV_1));
    assert!(!mesh.contains_attribute(Mesh::ATTRIBUTE_COLOR));
    assert!(is_ready_for_rays(&mesh));
}

#[test]
fn computes_missing_normals_and_keeps_good_indices() {
    // Positions and 32-bit indices only, as a point-cloud mesher might leave
    // them: the triangle faces +z.
    let mut mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_attribute(
        Mesh::ATTRIBUTE_POSITION,
        vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
    )
    .with_inserted_indices(Indices::U32(vec![0, 1, 2]));
    assert_eq!(
        make_ready_for_rays(&mut mesh),
        ["normals", "uvs", "tangents"]
    );
    assert!(is_ready_for_rays(&mesh));
    let Some(VertexAttributeValues::Float32x3(normals)) =
        mesh.attribute(Mesh::ATTRIBUTE_NORMAL)
    else {
        panic!("no normals");
    };
    assert!(normals.iter().all(|n| *n == [0.0, 0.0, 1.0]), "{normals:?}");
}

#[test]
fn only_triangles_are_ready() {
    // The four attributes and 32-bit indices, but lines: rays hit nothing.
    let lines = Mesh::new(PrimitiveTopology::LineList, RenderAssetUsages::default())
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, vec![[0.0, 0.0, 0.0]; 2])
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0, 0.0, 1.0]; 2])
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, vec![[0.0, 0.0]; 2])
        .with_inserted_attribute(Mesh::ATTRIBUTE_TANGENT, vec![[1.0, 0.0, 0.0, 1.0]; 2])
        .with_inserted_indices(Indices::U32(vec![0, 1]));
    assert!(!is_ready_for_rays(&lines));
}

#[test]
fn every_m1_and_m2_variant_is_known_to_fail() {
    let all = SolariPlugins::required_wgpu_features();
    for name in ["Apple M1", "Apple M1 Ultra", "Apple M2 Pro"] {
        assert_eq!(
            RayTracingSupport::classify(all, name),
            RayTracingSupport::KnownToFail {
                adapter: name.to_string()
            }
        );
    }
    assert!(RayTracingSupport::classify(all, "Apple M3").is_supported());
}
