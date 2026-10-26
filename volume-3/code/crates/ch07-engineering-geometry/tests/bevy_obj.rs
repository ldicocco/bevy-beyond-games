//! `bevy_obj` 0.20 next to the chapter's loader: which loader a file with a
//! `.meta` file gets, and what `bevy_obj` makes of the fixture.

use bevy::asset::LoadState;
use bevy::mesh::{MeshPlugin, VertexAttributeValues};
use bevy::prelude::*;
use bevy::world_serialization::WorldSerializationPlugin;
use bevy_obj::{ObjPlugin, ObjSettings};
use ch07_engineering_geometry::samples::sample_files;
use ch07_engineering_geometry::{CadModel, CadPlugin};

fn vectors(mesh: &Mesh, attribute: bevy::mesh::MeshVertexAttribute) -> Vec<Vec3> {
    match mesh.attribute(attribute) {
        Some(VertexAttributeValues::Float32x3(v)) => {
            v.iter().map(|&a| Vec3::from(a)).collect()
        }
        _ => panic!("no {}", attribute.name),
    }
}

// ANCHOR: meta_names_the_loader
#[test]
fn a_mesh_asked_of_a_file_whose_meta_names_another_loader_never_loads() {
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        AssetPlugin::default(),
        MeshPlugin,
        WorldSerializationPlugin,
        CadPlugin,
        ObjPlugin,
    ))
    .init_asset::<StandardMaterial>();
    // `bevy_obj` has a loader for meshes, but fixture.obj.meta names the
    // chapter's, which loads a `CadModel`.
    let server = app.world().resource::<AssetServer>().clone();
    let mesh: Handle<Mesh> = server.load("models/fixture.obj");
    let model: Handle<CadModel> = server.load("models/fixture.obj");
    let mut frames_after = 0;
    for _ in 0..400 {
        app.update();
        if server.is_loaded_with_dependencies(&model) {
            frames_after += 1;
            if frames_after == 50 {
                break;
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert_eq!(frames_after, 50, "the model did not load");
    // Bevy 0.20 logs the mismatch as an error and leaves the handle
    // loading: no `Failed` state, no `AssetLoadFailedEvent`.
    assert!(matches!(server.load_state(&mesh), LoadState::Loading));
}
// ANCHOR_END: meta_names_the_loader

// ANCHOR: file_numbers
#[test]
fn bevy_obj_keeps_the_files_numbers_and_smooths_every_edge() {
    let fixture = sample_files()
        .into_iter()
        .find(|file| file.path == "models/fixture.obj")
        .unwrap();
    let mesh =
        bevy_obj::mesh::load_obj_as_mesh(&fixture.bytes, &ObjSettings::default())
            .unwrap();
    // One vertex per `v` line, since the file has neither normals nor
    // texture coordinates; and the file's numbers, millimeters with Z up.
    let positions = vectors(&mesh, Mesh::ATTRIBUTE_POSITION);
    assert_eq!(positions.len(), 108);
    let lo = positions.iter().fold(Vec3::INFINITY, |m, &p| m.min(p));
    let hi = positions.iter().fold(Vec3::NEG_INFINITY, |m, &p| m.max(p));
    assert_eq!(
        (lo.x, hi.x, lo.y, hi.y, lo.z),
        (-150.0, 150.0, -60.0, 60.0, 0.0)
    );

    // A corner of the base plate is one vertex for three faces, so its
    // normal points out of the corner, not along any face's normal.
    let normals = vectors(&mesh, Mesh::ATTRIBUTE_NORMAL);
    let corner = positions
        .iter()
        .position(|&p| p == Vec3::new(150.0, -60.0, 0.0))
        .unwrap();
    let n = normals[corner];
    assert!(n.x > 0.1 && n.y < -0.1 && n.z < -0.1, "{n}");

    // Flat normals: three vertices of its own for every triangle.
    let flat_settings = ObjSettings {
        prefer_flat_normals: true,
        ..default()
    };
    let flat =
        bevy_obj::mesh::load_obj_as_mesh(&fixture.bytes, &flat_settings).unwrap();
    let triangles = mesh.indices().unwrap().len() / 3;
    assert_eq!(flat.count_vertices(), 3 * triangles);
}
// ANCHOR_END: file_numbers
