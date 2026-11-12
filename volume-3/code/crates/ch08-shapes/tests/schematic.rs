//! Shapes as entities, headless: what a lyon shape is in the world, what a
//! recolor costs it, and how the schematic follows the line.

use bevy::mesh::VertexAttributeValues;
use bevy::prelude::*;
use bevy::sprite_render::{ColorMaterial, MeshMaterial2d};
use bevy_prototype_lyon::prelude::*;
use ch08_shapes::schematic::{Frame, SlotRow};
use ch08_shapes::{
    LinePlugin, Queue, SchematicPlugin, Selected, Sensor, Station, Tessellated,
};

fn shapes_app() -> App {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, AssetPlugin::default()))
        .init_asset::<Mesh>()
        .init_asset::<ColorMaterial>()
        .add_plugins(ShapePlugin);
    app
}

fn station_shape() -> Shape {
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

// ANCHOR: entity_test
/// A shape is a 2D mesh entity: `Shape` requires `Mesh2d` and a material,
/// and `ShapePlugin` fills the mesh in `PostUpdate`, with the fill's and
/// the stroke's colors in its vertices.
#[test]
fn a_shape_is_a_2d_mesh_with_its_colors_in_the_vertices() {
    let mut app = shapes_app();
    let entity = app.world_mut().spawn(station_shape()).id();
    app.update();
    let world = app.world();
    let mesh = world.get::<Mesh2d>(entity).unwrap();
    let mesh = world.resource::<Assets<Mesh>>().get(&mesh.0).unwrap();
    assert_eq!(mesh.count_vertices(), 98);
    let Some(VertexAttributeValues::Float32x4(colors)) =
        mesh.attribute(Mesh::ATTRIBUTE_COLOR)
    else {
        panic!("no vertex colors");
    };
    let white = colors
        .iter()
        .filter(|c| **c == [1.0, 1.0, 1.0, 1.0])
        .count();
    let black = colors
        .iter()
        .filter(|c| **c == [0.0, 0.0, 0.0, 1.0])
        .count();
    assert_eq!((white, black), (32, 66));
    // Every shape shares one white material, unless it is given its own.
    assert!(world.get::<MeshMaterial2d<ColorMaterial>>(entity).is_some());
}
// ANCHOR_END: entity_test

// ANCHOR: recolor_test
/// A color in the `Shape` is a vertex color: changing it tessellates the
/// shape again and makes a new mesh. A color in the shape's own material
/// tints the white vertices and leaves the mesh alone.
#[test]
fn a_recolor_through_the_shape_makes_a_new_mesh() {
    let mut app = shapes_app();
    let material = app
        .world_mut()
        .resource_mut::<Assets<ColorMaterial>>()
        .add(Color::WHITE);
    let entity = app
        .world_mut()
        .spawn((station_shape(), MeshMaterial2d(material.clone())))
        .id();
    app.update();
    let mesh = |app: &App| app.world().get::<Mesh2d>(entity).unwrap().0.id();
    let before = mesh(&app);

    let mut materials = app.world_mut().resource_mut::<Assets<ColorMaterial>>();
    materials.get_mut(&material).unwrap().color = Color::srgb(0.7, 0.4, 0.4);
    app.update();
    assert_eq!(mesh(&app), before, "the material leaves the mesh");

    let mut shape = app.world_mut().get_mut::<Shape>(entity).unwrap();
    shape.fill = Some(Fill::color(Color::srgb(0.7, 0.4, 0.4)));
    app.update();
    assert_ne!(mesh(&app), before, "the shape's color is a new mesh");
}
// ANCHOR_END: recolor_test

#[test]
fn a_slot_row_is_one_path_of_closed_squares() {
    let row = SlotRow {
        origin: Vec2::ZERO,
        count: 6,
        size: 9.0,
        gap: 3.0,
    };
    let shape = ShapeBuilder::with(&row).stroke((Color::BLACK, 1.0)).build();
    let closed = shape
        .path
        .iter()
        .filter(|event| matches!(event, tess::path::PathEvent::End { close: true, .. }))
        .count();
    assert_eq!(closed, 6);
}

fn line_app() -> App {
    let mut app = shapes_app();
    app.add_plugins((LinePlugin, SchematicPlugin));
    app.update();
    app.update();
    app
}

// ANCHOR: schematic_test
/// The schematic's shapes are on the model's entities, and a change of the
/// model rebuilds only the shape it concerns.
#[test]
fn the_schematic_draws_on_the_models_entities() {
    let mut app = line_app();
    let world = app.world_mut();
    let stations: Vec<Entity> = world
        .query_filtered::<Entity, (With<Station>, With<Shape>, With<Mesh2d>)>()
        .iter(world)
        .collect();
    assert_eq!(stations.len(), 5);
    let sensors = world
        .query_filtered::<(), (With<Sensor>, With<Shape>)>()
        .iter(world)
        .count();
    assert_eq!(sensors, 5);

    // One queue changes: one shape, its filled slots, is tessellated again.
    let mut queues = world.query::<&mut Queue>();
    queues.iter_mut(world).next().unwrap().0 = 4;
    app.update();
    assert_eq!(app.world().resource::<Tessellated>().0, 1);

    // A selection rebuilds the station's frame, thicker; clearing it too.
    let frame_width = |app: &mut App| {
        let world = app.world_mut();
        let mut frames = world.query_filtered::<(&ChildOf, &Shape), With<Frame>>();
        frames
            .iter(world)
            .find(|(parent, _)| parent.parent() == stations[0])
            .and_then(|(_, shape)| shape.stroke)
            .map(|stroke| stroke.options.line_width)
    };
    assert_eq!(frame_width(&mut app), Some(1.5));
    app.world_mut().entity_mut(stations[0]).insert(Selected);
    app.update();
    assert_eq!(frame_width(&mut app), Some(5.0));
    app.world_mut().entity_mut(stations[0]).remove::<Selected>();
    app.update();
    assert_eq!(frame_width(&mut app), Some(1.5));
}
// ANCHOR_END: schematic_test
