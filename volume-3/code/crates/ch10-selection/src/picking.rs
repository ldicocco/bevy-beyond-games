//! Mesh picking or collider picking: both backends in one app, one of them
//! switched off by its own settings, and the time each takes per frame.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use avian3d::picking::{PhysicsPickingDiagnostics, PhysicsPickingSettings};
use bevy::camera::visibility::RenderLayers;
use bevy::picking::PickingSystems;
use bevy::picking::backend::PointerHits;
use bevy::picking::backend::ray::RayMap;
use bevy::picking::mesh_picking::ray_cast::MeshRayCast;
use bevy::picking::mesh_picking::{
    MeshPickingCamera, MeshPickingSettings, update_hits,
};
use bevy::prelude::*;

// ANCHOR: mode
/// Which backend answers the pointer.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PickingMode {
    #[default]
    Meshes,
    Colliders,
}

/// Both backends stay in the app. `require_markers` makes a backend skip
/// every camera without its marker, and no camera here has one, so the
/// backend that is not chosen tests nothing.
fn apply_picking_mode(
    mode: Res<PickingMode>,
    mut meshes: ResMut<MeshPickingSettings>,
    mut colliders: ResMut<PhysicsPickingSettings>,
) {
    if mode.is_changed() {
        meshes.require_markers = *mode != PickingMode::Meshes;
        colliders.require_markers = *mode != PickingMode::Colliders;
    }
}
// ANCHOR_END: mode

/// The last frames' picking times, per backend.
#[derive(Resource, Default)]
pub struct PickingCost {
    meshes: VecDeque<Duration>,
    colliders: VecDeque<Duration>,
}

const WINDOW: usize = 120;

impl PickingCost {
    /// The median over the last frames, in microseconds.
    pub fn median_us(&self, mode: PickingMode) -> Option<f64> {
        let samples = match mode {
            PickingMode::Meshes => &self.meshes,
            PickingMode::Colliders => &self.colliders,
        };
        let mut sorted: Vec<f64> =
            samples.iter().map(|d| d.as_secs_f64() * 1e6).collect();
        sorted.sort_by(f64::total_cmp);
        sorted.get(sorted.len() / 2).copied()
    }

    fn push(samples: &mut VecDeque<Duration>, sample: Duration) {
        if samples.len() == WINDOW {
            samples.pop_front();
        }
        samples.push_back(sample);
    }
}

// ANCHOR: timing
/// Bevy's mesh backend, with a clock. `MeshPickingPlugin` adds a resource
/// and one system, `update_hits`; this plugin adds the same resource and a
/// system that calls `update_hits` between two readings of the clock. Use
/// it in place of `MeshPickingPlugin`, not beside it.
pub struct TimedMeshPickingPlugin;

impl Plugin for TimedMeshPickingPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<MeshPickingSettings>()
            .init_resource::<PickingMode>()
            .init_resource::<PickingCost>()
            .add_systems(PreUpdate, timed_update_hits.in_set(PickingSystems::Backend));
    }
}

fn timed_update_hits(
    settings: Res<MeshPickingSettings>,
    ray_map: Res<RayMap>,
    cameras: Query<(&Camera, Has<MeshPickingCamera>, Option<&RenderLayers>)>,
    pickables: Query<&Pickable>,
    marked: Query<&Pickable>,
    layers: Query<&RenderLayers>,
    ray_cast: MeshRayCast,
    hits: MessageWriter<PointerHits>,
    mode: Res<PickingMode>,
    mut cost: ResMut<PickingCost>,
) {
    let start = Instant::now();
    update_hits(
        settings, ray_map, cameras, pickables, marked, layers, ray_cast, hits,
    );
    if *mode == PickingMode::Meshes {
        PickingCost::push(&mut cost.meshes, start.elapsed());
    }
}

/// Avian's backend times itself, in `PhysicsPickingDiagnostics`. Read it
/// right after the backend: Avian resets its diagnostics in the physics
/// step, which runs before `Update` (in `FixedPostUpdate`).
fn read_collider_clock(
    mode: Res<PickingMode>,
    diagnostics: Res<PhysicsPickingDiagnostics>,
    mut cost: ResMut<PickingCost>,
) {
    if *mode == PickingMode::Colliders {
        PickingCost::push(&mut cost.colliders, diagnostics.update_hits);
    }
}
// ANCHOR_END: timing

/// Needs `TimedMeshPickingPlugin` and Avian's `PhysicsPickingPlugin`.
pub struct PickingCostPlugin;

impl Plugin for PickingCostPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<PickingMode>()
            .init_resource::<PickingCost>()
            .add_systems(
                PreUpdate,
                (
                    apply_picking_mode.before(PickingSystems::Backend),
                    read_collider_clock
                        .in_set(PickingSystems::Backend)
                        .after(avian3d::picking::update_hits),
                ),
            );
    }
}
