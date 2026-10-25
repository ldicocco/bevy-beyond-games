//! Picking the stations by their colliders, in both modes (Chapter 10), and
//! only where the user interface lets the pointer through.
//!
//! The physical mode already steps Avian and picks by colliders (Volume 2,
//! Chapter 10). The discrete mode gets Avian too, with static colliders
//! only, which costs microseconds per step. A workbench draws its egui over
//! the whole window; egui's own pointer capture would then block picking
//! everywhere, so the workbench switches it off, and this module blocks
//! picking wherever `PointerGate` is closed instead.

use avian3d::prelude::*;
use bevy::picking::PickingSystems;
use bevy::picking::backend::{HitData, PointerHits};
use bevy::picking::pointer::{PointerId, PointerLocation};
use bevy::prelude::*;

use crate::camera::{PointerGate, TwinSceneCamera};

// ANCHOR: discrete
/// Collider picking for the discrete mode: Avian's plugins, which the
/// physical mode brings itself, and its picking backend.
pub struct DiscreteColliderPickingPlugin;

impl Plugin for DiscreteColliderPickingPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((PhysicsPlugins::default(), PhysicsPickingPlugin));
    }
}
// ANCHOR_END: discrete

// ANCHOR: gate
/// What the pointer hits where the user interface keeps it: nothing that
/// reacts, in front of everything.
#[derive(Component, Debug)]
pub struct InterfaceBlocker;

pub struct GatePickingPlugin;

impl Plugin for GatePickingPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, spawn_blocker).add_systems(
            PreUpdate,
            block_where_gated.in_set(PickingSystems::Backend),
        );
    }
}

fn spawn_blocker(mut commands: Commands) {
    commands.spawn((Name::new("interface blocker"), InterfaceBlocker));
}

/// A picking backend of its own: while the gate is closed, every pointer
/// hits the blocker, in front of every other backend's hits.
fn block_where_gated(
    gate: Res<PointerGate>,
    pointers: Query<(&PointerId, &PointerLocation)>,
    blocker: Single<Entity, With<InterfaceBlocker>>,
    camera: Single<Entity, With<TwinSceneCamera>>,
    mut hits: MessageWriter<PointerHits>,
) {
    if gate.open {
        return;
    }
    for (pointer, location) in &pointers {
        if location.location.is_some() {
            hits.write(PointerHits::new(
                *pointer,
                vec![(*blocker, HitData::new(*camera, 0.0, None, None))],
                f32::MAX,
            ));
        }
    }
}
// ANCHOR_END: gate
