// harness: window frame=90
//! The shaft fixture three times, once per way of making its normals (the
//! file has none): `bevy_obj`'s default, computed and smoothed across every
//! edge; `bevy_obj` with `prefer_flat_normals`, one normal per triangle;
//! and the chapter's loader, smooth up to a crease angle of 30 degrees.
//!
//! `bevy_obj` keeps the file's millimeters and Z up, so its two fixtures
//! stand in frame entities that scale and turn them into Bevy's frame.
//!
//! Controls: left drag orbit, right drag pan, wheel zoom (Chapter 4's
//! input for the built-in camera).
//!
//! Run with: `cargo run -p ch07-engineering-geometry --example ch07_obj_normals`

use std::path::{Path, PathBuf};

use bevy::asset::io::AssetSourceBuilder;
use bevy::asset::io::memory::{Dir, MemoryAssetReader};
use bevy::camera_controller::pan_orbit_camera::prelude::*;
use bevy::prelude::*;
use bevy_obj::{ObjPlugin, ObjSettings};
use ch04_cameras::input::CameraInputPlugin;
use ch07_engineering_geometry::samples::sample_files;
use ch07_engineering_geometry::{
    CadModelRoot, CadPlugin, CadSettings, LengthUnit, UpAxis,
};

fn main() {
    let mut app = App::new();
    // The sample files without their `.meta` files, as in `ch07_bevy_obj`,
    // and the fixture under a second name: a second load of one path
    // returns the first handle, whatever its settings.
    let files = Dir::new(PathBuf::new());
    for file in sample_files() {
        if file.path == "models/fixture.obj" {
            files
                .insert_asset(Path::new("models/fixture_flat.obj"), file.bytes.clone());
        }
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
    app.add_plugins((
        DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: "OBJ normals".into(),
                // Wide, for three long models in a row.
                resolution: (1440, 600).into(),
                ..default()
            }),
            ..default()
        }),
        DefaultPanOrbitCameraPlugins,
        CameraInputPlugin,
        CadPlugin,
        ObjPlugin,
    ))
    .add_systems(Startup, (spawn_fixtures, spawn_view, spawn_captions))
    .run();
}

// ANCHOR: spawn_fixtures
fn spawn_fixtures(mut commands: Commands, asset_server: Res<AssetServer>) {
    // The transform the chapter's loader applies while loading: from
    // millimeters with Z up to meters with Y up.
    let frame = CadSettings {
        unit: LengthUnit::Millimeter,
        up: UpAxis::Z,
        ..default()
    }
    .to_bevy();
    let smooth = asset_server.load("memory://models/fixture.obj");
    commands.spawn((
        WorldAssetRoot(smooth),
        frame.with_translation(Vec3::new(-0.42, 0.0, 0.0)),
    ));
    let flat = asset_server
        .load_builder()
        .with_settings(|settings: &mut ObjSettings| settings.prefer_flat_normals = true)
        .load("memory://models/fixture_flat.obj");
    commands.spawn((WorldAssetRoot(flat), frame));
    // The chapter's loader, chosen by the `.meta` file: already in meters.
    commands.spawn((
        CadModelRoot {
            model: asset_server.load("models/fixture.obj"),
            material: None,
        },
        Transform::from_xyz(0.42, 0.0, 0.0),
    ));
}
// ANCHOR_END: spawn_fixtures

fn spawn_view(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let eye = Vec3::new(0.0, 0.45, 0.5);
    let target = Vec3::new(0.0, 0.0, -0.02);
    commands.spawn((
        Camera3d::default(),
        Transform::from_translation(eye).looking_at(target, Vec3::Y),
        PanOrbitCamera::default()
            .with_initial_anchor_depth(f64::from((eye - target).length())),
    ));
    commands.spawn((
        DirectionalLight {
            illuminance: 8_000.0,
            shadow_maps_enabled: true,
            ..default()
        },
        Transform::from_xyz(-1.0, 3.0, 2.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));
    commands.spawn((
        Mesh3d(meshes.add(Plane3d::default().mesh().size(2.4, 1.4))),
        MeshMaterial3d(materials.add(Color::srgb(0.75, 0.76, 0.78))),
    ));
}

/// One caption under each fixture: three columns of equal width.
fn spawn_captions(mut commands: Commands) {
    let captions = [
        "bevy_obj, default:\nnormals smoothed across every edge",
        "bevy_obj, prefer_flat_normals:\none normal per triangle",
        "this chapter's loader:\nsmooth below a crease angle of 30 deg",
    ];
    commands
        .spawn(Node {
            position_type: PositionType::Absolute,
            bottom: px(24),
            width: percent(100),
            ..default()
        })
        .with_children(|row| {
            for caption in captions {
                row.spawn((
                    Node {
                        width: percent(100.0 / 3.0),
                        justify_content: JustifyContent::Center,
                        ..default()
                    },
                    children![(
                        Text::new(caption),
                        TextFont {
                            font_size: FontSize::Px(17.0),
                            ..default()
                        },
                        TextLayout::justify(Justify::Center),
                    )],
                ));
            }
        });
}
