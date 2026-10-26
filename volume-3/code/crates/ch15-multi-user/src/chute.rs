//! A physical scene for replication: parts sliding down a chute into a tote.
//!
//! Only the authority runs Avian (Volume 2, Chapters 7 and 8). Clients add no
//! physics plugin and hold no bodies or colliders: each part reaches them as
//! a `ChutePart` with a `Transform`, which is all a view needs.

use std::time::Duration;

use avian3d::prelude::*;
use bevy::prelude::*;
use bevy::time::common_conditions::on_timer;
use serde::{Deserialize, Serialize};

use crate::model::ModelEntity;

/// A part on the chute. Replicated with its `Transform`.
#[derive(Component, Serialize, Deserialize, Clone, Copy, Debug)]
#[require(ModelEntity)]
pub struct ChutePart {
    pub serial: u32,
}

/// The chute's incline, in degrees, and its geometry in meters.
pub const INCLINE_DEG: f32 = 25.0;
pub const CHUTE_LENGTH: f32 = 2.4;
pub const CHUTE_WIDTH: f32 = 0.5;
pub const PART_SIZE: Vec3 = Vec3::new(0.12, 0.06, 0.08);
/// How often a part is released, and how long it lives.
pub const RELEASE_EVERY: Duration = Duration::from_millis(700);
pub const PART_LIFETIME_S: f32 = 5.0;

/// Where the chute's surface starts (top) and ends (bottom).
pub fn chute_ends() -> (Vec3, Vec3) {
    let incline = INCLINE_DEG.to_radians();
    let half = CHUTE_LENGTH / 2.0;
    let along = Vec3::new(incline.cos(), -incline.sin(), 0.0) * half;
    let center = Vec3::new(0.0, 1.0, 0.0);
    (center - along, center + along)
}

// ANCHOR: plugin
/// The authority's physics: Avian with the chute, the tote and a part
/// released every 0.7 s.
pub struct ChutePhysicsPlugin;

impl Plugin for ChutePhysicsPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(PhysicsPlugins::default())
            .init_resource::<NextPart>()
            .add_systems(Startup, spawn_chute)
            .add_systems(
                FixedUpdate,
                (release_part.run_if(on_timer(RELEASE_EVERY)), retire_parts),
            );
    }
}
// ANCHOR_END: plugin

#[derive(Resource, Default)]
struct NextPart(u32);

#[derive(Component)]
struct Released(f32);

fn spawn_chute(mut commands: Commands) {
    let incline = INCLINE_DEG.to_radians();
    commands.spawn((
        RigidBody::Static,
        Collider::cuboid(CHUTE_LENGTH, 0.04, CHUTE_WIDTH),
        Friction::new(0.15),
        Transform::from_xyz(0.0, 1.0, 0.0)
            .with_rotation(Quat::from_rotation_z(-incline)),
    ));
    // The tote: a floor and four walls below the chute's end.
    let (_, bottom) = chute_ends();
    let tote = Vec3::new(bottom.x + 0.45, 0.0, 0.0);
    let walls = [
        (Vec3::new(0.0, 0.0, 0.0), Vec3::new(0.8, 0.04, 0.8)),
        (Vec3::new(-0.4, 0.15, 0.0), Vec3::new(0.04, 0.3, 0.8)),
        (Vec3::new(0.4, 0.15, 0.0), Vec3::new(0.04, 0.3, 0.8)),
        (Vec3::new(0.0, 0.15, -0.4), Vec3::new(0.8, 0.3, 0.04)),
        (Vec3::new(0.0, 0.15, 0.4), Vec3::new(0.8, 0.3, 0.04)),
    ];
    for (offset, size) in walls {
        commands.spawn((
            RigidBody::Static,
            Collider::cuboid(size.x, size.y, size.z),
            Transform::from_translation(tote + offset),
        ));
    }
}

fn release_part(mut commands: Commands, mut next: ResMut<NextPart>, time: Res<Time>) {
    next.0 += 1;
    let (top, _) = chute_ends();
    // Alternate the lane and the yaw a little, so that parts collide and
    // tumble differently.
    let lane = [-0.12, 0.0, 0.12][next.0 as usize % 3];
    let yaw = [0.0, 0.3, -0.25][next.0 as usize % 3];
    commands.spawn((
        ChutePart { serial: next.0 },
        RigidBody::Dynamic,
        Collider::cuboid(PART_SIZE.x, PART_SIZE.y, PART_SIZE.z),
        Friction::new(0.15),
        Released(time.elapsed_secs()),
        Transform::from_translation(top + Vec3::new(0.15, 0.12, lane)).with_rotation(
            Quat::from_rotation_z(-INCLINE_DEG.to_radians())
                * Quat::from_rotation_y(yaw),
        ),
    ));
}

fn retire_parts(
    mut commands: Commands,
    time: Res<Time>,
    parts: Query<(Entity, &Released)>,
) {
    for (entity, released) in &parts {
        if time.elapsed_secs() - released.0 > PART_LIFETIME_S {
            commands.entity(entity).despawn();
        }
    }
}
