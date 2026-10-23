//! The robot as an entity hierarchy: one entity per link, each placed
//! relative to its parent, so that a joint reading changes one local
//! transform and Bevy's transform propagation moves everything below it
//! (Volume 1, Chapters 8 and 18).

use bevy::prelude::*;
use twin2_signals::prelude::*;

use crate::arm::{FORE_DROP_M, FORE_M, STROKE_M, UPPER_M};

/// The height of the shoulder's axis above the floor.
const SHOULDER_HEIGHT: f32 = 0.55;
const QUILL_LENGTH: f32 = 0.25;

// ANCHOR: driven_joint
/// A link that moves with a joint signal: about the parent's `y` axis for a
/// revolute joint, down along it for the quill. `rest` is the link's
/// transform at a reading of zero.
#[derive(Component, Debug, Clone)]
pub struct DrivenJoint {
    pub tag: String,
    pub axis: JointAxis,
    pub rest: Transform,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JointAxis {
    /// Counterclockwise seen from above, in radians (Chapter 9's angles).
    Revolute,
    /// Downward, in meters.
    Prismatic,
}
// ANCHOR_END: driven_joint

/// The links' material, tinted by the joints' quality.
#[derive(Resource)]
pub struct ArmLook {
    pub links: Handle<StandardMaterial>,
    pub part: Handle<StandardMaterial>,
}

/// The box that hangs from the cup while the robot reports a grip.
#[derive(Component)]
pub struct HeldPart {
    pub tag: String,
}

/// The joints' signals, in the order of the arm's chain.
#[derive(Component, Debug, Clone)]
pub struct ArmSignals(pub Vec<String>);

// ANCHOR: spawn_arm
/// Spawns the arm at `base`, facing `+x`, with its joints driven by the
/// signals `<prefix>.shoulder`, `<prefix>.elbow` and `<prefix>.quill`.
pub fn spawn_arm(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    look: &ArmLook,
    base: Vec3,
    prefix: &str,
) -> Entity {
    let mut link = |size: Vec3, offset: Vec3| {
        (
            Mesh3d(meshes.add(Cuboid::from_size(size))),
            MeshMaterial3d(look.links.clone()),
            Transform::from_translation(offset),
        )
    };
    let column = link(
        Vec3::new(0.14, SHOULDER_HEIGHT, 0.14),
        Vec3::Y * SHOULDER_HEIGHT / 2.0,
    );
    let upper = link(Vec3::new(UPPER_M, 0.06, 0.09), Vec3::X * UPPER_M / 2.0);
    let fore = link(Vec3::new(FORE_M, 0.05, 0.07), Vec3::X * FORE_M / 2.0);
    let quill = link(
        Vec3::new(0.03, QUILL_LENGTH, 0.03),
        Vec3::Y * (FORE_DROP_M / 2.0 - QUILL_LENGTH / 2.0),
    );
    let joint = |tag: &str, axis, rest: Transform| {
        let driven = DrivenJoint {
            tag: format!("{prefix}.{tag}"),
            axis,
            rest,
        };
        (driven, rest)
    };
    let shoulder = Transform::from_xyz(0.0, SHOULDER_HEIGHT, 0.0);
    let elbow = Transform::from_xyz(UPPER_M, -FORE_DROP_M, 0.0);
    let quill_rest = Transform::from_xyz(FORE_M, 0.0, 0.0);
    let part = (
        Mesh3d(meshes.add(Cuboid::new(0.08, 0.06, 0.08))),
        MeshMaterial3d(look.part.clone()),
        Transform::from_xyz(0.0, FORE_DROP_M / 2.0 - QUILL_LENGTH - 0.03, 0.0),
        Visibility::Hidden,
        HeldPart {
            tag: format!("{prefix}.gripping"),
        },
    );
    commands
        .spawn((
            Name::new("Arm"),
            Transform::from_translation(base),
            Visibility::default(),
            ArmSignals(
                ["shoulder", "elbow", "quill"]
                    .map(|j| format!("{prefix}.{j}"))
                    .to_vec(),
            ),
            children![
                column,
                (
                    Name::new("Upper arm"),
                    joint("shoulder", JointAxis::Revolute, shoulder),
                    Visibility::default(),
                    children![
                        upper,
                        (
                            Name::new("Forearm"),
                            joint("elbow", JointAxis::Revolute, elbow),
                            Visibility::default(),
                            children![
                                fore,
                                (
                                    Name::new("Quill"),
                                    joint("quill", JointAxis::Prismatic, quill_rest),
                                    Visibility::default(),
                                    children![quill, part],
                                ),
                            ],
                        ),
                    ],
                ),
            ],
        ))
        .id()
}
// ANCHOR_END: spawn_arm

// ANCHOR: drive_joints
/// Copies each joint's reading into its link's local transform. Nothing
/// else moves: transform propagation carries the change down the chain.
pub fn drive_joints(
    index: Res<SignalIndex>,
    readings: Query<&Reading>,
    mut joints: Query<(&DrivenJoint, &mut Transform)>,
) {
    for (joint, mut transform) in &mut joints {
        let Some(reading) = index.tag(&joint.tag).and_then(|e| readings.get(e).ok())
        else {
            continue;
        };
        if !reading.has_value() {
            continue;
        }
        let value = reading.value.to_f64() as f32;
        *transform = match joint.axis {
            JointAxis::Revolute => {
                joint.rest.with_rotation(Quat::from_rotation_y(value))
            }
            JointAxis::Prismatic => joint.rest.with_translation(
                joint.rest.translation - Vec3::Y * value.min(STROKE_M),
            ),
        };
    }
}
// ANCHOR_END: drive_joints

// ANCHOR: show_quality
/// Tints the arm by the worst quality of its joints: as it should be while
/// they are good, amber while uncertain, gray once bad. A view must never
/// show an old pose as if it were the robot's current one.
pub fn show_quality(
    index: Res<SignalIndex>,
    readings: Query<&Reading>,
    arms: Query<&ArmSignals>,
    look: Res<ArmLook>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    for signals in &arms {
        let worst = signals
            .0
            .iter()
            .filter_map(|tag| index.tag(tag).and_then(|e| readings.get(e).ok()))
            .fold(Quality::Good, |worst, r| worst.worst(r.quality));
        let color = match worst {
            Quality::Good => Color::srgb(0.85, 0.55, 0.15),
            Quality::Uncertain(_) => Color::srgb(0.95, 0.8, 0.2),
            Quality::Bad(_) => Color::srgb(0.45, 0.45, 0.48),
        };
        if let Some(mut material) = materials.get_mut(&look.links)
            && material.base_color != color
        {
            material.base_color = color;
        }
    }
}
// ANCHOR_END: show_quality

/// Shows the part while the robot reports that the cup grips one.
pub fn show_held_part(
    index: Res<SignalIndex>,
    readings: Query<&Reading>,
    mut parts: Query<(&HeldPart, &mut Visibility)>,
) {
    for (part, mut visibility) in &mut parts {
        let held = index
            .tag(&part.tag)
            .and_then(|e| readings.get(e).ok())
            .and_then(|r| r.value.as_bool())
            .unwrap_or(false);
        visibility.set_if_neq(if held {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
    }
}
