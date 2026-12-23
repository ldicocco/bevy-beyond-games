//! The line drawn as a schematic with `bevy_prototype_lyon`: the shapes are
//! added to the model's own entities, so a station's body is the station,
//! and picking it picks the station.
//!
//! Colors that change often (a station's status, a conveyor under the
//! pointer) go through a material of the element's own, which multiplies
//! the shape's white vertex colors; geometry that changes (a queue, a
//! selection's frame, a sensor) is rebuilt, which tessellates it again.

use bevy::picking::hover::Hovered;
use bevy::prelude::*;
use bevy::sprite_render::{ColorMaterial, MeshMaterial2d};
use bevy_prototype_lyon::prelude::*;

use crate::line::{
    Conveyor, Place, Queue, Route, STATION_SIZE, Sensor, Station, Status,
};

// ANCHOR: slot_row
/// A buffer as a row of slots: `count` squares of `size`, `gap` apart,
/// starting at `origin`, the lower left corner of the first.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SlotRow {
    pub origin: Vec2,
    pub count: usize,
    pub size: f32,
    pub gap: f32,
}

impl Geometry<tess::path::path::Builder> for SlotRow {
    fn add_geometry(&self, b: &mut tess::path::path::Builder) {
        for i in 0..self.count {
            let x = self.origin.x + i as f32 * (self.size + self.gap);
            let corner = tess::math::point(x, self.origin.y);
            let rect = tess::math::Box2D::new(
                corner,
                corner + tess::math::vector(self.size, self.size),
            );
            b.add_rectangle(&rect, tess::path::Winding::Positive);
        }
    }
}
// ANCHOR_END: slot_row

/// An arrowhead whose tip is at `tip`, pointing along `direction`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Arrowhead {
    pub tip: Vec2,
    pub direction: Vec2,
    pub length: f32,
    pub width: f32,
}

impl Geometry<tess::path::path::Builder> for Arrowhead {
    fn add_geometry(&self, b: &mut tess::path::path::Builder) {
        let along = self.direction.normalize_or(Vec2::X);
        let across = along.perp() * self.width / 2.0;
        let base = self.tip - along * self.length;
        shapes::Polygon {
            points: vec![self.tip, base + across, base - across],
            closed: true,
        }
        .add_geometry(b);
    }
}

/// Selected by the user, as in Volume 1, Chapter 22.
#[derive(Component, Debug, Default)]
pub struct Selected;

/// A stroke's width in pixels, for the shapes that keep their lines thin
/// at any zoom (`StrokeWidths::Pixels`).
#[derive(Component, Clone, Copy, Debug)]
pub struct StrokePx(pub f32);

/// The frame around a station's body, which shows its selection.
#[derive(Component, Default)]
pub struct Frame {
    pub selected: bool,
}

/// The filled part of a conveyor's buffer, which shows its queue.
#[derive(Component)]
pub struct QueueFill {
    pub slots: SlotRow,
}

/// The invisible, wider shape that makes a thin conveyor easy to hit.
#[derive(Component)]
pub struct HitArea;

/// The element's own material, whose color tints its white shape.
#[derive(Component, Clone, Debug)]
pub struct OwnMaterial(pub Handle<ColorMaterial>);

pub const INK: Color = Color::srgb(0.16, 0.18, 0.21);
pub const CONVEYOR: Color = Color::srgb(0.40, 0.44, 0.50);
pub const CONVEYOR_HOVERED: Color = Color::srgb(0.20, 0.50, 0.95);
pub const SELECTION: Color = Color::srgb(0.20, 0.55, 1.0);
pub const PAPER: Color = Color::srgb(0.96, 0.96, 0.94);

/// Status as the body's color, Chapter 10's muted colors.
pub fn status_color(status: Status) -> Color {
    match status {
        Status::Running => Color::srgb(0.55, 0.68, 0.58),
        Status::Idle => Color::srgb(0.66, 0.68, 0.70),
        Status::Blocked => Color::srgb(0.80, 0.67, 0.40),
        Status::Down => Color::srgb(0.70, 0.42, 0.40),
    }
}

/// A station's frame: thin and dark, or thick and blue when selected.
pub fn frame(selected: bool) -> Shape {
    let (color, width) = if selected {
        (SELECTION, 5.0)
    } else {
        (INK, 1.5)
    };
    ShapeBuilder::with(&body_rect())
        .stroke((color, width))
        .build()
}

fn body_rect() -> shapes::Rectangle {
    shapes::Rectangle {
        extents: STATION_SIZE,
        origin: shapes::RectangleOrigin::Center,
        radii: Some(shapes::BorderRadii::single(12.0)),
    }
}

// ANCHOR: draw_stations
/// A station becomes a rounded rectangle, filled white and tinted by a
/// material of its own, with a frame and its name as children. The body
/// is on the station's entity: a click on it is a click on the station.
fn draw_stations(
    stations: Query<(Entity, &Station, &Place, &Status), Added<Station>>,
    mut materials: ResMut<Assets<ColorMaterial>>,
    mut commands: Commands,
) {
    for (entity, station, place, status) in &stations {
        let material = materials.add(status_color(*status));
        commands
            .entity(entity)
            .insert((
                ShapeBuilder::with(&body_rect()).fill(Color::WHITE).build(),
                MeshMaterial2d(material.clone()),
                OwnMaterial(material),
                Transform::from_translation(place.0.extend(1.0)),
                Hovered::default(),
            ))
            .with_children(|parts| {
                parts.spawn((
                    Frame::default(),
                    frame(false),
                    StrokePx(1.5),
                    Transform::from_xyz(0.0, 0.0, 0.1),
                ));
                parts.spawn((
                    Text2d::new(station.name),
                    TextFont::from_font_size(20.0),
                    TextColor(INK),
                    Transform::from_xyz(0.0, 0.0, 0.2),
                    Pickable::IGNORE,
                ));
            });
    }
}
// ANCHOR_END: draw_stations

// ANCHOR: draw_conveyors
/// A conveyor becomes a polyline with an arrowhead, a row of slots for its
/// buffer above its longest segment, and a wide, invisible hit area.
fn draw_conveyors(
    conveyors: Query<(Entity, &Conveyor, &Route, &Queue), Added<Conveyor>>,
    mut materials: ResMut<Assets<ColorMaterial>>,
    mut commands: Commands,
) {
    for (entity, conveyor, route, queue) in &conveyors {
        let points = &route.0;
        // A route without a segment draws nothing.
        let &[.., before, last] = points.as_slice() else {
            continue;
        };
        let line = shapes::Polygon {
            points: points.clone(),
            closed: false,
        };
        let material = materials.add(CONVEYOR);
        let mut stroke = Stroke::new(Color::WHITE, 3.0);
        stroke.options.line_join = LineJoin::Round;
        // The buffer's slots stand above the route's longest segment.
        let &[a, b] = points
            .array_windows()
            .max_by(|[a, b], [c, d]| a.distance(*b).total_cmp(&c.distance(*d)))
            .unwrap_or(&[before, last]);
        let slots = SlotRow {
            origin: Vec2::new(a.x.min(b.x), a.y.max(b.y)) + Vec2::new(14.0, 8.0),
            count: conveyor.capacity,
            size: 9.0,
            gap: 3.0,
        };
        commands
            .entity(entity)
            .insert((
                ShapeBuilder::with(&line).stroke(stroke).build(),
                MeshMaterial2d(material.clone()),
                OwnMaterial(material.clone()),
                StrokePx(3.0),
                Transform::default(),
                Hovered::default(),
            ))
            .with_children(|parts| {
                let tip = Arrowhead {
                    tip: last,
                    direction: last - before,
                    length: 14.0,
                    width: 11.0,
                };
                parts.spawn((
                    ShapeBuilder::with(&tip).fill(Color::WHITE).build(),
                    MeshMaterial2d(material),
                    Transform::from_xyz(0.0, 0.0, 0.1),
                ));
                // The hit area: 18 pixels wide, fully transparent. Drawn
                // (and so pickable), but never seen.
                parts.spawn((
                    HitArea,
                    ShapeBuilder::with(&line)
                        .stroke((Color::NONE, 18.0))
                        .build(),
                    StrokePx(18.0),
                    Transform::from_xyz(0.0, 0.0, 0.05),
                ));
                parts.spawn((
                    ShapeBuilder::with(&slots).stroke((INK, 1.0)).build(),
                    StrokePx(1.0),
                    Transform::from_xyz(0.0, 0.0, 0.2),
                    Pickable::IGNORE,
                ));
                parts.spawn((
                    QueueFill { slots },
                    queue_fill(slots, queue.0),
                    Transform::from_xyz(0.0, 0.0, 0.15),
                    Pickable::IGNORE,
                ));
            });
    }
}

/// The first `count` slots, filled.
pub fn queue_fill(slots: SlotRow, count: usize) -> Shape {
    let filled = SlotRow { count, ..slots };
    ShapeBuilder::with(&filled)
        .fill(Color::srgb(0.85, 0.62, 0.30))
        .build()
}
// ANCHOR_END: draw_conveyors

/// A light barrier: a small circle near the end of its conveyor, filled
/// while it is blocked, outlined in red while its reading is bad.
pub fn sensor_shape(sensor: &Sensor) -> Shape {
    let circle = shapes::Circle {
        radius: 7.0,
        center: Vec2::ZERO,
    };
    let fill = if sensor.blocked { INK } else { PAPER };
    let edge = if sensor.good {
        INK
    } else {
        Color::srgb(0.85, 0.15, 0.12)
    };
    ShapeBuilder::with(&circle)
        .fill(fill)
        .stroke((edge, 2.0))
        .build()
}

fn draw_sensors(
    sensors: Query<(Entity, &Sensor), Added<Sensor>>,
    routes: Query<&Route>,
    mut commands: Commands,
) {
    for (entity, sensor) in &sensors {
        let Ok(route) = routes.get(sensor.conveyor) else {
            continue;
        };
        let &[.., before, last] = route.0.as_slice() else {
            continue;
        };
        let at = last - (last - before).normalize_or(Vec2::X) * 30.0;
        commands.entity(entity).insert((
            sensor_shape(sensor),
            StrokePx(2.0),
            Transform::from_translation(at.extend(0.5)),
        ));
    }
}

// ANCHOR: recolor
/// A changed status tints the body through its own material: no
/// tessellation, no new mesh, one changed material.
fn recolor_stations(
    stations: Query<(&Status, &OwnMaterial), Changed<Status>>,
    mut materials: ResMut<Assets<ColorMaterial>>,
) {
    for (status, own) in &stations {
        if let Some(mut material) = materials.get_mut(&own.0) {
            material.color = status_color(*status);
        }
    }
}
// ANCHOR_END: recolor

// ANCHOR: rebuild
/// A changed queue, sensor or selection changes geometry or vertex colors:
/// the shape is replaced, and lyon tessellates it again.
fn rebuild_queues(
    conveyors: Query<(&Queue, &Children), Changed<Queue>>,
    mut fills: Query<(&QueueFill, &mut Shape)>,
) {
    for (queue, children) in &conveyors {
        for child in children {
            if let Ok((fill, mut shape)) = fills.get_mut(*child) {
                *shape = queue_fill(fill.slots, queue.0);
            }
        }
    }
}

fn rebuild_sensors(mut sensors: Query<(&Sensor, &mut Shape), Changed<Sensor>>) {
    for (sensor, mut shape) in &mut sensors {
        *shape = sensor_shape(sensor);
    }
}

/// The frame follows the station's selection, removals included: the few
/// stations are checked every frame, and a frame is rebuilt only when its
/// state differs.
fn rebuild_frames(
    stations: Query<(Has<Selected>, &Children), With<Station>>,
    mut frames: Query<(&mut Frame, &mut Shape, &mut StrokePx)>,
) {
    for (selected, children) in &stations {
        for child in children {
            if let Ok((mut state, mut shape, mut px)) = frames.get_mut(*child)
                && state.selected != selected
            {
                state.selected = selected;
                *shape = frame(selected);
                px.0 = if selected { 5.0 } else { 1.5 };
            }
        }
    }
}
// ANCHOR_END: rebuild

// ANCHOR: hover
/// The conveyor under the pointer, its hit area included, turns blue:
/// `Hovered` covers the entity and its descendants (Chapter 10).
#[allow(clippy::type_complexity)]
fn hover_conveyors(
    conveyors: Query<(&Hovered, &OwnMaterial), (With<Conveyor>, Changed<Hovered>)>,
    mut materials: ResMut<Assets<ColorMaterial>>,
) {
    for (hovered, own) in &conveyors {
        if let Some(mut material) = materials.get_mut(&own.0) {
            material.color = if hovered.get() {
                CONVEYOR_HOVERED
            } else {
                CONVEYOR
            };
        }
    }
}
// ANCHOR_END: hover

// ANCHOR: select
/// A click on a station's body, or on its frame, which bubbles up to it,
/// selects that station alone; a click on the background clears.
fn click_station(
    mut click: On<PointerClick>,
    stations: Query<(), With<Station>>,
    windows: Query<(), With<Window>>,
    selection: Query<Entity, With<Selected>>,
    mut commands: Commands,
) {
    let on_station = stations.contains(click.entity);
    if !(on_station || windows.contains(click.entity)) {
        return;
    }
    click.propagate(false);
    for entity in &selection {
        if entity != click.entity {
            commands.entity(entity).remove::<Selected>();
        }
    }
    if on_station {
        commands.entity(click.entity).insert(Selected);
    }
}
// ANCHOR_END: select

/// How strokes behave under zoom: in world units, as lyon draws them, or
/// kept at their width in pixels by tessellating them again.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum StrokeWidths {
    #[default]
    World,
    Pixels,
}

// ANCHOR: pixel_strokes
/// With `StrokeWidths::Pixels`, a stroke is as wide as its `StrokePx` times
/// the projection's scale, so every stroke is rebuilt whenever the zoom
/// changes. Reading a `Shape` does not mark it changed; only a write does.
fn keep_strokes_in_pixels(
    widths: Res<StrokeWidths>,
    projection: Single<&Projection, With<Camera2d>>,
    mut shapes: Query<(&mut Shape, &StrokePx)>,
) {
    let scale = match (*widths, *projection) {
        (StrokeWidths::Pixels, Projection::Orthographic(ortho)) => ortho.scale,
        _ => 1.0,
    };
    for (mut shape, px) in &mut shapes {
        let wanted = px.0 * scale;
        let current = shape.stroke.map(|s| s.options.line_width);
        if current.is_some_and(|width| width != wanted)
            && let Some(stroke) = shape.stroke.as_mut()
        {
            stroke.options.line_width = wanted;
        }
    }
}
// ANCHOR_END: pixel_strokes

/// How many shapes lyon tessellated in the last frame.
#[derive(Resource, Clone, Copy, Debug, Default)]
pub struct Tessellated(pub usize);

fn count_tessellations(
    changed: Query<(), Changed<Shape>>,
    mut count: ResMut<Tessellated>,
) {
    count.0 = changed.iter().count();
}

/// Draws the model's line as a schematic. Needs `ShapePlugin` and a
/// picking backend that sees 2D meshes (`MeshPickingPlugin`).
pub struct SchematicPlugin;

impl Plugin for SchematicPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<StrokeWidths>()
            .init_resource::<Tessellated>()
            .add_observer(click_station)
            .add_systems(
                Update,
                (
                    (draw_stations, draw_conveyors, draw_sensors).chain(),
                    (
                        recolor_stations,
                        rebuild_queues,
                        rebuild_sensors,
                        rebuild_frames,
                        hover_conveyors,
                        keep_strokes_in_pixels,
                    ),
                )
                    .chain(),
            )
            .add_systems(
                PostUpdate,
                count_tessellations.before(bevy_prototype_lyon::plugin::BuildShapes),
            );
    }
}
