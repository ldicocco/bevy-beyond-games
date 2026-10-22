//! The physical mode's vehicles in the 3D view (Volume 2, Chapter 12): a
//! body and the tote it carries, the track as lines on the floor, and each
//! vehicle's scanner fields.

use bevy::color::palettes::tailwind;
use bevy::prelude::*;
use twin2_physics::avian3d::prelude::TransformInterpolation;
use twin2_physics::vehicles::body::{VehicleBody, world_at};
use twin2_physics::vehicles::fields::FieldState;
use twin2_physics::vehicles::jobs::Task;
use twin2_physics::vehicles::track::{SegmentFrom, SegmentTo, TrackNode, TrackSegment};
use twin2_physics::vehicles::{FloorPose, Vehicle};

/// The tote on a vehicle, shown while it carries one.
#[derive(Component)]
pub(crate) struct ToteOnVehicle;

/// Every new vehicle gets a body and a tote, hidden until loaded; both
/// glide between physics steps.
pub(crate) fn decorate_vehicles(
    mut commands: Commands,
    vehicles: Query<(Entity, &Vehicle), Added<VehicleBody>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    for (entity, vehicle) in &vehicles {
        let body = Cuboid::new(vehicle.length_m, 0.35, vehicle.width_m);
        commands.entity(entity).insert((
            Mesh3d(meshes.add(body)),
            MeshMaterial3d(materials.add(Color::from(tailwind::SKY_400))),
            TransformInterpolation,
            children![(
                ToteOnVehicle,
                Mesh3d(meshes.add(Cuboid::new(0.6, 0.3, 0.4))),
                MeshMaterial3d(materials.add(Color::from(tailwind::ORANGE_500))),
                Transform::from_xyz(0.0, 0.33, 0.0),
                Visibility::Hidden,
            )],
        ));
    }
}

/// The tote shows while its vehicle carries one.
pub(crate) fn show_totes(
    vehicles: Query<(&Task, &Children), Changed<Task>>,
    mut totes: Query<&mut Visibility, With<ToteOnVehicle>>,
) {
    for (task, children) in &vehicles {
        let carrying = matches!(
            task,
            Task::Loading(..) | Task::ToDrop(..) | Task::Unloading(..)
        );
        for child in children.iter() {
            if let Ok(mut visibility) = totes.get_mut(child) {
                visibility.set_if_neq(if carrying {
                    Visibility::Inherited
                } else {
                    Visibility::Hidden
                });
            }
        }
    }
}

/// The track on the floor, and the fields in front of every vehicle:
/// warning amber, protective red, faint while clear.
pub(crate) fn draw_vehicles(
    mut gizmos: Gizmos,
    nodes: Query<&TrackNode>,
    segments: Query<(&SegmentFrom, &SegmentTo), With<TrackSegment>>,
    vehicles: Query<(&Vehicle, &FloorPose, &FieldState)>,
) {
    for (from, to) in &segments {
        if let (Ok(a), Ok(b)) = (nodes.get(from.0), nodes.get(to.0)) {
            gizmos.line(
                world_at(a.at, 0.01),
                world_at(b.at, 0.01),
                tailwind::SLATE_400,
            );
        }
    }
    for (vehicle, pose, fields) in &vehicles {
        let forward = Vec2::from_angle(pose.heading);
        let left = forward.perp() * (vehicle.width_m / 2.0 + 0.1);
        let front = pose.at + forward * vehicle.length_m / 2.0;
        for (length, color, hit) in [
            (fields.warning_m, tailwind::AMBER_400, fields.warning),
            (fields.protective_m, tailwind::RED_500, fields.protective),
        ] {
            let far = front + forward * length;
            let corners = [
                front + left,
                far + left,
                far - left,
                front - left,
                front + left,
            ]
            .map(|p| world_at(p, 0.1));
            gizmos.linestrip(corners, if hit { color } else { color.with_alpha(0.35) });
        }
    }
}
