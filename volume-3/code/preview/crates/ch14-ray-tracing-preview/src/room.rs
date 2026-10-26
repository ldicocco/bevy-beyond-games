//! The demo room of Bevy's own `solari` example: a small diorama from
//! SEED's "pica pica" project and a robot that patrols it, downloaded from
//! Bevy's asset repository at a fixed commit. The scene, its sun and the
//! material changes are the example's (MIT or Apache-2.0); the meshes are
//! made ready for rays with Chapter 13's `make_ready_for_rays`.

use std::f32::consts::PI;

use bevy::gltf::GltfMaterialName;
use bevy::light::light_consts::lux;
use bevy::prelude::*;
use bevy::solari::prelude::RaytracingMesh3d;
use bevy::world_serialization::WorldInstanceReady;

use crate::photo::make_ready_for_rays;

const ASSETS: &str = "https://github.com/bevyengine/bevy_asset_files/raw/2a5950295a8b6d9d051d59c0df69e87abcda58c3/pica_pica";

/// Spawns the room, the robot and the sun; the camera is the program's.
pub struct RoomPlugin;

impl Plugin for RoomPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, spawn_room)
            .add_systems(Update, patrol);
    }
}

/// Where Bevy's example puts its camera: in front of the room, looking in.
pub fn room_camera_transform() -> Transform {
    Transform::from_xyz(0.219417, 2.5764852, 6.9718704).with_rotation(Quat::from_xyzw(
        -0.1466768,
        0.013738206,
        0.002037309,
        0.989087,
    ))
}

/// The robot walks a square around the room, one meter per second.
#[derive(Component)]
pub struct Patrol {
    corners: Vec<(Vec3, Quat)>,
    next: usize,
}

fn spawn_room(mut commands: Commands, assets: Res<AssetServer>) {
    commands
        .spawn((
            WorldAssetRoot(
                assets.load(
                    GltfAssetLabel::Scene(0)
                        .from_asset(format!("{ASSETS}/mini_diorama_01.glb")),
                ),
            ),
            Transform::from_scale(Vec3::splat(10.0)),
        ))
        .observe(ready_for_rays);

    let corners = vec![
        (Vec3::new(-2.0, 0.05, -2.1), Quat::from_rotation_y(PI / 2.0)),
        (Vec3::new(2.2, 0.05, -2.1), Quat::from_rotation_y(0.0)),
        (
            Vec3::new(2.2, 0.05, 2.1),
            Quat::from_rotation_y(3.0 * PI / 2.0),
        ),
        (Vec3::new(-2.0, 0.05, 2.1), Quat::from_rotation_y(PI)),
    ];
    commands
        .spawn((
            WorldAssetRoot(assets.load(
                GltfAssetLabel::Scene(0).from_asset(format!("{ASSETS}/robot_01.glb")),
            )),
            Transform::from_scale(Vec3::splat(2.0))
                .with_translation(corners[0].0)
                .with_rotation(corners[0].1),
            Patrol { corners, next: 1 },
        ))
        .observe(ready_for_rays);

    commands.spawn((
        DirectionalLight {
            illuminance: lux::FULL_DAYLIGHT,
            // Solari traces the sun's shadows; shadow maps would only cost.
            shadow_maps_enabled: false,
            ..default()
        },
        Transform::from_rotation(Quat::from_xyzw(
            -0.13334629,
            -0.86597735,
            -0.3586996,
            0.3219264,
        )),
    ));
}

// ANCHOR: ready_for_rays
/// When a glTF scene has spawned, every mesh in it joins the scene for rays,
/// in the form Solari reads. Three materials change as in Bevy's example:
/// the room's walls stop glowing, the robot's lights glow brightly (they
/// light the room), and its dark glass becomes opaque, which Solari needs.
fn ready_for_rays(
    ready: On<WorldInstanceReady>,
    children: Query<&Children>,
    parts: Query<(
        &Mesh3d,
        &MeshMaterial3d<StandardMaterial>,
        Option<&GltfMaterialName>,
    )>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut commands: Commands,
) {
    for part in children.iter_descendants(ready.entity) {
        let Ok((mesh, material, name)) = parts.get(part) else {
            continue;
        };
        if let Some(mut asset) = meshes.get_mut(&mesh.0) {
            make_ready_for_rays(&mut asset);
        }
        commands
            .entity(part)
            .insert(RaytracingMesh3d(mesh.0.clone()));
        let Some(mut material) = materials.get_mut(&material.0) else {
            continue;
        };
        match name.map(|n| n.0.as_str()) {
            Some("material") => material.emissive = LinearRgba::BLACK,
            Some("Lights") => {
                material.emissive =
                    LinearRgba::from(Color::srgb(0.941, 0.714, 0.043)) * 1_000_000.0;
                material.alpha_mode = AlphaMode::Opaque;
                material.specular_transmission = 0.0;
            }
            Some("Glass_Dark_01") => {
                material.alpha_mode = AlphaMode::Opaque;
                material.specular_transmission = 0.0;
            }
            _ => {}
        }
    }
}
// ANCHOR_END: ready_for_rays

/// Moves the robot toward its next corner, and turns it there.
fn patrol(mut robots: Query<(&mut Patrol, &mut Transform)>, time: Res<Time>) {
    for (mut patrol, mut transform) in &mut robots {
        let (target, turn) = patrol.corners[patrol.next];
        let to_go = target - transform.translation;
        let step = time.delta_secs();
        if to_go.length() <= step {
            transform.translation = target;
            transform.rotation = turn;
            patrol.next = (patrol.next + 1) % patrol.corners.len();
        } else {
            transform.translation += to_go.normalize() * step;
        }
    }
}
