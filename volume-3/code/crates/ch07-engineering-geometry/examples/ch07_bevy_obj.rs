// harness: headless
//! `bevy_obj` 0.20 next to the chapter's OBJ loader, without a window: the
//! shaft fixture as a `Mesh` and as a `WorldAsset` from `bevy_obj`, and as
//! a `CadModel` from the chapter's loader; what each made of it, how far
//! its normals lean from the faces, and what the fixture's `.meta` file
//! does to a request for a `Mesh`: the load never ends, and only the log
//! says why.
//!
//! Run with: `cargo run -p ch07-engineering-geometry --example ch07_bevy_obj`

use std::path::{Path, PathBuf};

use bevy::asset::UntypedAssetId;
use bevy::asset::io::AssetSourceBuilder;
use bevy::asset::io::memory::{Dir, MemoryAssetReader};
use bevy::log::tracing_subscriber::fmt;
use bevy::log::{BoxedFmtLayer, LogPlugin};
use bevy::mesh::{MeshPlugin, VertexAttributeValues};
use bevy::prelude::*;
use bevy::world_serialization::WorldSerializationPlugin;
use bevy_obj::{ObjPlugin, ObjSettings};
use ch07_engineering_geometry::samples::sample_files;
use ch07_engineering_geometry::{CadModel, CadPlugin};

fn main() {
    let mut app = App::new();
    // ANCHOR: without_meta
    // The sample files once more, from memory and without their `.meta`
    // files: `memory://models/fixture.obj` names no loader.
    let files = Dir::new(PathBuf::new());
    for file in sample_files() {
        if !file.path.ends_with(".meta") {
            files.insert_asset(Path::new(file.path), file.bytes);
        }
    }
    app.register_asset_source(
        "memory",
        AssetSourceBuilder::new(move || {
            Box::new(MemoryAssetReader {
                root: files.clone(),
            })
        }),
    );
    // ANCHOR_END: without_meta
    app.add_plugins((
        MinimalPlugins,
        // Warnings and errors: the asset server's errors are the only report
        // of the request the `.meta` file contradicts.
        LogPlugin {
            filter: "warn".into(),
            fmt_layer: plain_log,
            ..default()
        },
        AssetPlugin::default(),
        MeshPlugin,
        // `WorldAsset`, which `bevy_obj`'s second loader produces.
        WorldSerializationPlugin,
        // ANCHOR: plugins
        // Three loaders for the extension `obj`: the chapter's, then
        // `bevy_obj`'s two, one for a `Mesh` and one for a `WorldAsset`.
        CadPlugin,
        ObjPlugin,
        // ANCHOR_END: plugins
    ))
    .init_asset::<StandardMaterial>()
    .add_systems(Startup, request_loads)
    .add_systems(Update, report_when_settled)
    .run();
}

/// Log lines without time stamps and colors, on standard output.
fn plain_log(_: &mut App) -> Option<BoxedFmtLayer> {
    let layer = fmt::Layer::default()
        .without_time()
        .with_ansi(false)
        .with_writer(std::io::stdout);
    Some(Box::new(layer))
}

#[derive(Resource)]
struct Requests {
    with_meta: Handle<Mesh>,
    mesh: Handle<Mesh>,
    world: Handle<WorldAsset>,
    model: Handle<CadModel>,
}

// ANCHOR: request
fn request_loads(mut commands: Commands, asset_server: Res<AssetServer>) {
    commands.insert_resource(Requests {
        // The `.meta` file names the chapter's loader, whatever is asked for.
        with_meta: asset_server.load("models/fixture.obj"),
        // Without one, the type asked for picks the loader.
        mesh: asset_server.load("memory://models/fixture.obj"),
        world: asset_server.load("memory://models/fixture.obj"),
        model: asset_server.load("models/fixture.obj"),
    });
}
// ANCHOR_END: request

fn report_when_settled(
    requests: Res<Requests>,
    asset_server: Res<AssetServer>,
    meshes: Res<Assets<Mesh>>,
    worlds: Res<Assets<WorldAsset>>,
    models: Res<Assets<CadModel>>,
    materials: Res<Assets<StandardMaterial>>,
    mut exit: MessageWriter<AppExit>,
) {
    // Not `with_meta`: it never settles.
    let ids: [UntypedAssetId; 3] = [
        requests.mesh.id().untyped(),
        requests.world.id().untyped(),
        requests.model.id().untyped(),
    ];
    let settled = ids.iter().all(|&id| {
        asset_server.is_loaded_with_dependencies(id)
            || asset_server.load_state(id).is_failed()
    });
    if !settled {
        return;
    }
    let (Some(mesh), Some(world), Some(model)) = (
        meshes.get(&requests.mesh),
        worlds.get(&requests.world),
        models.get(&requests.model),
    ) else {
        println!("a load failed");
        exit.write(AppExit::error());
        return;
    };
    // ANCHOR: still_loading
    println!(
        "models/fixture.obj as Mesh: {:?}, after every other load finished",
        asset_server.load_state(&requests.with_meta)
    );
    // ANCHOR_END: still_loading
    println!("memory://models/fixture.obj, the same files without .meta files:");
    report_mesh(mesh);
    report_world(world, &asset_server, &meshes, &materials);
    report_model(model, &asset_server, &meshes);
    exit.write(AppExit::Success);
}

// ANCHOR: report_mesh
/// `bevy_obj`'s mesh loader: every object in one mesh, in the file's
/// numbers. The flat variant comes from the function the loader calls.
fn report_mesh(mesh: &Mesh) {
    let (lo, hi) = bounds(mesh);
    println!(
        "as Mesh, bevy_obj::mesh::ObjLoader: one mesh, {} triangles, {} vertices",
        triangles(mesh),
        mesh.count_vertices()
    );
    println!(
        "  x {}..{}, y {}..{}, z {}..{}: the file's millimeters, read as meters, Z up",
        lo.x, hi.x, lo.y, hi.y, lo.z, hi.z
    );
    println!(
        "  normals computed, smooth: up to {:.1} deg from their faces",
        widest_normal_angle(mesh)
    );
    let fixture = sample_files()
        .into_iter()
        .find(|file| file.path == "models/fixture.obj")
        .unwrap();
    let settings = ObjSettings {
        prefer_flat_normals: true,
        ..default()
    };
    let flat = bevy_obj::mesh::load_obj_as_mesh(&fixture.bytes, &settings).unwrap();
    println!(
        "  with prefer_flat_normals: {} vertices, normals up to {:.1} deg",
        flat.count_vertices(),
        widest_normal_angle(&flat)
    );
}
// ANCHOR_END: report_mesh

// ANCHOR: report_world
/// `bevy_obj`'s scene loader: a world with an entity per object, read
/// here without spawning it.
fn report_world(
    asset: &WorldAsset,
    asset_server: &AssetServer,
    meshes: &Assets<Mesh>,
    materials: &Assets<StandardMaterial>,
) {
    let world = &asset.world;
    let mut query = world
        .try_query::<(&Name, &Mesh3d, &MeshMaterial3d<StandardMaterial>)>()
        .unwrap();
    // In the order of the mesh labels, which is the file's.
    let mut entities: Vec<_> = query.iter(world).collect();
    entities
        .sort_by_cached_key(|(_, mesh, _)| label(asset_server, mesh.id().untyped()));
    println!(
        "as WorldAsset, bevy_obj::scene::ObjLoader: {} entities",
        entities.len()
    );
    let mut used = Vec::new();
    for (name, mesh, material) in entities {
        let part = meshes.get(mesh).unwrap();
        println!(
            "  {:<9} {:<7} {:<11} {:>3} vertices, normals up to {:>4.1} deg",
            name.as_str(),
            label(asset_server, mesh.id().untyped()),
            label(asset_server, material.id().untyped()),
            part.count_vertices(),
            widest_normal_angle(part)
        );
        if !used.contains(&material.0) {
            used.push(material.0.clone());
        }
    }
    used.sort_by_cached_key(|handle| label(asset_server, handle.id().untyped()));
    for handle in used {
        let m = materials.get(&handle).unwrap();
        let [r, g, b, _] = m.base_color.to_srgba().to_f32_array();
        println!(
            "  {}: Kd {r:.2} {g:.2} {b:.2}, Pr {:.2}, Pm {:.2}",
            label(asset_server, handle.id().untyped()),
            m.perceptual_roughness,
            m.metallic
        );
    }
}
// ANCHOR_END: report_world

/// The chapter's loader, which the `.meta` file chose: units and axes
/// converted, labels by name, normals with a crease angle.
fn report_model(model: &CadModel, asset_server: &AssetServer, meshes: &Assets<Mesh>) {
    let size = model.stats.size_m;
    println!(
        "models/fixture.obj as CadModel, this chapter's loader: {} parts, {} vertices",
        model.parts.len(),
        model.stats.vertices
    );
    println!(
        "  {:.3} x {:.3} x {:.3} m (x, y up, z), from its .meta file",
        size.x, size.y, size.z
    );
    for part in &model.parts {
        let mesh = meshes.get(&part.mesh).unwrap();
        let material = part.material.as_ref().unwrap();
        println!(
            "  {:<9} {:<16} {:<18} {:>3} vertices, normals up to {:>4.1} deg",
            part.name,
            label(asset_server, part.mesh.id().untyped()),
            label(asset_server, material.id().untyped()),
            mesh.count_vertices(),
            widest_normal_angle(mesh)
        );
    }
}

// ANCHOR: widest_normal_angle
/// The largest angle between a vertex normal and the face of a triangle
/// that uses the vertex, in degrees: 0 where every face is shaded flat,
/// large where normals were smoothed across a sharp edge.
fn widest_normal_angle(mesh: &Mesh) -> f32 {
    let positions = vectors(mesh, Mesh::ATTRIBUTE_POSITION);
    let normals = vectors(mesh, Mesh::ATTRIBUTE_NORMAL);
    // Flat normals duplicate the vertices and drop the index buffer.
    let indices: Vec<usize> = match mesh.indices() {
        Some(indices) => indices.iter().collect(),
        None => (0..positions.len()).collect(),
    };
    indices
        .as_chunks::<3>()
        .0
        .iter()
        .flat_map(|t| {
            let [a, b, c] = t.map(|i| positions[i]);
            let face = (b - a).cross(c - a).normalize_or_zero();
            t.map(|i| face.angle_between(normals[i]).to_degrees())
        })
        .fold(0.0, f32::max)
}
// ANCHOR_END: widest_normal_angle

fn vectors(mesh: &Mesh, attribute: bevy::mesh::MeshVertexAttribute) -> Vec<Vec3> {
    match mesh.attribute(attribute) {
        Some(VertexAttributeValues::Float32x3(v)) => {
            v.iter().map(|&a| Vec3::from(a)).collect()
        }
        _ => panic!("no {}", attribute.name),
    }
}

fn bounds(mesh: &Mesh) -> (Vec3, Vec3) {
    let positions = vectors(mesh, Mesh::ATTRIBUTE_POSITION);
    let lo = positions.iter().fold(Vec3::INFINITY, |m, &p| m.min(p));
    let hi = positions.iter().fold(Vec3::NEG_INFINITY, |m, &p| m.max(p));
    (lo, hi)
}

fn triangles(mesh: &Mesh) -> usize {
    mesh.indices().map_or(mesh.count_vertices(), |i| i.len()) / 3
}

fn label(asset_server: &AssetServer, id: UntypedAssetId) -> String {
    asset_server
        .get_path(id)
        .and_then(|p| p.label().map(|l| format!("#{l}")))
        .unwrap_or_default()
}
