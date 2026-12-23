//! The loaders: units and axes, merging, normals, what `stl_io` gets
//! wrong on its own, errors, labeled sub-assets and `.meta` files.

use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use avian3d::prelude::Collider;
use bevy::asset::io::AssetSourceBuilder;
use bevy::asset::io::memory::{Dir, MemoryAssetReader};
use bevy::asset::{AssetLoadError, LoadState, UntypedAssetId};
use bevy::mesh::{Indices, MeshPlugin, VertexAttributeValues};
use bevy::prelude::*;
use ch07_engineering_geometry::geometry::{Triangles, build_mesh, merge_corners};
use ch07_engineering_geometry::samples::{self, ascii_stl, binary_stl, triangulate};
use ch07_engineering_geometry::stl::{StlKind, parse_stl, sniff};
use ch07_engineering_geometry::{
    CadLoadError, CadModel, CadModelRoot, CadModelSpawned, CadPartIndex, CadPlugin,
    CadSettings, LengthUnit, UpAxis,
};

fn mm_z_up() -> CadSettings {
    CadSettings {
        unit: LengthUnit::Millimeter,
        up: UpAxis::Z,
        ..default()
    }
}

fn positions(mesh: &Mesh) -> Vec<Vec3> {
    match mesh.attribute(Mesh::ATTRIBUTE_POSITION) {
        Some(VertexAttributeValues::Float32x3(p)) => {
            p.iter().map(|&a| Vec3::from(a)).collect()
        }
        _ => panic!("no positions"),
    }
}

// ANCHOR: axes_test
#[test]
fn z_up_millimeters_become_y_up_meters() {
    let to_bevy = mm_z_up().to_bevy();
    // The file's X stays X, its Z (up) becomes Y, its Y (away) becomes -Z.
    let p = to_bevy.transform_point(Vec3::new(600.0, 400.0, 620.0));
    assert!(p.abs_diff_eq(Vec3::new(0.6, 0.62, -0.4), 1e-6));
    let inch = CadSettings {
        unit: LengthUnit::Inch,
        ..mm_z_up()
    };
    let p = inch.to_bevy().transform_point(Vec3::new(1.5, 3.0, 2.0));
    assert!(p.abs_diff_eq(Vec3::new(0.0381, 0.0508, -0.0762), 1e-6));
}
// ANCHOR_END: axes_test

#[test]
fn a_frame_gives_the_same_mesh_as_converting() {
    let (triangles, _) = merge_corners(triangulate(&samples::housing(24)));
    let converted = build_mesh(&triangles, None, &mm_z_up());
    let raw = build_mesh(
        &triangles,
        None,
        &CadSettings {
            convert: false,
            ..mm_z_up()
        },
    );
    // The same vertices, each mapped by the frame: positions turned,
    // scaled and moved, normals only turned.
    assert_eq!(converted.vertices, raw.vertices);
    let frame = mm_z_up().to_bevy();
    for (a, b) in positions(&converted.mesh).iter().zip(positions(&raw.mesh)) {
        assert!(a.abs_diff_eq(frame.transform_point(b), 1e-6));
    }
    for (a, b) in normals(&converted.mesh).iter().zip(normals(&raw.mesh)) {
        assert!(a.abs_diff_eq(frame.rotation * b, 1e-5), "{a} {b}");
    }
}

// ANCHOR: merge_test
#[test]
fn merging_treats_minus_zero_as_zero_and_stl_io_does_not() {
    let v = Vec3::new;
    let corners = [
        [v(0.0, 0.0, 0.0), v(1.0, 0.0, 0.0), v(0.0, 1.0, 0.0)],
        // The same corner as (0, 1, 0), written by an exporter as -0.0.
        [v(1.0, 0.0, 0.0), v(1.0, 1.0, 0.0), v(-0.0, 1.0, 0.0)],
    ];
    let (merged, degenerate) = merge_corners(corners);
    assert_eq!((merged.positions.len(), degenerate), (4, 0));

    let bytes = binary_stl("two triangles", &corners);
    let indexed = stl_io::read_stl(&mut Cursor::new(bytes)).unwrap();
    assert_eq!(indexed.vertices.len(), 5);
}
// ANCHOR_END: merge_test

// ANCHOR: normals_test
#[test]
fn sharp_edges_split_vertices_and_smooth_ones_do_not() {
    let settings = mm_z_up();
    let count = |faces: &[samples::Face]| {
        let (triangles, _) = merge_corners(triangulate(faces));
        let built = build_mesh(&triangles, None, &settings);
        (built.positions, built.vertices)
    };
    // An extrusion with only sharp edges: three normals at every corner.
    assert_eq!(count(&samples::bracket()), (12, 36));
    // A pin of 16 segments: the side is smooth (22.5 degrees between
    // facets), the rims are sharp, so every position has two normals.
    let pin = samples::fixture().swap_remove(4).2;
    assert_eq!(count(&pin), (32, 64));
}
// ANCHOR_END: normals_test

#[test]
fn sample_shells_are_closed() {
    // `stl_io` checks that every edge has a partner facing the other way.
    let housing = binary_stl("housing", &triangulate(&samples::housing(24)));
    let mesh = stl_io::read_stl(&mut Cursor::new(housing)).unwrap();
    mesh.validate().unwrap();
    let bracket = binary_stl("bracket", &triangulate(&samples::bracket()));
    let mesh = stl_io::read_stl(&mut Cursor::new(bracket)).unwrap();
    mesh.validate().unwrap();
    for (name, _, faces) in samples::fixture() {
        let bytes = binary_stl(name, &triangulate(&faces));
        let mesh = stl_io::read_stl(&mut Cursor::new(bytes)).unwrap();
        mesh.validate().unwrap_or_else(|e| panic!("{name}: {e}"));
    }
}

// ANCHOR: header_test
#[test]
fn binary_files_whose_header_starts_with_solid() {
    let corners = triangulate(&samples::bracket());
    // Since 0.11.1, `stl_io` first checks whether the length is exactly
    // that of a binary file, so a header that starts with "solid" no longer
    // passes for ASCII. Before, it read the first line as text: with 10
    // triangles the count's first byte is 0x0A, a newline, and it failed.
    for count in [20, 10] {
        let bytes = binary_stl("solid bracket", &corners[..count]);
        assert!(stl_io::read_stl(&mut Cursor::new(bytes.clone())).is_ok());
        let triangles = u32::try_from(count).unwrap();
        assert_eq!(sniff(&bytes).unwrap(), StlKind::Binary { triangles });
        let (parsed, _, _) = parse_stl(bytes).unwrap();
        assert_eq!(parsed.indices.len(), count);
    }
}

#[test]
fn ascii_files_without_a_solid_name() {
    let text = ascii_stl("bracket", &triangulate(&samples::bracket()));
    let unnamed = text.replacen("solid bracket", "solid", 1).into_bytes();
    assert!(stl_io::read_stl(&mut Cursor::new(unnamed.clone())).is_err());
    let (triangles, _, kind) = parse_stl(unnamed).unwrap();
    assert_eq!((triangles.indices.len(), kind), (20, StlKind::Ascii));
}
// ANCHOR_END: header_test

#[test]
fn truncated_and_short_files_are_typed_errors() {
    let bytes = binary_stl("housing", &triangulate(&samples::housing(24)));
    let error = parse_stl(bytes[..10_000].to_vec()).unwrap_err();
    assert!(matches!(
        error,
        CadLoadError::StlSize {
            triangles: 528,
            expected: 26_484,
            actual: 10_000
        }
    ));
    assert!(matches!(
        parse_stl(vec![0; 40]),
        Err(CadLoadError::TooShort(40))
    ));
    // A valid file without triangles parses; the loader then refuses it.
    let empty = b"solid nothing\nendsolid nothing\n".to_vec();
    let (triangles, _, _) = parse_stl(empty).unwrap();
    assert!(triangles.indices.is_empty());
}

/// An app that loads the crate's sample models, with their `.meta` files.
fn asset_app() -> App {
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        AssetPlugin::default(),
        MeshPlugin,
        CadPlugin,
    ))
    .init_asset::<StandardMaterial>();
    app
}

/// Updates until the model is loaded; a failed load fails the test with
/// the loader's error.
fn load(app: &mut App, handle: &Handle<CadModel>) {
    if let Some(error) = settle(app, handle) {
        panic!("the load failed: {error}");
    }
}

// ANCHOR: labels_test
#[test]
fn obj_objects_and_materials_are_labeled_sub_assets() {
    let mut app = asset_app();
    let handle: Handle<CadModel> = app
        .world()
        .resource::<AssetServer>()
        .load("models/fixture.obj");
    load(&mut app, &handle);
    let world = app.world();
    let model = world.resource::<Assets<CadModel>>().get(&handle).unwrap();
    let names: Vec<&str> = model.parts.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(
        names,
        ["base", "vblock_1", "vblock_2", "stop", "pin_1", "pin_2"]
    );

    let server = world.resource::<AssetServer>();
    let vblock = &model.parts[1];
    let path = server.get_path(vblock.mesh.id()).unwrap();
    assert_eq!(path.to_string(), "models/fixture.obj#Mesh/vblock_1");
    let material = vblock.material.as_ref().unwrap();
    let path = server.get_path(material.id()).unwrap();
    assert_eq!(path.to_string(), "models/fixture.obj#Material/steel");
    // Kd from the MTL file, read as sRGB; Pm and Pr from its PBR extension.
    let steel = world
        .resource::<Assets<StandardMaterial>>()
        .get(material)
        .unwrap();
    assert_eq!(steel.base_color, Color::srgb(0.62, 0.63, 0.65));
    assert_eq!((steel.metallic, steel.perceptual_roughness), (1.0, 0.3));
}
// ANCHOR_END: labels_test

// ANCHOR: meta_test
#[test]
fn meta_files_set_units_and_one_path_is_one_asset() {
    let mut app = asset_app();
    let server = app.world().resource::<AssetServer>().clone();
    let housing: Handle<CadModel> = server.load("models/housing.stl");
    // A second load of the same path, with other settings, returns the
    // first handle: the settings of the second are never used.
    let again: Handle<CadModel> = server
        .load_builder()
        .with_settings(|s: &mut CadSettings| s.unit = LengthUnit::Meter)
        .load("models/housing.stl");
    assert_eq!(housing, again);
    load(&mut app, &housing);
    let model = app
        .world()
        .resource::<Assets<CadModel>>()
        .get(&housing)
        .unwrap();
    assert_eq!(model.settings.unit, LengthUnit::Millimeter);
    assert!(
        model
            .stats
            .size_m
            .abs_diff_eq(Vec3::new(0.6, 0.62, 0.4), 1e-5)
    );
    // housing.stl.meta also asks for a triangle-mesh collider.
    assert!(model.parts[0].collider.is_some());
}
// ANCHOR_END: meta_test

#[test]
fn the_length_decides_between_binary_and_ascii() {
    // A binary file without triangles: the header and a count of zero,
    // even when the header starts with "solid".
    let empty = binary_stl("solid, but binary", &[]);
    assert_eq!(sniff(&empty).unwrap(), StlKind::Binary { triangles: 0 });
    let (triangles, degenerate, _) = parse_stl(empty).unwrap();
    assert_eq!((triangles.indices.len(), degenerate), (0, 0));
    // An ASCII file may be shorter than a binary header.
    assert_eq!(sniff(b"solid\nendsolid\n").unwrap(), StlKind::Ascii);
    // Neither "solid" nor a binary length: too short, or the wrong size.
    assert!(matches!(sniff(b"facet"), Err(CadLoadError::TooShort(5))));
    let mut bytes = binary_stl("bracket", &triangulate(&samples::bracket()));
    bytes.push(0);
    assert!(matches!(
        sniff(&bytes),
        Err(CadLoadError::StlSize {
            triangles: 20,
            expected: 1084,
            actual: 1085
        })
    ));
}

#[test]
fn triangles_with_coinciding_corners_are_dropped_and_counted() {
    let v = Vec3::new;
    let corners = [
        [v(0.0, 0.0, 0.0), v(1.0, 0.0, 0.0), v(0.0, 1.0, 0.0)],
        [v(1.0, 0.0, 0.0), v(1.0, 0.0, 0.0), v(0.0, 1.0, 0.0)],
        [v(0.0, 1.0, 0.0), v(0.0, 1.0, 0.0), v(0.0, 1.0, 0.0)],
    ];
    let bytes = binary_stl("two of three degenerate", &corners);
    let (triangles, degenerate, _) = parse_stl(bytes).unwrap();
    assert_eq!(triangles.indices, [[0, 1, 2]]);
    assert_eq!((triangles.positions.len(), degenerate), (3, 2));
}

fn normals(mesh: &Mesh) -> Vec<Vec3> {
    match mesh.attribute(Mesh::ATTRIBUTE_NORMAL) {
        Some(VertexAttributeValues::Float32x3(n)) => {
            n.iter().map(|&a| Vec3::from(a)).collect()
        }
        _ => panic!("no normals"),
    }
}

#[test]
fn file_normals_turn_with_the_frame_and_keep_their_length() {
    let triangles = Triangles {
        positions: vec![Vec3::ZERO, Vec3::X * 1000.0, Vec3::Y * 1000.0],
        indices: vec![[0, 1, 2]],
    };
    let built = build_mesh(&triangles, Some(&[Vec3::Z; 3]), &mm_z_up());
    // The file's Z (up) is Bevy's Y; 1000 mm is a meter, a normal stays 1.
    assert!(
        normals(&built.mesh)
            .iter()
            .all(|n| n.abs_diff_eq(Vec3::Y, 1e-6))
    );
    assert!(positions(&built.mesh)[1].abs_diff_eq(Vec3::X, 1e-6));
    // Three vertices fit 16-bit indices: 3 x 24 bytes of position and
    // normal, and 3 x 2 bytes of index.
    assert!(matches!(built.mesh.indices(), Some(Indices::U16(_))));
    assert_eq!(built.gpu_bytes, 3 * 24 + 3 * 2);
    assert_eq!(
        (built.file_min, built.file_max),
        (Vec3::ZERO, Vec3::new(1000.0, 1000.0, 0.0))
    );
}

/// One object whose two triangles have different materials: `tobj` makes
/// two models of the same name.
const PLATE_OBJ: &str = "mtllib plate.mtl\no plate\n\
                         v 0 0 0\nv 1 0 0\nv 1 1 0\nv 0 1 0\n\
                         usemtl red\nf 1 2 3\nusemtl blue\nf 1 3 4\n";
const PLATE_MTL: &str = "newmtl red\nKd 1 0 0\nnewmtl blue\nKd 0 0 1\n";

/// An app that loads files from memory, from `memory://`.
fn memory_app(files: &[(&str, &str)]) -> App {
    let dir = Dir::new(PathBuf::new());
    for (path, text) in files {
        dir.insert_asset_text(Path::new(path), text);
    }
    let mut app = App::new();
    app.register_asset_source(
        "memory",
        AssetSourceBuilder::new(move || {
            Box::new(MemoryAssetReader { root: dir.clone() })
        }),
    );
    app.add_plugins((
        MinimalPlugins,
        AssetPlugin::default(),
        MeshPlugin,
        CadPlugin,
    ))
    .init_asset::<StandardMaterial>();
    app
}

/// Updates until the load has finished or failed; the loader's error, if
/// it failed. Loads run on other threads, so this waits for them, a few
/// milliseconds at a time.
fn settle(app: &mut App, handle: &Handle<CadModel>) -> Option<String> {
    let deadline = Instant::now() + Duration::from_secs(20);
    while Instant::now() < deadline {
        app.update();
        let server = app.world().resource::<AssetServer>();
        if server.is_loaded_with_dependencies(handle) {
            return None;
        }
        if let LoadState::Failed(error) = server.load_state(handle) {
            return Some(match &*error {
                AssetLoadError::AssetLoaderError(error) => error
                    .error()
                    .downcast_ref::<CadLoadError>()
                    .map_or_else(|| error.to_string(), ToString::to_string),
                other => other.to_string(),
            });
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("never settled");
}

#[test]
fn repeated_object_names_are_numbered() {
    let mut app = memory_app(&[("plate.obj", PLATE_OBJ), ("plate.mtl", PLATE_MTL)]);
    let handle: Handle<CadModel> = app
        .world()
        .resource::<AssetServer>()
        .load("memory://plate.obj");
    assert_eq!(settle(&mut app, &handle), None);
    let world = app.world();
    let model = world.resource::<Assets<CadModel>>().get(&handle).unwrap();
    let server = world.resource::<AssetServer>();
    let label = |id: UntypedAssetId| server.get_path(id).unwrap().to_string();
    let parts: Vec<(&str, String, String)> = model
        .parts
        .iter()
        .map(|part| {
            let material = part.material.as_ref().unwrap();
            (
                part.name.as_str(),
                label(part.mesh.id().untyped()),
                label(material.id().untyped()),
            )
        })
        .collect();
    assert_eq!(
        parts,
        [
            (
                "plate",
                "memory://plate.obj#Mesh/plate".to_string(),
                "memory://plate.obj#Material/red".to_string()
            ),
            (
                "plate-2",
                "memory://plate.obj#Mesh/plate-2".to_string(),
                "memory://plate.obj#Material/blue".to_string()
            ),
        ]
    );
    assert_eq!((model.stats.triangles, model.stats.format), (2, "OBJ"));
}

#[test]
fn an_obj_file_without_faces_does_not_load() {
    let mut app = memory_app(&[("points.obj", "v 0 0 0\nv 1 0 0\np 1 2\n")]);
    let handle: Handle<CadModel> = app
        .world()
        .resource::<AssetServer>()
        .load("memory://points.obj");
    let error = settle(&mut app, &handle);
    assert_eq!(error.as_deref(), Some("the file contains no triangles"));
}

/// The roots that reported their parts spawned, in order.
#[derive(Resource, Default)]
struct Spawned(Vec<Entity>);

#[test]
fn a_root_gets_its_parts_as_children_once_its_model_is_loaded() {
    let mut app = asset_app();
    app.init_resource::<Spawned>().add_observer(
        |spawned: On<CadModelSpawned>, mut seen: ResMut<Spawned>| {
            seen.0.push(spawned.entity);
        },
    );
    let server = app.world().resource::<AssetServer>().clone();
    // The fixture as its `.meta` file says: converted, materials from MTL.
    let fixture: Handle<CadModel> = server.load("models/fixture.obj");
    // The housing in the file's numbers, with the collider its `.meta`
    // file asks for and no material; the bracket with a material of the
    // root's.
    let housing: Handle<CadModel> = server
        .load_builder()
        .with_settings(|settings: &mut CadSettings| settings.convert = false)
        .load("models/housing.stl");
    let bracket: Handle<CadModel> = server.load("models/bracket.stl");
    let blue = app
        .world_mut()
        .resource_mut::<Assets<StandardMaterial>>()
        .add(Color::srgb(0.2, 0.3, 0.9));
    let root = |model: &Handle<CadModel>,
                material: Option<Handle<StandardMaterial>>| {
        CadModelRoot {
            model: model.clone(),
            material,
        }
    };
    let world = app.world_mut();
    let roots = [
        world.spawn(root(&fixture, None)).id(),
        world.spawn(root(&housing, None)).id(),
        world.spawn(root(&bracket, Some(blue.clone()))).id(),
    ];
    for handle in [&fixture, &housing, &bracket] {
        load(&mut app, handle);
    }
    // Each root's parts come in the frame its model arrives, and only once.
    app.update();
    app.update();
    let mut spawned = app.world().resource::<Spawned>().0.clone();
    spawned.sort();
    let mut expected = roots.to_vec();
    expected.sort();
    assert_eq!(spawned, expected);

    let world = app.world_mut();
    let parts = |world: &mut World, root: Entity| {
        let mut parts: Vec<_> = world
            .query::<(
                &ChildOf,
                &CadPartIndex,
                &Name,
                &Mesh3d,
                &MeshMaterial3d<StandardMaterial>,
                &Transform,
                Has<Collider>,
            )>()
            .iter(world)
            .filter(|row| row.0.parent() == root)
            .map(|(_, index, name, mesh, material, transform, collider)| {
                let names = (index.0, name.to_string());
                (
                    names,
                    mesh.0.clone(),
                    material.0.clone(),
                    *transform,
                    collider,
                )
            })
            .collect();
        parts.sort_by_key(|part| part.0.0);
        parts
    };
    let models = |world: &World, handle: &Handle<CadModel>| {
        let model = world.resource::<Assets<CadModel>>().get(handle).unwrap();
        (model.parts.clone(), model.frame())
    };

    // Every part of the fixture, in order, with its mesh and material.
    let (fixture_parts, frame) = models(world, &fixture);
    let children = parts(world, roots[0]);
    assert_eq!(children.len(), 6);
    for ((names, mesh, material, transform, collider), part) in
        children.iter().zip(&fixture_parts)
    {
        assert_eq!(names.1, part.name);
        assert_eq!(*mesh, part.mesh);
        assert_eq!(Some(material), part.material.as_ref());
        assert_eq!(*transform, frame);
        assert!(!collider);
    }
    assert_eq!(frame, Transform::IDENTITY, "converted while loading");

    // The housing keeps millimeters: its part stands in the model's frame,
    // gray, with the loader's collider.
    let (_, frame) = models(world, &housing);
    let children = parts(world, roots[1]);
    let (names, _, gray, transform, collider) = &children[0];
    assert_eq!((children.len(), names.1.as_str()), (1, "housing"));
    assert_eq!(*transform, frame);
    assert!((transform.scale - Vec3::splat(0.001)).abs().max_element() < 1e-9);
    assert!(collider);
    let gray = world
        .resource::<Assets<StandardMaterial>>()
        .get(gray)
        .unwrap();
    assert_eq!(gray.base_color, Color::srgb(0.72, 0.74, 0.76));

    // The bracket wears the root's material.
    let children = parts(world, roots[2]);
    assert_eq!(children.len(), 1);
    assert_eq!(children[0].2, blue);
}
