// harness: headless
//! The chapter's STL and OBJ loaders at work, without a window: the three
//! sample models with the units and up axes their `.meta` files state, what
//! each load found and cost, the OBJ file's labeled sub-assets, and four
//! files that go wrong, served from memory.
//!
//! With `--heavy DIR`, loads `DIR/housing_heavy.stl` instead (write it
//! first with `ch07_make_models --heavy 34 DIR`).
//!
//! Run with: `cargo run -p ch07-engineering-geometry --example ch07_custom_loader`

use std::path::{Path, PathBuf};
use std::time::Instant;

use bevy::asset::io::memory::{Dir, MemoryAssetReader};
use bevy::asset::io::{AssetSource, AssetSourceBuilder};
use bevy::asset::{AssetLoadError, AssetLoadFailedEvent, UntypedAssetId};
use bevy::log::tracing_subscriber::fmt;
use bevy::log::{BoxedFmtLayer, LogPlugin};
use bevy::mesh::MeshPlugin;
use bevy::prelude::*;
use ch07_engineering_geometry::samples::{binary_stl, triangulate};
use ch07_engineering_geometry::{
    CadLoadError, CadModel, CadPlugin, PartCollider, samples,
};

fn main() {
    let heavy = std::env::args().skip_while(|a| a != "--heavy").nth(1);
    let mut app = App::new();
    // ANCHOR: memory_source
    // Files that go wrong, from memory: a second asset source, `memory://`.
    let broken = broken_files();
    app.register_asset_source(
        "memory",
        AssetSourceBuilder::new(move || {
            Box::new(MemoryAssetReader {
                root: broken.clone(),
            })
        }),
    );
    // ANCHOR_END: memory_source
    if let Some(dir) = &heavy {
        let dir = std::fs::canonicalize(dir).expect("no such folder");
        let reader =
            AssetSource::get_default_reader(dir.to_string_lossy().into_owned());
        app.register_asset_source("heavy", AssetSourceBuilder::new(reader));
    }
    app.add_plugins((
        MinimalPlugins,
        // Only warnings, such as the loader's plausibility check. (The
        // asset server also logs every failed load as an error.)
        LogPlugin {
            filter: "warn,bevy_asset::server=off".into(),
            fmt_layer: plain_log,
            ..default()
        },
        AssetPlugin::default(),
        MeshPlugin,
        CadPlugin,
    ))
    // Labeled sub-assets need storage: OBJ materials are `StandardMaterial`s.
    .init_asset::<StandardMaterial>()
    .insert_resource(Requests::new(heavy.is_some()))
    .add_systems(Startup, request_loads)
    .add_systems(Update, (report_failures, report_when_settled).chain())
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

// ANCHOR: broken_files
/// Four ways a model file goes wrong.
fn broken_files() -> Dir {
    let dir = Dir::new(PathBuf::new());
    let housing = binary_stl("housing", &triangulate(&samples::housing(24)));
    // Cut short, as by an interrupted download.
    dir.insert_asset(Path::new("truncated.stl"), housing[..10_000].to_vec());
    // Millimeters, without a .meta file: read as meters.
    dir.insert_asset(Path::new("no_meta.stl"), housing);
    dir.insert_asset_text(Path::new("empty.stl"), "solid nothing\nendsolid nothing\n");
    // An OBJ file whose material library is missing loads, without colors.
    let fixture = samples::obj("fixture", "missing.mtl", &samples::fixture());
    dir.insert_asset_text(Path::new("no_mtl.obj"), &fixture);
    dir
}
// ANCHOR_END: broken_files

#[derive(Resource)]
struct Requests {
    paths: Vec<&'static str>,
    handles: Vec<Handle<CadModel>>,
    started: Option<Instant>,
}

impl Requests {
    fn new(heavy: bool) -> Self {
        let paths = if heavy {
            vec!["heavy://housing_heavy.stl"]
        } else {
            vec![
                "models/housing.stl",
                "models/fixture.obj",
                "models/bracket.stl",
                "memory://truncated.stl",
                "memory://empty.stl",
                "memory://no_meta.stl",
                "memory://no_mtl.obj",
            ]
        };
        Self {
            paths,
            handles: Vec::new(),
            started: None,
        }
    }
}

// ANCHOR: request
fn request_loads(mut requests: ResMut<Requests>, asset_server: Res<AssetServer>) {
    requests.started = Some(Instant::now());
    requests.handles = requests
        .paths
        .iter()
        .map(|&p| asset_server.load(p))
        .collect();
}
// ANCHOR_END: request

// ANCHOR: failures
fn report_failures(mut failures: MessageReader<AssetLoadFailedEvent<CadModel>>) {
    for failure in failures.read() {
        // The loader's own error type is inside; downcast to get it back.
        let reason = match &failure.error {
            AssetLoadError::AssetLoaderError(error) => error
                .error()
                .downcast_ref::<CadLoadError>()
                .map(ToString::to_string),
            _ => None,
        };
        let reason = reason.unwrap_or_else(|| failure.error.to_string());
        println!("FAILED {}: {reason}", failure.path);
    }
}
// ANCHOR_END: failures

// ANCHOR: report
fn report_when_settled(
    requests: Res<Requests>,
    asset_server: Res<AssetServer>,
    models: Res<Assets<CadModel>>,
    colliders: Res<Assets<PartCollider>>,
    mut exit: MessageWriter<AppExit>,
) {
    let settled = requests.handles.iter().all(|h| {
        asset_server.is_loaded_with_dependencies(h)
            || asset_server.load_state(h).is_failed()
    });
    if !settled {
        return;
    }
    let elapsed = requests
        .started
        .map_or(0.0, |t| t.elapsed().as_secs_f64() * 1e3);
    for (path, handle) in requests.paths.iter().zip(&requests.handles) {
        let Some(model) = models.get(handle) else {
            continue;
        };
        report(path, model, &asset_server, &colliders);
    }
    println!("all settled {elapsed:.0} ms after the requests");
    exit.write(AppExit::Success);
}
// ANCHOR_END: report

fn report(
    path: &str,
    model: &CadModel,
    asset_server: &AssetServer,
    colliders: &Assets<PartCollider>,
) {
    let s = &model.stats;
    if path.starts_with("memory://") {
        // The broken files that still loaded: one line each is enough.
        let size = s.size_m;
        let materials = model.parts.iter().filter(|p| p.material.is_some()).count();
        println!(
            "{path}: loaded, {} x {} x {} m, {} parts, {materials} with a material",
            size.x,
            size.y,
            size.z,
            model.parts.len()
        );
        return;
    }
    let unit = model.settings.unit.symbol();
    let (lo, hi) = (s.file_min, s.file_max);
    println!(
        "{path}: {}, {} bytes, {} triangles",
        s.format, s.file_bytes, s.triangles
    );
    println!(
        "  corners {} -> positions {} -> vertices {}; {} for the GPU",
        s.corners,
        s.positions,
        s.vertices,
        size(s.gpu_bytes)
    );
    println!(
        "  in the file: x {}..{}, y {}..{}, z {}..{} {unit}",
        lo.x, hi.x, lo.y, hi.y, lo.z, hi.z
    );
    println!(
        "  in Bevy: {:.4} x {:.4} x {:.4} m (x, y up, z)",
        s.size_m.x, s.size_m.y, s.size_m.z
    );
    println!(
        "  parsed in {:.2} ms, built in {:.2} ms",
        s.parse_ms, s.build_ms
    );
    // The labeled sub-assets, by the paths they can be loaded from.
    if model.parts.len() > 1 {
        let labels: Vec<String> = model
            .parts
            .iter()
            .map(|part| label(asset_server, part.mesh.id().untyped()))
            .collect();
        println!("  meshes: {}", labels.join(", "));
        let mut materials: Vec<String> = Vec::new();
        for material in model.parts.iter().filter_map(|part| part.material.as_ref()) {
            let label = label(asset_server, material.id().untyped());
            if !materials.contains(&label) {
                materials.push(label);
            }
        }
        println!("  materials: {}", materials.join(", "));
    }
    for part in &model.parts {
        if let Some(handle) = &part.collider
            && let Some(collider) = colliders.get(handle)
        {
            println!(
                "  {}: {}, built by the loader in {:.2} ms",
                label(asset_server, handle.id().untyped()),
                ch07_engineering_geometry::collider::describe(&collider.0),
                s.collider_ms
            );
        }
    }
}

fn size(bytes: usize) -> String {
    match bytes {
        0..1_000_000 => format!("{:.1} KB", bytes as f64 / 1e3),
        _ => format!("{:.1} MB", bytes as f64 / 1e6),
    }
}

fn label(asset_server: &AssetServer, id: UntypedAssetId) -> String {
    asset_server
        .get_path(id)
        .and_then(|p| p.label().map(|l| format!("#{l}")))
        .unwrap_or_default()
}
