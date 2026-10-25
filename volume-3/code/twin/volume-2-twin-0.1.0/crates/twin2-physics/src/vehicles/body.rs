//! The vehicle as an Avian 3D body: kinematic, moved by the velocities its
//! drive reached, with a safety scanner at its front.
//!
//! The floor plan's `x` and `y` are the world's `x` and `-z`: seen from
//! above, with `-z` up the screen as Bevy's cameras look down, the plan
//! appears as drawn, and a heading counterclockwise on the plan is a
//! rotation about the world's `y`.

use avian3d::prelude::*;
use bevy::prelude::*;

use super::drive::Drive;
use super::fields::FieldState;
use super::{FloorPose, Vehicle, VehicleSystems};
use crate::flow::FlowLayer;
use crate::sensing::Scanner;

/// The vehicle's body reaches from just above the floor to this height, m.
pub const BODY_HEIGHT_M: f32 = 0.35;
/// The body's underside clears the floor by this much, so that it never
/// touches it, m.
pub const GROUND_CLEARANCE_M: f32 = 0.02;
/// The scanner's plane, above the floor, m: low enough to see a person's
/// feet and an empty pallet, which is 144 mm high.
pub const SCAN_HEIGHT_M: f32 = 0.1;
/// The scanner's beams over 270°, and its range, m. The mirror turns at
/// half the physics rate: each step casts half the fan.
pub const SCAN_BEAMS: u32 = 55;
pub const SCAN_RANGE_M: f32 = 8.0;

// ANCHOR: pose
/// The body's rotation for a heading on the floor plan.
pub fn rotation_for(heading: f32) -> Quat {
    Quat::from_rotation_y(heading)
}

/// The world position of a point on the floor plan, at `height`.
pub fn world_at(at: Vec2, height: f32) -> Vec3 {
    Vec3::new(at.x, height, -at.y)
}

/// The world position of the body's center for a point on the floor plan.
pub fn center_at(at: Vec2) -> Vec3 {
    world_at(at, GROUND_CLEARANCE_M + BODY_HEIGHT_M / 2.0)
}
// ANCHOR_END: pose

// ANCHOR: body
/// A vehicle's body at `at`, heading `heading`: kinematic, so nothing it
/// meets moves it, and it pushes loose parts it drives into. Its scanner
/// is added when the body is, by an observer that knows the body's entity
/// and keeps it out of its own beams.
pub fn vehicle_body(vehicle: &Vehicle, at: Vec2, heading: f32) -> impl Bundle + use<> {
    (
        VehicleBody,
        FloorPose { at, heading },
        RigidBody::Kinematic,
        Collider::cuboid(vehicle.length_m, BODY_HEIGHT_M, vehicle.width_m),
        CollisionLayers::new(FlowLayer::Vehicle, FlowLayer::Part),
        Position(center_at(at)),
        Rotation(rotation_for(heading)),
        Transform::from_translation(center_at(at)).with_rotation(rotation_for(heading)),
    )
}

/// Marks a vehicle that has an Avian 3D body.
#[derive(Component, Debug, Default)]
pub struct VehicleBody;
// ANCHOR_END: body

// ANCHOR: scanner
/// Mounts a safety scanner at the front of every new vehicle body: a fan of
/// beams over 270° in a plane `SCAN_HEIGHT_M` above the floor, which sees
/// everything but the vehicle itself.
fn mount_scanner(
    add: On<Add<VehicleBody>>,
    vehicles: Query<&Vehicle>,
    mut commands: Commands,
) {
    let Ok(vehicle) = vehicles.get(add.entity) else {
        return;
    };
    let center_height = GROUND_CLEARANCE_M + BODY_HEIGHT_M / 2.0;
    let origin = Vec3::new(vehicle.length_m / 2.0, SCAN_HEIGHT_M - center_height, 0.0);
    let sees = SpatialQueryFilter::from_mask([
        FlowLayer::Fixture,
        FlowLayer::Part,
        FlowLayer::Held,
        FlowLayer::Station,
        FlowLayer::Vehicle,
    ])
    .with_excluded_entities([add.entity]);
    let half = 135f32.to_radians();
    let mut scanner = Scanner::new(
        origin,
        Dir3::X,
        Dir3::Y,
        (-half, half),
        SCAN_BEAMS,
        SCAN_RANGE_M,
        sees,
    );
    scanner.per_step = SCAN_BEAMS.div_ceil(2);
    commands.entity(add.entity).insert(scanner);
}
// ANCHOR_END: scanner

// ANCHOR: read_pose
/// Where every vehicle is, from its body after the last step.
fn read_pose(
    mut vehicles: Query<(&Position, &Rotation, &mut FloorPose), With<VehicleBody>>,
) {
    for (position, rotation, mut pose) in &mut vehicles {
        // `0.0 - z`, not `-z`: on the plan's axis, -0.0 would print as such.
        let forward = rotation.0 * Vec3::X;
        pose.at = Vec2::new(position.x, 0.0 - position.z);
        pose.heading = (0.0 - forward.z).atan2(forward.x);
    }
}
// ANCHOR_END: read_pose

// ANCHOR: read_fields
/// What every vehicle's scanner saw in its fields: the beams' latest ranges
/// as points in the vehicle's frame, measured from its front edge.
fn read_fields(
    time: Res<Time>,
    mut vehicles: Query<
        (&Vehicle, &Scanner, &mut FieldState, &mut Drive),
        With<VehicleBody>,
    >,
) {
    let dt = time.delta_secs();
    for (vehicle, scanner, mut fields, mut drive) in &mut vehicles {
        let hits = scanner
            .ranges
            .iter()
            .enumerate()
            .filter_map(|(beam, range)| {
                let range = (*range)?;
                let point = scanner.origin + scanner.direction(beam as u32) * range;
                Some(Vec2::new(point.x - vehicle.length_m / 2.0, -point.z))
            });
        drive.emergency = fields.update(vehicle, drive.speed, hits, dt);
    }
}
// ANCHOR_END: read_fields

// ANCHOR: apply_drive
/// Moves every body at the speed and turn rate its drive reached: Avian
/// integrates a kinematic body's velocities in the step that follows.
fn apply_drive(
    mut vehicles: Query<
        (
            &Drive,
            &FloorPose,
            &mut LinearVelocity,
            &mut AngularVelocity,
        ),
        With<VehicleBody>,
    >,
) {
    for (drive, pose, mut linear, mut angular) in &mut vehicles {
        let (sin, cos) = pose.heading.sin_cos();
        linear.0 = Vec3::new(cos, 0.0, -sin) * drive.speed;
        angular.0 = Vec3::new(0.0, drive.turn_rate, 0.0);
    }
}
// ANCHOR_END: apply_drive

/// Vehicles as Avian 3D bodies. Requires `VehiclesPlugin`,
/// `PhysicsPlugins` and `sensing::SensingPlugin`, which sweeps the
/// scanners after every step.
pub struct VehicleBodyPlugin;

impl Plugin for VehicleBodyPlugin {
    fn build(&self, app: &mut App) {
        app.add_observer(mount_scanner)
            .add_systems(
                FixedUpdate,
                (read_pose, read_fields)
                    .chain()
                    .in_set(VehicleSystems::Sense),
            )
            .add_systems(FixedUpdate, apply_drive.in_set(VehicleSystems::Act));
    }
}
