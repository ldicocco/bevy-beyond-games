//! Spatial queries (Chapter 10): what the chapter's programs share.
//!
//! - `headless_app`: Avian with moving belt surfaces and the sensors of
//!   `twin2_physics::sensing`, without a window.
//! - `PartKind`, `part`, `fixture` and `straight_belt`: the bodies the
//!   chapter's scenes are made of.
//! - `gauge`: a belt through a measuring light curtain and under a laser
//!   distance sensor, which classify every part (the windowed
//!   `ch10_light_curtain`).
//! - `jams`: a belt that narrows into a funnel, where an oversized part
//!   jams, and two ways to notice (the windowed `ch10_jam_watch`).
//!
//! The sensors themselves come from `twin2_physics::sensing`, because the
//! twin's physical mode uses them too.

use avian3d::prelude::*;
use bevy::prelude::*;
use twin2_physics::LENGTH_UNIT;
use twin2_physics::flow::{Belt, BeltHooks, FlowLayer, FlowPlugin};
use twin2_physics::sensing::SensingPlugin;

pub mod gauge;
pub mod jams;

pub const PART_FRICTION: f32 = 0.5;
pub const BELT_FRICTION: f32 = 0.6;
pub const STEEL_FRICTION: f32 = 0.15;
/// The belts' top surface, as in the twin.
pub const BELT_TOP: f32 = 0.66;

// ANCHOR: headless_app
/// An app that steps physics without a window: Chapter 8's headless app,
/// with the sensors that read spatial queries after every step.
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
        SensingPlugin,
    ));
    app
}
// ANCHOR_END: headless_app

// ANCHOR: part_kinds
/// The parts of the chapter's line, as boxes: length along the belt, height
/// and width, in meters.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PartKind {
    /// The pump housing of Chapters 7 to 9.
    Housing,
    /// The housing's cover: flat.
    Cover,
    /// The assembled pump body: tall.
    PumpBody,
    /// A housing of the next size up, wider than the funnel it must pass.
    Oversized,
}

impl PartKind {
    pub fn size(self) -> Vec3 {
        match self {
            PartKind::Housing => Vec3::new(0.12, 0.08, 0.10),
            PartKind::Cover => Vec3::new(0.14, 0.03, 0.10),
            PartKind::PumpBody => Vec3::new(0.10, 0.14, 0.09),
            PartKind::Oversized => Vec3::new(0.14, 0.09, 0.15),
        }
    }

    pub fn mass(self) -> f32 {
        match self {
            PartKind::Housing => 1.2,
            PartKind::Cover => 0.4,
            PartKind::PumpBody => 2.0,
            PartKind::Oversized => 1.8,
        }
    }
}
// ANCHOR_END: part_kinds

/// What a box of a scene is made of. A view picks a material from it.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    Frame,
    Belt,
    Steel,
    Part,
    Odd,
}

/// A box-shaped entity: its full size, for a view's mesh. Its collider has
/// the same size.
#[derive(Component, Clone, Copy, Debug)]
pub struct Slab {
    pub size: Vec3,
    pub look: Look,
}

/// A part of `kind`, at rest at `center`, turned by `rotation`.
pub fn part(kind: PartKind, name: String, center: Vec3, rotation: Quat) -> impl Bundle {
    let size = kind.size();
    let look = match kind {
        PartKind::Oversized => Look::Odd,
        _ => Look::Part,
    };
    (
        Name::new(name),
        kind,
        Slab { size, look },
        RigidBody::Dynamic,
        Collider::cuboid(size.x, size.y, size.z),
        Mass(kind.mass()),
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
) -> impl Bundle + use<> {
    (
        Name::new(name.to_string()),
        Slab { size, look },
        RigidBody::Static,
        Collider::cuboid(size.x, size.y, size.z),
        Friction::new(friction),
        Transform::from_translation(center).with_rotation(rotation),
    )
}

// ANCHOR: straight_belt
/// A straight belt along `x` from `start_x` to `end_x`, centered on
/// `lane_z`, its top surface at `BELT_TOP`, `width` between two guides 4 cm
/// tall, running at `speed`. Returns the belt.
pub fn straight_belt(
    commands: &mut Commands,
    name: &str,
    (start_x, end_x): (f32, f32),
    lane_z: f32,
    width: f32,
    speed: f32,
) -> Entity {
    let length = end_x - start_x;
    let middle = Vec3::new((start_x + end_x) / 2.0, BELT_TOP, lane_z);
    let size = Vec3::new(length, 0.04, width);
    let belt = commands
        .spawn((
            fixture(
                name,
                size,
                middle - Vec3::Y * size.y / 2.0,
                Quat::IDENTITY,
                BELT_FRICTION,
                Look::Belt,
            ),
            Belt { speed },
        ))
        .id();
    for side in [-1.0, 1.0] {
        let size = Vec3::new(length, 0.08, 0.01);
        let center = middle + Vec3::Z * side * (width + size.z) / 2.0;
        commands.spawn(fixture(
            "guide",
            size,
            center,
            Quat::IDENTITY,
            STEEL_FRICTION,
            Look::Steel,
        ));
    }
    belt
}
// ANCHOR_END: straight_belt
