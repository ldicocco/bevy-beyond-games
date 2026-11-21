//! The hall as a 2D floor plan, with `avian2d`: the same vehicles, the same
//! track, traffic and fields, on 2D bodies.
//!
//! An adapter of three systems, as `twin2_physics::vehicles::body` is for
//! 3D: read the pose from the body, read the scanner into the fields, and
//! move the body at the drive's speed. The floor plan's `x` and `y` are the
//! 2D world's, and headings need no conversion.

use avian2d::prelude::*;
use bevy::prelude::*;
use twin2_physics::vehicles::drive::Drive;
use twin2_physics::vehicles::fields::FieldState;
use twin2_physics::vehicles::{FloorPose, Vehicle, VehicleSystems};

/// The 2D scanner: a fan of beams over 270° from the vehicle's front edge,
/// swept in halves, as the 3D one.
#[derive(Component, Debug, Clone)]
pub struct Scanner2d {
    pub beams: u32,
    pub range_m: f32,
    pub ranges: Vec<Option<f32>>,
    pub next: u32,
    pub sees: SpatialQueryFilter,
}

impl Scanner2d {
    /// The beam's direction in the vehicle's frame.
    pub fn direction(&self, beam: u32) -> Vec2 {
        let half = 135f32.to_radians();
        let share = beam as f32 / (self.beams - 1) as f32;
        Vec2::from_angle(-half + 2.0 * half * share)
    }
}

// ANCHOR: body2d
/// A vehicle's 2D body at `at`, heading `heading`: a kinematic rectangle.
pub fn vehicle_body_2d(
    vehicle: &Vehicle,
    at: Vec2,
    heading: f32,
) -> impl Bundle + use<> {
    (
        VehicleBody2d,
        FloorPose { at, heading },
        RigidBody::Kinematic,
        Collider::rectangle(vehicle.length_m, vehicle.width_m),
        Position(at),
        Rotation::radians(heading),
        Transform::from_translation(at.extend(0.0))
            .with_rotation(Quat::from_rotation_z(heading)),
    )
}

/// Marks a vehicle with a 2D body.
#[derive(Component, Debug, Default)]
pub struct VehicleBody2d;
// ANCHOR_END: body2d

fn mount_scanner(add: On<Add<VehicleBody2d>>, mut commands: Commands) {
    const BEAMS: u32 = 55;
    commands.entity(add.entity).insert(Scanner2d {
        beams: BEAMS,
        range_m: 8.0,
        ranges: vec![None; BEAMS as usize],
        next: 0,
        sees: SpatialQueryFilter::default().with_excluded_entities([add.entity]),
    });
}

fn read_pose(
    mut vehicles: Query<(&Position, &Rotation, &mut FloorPose), With<VehicleBody2d>>,
) {
    for (position, rotation, mut pose) in &mut vehicles {
        pose.at = position.0;
        pose.heading = rotation.as_radians();
    }
}

fn read_fields(
    time: Res<Time>,
    mut vehicles: Query<(&Vehicle, &Scanner2d, &mut FieldState, &mut Drive)>,
) {
    let dt = time.delta_secs();
    for (vehicle, scanner, mut fields, mut drive) in &mut vehicles {
        let hits = scanner
            .ranges
            .iter()
            .enumerate()
            .filter_map(|(beam, range)| {
                Some(scanner.direction(beam as u32) * (*range)?)
            });
        drive.emergency = fields.update(vehicle, drive.speed, hits, dt);
    }
}

fn apply_drive(
    mut vehicles: Query<
        (
            &Drive,
            &FloorPose,
            &mut LinearVelocity,
            &mut AngularVelocity,
        ),
        With<VehicleBody2d>,
    >,
) {
    for (drive, pose, mut linear, mut angular) in &mut vehicles {
        linear.0 = Vec2::from_angle(pose.heading) * drive.speed;
        angular.0 = drive.turn_rate;
    }
}

/// Half of every scanner's fan, from where the body is after the step.
fn sweep_scanners(
    spatial: SpatialQuery,
    mut scanners: Query<(&Vehicle, &Position, &Rotation, &mut Scanner2d)>,
) {
    for (vehicle, position, rotation, mut scanner) in &mut scanners {
        let origin = position.0 + *rotation * Vec2::new(vehicle.length_m / 2.0, 0.0);
        for _ in 0..scanner.beams.div_ceil(2) {
            let beam = scanner.next;
            let direction = Dir2::new(*rotation * scanner.direction(beam))
                .expect("a rotated unit vector");
            let hit = spatial.cast_ray(
                origin,
                direction,
                scanner.range_m,
                true,
                &scanner.sees,
            );
            scanner.ranges[beam as usize] = hit.map(|hit| hit.distance);
            scanner.next = (beam + 1) % scanner.beams;
        }
    }
}

/// Vehicles as `avian2d` bodies. Requires `VehiclesPlugin` and `avian2d`'s
/// `PhysicsPlugins`.
pub struct Floor2dPlugin;

impl Plugin for Floor2dPlugin {
    fn build(&self, app: &mut App) {
        app.add_observer(mount_scanner)
            .add_systems(
                FixedUpdate,
                (read_pose, read_fields)
                    .chain()
                    .in_set(VehicleSystems::Sense),
            )
            .add_systems(FixedUpdate, apply_drive.in_set(VehicleSystems::Act))
            .add_systems(
                FixedPostUpdate,
                sweep_scanners
                    .after(PhysicsSystems::Writeback)
                    .after(SpatialQuerySystems),
            );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_fan_spans_270_degrees_with_its_middle_beam_ahead() {
        let scanner = Scanner2d {
            beams: 55,
            range_m: 8.0,
            ranges: vec![None; 55],
            next: 0,
            sees: SpatialQueryFilter::default(),
        };
        let degrees = |beam| scanner.direction(beam).to_angle().to_degrees();
        assert!((degrees(0) + 135.0).abs() < 1e-4);
        assert!((degrees(54) - 135.0).abs() < 1e-4);
        assert!(degrees(27).abs() < 1e-4);
        // Evenly, 5 degrees apart, every direction a unit vector.
        for beam in 1..55 {
            assert!((degrees(beam) - degrees(beam - 1) - 5.0).abs() < 1e-3);
            assert!(scanner.direction(beam).is_normalized());
        }
    }
}
