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

#[cfg(test)]
mod tests {
    use twin2_physics::mechanisms::{forward_kinematics, plane_of};

    use super::*;

    /// The view's systems on an arm at the origin, with the arm's six
    /// signals and no source: the tests write the readings themselves.
    fn arm_app() -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default(), TransformPlugin))
            .init_asset::<Mesh>()
            .init_asset::<StandardMaterial>()
            .init_resource::<SignalIndex>()
            .add_systems(Update, (drive_joints, show_quality, show_held_part));
        let world = app.world_mut();
        let mut materials = world.resource_mut::<Assets<StandardMaterial>>();
        let look = ArmLook {
            links: materials.add(Color::WHITE),
            part: materials.add(Color::BLACK),
        };
        world.resource_scope(|world, mut meshes: Mut<Assets<Mesh>>| {
            spawn_arm(
                &mut world.commands(),
                &mut meshes,
                &look,
                Vec3::ZERO,
                "arm1",
            );
        });
        world.insert_resource(look);
        let (source, arm) = (world.spawn_empty().id(), world.spawn_empty().id());
        spawn_signals(
            &mut world.commands(),
            &crate::arm_tag_map(),
            |_| Some(arm),
            source,
        )
        .expect("the arm's equipment exists");
        world.flush();
        app
    }

    fn set(app: &mut App, tag: &str, value: Value, quality: Quality) {
        let world = app.world_mut();
        let signal = world.resource::<SignalIndex>().tag(tag).expect(tag);
        *world.get_mut::<Reading>(signal).expect("a reading") = Reading {
            value,
            at_s: 1.0,
            arrived_s: 1.0,
            quality,
        };
    }

    fn link(app: &mut App, name: &str) -> Entity {
        let world = app.world_mut();
        let mut names = world.query::<(Entity, &Name)>();
        let found = names.iter(world).find(|(_, n)| n.as_str() == name);
        found.map(|(entity, _)| entity).expect(name)
    }

    /// Three joint readings change three local transforms, and propagation
    /// puts the quill where Chapter 9's kinematics put the arm's tip.
    #[test]
    fn the_hierarchy_puts_the_quill_where_the_kinematics_say() {
        let mut app = arm_app();
        set(&mut app, "arm1.shoulder", Value::Number(0.6), Quality::Good);
        set(&mut app, "arm1.elbow", Value::Number(-1.1), Quality::Good);
        // Beyond the stroke: the quill stops at its end.
        set(&mut app, "arm1.quill", Value::Number(0.5), Quality::Good);
        app.update();

        let quill = link(&mut app, "Quill");
        let at = app
            .world()
            .get::<GlobalTransform>(quill)
            .unwrap()
            .translation();
        let tip = forward_kinematics(UPPER_M, FORE_M, [0.6, -1.1]);
        assert!(plane_of(at).distance(tip) < 1e-5, "{at} vs {tip}");
        let height = SHOULDER_HEIGHT - FORE_DROP_M - STROKE_M;
        assert!((at.y - height).abs() < 1e-5, "{}", at.y);
        // A revolute joint turns its link in place: the upper arm still
        // sits on top of the column.
        let upper = link(&mut app, "Upper arm");
        let local = app.world().get::<Transform>(upper).unwrap();
        assert_eq!(local.translation, Vec3::Y * SHOULDER_HEIGHT);
    }

    /// The tint follows the worst of the joints' qualities, and the part
    /// hangs from the cup only while the robot reports a grip.
    #[test]
    fn the_arm_shows_quality_and_grip() {
        let mut app = arm_app();
        for joint in ["arm1.shoulder", "arm1.elbow", "arm1.quill"] {
            set(&mut app, joint, Value::Number(0.0), Quality::Good);
        }
        set(&mut app, "arm1.gripping", Value::Bool(true), Quality::Good);
        let tint = |app: &App| {
            let links = &app.world().resource::<ArmLook>().links;
            let materials = app.world().resource::<Assets<StandardMaterial>>();
            materials
                .get(links)
                .expect("the links' material")
                .base_color
        };
        let part = |app: &mut App| {
            let world = app.world_mut();
            let mut parts = world.query_filtered::<&Visibility, With<HeldPart>>();
            *parts.single(world).expect("one part")
        };
        app.update();
        assert_eq!(tint(&app), Color::srgb(0.85, 0.55, 0.15));
        assert_eq!(part(&mut app), Visibility::Inherited);

        set(
            &mut app,
            "arm1.elbow",
            Value::Number(0.0),
            Quality::Uncertain(Cause::Stale),
        );
        set(&mut app, "arm1.gripping", Value::Bool(false), Quality::Good);
        app.update();
        assert_eq!(tint(&app), Color::srgb(0.95, 0.8, 0.2));
        assert_eq!(part(&mut app), Visibility::Hidden);

        set(
            &mut app,
            "arm1.quill",
            Value::Number(0.0),
            Quality::Bad(Cause::LinkLost),
        );
        app.update();
        assert_eq!(tint(&app), Color::srgb(0.45, 0.45, 0.48));
    }
}
