//! Material flow (Chapter 8): what the chapter's programs share.
//!
//! - `headless_flow_app`: Avian with moving belt surfaces, without a window.
//! - `part` and `fixture`: the bodies every scene of the chapter is made of.
//! - `cell`: two belts, a transfer, a stop and four barriers, with the
//!   cell's six signals (the windowed `ch08_belt_sensors`).
//!
//! The belts and barriers themselves come from `twin2_physics::flow`,
//! because the twin's physical transport uses them too.

use avian3d::prelude::*;
use bevy::prelude::*;
use twin2_physics::LENGTH_UNIT;
use twin2_physics::flow::{BeltHooks, FlowLayer, FlowPlugin};

pub mod cell;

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

// ANCHOR: headless_app
/// An app that steps physics without a window: Chapter 7's headless app,
/// with the belts' collision hooks and the flow plugin.
pub fn headless_flow_app() -> App {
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
    Barrier,
}

/// A box-shaped entity: its full size, for a view's mesh. Its collider has
/// the same size.
#[derive(Component, Clone, Copy, Debug)]
pub struct Slab {
    pub size: Vec3,
    pub look: Look,
}

// ANCHOR: part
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
        // Barriers look at this layer.
        FlowLayer::part(),
        Transform::from_translation(center).with_rotation(rotation),
    )
}
// ANCHOR_END: part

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
