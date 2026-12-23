//! Graph nodes: spawning, hovering, dragging, selection and deletion.

use std::f32::consts::{FRAC_PI_2, PI};

use bevy::input::mouse::MouseScrollUnit;
use bevy::picking::pointer::PointerButton;
use bevy::prelude::*;
use bevy::window::PrimaryWindow;

use crate::edges::{Connect, WireDraft, observe_port};
use crate::eval::NodeValue;

pub const NODE_SIZE: Vec2 = Vec2::new(150.0, 96.0);
const HEADER_HEIGHT: f32 = 28.0;
const CORNER_RADIUS: f32 = 10.0;
const PORT_RADIUS: f32 = 7.0;
const SELECTED_COLOR: Color = Color::srgb(0.96, 0.45, 0.71);
const HOVERED_COLOR: Color = Color::srgb(0.58, 0.64, 0.72);

pub struct NodesPlugin;

impl Plugin for NodesPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<NodeAssets>()
            .init_resource::<TopZ>()
            .add_systems(Startup, (observe_background_clicks, configure_gizmos))
            .add_systems(Update, (delete_selection, draw_node_outlines));
    }
}

// ANCHOR: components
/// What a node computes. A `Constant` stores its value in the variant.
#[derive(Component, Clone, Copy, Debug)]
#[require(NodeValue)]
pub enum NodeKind {
    Constant(f32),
    Add,
    Multiply,
    Display,
}

/// A connection point on a node. Ports are child entities of their node.
#[derive(Component, Clone, Copy, PartialEq, Eq, Debug)]
pub enum Port {
    Input(u8),
    Output,
}

/// Selection is just a marker component: "selected" is a query filter away.
#[derive(Component)]
pub struct Selected;

/// The pointer is over the node or one of its parts (header, ports, ...).
#[derive(Component)]
pub struct NodeHovered;

/// Where, relative to the pointer, the node was grabbed.
#[derive(Component)]
struct DragOffset(Vec2);

/// The text child that shows a node's value.
#[derive(Component)]
pub struct ValueLabel;
// ANCHOR_END: components

impl NodeKind {
    fn title(self) -> &'static str {
        match self {
            Self::Constant(_) => "Constant",
            Self::Add => "Add",
            Self::Multiply => "Multiply",
            Self::Display => "Display",
        }
    }

    pub fn input_count(self) -> u8 {
        match self {
            Self::Constant(_) => 0,
            Self::Add | Self::Multiply => 2,
            Self::Display => 1,
        }
    }

    fn index(self) -> usize {
        match self {
            Self::Constant(_) => 0,
            Self::Add => 1,
            Self::Multiply => 2,
            Self::Display => 3,
        }
    }
}

/// Meshes, materials and fonts shared by all nodes.
#[derive(Resource)]
pub struct NodeAssets {
    body_mesh: Handle<Mesh>,
    header_mesh: Handle<Mesh>,
    port_mesh: Handle<Mesh>,
    body_material: Handle<ColorMaterial>,
    header_materials: [Handle<ColorMaterial>; 4],
    pub port_idle: Handle<ColorMaterial>,
    pub port_hover: Handle<ColorMaterial>,
    pub port_accept: Handle<ColorMaterial>,
    title_font: Handle<Font>,
    value_font: Handle<Font>,
}

impl FromWorld for NodeAssets {
    fn from_world(world: &mut World) -> Self {
        let mut meshes = world.resource_mut::<Assets<Mesh>>();
        let body_mesh =
            meshes.add(rounded_rect(NODE_SIZE, CORNER_RADIUS, CORNER_RADIUS));
        let header_size = Vec2::new(NODE_SIZE.x, HEADER_HEIGHT);
        let header_mesh = meshes.add(rounded_rect(header_size, CORNER_RADIUS, 0.0));
        let port_mesh = meshes.add(Circle::new(PORT_RADIUS));

        let mut materials = world.resource_mut::<Assets<ColorMaterial>>();
        let mut color = |r, g, b| materials.add(Color::srgb_u8(r, g, b));
        let body_material = color(42, 47, 58);
        let header_materials = [
            color(37, 99, 235),  // Constant: blue
            color(217, 119, 6),  // Add: amber
            color(147, 51, 234), // Multiply: purple
            color(5, 150, 105),  // Display: green
        ];
        let (port_idle, port_hover, port_accept) = (
            color(203, 213, 225),
            color(255, 255, 255),
            color(34, 197, 94),
        );

        let assets = world.resource::<AssetServer>();
        Self {
            body_mesh,
            header_mesh,
            port_mesh,
            body_material,
            header_materials,
            port_idle,
            port_hover,
            port_accept,
            title_font: assets.load("fonts/FiraSans-Bold.ttf"),
            value_font: assets.load("fonts/FiraMono-Medium.ttf"),
        }
    }
}

/// A rounded rectangle as a convex polygon; the top and bottom corners can have
/// different radii (the header strip has square bottom corners).
fn rounded_rect(size: Vec2, top_radius: f32, bottom_radius: f32) -> Mesh {
    let half = size / 2.0;
    // Corners in counter-clockwise order, with the angle at which each arc starts.
    let corners = [
        (Vec2::new(half.x, -half.y), bottom_radius, -FRAC_PI_2),
        (Vec2::new(half.x, half.y), top_radius, 0.0),
        (Vec2::new(-half.x, half.y), top_radius, FRAC_PI_2),
        (Vec2::new(-half.x, -half.y), bottom_radius, PI),
    ];
    let mut points = Vec::new();
    for (corner, radius, start) in corners {
        if radius <= 0.0 {
            points.push(corner);
            continue;
        }
        let center = corner - corner.signum() * radius;
        for step in 0..=8 {
            let angle = start + FRAC_PI_2 * step as f32 / 8.0;
            points.push(center + radius * Vec2::from_angle(angle));
        }
    }
    ConvexPolygon::new(points)
        .expect("a rounded rectangle is convex")
        .into()
}

/// The z coordinate of the frontmost node; a node that is grabbed moves on top.
#[derive(Resource, Default)]
struct TopZ(f32);

pub struct SpawnedNode {
    pub inputs: Vec<Entity>,
    pub output: Option<Entity>,
}

// ANCHOR: spawn_node
pub fn spawn_node(
    commands: &mut Commands,
    assets: &NodeAssets,
    kind: NodeKind,
    name: &str,
    position: Vec2,
) -> SpawnedNode {
    let mut inputs = Vec::new();
    let mut output = None;
    let header_y = (NODE_SIZE.y - HEADER_HEIGHT) / 2.0;
    let mut node = commands.spawn((
        Name::new(name.to_string()),
        kind,
        Mesh2d(assets.body_mesh.clone()),
        MeshMaterial2d(assets.body_material.clone()),
        Transform::from_translation(position.extend(0.0)),
    ));
    node.with_children(|parts| {
        // The header is a separate mesh. It is pickable, and pointer events that
        // hit it bubble up to the node, so the node's observers handle them.
        parts.spawn((
            Mesh2d(assets.header_mesh.clone()),
            MeshMaterial2d(assets.header_materials[kind.index()].clone()),
            Transform::from_xyz(0.0, header_y, 0.1),
        ));
        parts.spawn((
            Text2d::new(kind.title()),
            text_font(&assets.title_font, 15.0),
            Transform::from_xyz(0.0, header_y, 0.2),
        ));
        parts.spawn((
            ValueLabel,
            Text2d::default(),
            text_font(&assets.value_font, 20.0),
            Transform::from_xyz(0.0, -HEADER_HEIGHT / 2.0, 0.2),
        ));
        for index in 0..kind.input_count() {
            let y = input_port_y(kind.input_count(), index);
            let label = format!("{name}/in {index}");
            let mut port =
                parts.spawn(port_bundle(assets, Port::Input(index), label, -1.0, y));
            observe_port(&mut port);
            inputs.push(port.id());
        }
        if !matches!(kind, NodeKind::Display) {
            let y = input_port_y(1, 0);
            let label = format!("{name}/out");
            let mut port =
                parts.spawn(port_bundle(assets, Port::Output, label, 1.0, y));
            observe_port(&mut port);
            output = Some(port.id());
        }
    });
    // Observers on the node itself. Events that target the header or the body
    // arrive here; events on ports are stopped by the ports' own observers.
    node.observe(hover_enter)
        .observe(hover_leave)
        .observe(select_on_click)
        .observe(start_drag)
        .observe(drag_node)
        .observe(end_drag);
    if matches!(kind, NodeKind::Constant(_)) {
        node.observe(scroll_constant);
    }
    SpawnedNode { inputs, output }
}
// ANCHOR_END: spawn_node

fn text_font(font: &Handle<Font>, size: f32) -> TextFont {
    TextFont {
        font: FontSource::Handle(font.clone()),
        font_size: FontSize::Px(size),
        ..default()
    }
}

/// Vertical position of input `index` when a node has `count` inputs.
fn input_port_y(count: u8, index: u8) -> f32 {
    let body_center = -HEADER_HEIGHT / 2.0;
    match count {
        1 => body_center,
        _ => body_center + 15.0 - 30.0 * f32::from(index),
    }
}

/// A port: a small pickable circle on the left (inputs) or right (output) edge.
fn port_bundle(
    assets: &NodeAssets,
    port: Port,
    name: String,
    side: f32,
    y: f32,
) -> impl Bundle {
    (
        port,
        Name::new(name),
        Mesh2d(assets.port_mesh.clone()),
        MeshMaterial2d(assets.port_idle.clone()),
        Transform::from_xyz(side * NODE_SIZE.x / 2.0, y, 0.3),
    )
}

// ANCHOR: example_graph
/// The startup graph: (3 + 4) x 2.5, with the last wire left for the demo pointer.
pub fn spawn_example_graph(mut commands: Commands, assets: Res<NodeAssets>) {
    let mut node =
        |kind, name, x, y| spawn_node(&mut commands, &assets, kind, name, vec2(x, y));
    let a = node(NodeKind::Constant(3.0), "Constant A", -470.0, 170.0);
    let b = node(NodeKind::Constant(4.0), "Constant B", -470.0, 10.0);
    // Constant C -> Multiply input 1 is left unconnected: the demo pointer wires it.
    node(NodeKind::Constant(2.5), "Constant C", -200.0, -170.0);
    let add = node(NodeKind::Add, "Add", -200.0, 90.0);
    let mul = node(NodeKind::Multiply, "Multiply", 90.0, 20.0);
    let display = node(NodeKind::Display, "Display", 380.0, 20.0);

    let wires = [
        (a.output, add.inputs[0]),
        (b.output, add.inputs[1]),
        (add.output, mul.inputs[0]),
        (mul.output, display.inputs[0]),
    ];
    for (from, to) in wires {
        commands.queue(Connect {
            from: from.unwrap(),
            to,
        });
    }
}
// ANCHOR_END: example_graph

fn configure_gizmos(mut store: ResMut<GizmoConfigStore>) {
    store.config_mut::<DefaultGizmoConfigGroup>().0.line.width = 3.0;
}

// ANCHOR: hover
fn hover_enter(enter: On<PointerEnter>, mut commands: Commands) {
    commands.entity(enter.entity).insert(NodeHovered);
}

fn hover_leave(leave: On<PointerLeave>, mut commands: Commands) {
    commands.entity(leave.entity).remove::<NodeHovered>();
}
// ANCHOR_END: hover

// ANCHOR: select
/// Shared by nodes and edges: a primary click selects the clicked entity.
pub fn select_on_click(
    mut click: On<PointerClick>,
    keys: Res<ButtonInput<KeyCode>>,
    selected: Query<Entity, With<Selected>>,
    mut commands: Commands,
) {
    if click.button != PointerButton::Primary {
        return;
    }
    // Without this, the click would keep bubbling up to the window, whose
    // observer clears the selection.
    click.propagate(false);
    if !keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]) {
        for entity in &selected {
            commands.entity(entity).remove::<Selected>();
        }
    }
    commands.entity(click.entity).insert(Selected);
}

/// Clicks that hit nothing land on the window entity: they clear the selection.
fn observe_background_clicks(
    window: Single<Entity, With<PrimaryWindow>>,
    mut commands: Commands,
) {
    commands.entity(*window).observe(
        |click: On<PointerClick>,
         selected: Query<Entity, With<Selected>>,
         mut commands: Commands| {
            for entity in &selected {
                commands.entity(entity).remove::<Selected>();
            }
            info!("background click at {}", click.pointer.position);
        },
    );
}
// ANCHOR_END: select

// ANCHOR: drag
fn start_drag(
    drag: On<PointerDragStart>,
    camera: Single<(&Camera, &GlobalTransform)>,
    mut nodes: Query<&mut Transform, With<NodeKind>>,
    mut top_z: ResMut<TopZ>,
    mut commands: Commands,
) {
    let Ok(mut transform) = nodes.get_mut(drag.entity) else {
        return;
    };
    let (camera, camera_transform) = *camera;
    // Pointer positions are in window pixels (origin top-left, y down); the
    // camera converts them to world coordinates (origin center, y up).
    let Ok(pointer) =
        camera.viewport_to_world_2d(camera_transform, drag.pointer.position)
    else {
        return;
    };
    top_z.0 += 1.0;
    transform.translation.z = top_z.0;
    let offset = transform.translation.truncate() - pointer;
    commands.entity(drag.entity).insert(DragOffset(offset));
}

fn drag_node(
    drag: On<PointerDrag>,
    camera: Single<(&Camera, &GlobalTransform)>,
    mut nodes: Query<(&mut Transform, &DragOffset)>,
) {
    let Ok((mut transform, offset)) = nodes.get_mut(drag.entity) else {
        return;
    };
    let (camera, camera_transform) = *camera;
    if let Ok(pointer) =
        camera.viewport_to_world_2d(camera_transform, drag.pointer.position)
    {
        let z = transform.translation.z;
        transform.translation = (pointer + offset.0).extend(z);
    }
}

fn end_drag(drag: On<PointerDragEnd>, mut commands: Commands) {
    commands.entity(drag.entity).remove::<DragOffset>();
}
// ANCHOR_END: drag

// ANCHOR: scroll
fn scroll_constant(mut scroll: On<PointerScroll>, mut kinds: Query<&mut NodeKind>) {
    let Ok(mut kind) = kinds.get_mut(scroll.entity) else {
        return;
    };
    if let NodeKind::Constant(value) = kind.as_mut() {
        // Mouse wheels report lines, touchpads report pixels.
        let step = match scroll.unit {
            MouseScrollUnit::Line => 0.5 * scroll.y,
            MouseScrollUnit::Pixel => 0.02 * scroll.y,
        };
        *value = ((*value + step) * 10.0).round() / 10.0;
        scroll.propagate(false);
    }
}
// ANCHOR_END: scroll

// ANCHOR: delete
fn delete_selection(
    keys: Res<ButtonInput<KeyCode>>,
    selected: Query<Entity, With<Selected>>,
    wire_drafts: Query<(), With<WireDraft>>,
    mut commands: Commands,
) {
    if !keys.any_just_pressed([KeyCode::Delete, KeyCode::Backspace])
        || !wire_drafts.is_empty()
    {
        return;
    }
    for entity in &selected {
        // Despawning a node despawns its children (ports), and despawning a port
        // despawns the edges attached to it (`linked_spawn`). `try_despawn`
        // because a selected edge may already be gone with its node.
        commands.entity(entity).try_despawn();
    }
}
// ANCHOR_END: delete

/// Where a node is and whether it is selected or hovered.
type NodeLook = (&'static GlobalTransform, Has<Selected>, Has<NodeHovered>);

fn draw_node_outlines(nodes: Query<NodeLook, With<NodeKind>>, mut gizmos: Gizmos) {
    for (transform, selected, hovered) in &nodes {
        let color = match (selected, hovered) {
            (true, _) => SELECTED_COLOR,
            (false, true) => HOVERED_COLOR,
            (false, false) => continue,
        };
        let center = transform.translation().truncate();
        gizmos
            .rounded_rect_2d(center, NODE_SIZE + Vec2::splat(8.0), color)
            .corner_radius(CORNER_RADIUS + 4.0);
    }
}

#[cfg(test)]
mod tests {
    use bevy::mesh::VertexAttributeValues;

    use super::*;

    #[test]
    fn input_ports_are_placed_on_the_body() {
        let body_center = -HEADER_HEIGHT / 2.0;
        assert_eq!(input_port_y(1, 0), body_center);
        let (first, second) = (input_port_y(2, 0), input_port_y(2, 1));
        assert_eq!(first - body_center, body_center - second);
        assert!(first > second, "input 0 is the upper port");
        // Both ports fit below the header.
        let body_top = NODE_SIZE.y / 2.0 - HEADER_HEIGHT;
        assert!(first + PORT_RADIUS < body_top);
        assert!(second - PORT_RADIUS > -NODE_SIZE.y / 2.0);
    }

    #[test]
    fn port_counts_match_the_node_kinds() {
        let kinds = [
            NodeKind::Constant(1.0),
            NodeKind::Add,
            NodeKind::Multiply,
            NodeKind::Display,
        ];
        let counts = kinds.map(NodeKind::input_count);
        assert_eq!(counts, [0, 2, 2, 1]);
        // Every kind has its own header color.
        assert_eq!(kinds.map(NodeKind::index), [0, 1, 2, 3]);
    }

    #[test]
    fn node_shapes_are_convex_and_fill_their_size() {
        let header = Vec2::new(NODE_SIZE.x, HEADER_HEIGHT);
        let shapes = [
            (NODE_SIZE, CORNER_RADIUS, CORNER_RADIUS),
            (header, CORNER_RADIUS, 0.0),
        ];
        for (size, top_radius, bottom_radius) in shapes {
            // `rounded_rect` panics if the polygon is not convex.
            let mesh = rounded_rect(size, top_radius, bottom_radius);
            let Some(VertexAttributeValues::Float32x3(positions)) =
                mesh.attribute(Mesh::ATTRIBUTE_POSITION)
            else {
                panic!("a 2D mesh has 3D positions");
            };
            let (min, max) = positions.iter().fold(
                (Vec2::splat(f32::MAX), Vec2::splat(f32::MIN)),
                |(min, max), &[x, y, _]| (min.min(vec2(x, y)), max.max(vec2(x, y))),
            );
            assert!(min.abs_diff_eq(-size / 2.0, 1e-4), "{size}: {min}");
            assert!(max.abs_diff_eq(size / 2.0, 1e-4), "{size}: {max}");
        }
    }
}
