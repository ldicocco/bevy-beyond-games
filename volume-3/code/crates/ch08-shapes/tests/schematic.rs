//! Shapes as entities, headless: what a lyon shape is in the world, what a
//! recolor costs it, and how the schematic follows the line.

use std::time::Duration;

use bevy::camera::NormalizedRenderTarget;
use bevy::mesh::VertexAttributeValues;
use bevy::picking::backend::HitData;
use bevy::picking::events::{Pointer, PointerClick};
use bevy::picking::hover::Hovered;
use bevy::picking::pointer::{Location, PointerButton, PointerId};
use bevy::prelude::*;
use bevy::sprite_render::{ColorMaterial, MeshMaterial2d};
use bevy::time::TimeUpdateStrategy;
use bevy_prototype_lyon::prelude::*;
use ch08_shapes::schematic::{
    Arrowhead, CONVEYOR, CONVEYOR_HOVERED, Frame, INK, OwnMaterial, PAPER, QueueFill,
    SlotRow, StrokePx, status_color,
};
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

/// The line and its schematic, drawn. No time passes, so the script never
/// runs: only what a test changes changes.
fn line_app() -> App {
    let mut app = shapes_app();
    app.add_plugins((LinePlugin, SchematicPlugin))
        .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::ZERO));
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
    // Thirty steps, ten for each kind. A sensor toggles on every turn; a
    // status and a queue each land twice on the value they had.
    assert_eq!((statuses, queues, sensors), (8, 8, 10));
}

#[test]
fn pixel_strokes_follow_the_zoom_and_are_rebuilt_only_when_it_changes() {
    let mut app = line_app();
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

/// The element's own material, as the schematic gave it.
fn own_color(app: &App, entity: Entity) -> Color {
    let world = app.world();
    let own = world.get::<OwnMaterial>(entity).unwrap();
    world
        .resource::<Assets<ColorMaterial>>()
        .get(&own.0)
        .unwrap()
        .color
}

#[test]
fn a_status_change_recolors_the_material_and_tessellates_nothing() {
    let mut app = line_app();
    let world = app.world_mut();
    let (station, status, mesh) = world
        .query_filtered::<(Entity, &Status, &Mesh2d), With<Station>>()
        .iter(world)
        .map(|(entity, status, mesh)| (entity, *status, mesh.0.id()))
        .next()
        .unwrap();
    assert_eq!(own_color(&app, station), status_color(status));

    *app.world_mut().get_mut::<Status>(station).unwrap() = Status::Down;
    app.update();
    assert_eq!(own_color(&app, station), status_color(Status::Down));
    assert_eq!(app.world().resource::<Tessellated>().0, 0);
    let after = app.world().get::<Mesh2d>(station).unwrap().0.id();
    assert_eq!(after, mesh, "the body keeps its mesh");
}

#[test]
fn a_sensor_change_rebuilds_its_circle_alone() {
    let mut app = line_app();
    let world = app.world_mut();
    let sensor = world
        .query_filtered::<Entity, With<Sensor>>()
        .iter(world)
        .next()
        .unwrap();
    let fill = |app: &App| {
        let shape = app.world().get::<Shape>(sensor).unwrap();
        shape.fill.map(|fill| fill.color)
    };
    assert_eq!(fill(&app), Some(PAPER));

    let mut reading = app.world_mut().get_mut::<Sensor>(sensor).unwrap();
    reading.blocked = true;
    reading.good = false;
    app.update();
    assert_eq!(fill(&app), Some(INK), "filled while blocked");
    let shape = app.world().get::<Shape>(sensor).unwrap();
    let edge = shape.stroke.map(|stroke| stroke.color);
    assert_eq!(edge, Some(Color::srgb(0.85, 0.15, 0.12)), "red while bad");
    assert_eq!(app.world().resource::<Tessellated>().0, 1);
}

#[test]
fn a_buffer_stands_above_the_longest_segment_of_its_route() {
    let mut app = line_app();
    let world = app.world_mut();
    let fills: Vec<(Entity, SlotRow)> = world
        .query::<(&QueueFill, &ChildOf)>()
        .iter(world)
        .map(|(fill, parent)| (parent.parent(), fill.slots))
        .collect();
    let mut origins: Vec<(usize, Vec2)> = fills
        .into_iter()
        .map(|(conveyor, slots)| {
            let capacity = world.get::<Conveyor>(conveyor).unwrap().capacity;
            assert_eq!(slots.count, capacity, "a slot per part");
            (capacity, slots.origin)
        })
        .collect();
    origins.sort_by(|a, b| a.1.x.total_cmp(&b.1.x));
    // Straight conveyors run at y 60 between the stations; the rework
    // loop's longest segment is the bottom one, from x 500 to -250 at y -120.
    assert_eq!(
        origins,
        [
            (6, Vec2::new(-411.0, 68.0)),
            (8, Vec2::new(-236.0, -112.0)),
            (6, Vec2::new(-161.0, 68.0)),
            (6, Vec2::new(89.0, 68.0)),
            (6, Vec2::new(339.0, 68.0)),
        ]
    );
}

#[test]
fn a_hovered_conveyor_turns_blue_and_back() {
    let mut app = line_app();
    let world = app.world_mut();
    let conveyor = world
        .query_filtered::<Entity, With<Conveyor>>()
        .iter(world)
        .next()
        .unwrap();
    assert_eq!(own_color(&app, conveyor), CONVEYOR);
    app.world_mut().entity_mut(conveyor).insert(Hovered(true));
    app.update();
    assert_eq!(own_color(&app, conveyor), CONVEYOR_HOVERED);
    app.world_mut().entity_mut(conveyor).insert(Hovered(false));
    app.update();
    assert_eq!(own_color(&app, conveyor), CONVEYOR);
}

/// A primary click on `entity`, as mesh picking would trigger it.
fn click(entity: Entity) -> PointerClick {
    let location = Location {
        target: NormalizedRenderTarget::None {
            width: 1280,
            height: 720,
        },
        position: Vec2::ZERO,
    };
    PointerClick {
        entity,
        pointer: Pointer::new(PointerId::Mouse, location),
        button: PointerButton::Primary,
        hit: HitData::new(Entity::PLACEHOLDER, 0.0, None, None),
        duration: Duration::from_millis(80),
        count: 1,
    }
}

#[test]
fn a_click_selects_one_station_and_a_click_on_the_window_clears() {
    let mut app = line_app();
    let window = app.world_mut().spawn(Window::default()).id();
    let world = app.world_mut();
    let stations: Vec<Entity> = world
        .query_filtered::<Entity, With<Station>>()
        .iter(world)
        .collect();
    let frame_of = |world: &mut World, station: Entity| {
        world
            .query_filtered::<(Entity, &ChildOf), With<Frame>>()
            .iter(world)
            .find(|(_, parent)| parent.parent() == station)
            .map(|(frame, _)| frame)
            .unwrap()
    };
    let selected = |world: &mut World| -> Vec<Entity> {
        world
            .query_filtered::<Entity, With<Selected>>()
            .iter(world)
            .collect()
    };
    world.entity_mut(stations[0]).insert(Selected);

    // A click on the Mill's frame bubbles up to the Mill. (The observer's
    // commands are applied by the flush.)
    let frame = frame_of(world, stations[1]);
    world.trigger(click(frame));
    world.flush();
    assert_eq!(selected(world), [stations[1]]);
    // A click on a conveyor is no click on a station: nothing changes.
    let conveyor = world
        .query_filtered::<Entity, With<Conveyor>>()
        .iter(world)
        .next()
        .unwrap();
    world.trigger(click(conveyor));
    world.flush();
    assert_eq!(selected(world), [stations[1]]);
    // The background is the window.
    world.trigger(click(window));
    world.flush();
    assert!(selected(world).is_empty());
}
