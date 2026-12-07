// harness: window frame=90
//! The chapter's symbols drawn by Vello beside the meshes. Left, at a zoom
//! of 1, three rows: the symbols as meshes, through `bevy_vello`'s own SVG
//! loader (`VelloSvg2d`), and through the chapter's loader with the book's
//! font (`VelloSymbol2d`), the Wash in red ink. Right, the framed cell four
//! times as large: the saw as a mesh and as a Vello scene, each under a
//! blue square placed in front of it, and one label as outlines and as
//! Vello text.
//!
//! Controls: [Z] the right view's zoom (2, 4, 8).
//!
//! Run with: `cargo run -p ch09-symbols --example ch09_vello_sheet`

use bevy::camera::Viewport;
use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use bevy_prototype_lyon::prelude::*;
use bevy_vello::VelloPlugin;
use bevy_vello::prelude::*;
use ch09_symbols::{
    DrawingPlugins, OutlineText, Symbol, VectorSymbol, VelloLabelFont, VelloSymbol,
    VelloSymbol2d, VelloSymbolPlugin, vello_label,
};

const PAPER: Color = Color::srgb(0.96, 0.96, 0.94);
const INK: Color = Color::srgb(0.12, 0.14, 0.16);
const DOWN: Color = Color::srgb(0.85, 0.20, 0.15);
const SYMBOLS: [&str; 6] = ["saw", "mill", "drill", "wash", "inspect", "tank"];
/// The cell the right view magnifies.
const CELL: Vec2 = Vec2::new(0.0, -130.0);

#[derive(Component)]
struct LeftCamera;

#[derive(Component)]
struct RightCamera;

fn main() {
    App::new()
        .add_plugins((
            DefaultPlugins.set(WindowPlugin {
                primary_window: Some(Window {
                    title: "Symbols drawn by Vello".into(),
                    resolution: (1280, 720).into(),
                    ..default()
                }),
                ..default()
            }),
            ShapePlugin,
            DrawingPlugins,
            VelloPlugin::default(),
            VelloSymbolPlugin,
        ))
        .insert_resource(ClearColor(PAPER))
        .add_systems(Startup, (spawn_cameras, spawn_rows, spawn_cell))
        .add_systems(Update, (fit_viewports, zoom))
        .run();
}

// ANCHOR: cameras
/// Two views of one world, as in the symbol sheet; each camera with
/// `VelloView` gets Vello's drawings, rendered for its own viewport.
fn spawn_cameras(mut commands: Commands) {
    commands.spawn((LeftCamera, Camera2d, VelloView, Msaa::Sample4));
    commands.spawn((
        RightCamera,
        Camera2d,
        VelloView,
        Camera {
            order: 1,
            ..default()
        },
        Msaa::Sample4,
        Projection::Orthographic(OrthographicProjection {
            scale: 0.25,
            ..OrthographicProjection::default_2d()
        }),
        Transform::from_translation(CELL.extend(0.0)),
    ));
}
// ANCHOR_END: cameras

/// Each camera takes half of the window.
fn fit_viewports(
    window: Single<&Window, With<PrimaryWindow>>,
    mut left: Single<&mut Camera, (With<LeftCamera>, Without<RightCamera>)>,
    mut right: Single<&mut Camera, With<RightCamera>>,
) {
    let size = window.physical_size();
    let half = UVec2::new(size.x / 2, size.y);
    let views = [
        (&mut **left, UVec2::ZERO),
        (&mut **right, UVec2::new(half.x, 0)),
    ];
    for (camera, position) in views {
        let wanted = (position, half);
        let current = camera
            .viewport
            .as_ref()
            .map(|v| (v.physical_position, v.physical_size));
        if current != Some(wanted) {
            camera.viewport = Some(Viewport {
                physical_position: position,
                physical_size: half,
                ..default()
            });
        }
    }
}

// ANCHOR: rows
/// The six symbols three ways: meshes, `bevy_vello`'s loader, the chapter's.
/// The handle's type chooses the loader.
fn spawn_rows(asset_server: Res<AssetServer>, mut commands: Commands) {
    for (i, name) in SYMBOLS.iter().enumerate() {
        let x = -265.0 + 80.0 * i as f32;
        let path = format!("symbols/{name}.svg");
        let mesh: Handle<VectorSymbol> = asset_server.load(&path);
        commands.spawn((Symbol(mesh), Transform::from_xyz(x, 260.0, 0.0)));
        let svg: Handle<VelloSvg> = asset_server.load(&path);
        commands.spawn((VelloSvg2d(svg), Transform::from_xyz(x, 170.0, 0.0)));
        let symbol: Handle<VelloSymbol> = asset_server.load(&path);
        let ink = (*name == "wash").then_some(DOWN);
        commands.spawn((
            VelloSymbol2d { symbol, ink },
            Transform::from_xyz(x, 80.0, 0.0),
        ));
    }
    let captions = [
        ("meshes", 260.0),
        ("VelloSvg2d", 170.0),
        ("VelloSymbol2d", 80.0),
    ];
    for (caption, y) in captions {
        commands.spawn((
            OutlineText::new(caption, 9.0).anchored(-0.5),
            Transform::from_xyz(-265.0 + 80.0 * 6.0 - 30.0, y, 0.0),
        ));
    }
}
// ANCHOR_END: rows

// ANCHOR: cell
/// The cell: the saw as a mesh and as a Vello scene, a translucent square
/// in front of each (z = 5, the symbols are at 0), and one label twice.
fn spawn_cell(
    asset_server: Res<AssetServer>,
    font: Res<VelloLabelFont>,
    mut commands: Commands,
) {
    let at = |x: f32, y: f32| {
        Transform::from_translation((CELL + Vec2::new(x, y)).extend(0.0))
    };
    let mesh: Handle<VectorSymbol> = asset_server.load("symbols/saw.svg");
    commands.spawn((Symbol(mesh), at(-38.0, 45.0)));
    let symbol: Handle<VelloSymbol> = asset_server.load("symbols/saw.svg");
    commands.spawn((VelloSymbol2d { symbol, ink: None }, at(38.0, 45.0)));
    let square = shapes::Rectangle {
        extents: Vec2::splat(30.0),
        origin: shapes::RectangleOrigin::Center,
        radii: None,
    };
    for x in [-26.0, 50.0] {
        commands.spawn((
            ShapeBuilder::with(&square)
                .fill(Color::srgba(0.20, 0.55, 1.0, 0.85))
                .build(),
            Transform::from_translation((CELL + Vec2::new(x, 35.0)).extend(5.0)),
        ));
    }
    let label = "Mill 87.5 %";
    commands.spawn((OutlineText::new(label, 10.0), at(14.0, -25.0)));
    commands.spawn((vello_label(label, 10.0, INK, &font), at(14.0, -55.0)));
    let captions = [
        ("mesh", -38.0, 6.0),
        ("Vello", 38.0, 6.0),
        ("outline", -76.0, -25.0),
        ("Vello", -76.0, -55.0),
    ];
    for (caption, x, y) in captions {
        let anchor = if x < -70.0 { -0.5 } else { 0.0 };
        commands.spawn((OutlineText::new(caption, 6.0).anchored(anchor), at(x, y)));
    }
    let frame = shapes::Rectangle {
        extents: Vec2::new(160.0, 160.0),
        origin: shapes::RectangleOrigin::Center,
        radii: None,
    };
    commands.spawn((
        ShapeBuilder::with(&frame)
            .stroke((Color::srgb(0.20, 0.55, 1.0), 1.0))
            .build(),
        Transform::from_translation(CELL.extend(-1.0)),
    ));
}
// ANCHOR_END: cell

/// [Z] cycles the right view's zoom: 2, 4, 8.
fn zoom(
    keys: Res<ButtonInput<KeyCode>>,
    mut right: Single<&mut Projection, With<RightCamera>>,
) {
    let Projection::Orthographic(ortho) = &mut **right else {
        return;
    };
    if keys.just_pressed(KeyCode::KeyZ) {
        ortho.scale = match ortho.scale {
            s if s > 0.4 => 0.25,
            s if s > 0.2 => 0.125,
            _ => 0.5,
        };
    }
}
