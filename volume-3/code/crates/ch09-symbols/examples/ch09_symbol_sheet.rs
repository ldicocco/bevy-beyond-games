// harness: window frame=90
//! The chapter's symbols on a sheet, and what zoom does to them. Left, at a
//! zoom of 1: every symbol tessellated by the chapter's loader, with its
//! name as outlines, and the tank once more as resvg draws it, gradient and
//! shadow included. Right, the framed cell four times as large: the saw as
//! a mesh and as a 64-pixel image, and one label three ways: `Text2d`,
//! `Text2d` rasterized again for the zoom (`SharpText`), and outlines.
//!
//! Controls: [Z] the right view's zoom (2, 4, 8); [R] rasterize the
//! image again for that zoom, or at 64 pixels.
//!
//! Run with: `cargo run -p ch09-symbols --example ch09_symbol_sheet`

use bevy::camera::Viewport;
use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use bevy_prototype_lyon::prelude::*;
use ch09_symbols::{
    DrawingPlugins, OutlineCost, OutlineText, RasterCost, RasterSymbol, SharpText,
    Symbol, VectorSymbol, ZoomLevel, ZoomTarget,
};

const PAPER: Color = Color::srgb(0.96, 0.96, 0.94);
const INK: Color = Color::srgb(0.12, 0.14, 0.16);
const SYMBOLS: [&str; 6] = ["saw", "mill", "drill", "wash", "inspect", "tank"];
/// The cell the right view magnifies.
const CELL: Vec2 = Vec2::new(0.0, -110.0);

#[derive(Component)]
struct LeftCamera;

#[derive(Component)]
struct RightCamera;

#[derive(Component)]
struct Panel;

/// The saw as a raster image, in the cell.
#[derive(Component)]
struct CellRaster;

fn main() {
    App::new()
        .add_plugins((
            DefaultPlugins.set(WindowPlugin {
                primary_window: Some(Window {
                    title: "Symbols on a sheet".into(),
                    resolution: (1280, 720).into(),
                    ..default()
                }),
                ..default()
            }),
            ShapePlugin,
            DrawingPlugins,
        ))
        .insert_resource(ClearColor(PAPER))
        .add_systems(Startup, (spawn_cameras, spawn_sheet, spawn_panel))
        .add_systems(Update, (fit_viewports, keys, show_panel))
        .run();
}

fn spawn_cameras(mut commands: Commands) {
    commands.spawn((LeftCamera, Camera2d, Msaa::Sample4, IsDefaultUiCamera));
    // ANCHOR: zoom_camera
    // The right view: the same world, four times as large, around the cell.
    // `SharpText` follows its zoom.
    let right = commands
        .spawn((
            RightCamera,
            ZoomTarget,
            Camera2d,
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
        ))
        .id();
    // ANCHOR_END: zoom_camera
    commands.spawn((
        Text::new("the framed cell, magnified"),
        TextFont::from_font_size(15.0),
        TextColor(INK),
        Node {
            position_type: PositionType::Absolute,
            top: px(10),
            left: px(12),
            ..default()
        },
        UiTargetCamera(right),
    ));
}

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

// ANCHOR: sheet
fn spawn_sheet(asset_server: Res<AssetServer>, mut commands: Commands) {
    let font = TextFont {
        font: FontSource::Handle(asset_server.load("fonts/FiraMono-Medium.ttf")),
        ..default()
    };
    let handles: Vec<Handle<VectorSymbol>> = SYMBOLS
        .iter()
        .map(|name| asset_server.load(format!("symbols/{name}.svg")))
        .collect();
    // The gallery: every symbol as a mesh, and the tank as an image too.
    for (i, (name, handle)) in SYMBOLS.iter().zip(&handles).enumerate() {
        let at = Vec2::new(-255.0 + 85.0 * i as f32, 200.0);
        commands.spawn((
            Symbol(handle.clone()),
            Transform::from_translation(at.extend(0.0)),
        ));
        commands.spawn((
            OutlineText::new(*name, 9.0),
            Transform::from_translation((at - Vec2::Y * 46.0).extend(0.0)),
        ));
    }
    let at = Vec2::new(-255.0 + 85.0 * 6.0, 200.0);
    commands.spawn((
        RasterSymbol {
            symbol: handles[5].clone(),
            pixels_per_unit: 2.0,
        },
        Transform::from_translation(at.extend(0.0)),
    ));
    commands.spawn((
        OutlineText::new("tank, resvg", 9.0),
        Transform::from_translation((at - Vec2::Y * 46.0).extend(0.0)),
    ));

    // The cell: the saw both ways, and one label three ways.
    let saw = handles[0].clone();
    commands.spawn((
        Symbol(saw.clone()),
        Transform::from_translation((CELL + Vec2::new(-38.0, 45.0)).extend(0.0)),
    ));
    commands.spawn((
        CellRaster,
        RasterSymbol {
            symbol: saw,
            pixels_per_unit: 1.0,
        },
        Transform::from_translation((CELL + Vec2::new(38.0, 45.0)).extend(0.0)),
    ));
    let captions = [("mesh", -38.0), ("image", 38.0)];
    for (caption, x) in captions {
        commands.spawn((
            OutlineText::new(caption, 6.0),
            Transform::from_translation((CELL + Vec2::new(x, 6.0)).extend(0.0)),
        ));
    }
    let label = "Mill 87.5 %";
    let rows = [-18.0, -42.0, -66.0];
    commands.spawn((
        Text2d::new(label),
        TextFont {
            font_size: FontSize::Px(10.0),
            ..font.clone()
        },
        TextColor(INK),
        Transform::from_translation((CELL + Vec2::new(14.0, rows[0])).extend(0.0)),
    ));
    commands.spawn((
        Text2d::new(label),
        SharpText { size: 10.0 },
        font.clone(),
        TextColor(INK),
        Transform::from_translation((CELL + Vec2::new(14.0, rows[1])).extend(0.0)),
    ));
    commands.spawn((
        OutlineText::new(label, 10.0),
        Transform::from_translation((CELL + Vec2::new(14.0, rows[2])).extend(0.0)),
    ));
    for (caption, y) in ["Text2d", "sharp", "outline"].into_iter().zip(rows) {
        commands.spawn((
            OutlineText::new(caption, 6.0).anchored(-0.5),
            Transform::from_translation((CELL + Vec2::new(-76.0, y)).extend(0.0)),
        ));
    }
    // The frame around the cell, which the right view fills.
    let frame = shapes::Rectangle {
        extents: Vec2::new(160.0, 180.0),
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
// ANCHOR_END: sheet

/// [Z] cycles the right view's zoom; [R] rasterizes the cell's image at
/// that zoom, or at one pixel per unit again.
fn keys(
    keys: Res<ButtonInput<KeyCode>>,
    mut right: Single<&mut Projection, With<RightCamera>>,
    mut raster: Single<&mut RasterSymbol, With<CellRaster>>,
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
    if keys.just_pressed(KeyCode::KeyR) {
        let zoom = 1.0 / ortho.scale;
        raster.pixels_per_unit = if raster.pixels_per_unit > 1.0 {
            1.0
        } else {
            zoom
        };
    }
}

fn spawn_panel(mut commands: Commands) {
    commands.spawn((
        Panel,
        Text::default(),
        TextFont::from_font_size(14.0),
        TextColor(INK),
        Node {
            position_type: PositionType::Absolute,
            left: px(12),
            bottom: px(10),
            ..default()
        },
    ));
}

fn show_panel(
    mut panel: Single<&mut Text, With<Panel>>,
    zoom: Res<ZoomLevel>,
    outlines: Res<OutlineCost>,
    raster: Res<RasterCost>,
    image: Single<&RasterSymbol, With<CellRaster>>,
    right: Single<&Projection, With<RightCamera>>,
    mut built: Local<(usize, f64)>,
) {
    if outlines.labels > 0 {
        *built = (outlines.labels, outlines.ms);
    }
    let magnification = match *right {
        Projection::Orthographic(ortho) => 1.0 / ortho.scale,
        _ => 1.0,
    };
    panel.0 = format!(
        "right view: {magnification}x; sharp text rasterized at {}x\n\
         cell image rasterized at {}x\n\
         outline labels built: {} in {:.2} ms\n\
         last rasterization: {} image(s), {:.2} ms, {} KiB\n\
         [Z] zoom   [R] rasterize the image for the zoom",
        zoom.level,
        image.pixels_per_unit,
        built.0,
        built.1,
        raster.symbols,
        raster.ms,
        raster.bytes / 1024,
    );
}
