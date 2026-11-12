// harness: headless timeout=120
//! What tessellation costs. Part 1 tessellates three of the schematic's
//! shapes with lyon at three tolerances and prints the vertices, triangles
//! and time of each. Part 2 recolors a thousand stations every frame in a
//! headless app, through the shape (lyon tessellates each again) and
//! through each station's own material (it does not).
//!
//! Run with: `cargo run -p ch08-shapes --example ch08_tessellation`

use std::time::{Duration, Instant};

use bevy::prelude::*;
use bevy::sprite_render::{ColorMaterial, MeshMaterial2d};
use bevy_prototype_lyon::prelude::*;
use tess::{BuffersBuilder, FillVertex, StrokeVertex, VertexBuffers};

fn median(mut samples: Vec<Duration>) -> Duration {
    samples.sort();
    samples[samples.len() / 2]
}

// ANCHOR: tessellate
/// Tessellates a shape's fill and stroke as `ShapePlugin` does, at the
/// given tolerance, and returns the vertex and triangle counts.
fn tessellate(shape: &Shape, tolerance: f32) -> (usize, usize) {
    let mut buffers: VertexBuffers<[f32; 2], u32> = VertexBuffers::new();
    if let Some(fill) = shape.fill {
        let options = fill.options.with_tolerance(tolerance);
        tess::FillTessellator::new()
            .tessellate_path(
                &shape.path,
                &options,
                &mut BuffersBuilder::new(&mut buffers, |v: FillVertex| {
                    v.position().to_array()
                }),
            )
            .unwrap();
    }
    if let Some(stroke) = shape.stroke {
        let options = stroke.options.with_tolerance(tolerance);
        tess::StrokeTessellator::new()
            .tessellate_path(
                &shape.path,
                &options,
                &mut BuffersBuilder::new(&mut buffers, |v: StrokeVertex| {
                    v.position().to_array()
                }),
            )
            .unwrap();
    }
    (buffers.vertices.len(), buffers.indices.len() / 3)
}
// ANCHOR_END: tessellate

fn station() -> Shape {
    let body = shapes::Rectangle {
        extents: Vec2::new(150.0, 90.0),
        origin: shapes::RectangleOrigin::Center,
        radii: Some(shapes::BorderRadii::single(12.0)),
    };
    ShapeBuilder::with(&body)
        .fill(Color::WHITE)
        .stroke((Color::BLACK, 1.5))
        .build()
}

fn shapes_to_measure() -> Vec<(&'static str, Shape)> {
    let circle = shapes::Circle {
        radius: 100.0,
        center: Vec2::ZERO,
    };
    let curve = ShapePath::new()
        .move_to(Vec2::new(-200.0, 0.0))
        .cubic_bezier_to(
            Vec2::new(-60.0, 160.0),
            Vec2::new(60.0, -160.0),
            Vec2::new(200.0, 0.0),
        );
    vec![
        (
            "circle, r 100, filled",
            ShapeBuilder::with(&circle).fill(Color::WHITE).build(),
        ),
        ("station, 150 x 90, filled and stroked", station()),
        (
            "Bezier curve, 400 long, stroked 3",
            ShapeBuilder::with(&curve)
                .stroke((Color::WHITE, 3.0))
                .build(),
        ),
    ]
}

fn part_1() {
    println!("tolerance  vertices  triangles      time   shape");
    for (name, shape) in shapes_to_measure() {
        for tolerance in [1.0, 0.1, 0.01] {
            let (vertices, triangles) = tessellate(&shape, tolerance);
            let times = (0..400)
                .map(|_| {
                    let start = Instant::now();
                    std::hint::black_box(tessellate(&shape, tolerance));
                    start.elapsed()
                })
                .collect();
            println!(
                "{tolerance:>9} {vertices:>9} {triangles:>10} {:>7.1} us   {name}",
                median(times).as_secs_f64() * 1e6
            );
        }
    }
}

// ANCHOR: recolor_app
/// A thousand stations, each with its own material, in a headless app with
/// lyon's plugin: what `ShapePlugin` does in `PostUpdate`, without a GPU.
fn stations_app() -> App {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, AssetPlugin::default()))
        .init_asset::<Mesh>()
        // Before `ShapePlugin`, which stores its shared material in it.
        .init_asset::<ColorMaterial>()
        .add_plugins(ShapePlugin);
    let world = app.world_mut();
    for i in 0..1000 {
        let material = world
            .resource_mut::<Assets<ColorMaterial>>()
            .add(Color::WHITE);
        let at = Vec3::new((i % 40) as f32 * 160.0, (i / 40) as f32 * 100.0, 0.0);
        world.spawn((
            station(),
            MeshMaterial2d(material),
            Transform::from_translation(at),
        ));
    }
    app.update();
    app
}
// ANCHOR_END: recolor_app

/// The median time of an update, over `frames` frames, after `change`.
fn time_updates(
    app: &mut App,
    frames: usize,
    change: fn(&mut World, usize),
) -> Duration {
    let times = (0..frames)
        .map(|frame| {
            change(app.world_mut(), frame);
            let start = Instant::now();
            app.update();
            start.elapsed()
        })
        .collect();
    median(times)
}

fn hue(frame: usize) -> Color {
    Color::hsl((frame * 37 % 360) as f32, 0.4, 0.6)
}

fn nothing(_: &mut World, _: usize) {}

// ANCHOR: recolor
fn through_the_shape(world: &mut World, frame: usize) {
    let mut shapes = world.query::<&mut Shape>();
    for mut shape in shapes.iter_mut(world) {
        if let Some(fill) = shape.fill.as_mut() {
            fill.color = hue(frame);
        }
    }
}

fn through_the_material(world: &mut World, frame: usize) {
    let mut handles = world.query::<&MeshMaterial2d<ColorMaterial>>();
    let handles: Vec<_> = handles.iter(world).map(|m| m.0.clone()).collect();
    let mut materials = world.resource_mut::<Assets<ColorMaterial>>();
    for handle in handles {
        if let Some(mut material) = materials.get_mut(&handle) {
            material.color = hue(frame);
        }
    }
}
// ANCHOR_END: recolor

fn part_2() {
    let mut app = stations_app();
    let meshes = |app: &App| app.world().resource::<Assets<Mesh>>().len();
    let quiet = time_updates(&mut app, 60, nothing);
    let shape = time_updates(&mut app, 60, through_the_shape);
    let after_shape = meshes(&app);
    let material = time_updates(&mut app, 60, through_the_material);
    let ms = |d: Duration| d.as_secs_f64() * 1e3;
    let per_station =
        |d: Duration| (d.as_secs_f64() - quiet.as_secs_f64()) * 1e6 / 1000.0;
    println!();
    println!("1000 stations, median of 60 frames");
    println!("  nothing changes:         {:>6.2} ms a frame", ms(quiet));
    println!(
        "  recolor through Shape:   {:>6.2} ms a frame ({:.2} us a station; {} meshes)",
        ms(shape),
        per_station(shape),
        after_shape
    );
    println!(
        "  recolor through material:{:>6.2} ms a frame ({:.2} us a station)",
        ms(material),
        per_station(material)
    );
}

fn main() {
    part_1();
    part_2();
}
