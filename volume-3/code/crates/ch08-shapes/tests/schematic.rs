//! Shapes as entities, headless: what a lyon shape is in the world, what a
//! recolor costs it, and how the schematic follows the line.

use std::time::Duration;

use bevy::mesh::VertexAttributeValues;
use bevy::prelude::*;
use bevy::sprite_render::{ColorMaterial, MeshMaterial2d};
use bevy::time::TimeUpdateStrategy;
use bevy_prototype_lyon::prelude::*;
use ch08_shapes::schematic::{Arrowhead, Frame, SlotRow, StrokePx};
use ch08_shapes::{
    Conveyor, LinePlugin, Queue, SchematicPlugin, Selected, Sensor, Station, Status,
    StrokeWidths, Tessellated,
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

#[test]
fn an_arrowhead_points_along_its_direction() {
    let corners = |head: &Arrowhead| -> Vec<Vec2> {
        let shape = ShapeBuilder::with(head).fill(Color::WHITE).build();
        shape
            .path
            .iter()
            .filter_map(|event| match event {
                tess::path::PathEvent::Begin { at } => Some(at),
                tess::path::PathEvent::Line { to, .. } => Some(to),
                _ => None,
            })
            .map(|p| Vec2::new(p.x, p.y))
            .collect()
    };
    let down = Arrowhead {
        tip: Vec2::new(10.0, 0.0),
        direction: Vec2::new(0.0, -5.0),
        length: 4.0,
        width: 2.0,
    };
    assert_eq!(
        corners(&down),
        [
            Vec2::new(10.0, 0.0),
            Vec2::new(11.0, 4.0),
            Vec2::new(9.0, 4.0)
        ]
    );
    // Without a direction, it points along +X.
    let unknown = Arrowhead {
        direction: Vec2::ZERO,
        ..down
    };
    assert_eq!(
        corners(&unknown),
        [
            Vec2::new(10.0, 0.0),
            Vec2::new(6.0, 1.0),
            Vec2::new(6.0, -1.0)
        ]
    );
}

/// The line's state: statuses, queues and sensor readings, in query order.
type LineState = (Vec<Status>, Vec<usize>, Vec<(bool, bool)>);

fn line_state(world: &mut World) -> LineState {
    let statuses = world.query::<&Status>().iter(world).copied().collect();
    let queues = world
        .query::<(&Conveyor, &Queue)>()
        .iter(world)
        .map(|(conveyor, queue)| {
            assert!(queue.0 <= conveyor.capacity, "a queue over capacity");
            queue.0
        })
        .collect();
    let sensors = world
        .query::<&Sensor>()
        .iter(world)
        .map(|s| (s.blocked, s.good))
        .collect();
    (statuses, queues, sensors)
}

/// One step of the script a frame: every update is a second (virtual
/// time's steps are at most a quarter of a second, unless told otherwise).
fn script_run(seconds: usize) -> Vec<LineState> {
    let mut app = App::new();
    let second = Duration::from_secs(1);
    app.add_plugins((MinimalPlugins, LinePlugin))
        .insert_resource(TimeUpdateStrategy::ManualDuration(second));
    app.world_mut()
        .resource_mut::<Time<Virtual>>()
        .set_max_delta(second);
    (0..seconds)
        .map(|_| {
            app.update();
            line_state(app.world_mut())
        })
        .collect()
}

#[test]
fn the_script_changes_one_kind_of_thing_at_a_time_the_same_way_every_run() {
    let states = script_run(31);
    assert_eq!(states, script_run(31));
    let (mut statuses, mut queues, mut sensors) = (0, 0, 0);
    for pair in states.windows(2) {
        let (a, b) = (&pair[0], &pair[1]);
        let changed = [a.0 != b.0, a.1 != b.1, a.2 != b.2];
        assert!(
            changed.iter().filter(|&&c| c).count() <= 1,
            "{a:?} -> {b:?}"
        );
        statuses += usize::from(changed[0]);
        queues += usize::from(changed[1]);
        sensors += usize::from(changed[2]);
    }
    // Every third second a sensor toggles; queues and statuses change on
    // most of their turns (a few land on the value they had).
    assert_eq!(sensors, 10, "{sensors} sensor changes");
    assert!(
        statuses > 0 && queues > 0,
        "{statuses} statuses, {queues} queues"
    );
}

#[test]
fn pixel_strokes_follow_the_zoom_and_are_rebuilt_only_when_it_changes() {
    let mut app = line_app();
    // No script while the test runs: only the widths change.
    app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::ZERO));
    app.world_mut().spawn((
        Camera2d,
        Projection::Orthographic(OrthographicProjection {
            scale: 2.0,
            ..OrthographicProjection::default_2d()
        }),
    ));
    app.update();
    assert_eq!(app.world().resource::<Tessellated>().0, 0, "world units");

    *app.world_mut().resource_mut::<StrokeWidths>() = StrokeWidths::Pixels;
    app.update();
    let world = app.world_mut();
    let strokes: Vec<(f32, f32)> = world
        .query::<(&StrokePx, &Shape)>()
        .iter(world)
        .map(|(px, shape)| (px.0, shape.stroke.unwrap().options.line_width))
        .collect();
    // Frames, conveyors, their hit areas and slots, and the sensors.
    assert_eq!(strokes.len(), 25);
    assert!(strokes.iter().all(|&(px, width)| width == 2.0 * px));
    assert_eq!(app.world().resource::<Tessellated>().0, 25);
    // The same zoom again: every shape is read, none is rebuilt.
    app.update();
    assert_eq!(app.world().resource::<Tessellated>().0, 0);
}
