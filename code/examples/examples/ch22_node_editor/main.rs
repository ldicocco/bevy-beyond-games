// harness: window frame=200
//! A small dataflow node editor built on `bevy_picking`.
//!
//! Demonstrates: flat pointer events (`PointerEnter`, `PointerClick`, `PointerDrag`,
//! `PointerDragDrop`, ...), entity observers and event bubbling, `Pickable`, the mesh
//! picking backend for 2D meshes, a custom picking backend for wires, selection as a
//! component, edges as entities linked by relationships, live evaluation of the graph,
//! and a virtual pointer that plays a short scripted demo at startup.
//!
//! Controls:
//! - drag a node (title bar or body) to move it
//! - drag from an output port (right side) to an input port (left side) to connect
//! - click a node or a wire to select it (Shift adds to the selection); click the
//!   background to clear the selection
//! - Delete or Backspace removes the selection
//! - scroll over a Constant node to change its value
//!
//! Run with: `cargo run --example ch22_node_editor`

mod demo;
mod edges;
mod eval;
mod nodes;

use bevy::prelude::*;

// ANCHOR: main
fn main() {
    App::new()
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: "Node editor".into(),
                ..default()
            }),
            ..default()
        }))
        // The mesh backend is not part of `DefaultPlugins`. Our nodes and ports
        // are `Mesh2d` entities, so this is the backend that hit-tests them.
        .add_plugins(MeshPickingPlugin)
        .add_plugins((
            nodes::NodesPlugin,
            edges::EdgesPlugin,
            eval::EvalPlugin,
            demo::DemoPlugin,
        ))
        .insert_resource(ClearColor(Color::srgb_u8(21, 23, 28)))
        .add_systems(Startup, (setup_view, nodes::spawn_example_graph))
        .run();
}
// ANCHOR_END: main

fn setup_view(mut commands: Commands, asset_server: Res<AssetServer>) {
    commands.spawn(Camera2d);
    commands.spawn((
        Text::new(
            "Drag nodes by their body | drag from an output (right) to an input (left) \
             to connect | click to select, Delete to remove | scroll over a Constant",
        ),
        TextFont {
            font: FontSource::Handle(
                asset_server.load("fonts/MonaSans-VariableFont.ttf"),
            ),
            font_size: FontSize::Px(15.0),
            ..default()
        },
        TextColor(Color::srgb_u8(148, 163, 184)),
        Node {
            position_type: PositionType::Absolute,
            top: px(12),
            left: px(16),
            ..default()
        },
        // UI nodes are pickable too (the UI backend is in DefaultPlugins). The hint
        // must not swallow clicks meant for the canvas below it.
        Pickable::IGNORE,
    ));
}
