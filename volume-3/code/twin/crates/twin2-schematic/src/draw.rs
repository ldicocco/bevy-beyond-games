//! The line as a drawing: Chapter 8's design on the twin's model, with
//! Chapter 9's symbols, labels and dimension lines.
//!
//! The model's entities already belong to the 3D view: Volume 2's view gives
//! each station a `Transform` at its footprint in the hall (in meters, Y
//! up), and each belt and part a mesh and a transform of their own. So the
//! drawing cannot go on them as Chapter 8's shapes did. Each drawing is an
//! entity of its own, linked to the model entity it stands for by a
//! relationship (`DrawingOf`), which Bevy keeps from both sides: the
//! station's `Drawings` lists them, and they are despawned with it.
//!
//! As in Chapter 8, colors that follow the model go through materials of
//! the drawing's own, and geometry is rebuilt only when it changes.

use std::f32::consts::{FRAC_PI_2, PI, TAU};

use bevy::picking::hover::Hovered;
use bevy::prelude::*;
use bevy::sprite_render::{ColorMaterial, MeshMaterial2d};
use bevy_prototype_lyon::prelude::*;
use twin2_core::prelude::*;
use twin2_viz::SelectedStation;
use twin2_viz_extras::config::{TwinView, TwinViewConfig};
use twin2_viz_extras::highlight::{ALARM, SELECTION, Selected, status_color};

use crate::svg::{Symbol, SymbolMesh, SymbolSettings, SymbolSpawned};
use crate::text::OutlineText;
use crate::{UNITS_PER_METER, on_schematic};

pub const INK: Color = Color::srgb(0.16, 0.18, 0.21);
pub const BELT: Color = Color::srgb(0.40, 0.44, 0.50);
pub const BELT_HOVERED: Color = Color::srgb(0.20, 0.50, 0.95);
pub const PARTS: Color = Color::srgb(0.85, 0.62, 0.30);
pub const ANNOTATION: Color = Color::srgb(0.20, 0.36, 0.55);

/// The symbol's size in the drawing (its SVG's 64 units) and the gap
/// between it and the station's body.
const SYMBOL: f32 = 64.0;
const SYMBOL_GAP: f32 = 8.0;
/// What the drawing needs above a station's body: the symbol, and the
/// dimension line with its label.
pub const SYMBOL_ROOM: f32 = SYMBOL_GAP + SYMBOL + 50.0;
/// How fast a symbol's parts turn while their station works.
const TURNS_PER_SECOND: f32 = 0.5;

// ANCHOR: relationship
/// A drawing of the schematic, and the model entity it stands for: one
/// relationship away, since the model entity's transform is the 3D view's.
#[derive(Component, Debug)]
#[relationship(relationship_target = Drawings)]
pub struct DrawingOf(pub Entity);

/// On a station or a belt: its drawings, kept by Bevy, and despawned with
/// it (`linked_spawn`).
#[derive(Component, Debug)]
#[relationship_target(relationship = DrawingOf, linked_spawn)]
pub struct Drawings(Vec<Entity>);

impl Drawings {
    pub fn entities(&self) -> &[Entity] {
        &self.0
    }
}
// ANCHOR_END: relationship

/// A station's drawing: its body, tinted by `material`, with the frame,
/// the name, the symbol and the utilization as children.
#[derive(Component, Debug)]
pub struct StationDrawing {
    pub material: Handle<ColorMaterial>,
}

/// A belt's drawing: the line and arrowhead, tinted by `material`, with the
/// buffer's slots and a hit area as children.
#[derive(Component, Debug)]
pub struct ConveyorDrawing {
    pub material: Handle<ColorMaterial>,
}

/// The dimension line along a belt, between its stations' centers.
#[derive(Component, Debug)]
pub struct DimensionDrawing;

/// The frame around a station's body, which shows its selection.
#[derive(Component, Debug, Default)]
pub struct Frame {
    pub selected: bool,
}

/// The filled slots of a belt's buffer, and how many it shows.
#[derive(Component, Debug)]
pub struct QueueFill {
    pub slots: SlotRow,
    pub shown: usize,
}

/// The label under a station with its utilization.
#[derive(Component, Debug)]
pub struct KpiLabel;

/// The child of a station's drawing that holds its symbol.
#[derive(Component, Debug)]
pub struct StationSymbol;

/// On a station's drawing once its symbol was looked up, found or not.
#[derive(Component, Debug)]
struct SymbolLookedUp;

/// A point of the hall's floor (meters; x along the hall, z across) on the
/// drawing: x to the right, -z up, at `UNITS_PER_METER`.
pub fn on_drawing(floor: Vec3) -> Vec2 {
    Vec2::new(floor.x, -floor.z) * UNITS_PER_METER
}

/// A station's footprint on the drawing.
pub fn footprint(placement: &Placement) -> Vec2 {
    Vec2::new(placement.size.x, placement.size.z) * UNITS_PER_METER
}

fn body(size: Vec2) -> shapes::Rectangle {
    shapes::Rectangle {
        extents: size,
        origin: shapes::RectangleOrigin::Center,
        radii: Some(shapes::BorderRadii::single(10.0)),
    }
}

/// A station's frame: thin and dark, or thick and blue when selected.
pub fn frame(size: Vec2, selected: bool) -> Shape {
    let (color, width) = if selected {
        (SELECTION, 5.0)
    } else {
        (INK, 1.5)
    };
    ShapeBuilder::with(&body(size))
        .stroke((color, width))
        .build()
}

/// A station without a drawing yet.
type Undrawn = (With<Station>, Without<Drawings>);

// ANCHOR: draw_stations
/// Every station without a drawing gets one: a rounded rectangle of its
/// footprint, filled white and tinted by a material of its own in the
/// status color, with its frame, name and utilization as children. The
/// body is pickable: mesh picking needs the marker (`require_markers`).
fn draw_stations(
    stations: Query<(Entity, &Name, &Placement, &StationStatus), Undrawn>,
    mut materials: ResMut<Assets<ColorMaterial>>,
    mut commands: Commands,
) {
    for (station, name, placement, status) in &stations {
        let size = footprint(placement);
        let material = materials.add(status_color(*status));
        commands
            .spawn((
                Name::new(format!("{name} (schematic)")),
                StationDrawing {
                    material: material.clone(),
                },
                DrawingOf(station),
                ShapeBuilder::with(&body(size)).fill(Color::WHITE).build(),
                MeshMaterial2d(material),
                Transform::from_translation(on_drawing(placement.floor).extend(1.0)),
                on_schematic(),
                Pickable::default(),
            ))
            .with_children(|parts| {
                parts.spawn((
                    Frame::default(),
                    frame(size, false),
                    Transform::from_xyz(0.0, 0.0, 0.1),
                    on_schematic(),
                ));
                parts.spawn((
                    OutlineText::new(name.as_str(), 15.0, INK),
                    Transform::from_xyz(0.0, 0.0, 0.2),
                    on_schematic(),
                ));
                parts.spawn((
                    KpiLabel,
                    OutlineText::new("", 12.0, INK),
                    Transform::from_xyz(0.0, -size.y / 2.0 - 16.0, 0.2),
                    on_schematic(),
                ));
            });
    }
}
// ANCHOR_END: draw_stations

/// A station drawing whose symbol has not been looked up yet.
type SymbolNotLookedUp = (With<StationDrawing>, Without<SymbolLookedUp>);

// ANCHOR: symbols
/// Once the view configuration is loaded, every station drawing gets the
/// symbol of its station's type above its body, loaded monochrome so that
/// materials of its own color it.
fn add_symbols(
    drawings: Query<(Entity, &DrawingOf), SymbolNotLookedUp>,
    stations: Query<(&Name, &Placement)>,
    view: Option<Res<TwinView>>,
    configs: Res<Assets<TwinViewConfig>>,
    asset_server: Res<AssetServer>,
    mut commands: Commands,
) {
    let Some(config) = view.and_then(|view| configs.get(&view.0)) else {
        return;
    };
    for (drawing, of) in &drawings {
        let Ok((name, placement)) = stations.get(of.0) else {
            continue;
        };
        commands.entity(drawing).insert(SymbolLookedUp);
        let Some(path) = config.symbol_of(name.as_str()) else {
            continue;
        };
        let symbol = asset_server
            .load_builder()
            .with_settings(|settings: &mut SymbolSettings| settings.monochrome = true)
            .load(path.clone());
        let above = footprint(placement).y / 2.0 + SYMBOL_GAP + SYMBOL / 2.0;
        commands.spawn((
            StationSymbol,
            Symbol(symbol),
            Transform::from_xyz(0.0, above, 0.2),
            on_schematic(),
            Pickable::default(),
            ChildOf(drawing),
        ));
    }
}

/// The station whose symbol this is, through the symbol's drawing.
fn station_of_symbol(
    symbol: Entity,
    parents: &Query<&ChildOf>,
    drawings: &Query<&DrawingOf>,
) -> Option<Entity> {
    let drawing = parents.get(symbol).ok()?.parent();
    Some(drawings.get(drawing).ok()?.0)
}

/// A symbol is drawn in ink, and in the alarm's red while its station is
/// down: its materials change, its meshes stay.
fn tint_symbols(
    symbols: Query<(Entity, &SymbolSpawned), With<StationSymbol>>,
    parents: Query<&ChildOf>,
    drawings: Query<&DrawingOf>,
    stations: Query<&StationStatus>,
    meshes: Query<&SymbolMesh>,
    mut materials: ResMut<Assets<ColorMaterial>>,
) {
    for (symbol, spawned) in &symbols {
        let down = station_of_symbol(symbol, &parents, &drawings)
            .and_then(|station| stations.get(station).ok())
            .is_some_and(|status| *status == StationStatus::Down);
        let color = if down { ALARM } else { INK };
        let children =
            std::iter::once(spawned.body).chain(spawned.parts.iter().copied());
        for mesh in meshes.iter_many(children).flatten() {
            if materials
                .get(&mesh.material)
                .is_some_and(|m| m.color != color)
                && let Some(mut material) = materials.get_mut(&mesh.material)
            {
                material.color = color;
            }
        }
    }
}

/// A symbol's parts (the saw's blade, the washer's fan) turn while their
/// station works, in wall-clock time, whatever the twin's speed.
fn turn_parts(
    time: Res<Time<Real>>,
    mut parts: Query<(&SymbolMesh, &ChildOf, &mut Transform)>,
    parents: Query<&ChildOf>,
    drawings: Query<&DrawingOf>,
    stations: Query<&StationStatus>,
) {
    let angle = -TAU * TURNS_PER_SECOND * time.delta_secs();
    for (mesh, symbol, mut transform) in &mut parts {
        if mesh.part.is_empty() {
            continue;
        }
        let working = station_of_symbol(symbol.parent(), &parents, &drawings)
            .and_then(|station| stations.get(station).ok())
            .is_some_and(|status| *status == StationStatus::Working);
        if working {
            transform.rotate_z(angle);
        }
    }
}
// ANCHOR_END: symbols

// ANCHOR: slot_row
/// A buffer as a row of slots (Chapter 8's `SlotRow`).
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

/// The first `count` slots, filled.
pub fn queue_fill(slots: SlotRow, count: usize) -> Shape {
    let filled = SlotRow { count, ..slots };
    ShapeBuilder::with(&filled).fill(PARTS).build()
}

fn arrowhead(tip: Vec2, direction: Vec2, length: f32, width: f32) -> shapes::Polygon {
    let along = direction.normalize_or(Vec2::X);
    let across = along.perp() * width / 2.0;
    let base = tip - along * length;
    shapes::Polygon {
        points: vec![tip, base + across, base - across],
        closed: true,
    }
}

fn polyline(points: Vec<Vec2>) -> shapes::Polygon {
    shapes::Polygon {
        points,
        closed: false,
    }
}

/// Where a line from `center` toward `other` leaves a rectangle of `size`.
fn edge_toward(center: Vec2, size: Vec2, other: Vec2) -> Vec2 {
    let d = (other - center).normalize_or(Vec2::X);
    let t = (size.x / 2.0 / d.x.abs()).min(size.y / 2.0 / d.y.abs());
    center + d * t
}

// ANCHOR: draw_conveyors
/// Every belt without a drawing gets one: a line from its station's edge to
/// the next one's, with an arrowhead, a row of slots for its capacity above
/// it, the filled slots for its load, and a wide, invisible hit area; and,
/// as a second drawing, the dimension between its stations' centers.
fn draw_conveyors(
    conveyors: Query<(Entity, &Conveyor, &FromStation, &ToStation), Without<Drawings>>,
    placements: Query<&Placement>,
    mut materials: ResMut<Assets<ColorMaterial>>,
    mut commands: Commands,
) {
    for (entity, conveyor, from, to) in &conveyors {
        let (Ok(a), Ok(b)) = (placements.get(from.0), placements.get(to.0)) else {
            continue;
        };
        let (a_center, b_center) = (on_drawing(a.floor), on_drawing(b.floor));
        let start = edge_toward(a_center, footprint(a), b_center);
        let end = edge_toward(b_center, footprint(b), a_center);
        let line = polyline(vec![start, end]);
        let material = materials.add(BELT);
        let mut stroke = Stroke::new(Color::WHITE, 3.0);
        stroke.options.line_join = LineJoin::Round;
        // The slots stand above the line, and shrink to fit a long buffer.
        let room = start.distance(end) - 40.0;
        let size = (room / conveyor.capacity.max(1) as f32 - 3.0).clamp(4.0, 12.0);
        let slots = SlotRow {
            origin: start.min(end) + Vec2::new(14.0, 8.0),
            count: conveyor.capacity,
            size,
            gap: 3.0,
        };
        let parts = conveyor.load.len().min(conveyor.capacity);
        commands
            .spawn((
                ConveyorDrawing {
                    material: material.clone(),
                },
                DrawingOf(entity),
                ShapeBuilder::with(&line).stroke(stroke).build(),
                MeshMaterial2d(material.clone()),
                Transform::default(),
                on_schematic(),
                Hovered::default(),
            ))
            .with_children(|children| {
                let tip = arrowhead(end, end - start, 14.0, 11.0);
                children.spawn((
                    ShapeBuilder::with(&tip).fill(Color::WHITE).build(),
                    MeshMaterial2d(material),
                    Transform::from_xyz(0.0, 0.0, 0.1),
                    on_schematic(),
                ));
                // Drawn (so pickable) but fully transparent.
                children.spawn((
                    ShapeBuilder::with(&line)
                        .stroke((Color::NONE, 18.0))
                        .build(),
                    Transform::from_xyz(0.0, 0.0, 0.05),
                    on_schematic(),
                    Pickable::default(),
                ));
                children.spawn((
                    ShapeBuilder::with(&slots).stroke((INK, 1.0)).build(),
                    Transform::from_xyz(0.0, 0.0, 0.2),
                    on_schematic(),
                ));
                children.spawn((
                    QueueFill {
                        slots,
                        shown: parts,
                    },
                    queue_fill(slots, parts),
                    Transform::from_xyz(0.0, 0.0, 0.15),
                    on_schematic(),
                ));
            });
        let above = footprint(a).y.max(footprint(b).y) / 2.0 + SYMBOL_GAP + SYMBOL;
        commands
            .spawn((
                DimensionDrawing,
                DrawingOf(entity),
                Transform::default(),
                Visibility::default(),
                on_schematic(),
            ))
            .with_children(|children| {
                dimension(children, a_center, b_center, above);
            });
    }
}
// ANCHOR_END: draw_conveyors

// ANCHOR: dimension
/// Chapter 9's dimension line between two points: extension lines that
/// start `clear` beside the points, past the symbols, a line 26 units
/// further with an arrowhead at each end, and the distance in meters above
/// it.
fn dimension(children: &mut ChildSpawnerCommands, a: Vec2, b: Vec2, clear: f32) {
    let along = (b - a).normalize_or(Vec2::X);
    let side = along.perp();
    let offset = clear + 26.0;
    let (a_line, b_line) = (a + side * offset, b + side * offset);
    let thin =
        ShapeBuilder::with(&polyline(vec![a + side * clear, a_line + side * 5.0]))
            .add(&polyline(vec![b + side * clear, b_line + side * 5.0]))
            .add(&polyline(vec![a_line, b_line]))
            .stroke((ANNOTATION, 1.0))
            .build();
    let heads = ShapeBuilder::with(&arrowhead(a_line, a_line - b_line, 10.0, 6.0))
        .add(&arrowhead(b_line, b_line - a_line, 10.0, 6.0))
        .fill(ANNOTATION)
        .build();
    let meters = a.distance(b) / UNITS_PER_METER;
    let mut angle = along.to_angle();
    if angle.abs() > FRAC_PI_2 {
        angle += PI;
    }
    let label_at = (a_line + b_line) / 2.0 + Vec2::from_angle(angle).perp() * 9.0;
    children.spawn((thin, on_schematic()));
    children.spawn((heads, on_schematic()));
    children.spawn((
        OutlineText::new(format!("{meters:.2} m"), 12.0, ANNOTATION),
        Transform::from_translation(label_at.extend(0.01))
            .with_rotation(Quat::from_rotation_z(angle)),
        on_schematic(),
    ));
}
// ANCHOR_END: dimension

// ANCHOR: recolor
/// A changed status tints the station's body through its own material: no
/// tessellation, no new mesh.
fn recolor_stations(
    stations: Query<(&StationStatus, &Drawings), Changed<StationStatus>>,
    drawings: Query<&StationDrawing>,
    mut materials: ResMut<Assets<ColorMaterial>>,
) {
    for (status, drawn) in &stations {
        for drawing in drawings.iter_many(drawn.entities()).flatten() {
            if let Some(mut material) = materials.get_mut(&drawing.material) {
                material.color = status_color(*status);
            }
        }
    }
}
// ANCHOR_END: recolor

// ANCHOR: rebuild
/// A belt's load changes many times a minute, and its drawing only when
/// the number of parts on it does: then lyon tessellates the filled slots
/// again, and nothing else.
fn rebuild_queues(
    conveyors: Query<(&Conveyor, &Drawings), Changed<Conveyor>>,
    belts: Query<&Children, With<ConveyorDrawing>>,
    mut fills: Query<(&mut QueueFill, &mut Shape)>,
) {
    for (conveyor, drawn) in &conveyors {
        let parts = conveyor.load.len().min(conveyor.capacity);
        for children in belts.iter_many(drawn.entities()).flatten() {
            for child in children {
                let Ok((mut fill, mut shape)) = fills.get_mut(*child) else {
                    continue;
                };
                if fill.shown != parts {
                    fill.shown = parts;
                    *shape = queue_fill(fill.slots, parts);
                }
            }
        }
    }
}

/// The frame follows the station's selection, whoever made it: the few
/// stations are checked every frame, and a frame is rebuilt only when its
/// state differs.
fn rebuild_frames(
    drawings: Query<(&DrawingOf, &Children), With<StationDrawing>>,
    stations: Query<(Has<Selected>, &Placement)>,
    mut frames: Query<(&mut Frame, &mut Shape)>,
) {
    for (of, children) in &drawings {
        let Ok((selected, placement)) = stations.get(of.0) else {
            continue;
        };
        for child in children {
            let Ok((mut state, mut shape)) = frames.get_mut(*child) else {
                continue;
            };
            if state.selected != selected {
                state.selected = selected;
                *shape = frame(footprint(placement), selected);
            }
        }
    }
}
// ANCHOR_END: rebuild

// ANCHOR: kpis
/// Under each station, its utilization: at most once a second of wall
/// time, and a label is laid out again only when its text changes.
fn update_kpis(
    time: Res<Time<Real>>,
    mut last: Local<Option<f32>>,
    drawings: Query<(&DrawingOf, &Children), With<StationDrawing>>,
    stations: Query<&StationStats>,
    mut labels: Query<&mut OutlineText, With<KpiLabel>>,
) {
    let now = time.elapsed_secs();
    let fresh = drawings.iter().any(|(_, children)| {
        labels
            .iter_many(children)
            .flatten()
            .any(|label| label.text.is_empty())
    });
    if !fresh && last.is_some_and(|at| now - at < 1.0) {
        return;
    }
    *last = Some(now);
    for (of, children) in &drawings {
        let Ok(stats) = stations.get(of.0) else {
            continue;
        };
        let text = format!("{:.1} % busy", 100.0 * stats.utilization());
        for child in children {
            let Ok(mut label) = labels.get_mut(*child) else {
                continue;
            };
            if label.text != text {
                label.text = text.clone();
            }
        }
    }
}
// ANCHOR_END: kpis

/// The belt under the pointer, its hit area included, turns blue.
fn hover_conveyors(
    belts: Query<(&Hovered, &ConveyorDrawing), Changed<Hovered>>,
    mut materials: ResMut<Assets<ColorMaterial>>,
) {
    for (hovered, belt) in &belts {
        if let Some(mut material) = materials.get_mut(&belt.material) {
            material.color = if hovered.get() { BELT_HOVERED } else { BELT };
        }
    }
}

/// A patched layout moves stations: every drawing goes, and the systems
/// above draw the line again, where it now stands.
fn redraw_moved(
    moved: Query<(), (Changed<Placement>, With<Drawings>)>,
    drawings: Query<Entity, With<DrawingOf>>,
    mut commands: Commands,
) {
    if moved.is_empty() {
        return;
    }
    for drawing in &drawings {
        commands.entity(drawing).despawn();
    }
}

// ANCHOR: select
/// A click on a station's drawing, its symbol included, selects that
/// station alone, for every view: the `Selected` marker that Chapter 10's
/// highlight reads, and Volume 2's `SelectedStation`. The click stops
/// here; a click on the background reaches the window, which clears.
fn click_station(
    mut click: On<PointerClick>,
    drawings: Query<&DrawingOf, With<StationDrawing>>,
    marked: Query<Entity, With<Selected>>,
    mut primary: ResMut<SelectedStation>,
    mut commands: Commands,
) {
    let Ok(of) = drawings.get(click.entity) else {
        return;
    };
    click.propagate(false);
    if click.button != PointerButton::Primary {
        return;
    }
    for entity in &marked {
        if entity != of.0 {
            commands.entity(entity).remove::<Selected>();
        }
    }
    commands.entity(of.0).insert(Selected);
    primary.0 = Some(of.0);
}
// ANCHOR_END: select

/// The drawing's systems, in `Update`, after the simulation.
#[derive(SystemSet, Clone, PartialEq, Eq, Hash, Debug)]
pub struct DrawSystems;

pub(crate) struct DrawPlugin;

impl Plugin for DrawPlugin {
    fn build(&self, app: &mut App) {
        app.add_observer(click_station).add_systems(
            Update,
            (
                redraw_moved,
                (draw_stations, draw_conveyors, add_symbols),
                (
                    recolor_stations,
                    tint_symbols,
                    turn_parts,
                    rebuild_queues,
                    rebuild_frames,
                    update_kpis,
                    hover_conveyors,
                ),
            )
                .chain()
                .in_set(DrawSystems),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_halls_floor_is_drawn_x_right_and_minus_z_up() {
        let placement = Placement {
            floor: Vec3::new(2.0, 0.0, 3.0),
            size: Vec3::new(2.6, 2.0, 1.5),
        };
        assert_eq!(on_drawing(placement.floor), Vec2::new(80.0, -120.0));
        assert_eq!(footprint(&placement), Vec2::new(104.0, 60.0));
    }

    #[test]
    fn a_belt_leaves_a_station_at_the_edge_toward_the_next() {
        let (center, size) = (Vec2::ZERO, Vec2::new(100.0, 50.0));
        let edge = |other| edge_toward(center, size, other);
        assert_eq!(edge(Vec2::new(300.0, 0.0)), Vec2::new(50.0, 0.0));
        assert_eq!(edge(Vec2::new(0.0, -300.0)), Vec2::new(0.0, -25.0));
        // Diagonally, through the nearer side: the top, at 45 degrees.
        assert!(edge(Vec2::new(100.0, 100.0)).abs_diff_eq(Vec2::splat(25.0), 1e-4));
        // A station on top of the other: toward +X.
        assert_eq!(edge(center), Vec2::new(50.0, 0.0));
    }
}
