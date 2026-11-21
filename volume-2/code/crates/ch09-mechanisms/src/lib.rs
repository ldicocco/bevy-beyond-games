//! Mechanisms (Chapter 9): what the chapter's programs share.
//!
//! - `headless_app`: Avian with moving belt surfaces and the mechanisms,
//!   without a window.
//! - `part` and `fixture`: the bodies the chapter's scenes are made of.
//! - `sorter`: a stop and a pusher on a belt, two pneumatic cylinders (the
//!   windowed `ch09_pusher`).
//! - `scara_cell`: belts around the pick-and-place cell of `twin2-physics`
//!   (the windowed `ch09_scara_cell`).
//!
//! The cylinders, the vacuum cup, the SCARA arm and the cell come from
//! `twin2_physics::mechanisms` and `twin2_physics::cell`, because the twin's
//! robot cell uses them too.

use avian3d::prelude::*;
use bevy::prelude::*;
use twin2_physics::LENGTH_UNIT;
use twin2_physics::flow::{BeltHooks, FlowLayer, FlowPlugin};
use twin2_physics::mechanisms::MechanismsPlugin;

pub mod scara_cell;
pub mod sorter;

/// A pump housing, as a box: length, height, width in meters (Chapter 7).
pub const PART_SIZE: Vec3 = Vec3::new(0.12, 0.08, 0.10);
/// The housing weighs 1.2 kg (data sheet).
pub const PART_MASS: f32 = 1.2;
/// The housing on rubber belting.
pub const PART_FRICTION: f32 = 0.5;
/// Belting: rubber, rough enough to carry parts up a slight incline.
pub const BELT_FRICTION: f32 = 0.6;
/// Guides and stops: polished steel, so parts slide along them.
pub const STEEL_FRICTION: f32 = 0.15;
/// The belts' top surface, as in the twin.
pub const BELT_TOP: f32 = 0.66;

// ANCHOR: headless_app
/// An app that steps physics without a window: Chapter 8's headless app,
/// with the mechanisms.
pub fn headless_app() -> App {
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        TransformPlugin,
        AssetPlugin::default(),
        bevy::mesh::MeshPlugin,
        bevy::scene::ScenePlugin,
        PhysicsPlugins::default()
            .with_length_unit(LENGTH_UNIT)
            .with_collision_hooks::<BeltHooks>(),
        FlowPlugin,
        MechanismsPlugin,
    ));
    app
}
// ANCHOR_END: headless_app

/// What a box of a scene is made of. A view picks a material from it.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    Frame,
    Belt,
    Steel,
    Part,
    Reject,
    Barrier,
}

/// A box-shaped entity: its full size, for a view's mesh.
#[derive(Component, Clone, Copy, Debug)]
pub struct Slab {
    pub size: Vec3,
    pub look: Look,
}

/// A pump housing, at rest at `center`, turned by `rotation`.
pub fn part(name: String, center: Vec3, rotation: Quat) -> impl Bundle {
    (
        Name::new(name),
        Slab {
            size: PART_SIZE,
            look: Look::Part,
        },
        RigidBody::Dynamic,
        Collider::cuboid(PART_SIZE.x, PART_SIZE.y, PART_SIZE.z),
        Mass(PART_MASS),
        Friction::new(PART_FRICTION),
        FlowLayer::part(),
        Transform::from_translation(center).with_rotation(rotation),
    )
}

/// A static box: a belt, a guide, a stop or a frame.
pub fn fixture(
    name: &str,
    size: Vec3,
    center: Vec3,
    rotation: Quat,
    friction: f32,
    look: Look,
) -> impl Bundle {
    (
        Name::new(name.to_string()),
        Slab { size, look },
        RigidBody::Static,
        Collider::cuboid(size.x, size.y, size.z),
        Friction::new(friction),
        Transform::from_translation(center).with_rotation(rotation),
    )
}

/// A straight belt of `length` along the direction `yaw` (an angle about
/// `y` from `x`) from `start` (a point on its top surface), 14 cm wide
/// between two guides 4 cm tall, with a stop of the guides' height at its
/// end if `stop`. Returns the belt.
pub fn straight_belt(
    commands: &mut Commands,
    name: &str,
    start: Vec3,
    yaw: f32,
    length: f32,
    speed: f32,
    stop: bool,
) -> Entity {
    use twin2_physics::flow::Belt;
    let rotation = Quat::from_rotation_y(yaw);
    let along = rotation * Vec3::X;
    let across = rotation * Vec3::Z;
    let width = 0.14;
    let middle = start + along * length / 2.0;
    let belt_size = Vec3::new(length, 0.04, width);
    let belt = commands
        .spawn((
            fixture(
                name,
                belt_size,
                middle - Vec3::Y * belt_size.y / 2.0,
                rotation,
                BELT_FRICTION,
                Look::Belt,
            ),
            Belt { speed },
        ))
        .id();
    for side in [-1.0, 1.0] {
        let size = Vec3::new(length, 0.08, 0.01);
        let center = middle + across * side * (width + size.z) / 2.0;
        commands.spawn(fixture(
            "guide",
            size,
            center,
            rotation,
            STEEL_FRICTION,
            Look::Steel,
        ));
    }
    if stop {
        let size = Vec3::new(0.02, 0.08, width);
        let center = start + along * (length + size.x / 2.0);
        commands.spawn(fixture(
            "end stop",
            size,
            center,
            rotation,
            STEEL_FRICTION,
            Look::Steel,
        ));
    }
    belt
}
