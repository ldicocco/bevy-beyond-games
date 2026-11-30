//! Photo mode: the hall rendered by Solari's reference path tracer, which
//! accumulates one sample per pixel and frame for as long as the camera
//! stands still.
//!
//! Solari needs ray-tracing hardware, so the decision comes first: probe the
//! GPU before building the app, and add the Solari plugins only if it can.

use bevy::anti_alias::taa::TemporalAntiAliasing;
use bevy::camera::visibility::RenderLayers;
use bevy::camera::{CameraMainTextureUsages, Exposure};
use bevy::light::AtmosphereEnvironmentMapLight;
use bevy::mesh::{Indices, VertexAttributeValues};
use bevy::pbr::{ContactShadows, ScreenSpaceAmbientOcclusion};
use bevy::post_process::bloom::Bloom;
use bevy::prelude::*;
use bevy::render::render_resource::{TextureUsages, WgpuFeatures};
use bevy::solari::pathtracer::{Pathtracer, PathtracingPlugin};
use bevy::solari::prelude::{RaytracingMesh3d, SolariPlugins};
use bevy::solari::scene::RaytracingScenePlugin;

use crate::hall::PRESENTATION;
use crate::looks::Quality;

// ANCHOR: support
/// Whether this machine can run Solari.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RayTracingSupport {
    Supported {
        adapter: String,
    },
    /// The GPU lacks features Solari needs (ray queries, binding arrays).
    MissingFeatures {
        adapter: String,
        missing: String,
    },
    /// The GPU reports the features but fails: Apple M1 and M2 chips have no
    /// ray-tracing hardware, and Solari's scene does not fit their limits
    /// (Bevy issue #26131, open in October 2026).
    KnownToFail {
        adapter: String,
    },
    NoAdapter,
}

impl RayTracingSupport {
    /// Classifies an adapter from its features and its name.
    pub fn classify(features: WgpuFeatures, adapter: &str) -> Self {
        let adapter = adapter.to_string();
        let missing = SolariPlugins::required_wgpu_features().difference(features);
        if !missing.is_empty() {
            return Self::MissingFeatures {
                adapter,
                missing: format!("{missing:?}"),
            };
        }
        let older_apple = ["Apple M1", "Apple M2"]
            .iter()
            .any(|chip| adapter.starts_with(chip));
        if older_apple {
            return Self::KnownToFail { adapter };
        }
        Self::Supported { adapter }
    }

    pub fn is_supported(&self) -> bool {
        matches!(self, Self::Supported { .. })
    }
}

/// Asks wgpu for the adapter Bevy would choose, before any app exists.
pub fn probe_ray_tracing() -> RayTracingSupport {
    let instance = wgpu::Instance::new(
        wgpu::InstanceDescriptor::new_without_display_handle_from_env(),
    );
    let request = instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::HighPerformance,
        ..default()
    });
    match bevy::tasks::block_on(request) {
        Ok(adapter) => {
            RayTracingSupport::classify(adapter.features(), &adapter.get_info().name)
        }
        Err(_) => RayTracingSupport::NoAdapter,
    }
}
// ANCHOR_END: support

// ANCHOR: ready_for_rays
/// Makes a mesh acceptable to Solari, which reads exactly four attributes
/// (position, normal, UV, tangent) from triangle lists with 32-bit indices.
/// Returns what it had to change.
pub fn make_ready_for_rays(mesh: &mut Mesh) -> Vec<&'static str> {
    let mut changed = Vec::new();
    let vertices = mesh.count_vertices();
    if !mesh.contains_attribute(Mesh::ATTRIBUTE_NORMAL) {
        mesh.compute_normals();
        changed.push("normals");
    }
    if !mesh.contains_attribute(Mesh::ATTRIBUTE_UV_0) {
        // A surface without a texture still needs UVs; zeros will do.
        mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, vec![[0.0_f32, 0.0]; vertices]);
        changed.push("uvs");
    }
    if !mesh.contains_attribute(Mesh::ATTRIBUTE_TANGENT) {
        if mesh.generate_tangents().is_err() {
            // Degenerate UVs (all zeros) give no tangent frame: any unit
            // vector across the normal is as good as another without a
            // normal map.
            mesh.insert_attribute(
                Mesh::ATTRIBUTE_TANGENT,
                vec![[1.0_f32, 0.0, 0.0, 1.0]; vertices],
            );
        }
        changed.push("tangents");
    }
    for extra in [Mesh::ATTRIBUTE_UV_1, Mesh::ATTRIBUTE_COLOR] {
        if mesh.contains_attribute(extra) {
            mesh.remove_attribute(extra);
            changed.push("extra attributes");
        }
    }
    if let Some(Indices::U16(short)) = mesh.indices() {
        let long = short.iter().map(|&i| u32::from(i)).collect();
        mesh.insert_indices(Indices::U32(long));
        changed.push("u32 indices");
    }
    changed
}

/// Whether a mesh already meets Solari's requirements.
pub fn is_ready_for_rays(mesh: &Mesh) -> bool {
    let attributes: Vec<_> = mesh.attributes().map(|(a, _)| a.id).collect();
    let wanted = [
        Mesh::ATTRIBUTE_POSITION.id,
        Mesh::ATTRIBUTE_NORMAL.id,
        Mesh::ATTRIBUTE_UV_0.id,
        Mesh::ATTRIBUTE_TANGENT.id,
    ];
    let float3_positions = matches!(
        mesh.attribute(Mesh::ATTRIBUTE_POSITION),
        Some(VertexAttributeValues::Float32x3(_))
    );
    attributes.len() == wanted.len()
        && wanted.iter().all(|id| attributes.contains(id))
        && float3_positions
        && mesh.primitive_topology() == bevy::mesh::PrimitiveTopology::TriangleList
        && matches!(mesh.indices(), Some(Indices::U32(_)))
}
// ANCHOR_END: ready_for_rays

/// Marks the camera that renders through the path tracer.
#[derive(Component, Default)]
pub struct PhotoCamera;

// ANCHOR: plugin
/// Adds Solari's scene and its path tracer, and turns the presentation into a
/// scene for rays. Add it only when `probe_ray_tracing` says so.
pub struct PhotoModePlugin;

impl Plugin for PhotoModePlugin {
    fn build(&self, app: &mut App) {
        // Not the whole `SolariPlugins` group: its real-time lighting plugin
        // switches every material to deferred rendering, which a camera
        // without a deferred prepass cannot draw. The path tracer needs only
        // the scene (meshes, materials and lights uploaded for rays).
        app.add_plugins((RaytracingScenePlugin, PathtracingPlugin))
            .add_systems(PostStartup, rays_for_presentation)
            // After `apply_quality`, which would put the effects back.
            .add_systems(
                PostUpdate,
                enter_photo_mode.after(crate::looks::apply_quality),
            );
    }
}
// ANCHOR_END: plugin

/// An entity drawn with a `StandardMaterial`.
type WithStandardMaterial = With<MeshMaterial3d<StandardMaterial>>;

// ANCHOR: rays_for_presentation
/// Every mesh of the presentation layer joins the ray-traced scene. The
/// scene for rays is opt-in: it ignores render layers and contains exactly
/// the entities with `RaytracingMesh3d`, so the engineering drawing, which
/// would otherwise block light, stays out.
fn rays_for_presentation(
    mut commands: Commands,
    entities: Query<(Entity, &Mesh3d, Option<&RenderLayers>), WithStandardMaterial>,
    mut meshes: ResMut<Assets<Mesh>>,
) {
    let presentation = RenderLayers::layer(PRESENTATION);
    for (entity, mesh, layers) in &entities {
        if !layers
            .unwrap_or(&RenderLayers::default())
            .intersects(&presentation)
        {
            continue;
        }
        if let Some(mut asset) = meshes.get_mut(&mesh.0) {
            make_ready_for_rays(&mut asset);
        }
        commands
            .entity(entity)
            .insert(RaytracingMesh3d(mesh.0.clone()));
    }
}
// ANCHOR_END: rays_for_presentation

// ANCHOR: enter_photo_mode
/// A camera marked `PhotoCamera` becomes a path tracer's: no multisampling,
/// a main texture the tracer can write to, and none of the screen-space
/// effects, which the tracer replaces (TAA's jitter would even restart its
/// accumulation every frame). The sky's light is used at full strength,
/// since rays know where the roof is, and the exposure is one stop darker:
/// the light that bounces off walls, floor and roof, which the rasterizer
/// leaves out, about doubles the light in this white hall.
fn enter_photo_mode(
    mut commands: Commands,
    cameras: Query<Entity, Added<PhotoCamera>>,
) {
    for camera in &cameras {
        commands
            .entity(camera)
            .remove::<(
                Quality,
                TemporalAntiAliasing,
                ScreenSpaceAmbientOcclusion,
                ContactShadows,
                Bloom,
            )>()
            .insert((
                Pathtracer::default(),
                Exposure { ev100: 10.0 },
                Msaa::Off,
                CameraMainTextureUsages::default().with(TextureUsages::STORAGE_BINDING),
                // Inserted again, so that its intensity is read again.
                AtmosphereEnvironmentMapLight::default(),
            ));
    }
}
// ANCHOR_END: enter_photo_mode
