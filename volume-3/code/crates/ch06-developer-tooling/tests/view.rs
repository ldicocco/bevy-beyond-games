//! The 3D view without a window or a GPU: it decorates the cell once,
//! colors the stations by what they show, and leaves the asset stores
//! alone in a frame in which nothing changes.

use bevy::asset::AssetEvent;
use bevy::input::InputPlugin;
use bevy::mesh::MeshPlugin;
use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use ch06_developer_tooling::CellCorePlugin;
use ch06_developer_tooling::cell::Station;
use ch06_developer_tooling::command::{CellCommand, CommandRequest, Via};
use ch06_developer_tooling::view::CellViewPlugin;

/// The asset events of the last frames: what was added, changed or freed.
#[derive(Resource, Default)]
struct Events {
    materials: Vec<AssetEvent<StandardMaterial>>,
    meshes: Vec<AssetEvent<Mesh>>,
}

fn record(
    mut materials: MessageReader<AssetEvent<StandardMaterial>>,
    mut meshes: MessageReader<AssetEvent<Mesh>>,
    mut events: ResMut<Events>,
) {
    events.materials.extend(materials.read().copied());
    events.meshes.extend(meshes.read().copied());
}

fn view_app() -> App {
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        AssetPlugin::default(),
        MeshPlugin,
        InputPlugin,
        CellCorePlugin,
        CellViewPlugin,
    ))
    .init_asset::<StandardMaterial>()
    .init_resource::<Events>()
    .insert_resource(TimeUpdateStrategy::FixedTimesteps(1))
    .add_systems(Last, record);
    app
}

/// Runs `frames` updates and returns their asset events.
fn run(app: &mut App, frames: usize) -> Events {
    for _ in 0..frames {
        app.update();
    }
    std::mem::take(&mut *app.world_mut().resource_mut::<Events>())
}

#[test]
fn a_quiet_frame_changes_no_asset_and_a_failure_one_material() {
    let mut app = view_app();
    // The decoration and the first colors.
    let first = run(&mut app, 3);
    assert!(!first.meshes.is_empty() && !first.materials.is_empty());
    // For the next second, while the press works on its first part,
    // nothing the view shows changes.
    let quiet = run(&mut app, 60);
    assert!(quiet.materials.is_empty(), "{:?}", quiet.materials);
    assert!(quiet.meshes.is_empty(), "{:?}", quiet.meshes);

    app.world_mut().write_message(CommandRequest {
        command: CellCommand::Fail {
            station: "oven".into(),
            seconds: 30.0,
        },
        via: Via::Script,
    });
    // Carried out in this frame's `Update` or recolored in the next one's.
    let failed = run(&mut app, 3);
    let world = app.world_mut();
    let oven = world
        .query::<(&Station, &MeshMaterial3d<StandardMaterial>)>()
        .iter(world)
        .find(|(station, _)| station.name == "oven")
        .map(|(_, material)| material.id())
        .unwrap();
    assert_eq!(failed.materials, [AssetEvent::Modified { id: oven }]);
    let materials = world.resource::<Assets<StandardMaterial>>();
    let red = Color::srgb(0.85, 0.22, 0.2);
    assert_eq!(materials.get(oven).unwrap().base_color, red);
}
