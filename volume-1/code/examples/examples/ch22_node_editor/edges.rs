//! Edges (wires) between ports: relationships, the connect command, port
//! interactions, drawing, and a custom picking backend for wires.

use bevy::picking::PickingSystems;
use bevy::picking::backend::{HitData, PointerHits, ray::RayMap};
use bevy::picking::pointer::PointerButton;
use bevy::prelude::*;

use crate::nodes::{NodeAssets, Port, Selected, select_on_click};

/// Wires live behind the nodes, in the plane z = -1.
const EDGE_Z: f32 = -1.0;
/// How close (in world units = pixels at zoom 1) the pointer must be to a wire.
const PICK_TOLERANCE: f32 = 6.0;
const WIRE_SEGMENTS: usize = 32;

pub struct EdgesPlugin;

impl Plugin for EdgesPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            PreUpdate,
            edge_picking_backend.in_set(PickingSystems::Backend),
        )
        .add_systems(Update, (draw_edges, draw_wire_drafts));
    }
}

// ANCHOR: edge_components
/// Marker for edge entities. An edge has no transform of its own: it is drawn
/// between the two ports it references.
#[derive(Component)]
pub struct Edge;

/// The output port an edge starts from. This is a relationship: Bevy keeps the
/// matching `OutgoingEdges` component on the port up to date.
#[derive(Component)]
#[relationship(relationship_target = OutgoingEdges)]
pub struct EdgeFrom(pub Entity);

/// All edges leaving an output port. `linked_spawn` despawns those edges when
/// the port is despawned, so deleting a node deletes its wires.
#[derive(Component)]
#[relationship_target(relationship = EdgeFrom, linked_spawn)]
pub struct OutgoingEdges(Vec<Entity>);

/// The input port an edge ends at.
#[derive(Component)]
#[relationship(relationship_target = IncomingEdges)]
pub struct EdgeTo(pub Entity);

/// The edges ending at an input port (at most one, enforced by `Connect`).
#[derive(Component)]
#[relationship_target(relationship = EdgeTo, linked_spawn)]
pub struct IncomingEdges(Vec<Entity>);

/// The pointer is over this edge.
#[derive(Component)]
struct EdgeHovered;
// ANCHOR_END: edge_components

// ANCHOR: connect
/// Connects an output port to an input port. A custom command, so that the
/// startup code and the drop handler share the same validation.
pub struct Connect {
    pub from: Entity,
    pub to: Entity,
}

impl Command for Connect {
    type Out = ();

    fn apply(self, world: &mut World) {
        let valid = matches!(world.get::<Port>(self.from), Some(Port::Output))
            && matches!(world.get::<Port>(self.to), Some(Port::Input(_)));
        let node_of = |port| world.get::<ChildOf>(port).map(ChildOf::parent);
        if !valid || node_of(self.from) == node_of(self.to) {
            return;
        }
        // An input takes a single wire: a new connection replaces the old one.
        let old: Vec<Entity> = world
            .get::<IncomingEdges>(self.to)
            .map_or_default(|edges| edges.iter().collect());
        for edge in old {
            world.despawn(edge);
        }
        world
            .spawn((
                Edge,
                Name::new("edge"),
                EdgeFrom(self.from),
                EdgeTo(self.to),
            ))
            .observe(|over: On<PointerOver>, mut commands: Commands| {
                commands.entity(over.entity).insert(EdgeHovered);
            })
            .observe(|out: On<PointerOut>, mut commands: Commands| {
                commands.entity(out.entity).remove::<EdgeHovered>();
            })
            .observe(select_on_click);
    }
}
// ANCHOR_END: connect

// ANCHOR: wire_draft
/// A wire being dragged out of an output port, following the pointer.
#[derive(Component)]
pub struct WireDraft {
    cursor: Vec2,
}

pub fn observe_port(port: &mut EntityCommands) {
    port.observe(port_drag_start)
        .observe(port_drag)
        .observe(port_drag_end)
        .observe(port_drag_enter)
        .observe(port_drag_leave)
        .observe(port_drop)
        .observe(port_over)
        .observe(port_out);
}

fn port_drag_start(
    mut drag: On<PointerDragStart>,
    ports: Query<&Port>,
    camera: Single<(&Camera, &GlobalTransform)>,
    mut commands: Commands,
) {
    // A drag that starts on a port must not bubble up and move the node.
    drag.propagate(false);
    if drag.button == PointerButton::Primary
        && matches!(ports.get(drag.entity), Ok(Port::Output))
    {
        let (camera, camera_transform) = *camera;
        let cursor = camera
            .viewport_to_world_2d(camera_transform, drag.pointer.position)
            .unwrap_or_default();
        commands.entity(drag.entity).insert(WireDraft { cursor });
    }
}

fn port_drag(
    mut drag: On<PointerDrag>,
    mut drafts: Query<&mut WireDraft>,
    camera: Single<(&Camera, &GlobalTransform)>,
) {
    drag.propagate(false);
    let (camera, camera_transform) = *camera;
    if let Ok(mut draft) = drafts.get_mut(drag.entity)
        && let Ok(cursor) =
            camera.viewport_to_world_2d(camera_transform, drag.pointer.position)
    {
        draft.cursor = cursor;
    }
}

fn port_drag_end(mut drag: On<PointerDragEnd>, mut commands: Commands) {
    drag.propagate(false);
    commands.entity(drag.entity).remove::<WireDraft>();
}
// ANCHOR_END: wire_draft

// ANCHOR: drop_target

/// `true` if dropping `dragged` on `target` would make a valid connection.
fn accepts(ports: &Query<(&Port, &ChildOf)>, target: Entity, dragged: Entity) -> bool {
    match (ports.get(target), ports.get(dragged)) {
        (Ok((Port::Input(_), to_node)), Ok((Port::Output, from_node))) => {
            to_node.parent() != from_node.parent()
        }
        _ => false,
    }
}

fn port_drag_enter(
    mut enter: On<PointerDragEnter>,
    ports: Query<(&Port, &ChildOf)>,
    assets: Res<NodeAssets>,
    mut materials: Query<&mut MeshMaterial2d<ColorMaterial>>,
) {
    enter.propagate(false);
    if accepts(&ports, enter.entity, enter.dragged)
        && let Ok(mut material) = materials.get_mut(enter.entity)
    {
        material.0 = assets.port_accept.clone();
    }
}

fn port_drag_leave(
    mut leave: On<PointerDragLeave>,
    assets: Res<NodeAssets>,
    mut materials: Query<&mut MeshMaterial2d<ColorMaterial>>,
) {
    leave.propagate(false);
    if let Ok(mut material) = materials.get_mut(leave.entity) {
        material.0 = assets.port_idle.clone();
    }
}

fn port_drop(mut drop: On<PointerDragDrop>, mut commands: Commands) {
    drop.propagate(false);
    // `dropped` is the entity the drag started on. `Connect` checks that it
    // really is an output port of another node.
    commands.queue(Connect {
        from: drop.dropped,
        to: drop.entity,
    });
}
// ANCHOR_END: drop_target

fn port_over(
    over: On<PointerOver>,
    assets: Res<NodeAssets>,
    mut ports: Query<(&mut Transform, &mut MeshMaterial2d<ColorMaterial>)>,
) {
    if let Ok((mut transform, mut material)) = ports.get_mut(over.entity) {
        transform.scale = Vec3::splat(1.4);
        // `PointerOver` arrives after `PointerDragEnter`: keep the "accept" color.
        if material.0 != assets.port_accept {
            material.0 = assets.port_hover.clone();
        }
    }
}

fn port_out(
    out: On<PointerOut>,
    assets: Res<NodeAssets>,
    mut ports: Query<(&mut Transform, &mut MeshMaterial2d<ColorMaterial>)>,
) {
    if let Ok((mut transform, mut material)) = ports.get_mut(out.entity) {
        transform.scale = Vec3::ONE;
        material.0 = assets.port_idle.clone();
    }
}

// ANCHOR: wire_geometry
/// Points along the cubic Bezier wire from an output port to an input port.
/// The control points leave and enter horizontally, as in most node editors.
fn wire_points(from: Vec2, to: Vec2) -> impl Iterator<Item = Vec2> {
    let bend = ((to.x - from.x).abs() * 0.5).max(60.0);
    let (c1, c2) = (from + Vec2::X * bend, to - Vec2::X * bend);
    (0..=WIRE_SEGMENTS).map(move |i| {
        let t = i as f32 / WIRE_SEGMENTS as f32;
        let u = 1.0 - t;
        u * u * u * from + 3.0 * u * u * t * c1 + 3.0 * u * t * t * c2 + t * t * t * to
    })
}

fn distance_to_wire(point: Vec2, from: Vec2, to: Vec2) -> f32 {
    let points: Vec<Vec2> = wire_points(from, to).collect();
    points
        .windows(2)
        .map(|segment| {
            let (a, b) = (segment[0], segment[1]);
            let t = ((point - a).dot(b - a) / (b - a).length_squared()).clamp(0.0, 1.0);
            point.distance(a + t * (b - a))
        })
        .fold(f32::INFINITY, f32::min)
}
// ANCHOR_END: wire_geometry

// ANCHOR: edge_backend
/// A picking backend for wires. Wires are gizmo lines, not meshes, so no
/// built-in backend can see them. A backend has one job: report which entities
/// each pointer is over, and how deep they are. Everything else (hover map,
/// events, bubbling) is shared with the other backends.
fn edge_picking_backend(
    ray_map: Res<RayMap>,
    cameras: Query<&Camera>,
    edges: Query<(Entity, &EdgeFrom, &EdgeTo), With<Edge>>,
    ports: Query<&GlobalTransform, With<Port>>,
    mut hits: MessageWriter<PointerHits>,
) {
    // One ray per (pointer, camera) pair, already built by bevy_picking.
    for (&ray_id, &ray) in ray_map.iter() {
        let Ok(camera) = cameras.get(ray_id.camera) else {
            continue;
        };
        // Where does the ray cross the plane of the wires? The distance along
        // the ray is the hit depth, comparable with the mesh backend's depths.
        let plane = InfinitePlane3d::new(Vec3::Z);
        let Some(depth) = ray.intersect_plane(Vec3::Z * EDGE_Z, plane) else {
            continue;
        };
        let point = ray.get_point(depth);
        let picks: Vec<(Entity, HitData)> = edges
            .iter()
            .filter_map(|(edge, from, to)| {
                let from = ports.get(from.0).ok()?.translation().truncate();
                let to = ports.get(to.0).ok()?.translation().truncate();
                (distance_to_wire(point.truncate(), from, to) <= PICK_TOLERANCE).then(
                    || (edge, HitData::new(ray_id.camera, depth, Some(point), None)),
                )
            })
            .collect();
        if !picks.is_empty() {
            hits.write(PointerHits::new(ray_id.pointer, picks, camera.order as f32));
        }
    }
}
// ANCHOR_END: edge_backend

/// A wire's two ends and whether it is selected or hovered.
type WireLook = (
    &'static EdgeFrom,
    &'static EdgeTo,
    Has<Selected>,
    Has<EdgeHovered>,
);

fn draw_edges(
    edges: Query<WireLook, With<Edge>>,
    ports: Query<&GlobalTransform, With<Port>>,
    mut gizmos: Gizmos,
) {
    for (from, to, selected, hovered) in &edges {
        let (Ok(from), Ok(to)) = (ports.get(from.0), ports.get(to.0)) else {
            continue;
        };
        let color = match (selected, hovered) {
            (true, _) => Color::srgb(0.96, 0.45, 0.71),
            (false, true) => Color::WHITE,
            (false, false) => Color::srgb(0.58, 0.64, 0.72),
        };
        let (from, to) = (from.translation().truncate(), to.translation().truncate());
        gizmos.linestrip_2d(wire_points(from, to), color);
    }
}

fn draw_wire_drafts(drafts: Query<(&GlobalTransform, &WireDraft)>, mut gizmos: Gizmos) {
    for (port, draft) in &drafts {
        let from = port.translation().truncate();
        gizmos.linestrip_2d(
            wire_points(from, draft.cursor),
            Color::srgb(0.98, 0.75, 0.14),
        );
    }
}

#[cfg(test)]
mod tests {
    use bevy::ecs::system::RunSystemOnce;

    use super::*;

    #[test]
    fn a_wire_runs_from_port_to_port() {
        let (from, to) = (vec2(-120.0, 40.0), vec2(250.0, -90.0));
        let points: Vec<Vec2> = wire_points(from, to).collect();
        assert_eq!(points.len(), WIRE_SEGMENTS + 1);
        assert_eq!(points[0], from);
        assert!(points[WIRE_SEGMENTS].distance(to) < 1e-3);
        // It leaves the output and enters the input horizontally.
        let start = (points[1] - points[0]).normalize();
        let end = (points[WIRE_SEGMENTS] - points[WIRE_SEGMENTS - 1]).normalize();
        assert!(start.x > 0.9 && end.x > 0.9, "{start} {end}");
    }

    #[test]
    fn picking_tolerance_around_a_wire() {
        // Ports at the same height: the wire is the straight segment between them.
        let (from, to) = (vec2(0.0, 0.0), vec2(200.0, 0.0));
        assert_eq!(distance_to_wire(from, from, to), 0.0);
        let near = distance_to_wire(vec2(100.0, 5.0), from, to);
        assert!((near - 5.0).abs() < 1e-3, "{near}");
        assert!(near <= PICK_TOLERANCE);
        assert!(distance_to_wire(vec2(100.0, 10.0), from, to) > PICK_TOLERANCE);
        // Beyond the end of the wire, the distance is to the nearest end point.
        let beyond = distance_to_wire(vec2(203.0, 4.0), from, to);
        assert!((beyond - 5.0).abs() < 1e-3, "{beyond}");
    }

    #[test]
    fn only_an_output_dropped_on_another_nodes_input_is_accepted() {
        let mut world = World::new();
        let (first, second) = (world.spawn_empty().id(), world.spawn_empty().id());
        let port = |world: &mut World, kind: Port, node| {
            world.spawn((kind, ChildOf(node))).id()
        };
        let output = port(&mut world, Port::Output, first);
        let own_input = port(&mut world, Port::Input(0), first);
        let other_input = port(&mut world, Port::Input(1), second);
        let other_output = port(&mut world, Port::Output, second);

        let accepted = world
            .run_system_once(move |ports: Query<(&Port, &ChildOf)>| {
                // (target, dragged)
                [
                    (other_input, output),
                    (own_input, output),
                    (output, other_input),
                    (other_output, output),
                    (other_input, first),
                ]
                .map(|(target, dragged)| accepts(&ports, target, dragged))
            })
            .unwrap();
        assert_eq!(accepted, [true, false, false, false, false]);
    }
}
