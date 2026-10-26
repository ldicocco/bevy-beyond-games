//! Solari's real-time lighting on a camera, with or without MetalFX ray
//! reconstruction, switchable while the app runs.

use bevy::anti_alias::taa::TemporalAntiAliasing;
use bevy::camera::CameraMainTextureUsages;
use bevy::pbr::{ContactShadows, ScreenSpaceAmbientOcclusion};
use bevy::post_process::bloom::Bloom;
use bevy::prelude::*;
use bevy::render::camera::{MipBias, TemporalJitter};
use bevy::render::render_resource::TextureUsages;
use bevy::solari::prelude::{SolariLighting, SolariPlugins};

use crate::denoise::{Denoiser, Upscale, usable};
use crate::looks::Quality;

// ANCHOR: metal_fx
/// MetalFX's ray reconstruction as a camera component, on Apple's systems
/// only: elsewhere the module does not exist, and neither does the type.
#[cfg(target_vendor = "apple")]
mod metal_fx {
    use bevy::anti_alias::metal_fx::{
        MetalFx, MetalFxQualityMode, MetalFxTemporalDenoisedScalerFeature,
    };
    use bevy::prelude::*;

    use crate::denoise::Upscale;

    pub type RayReconstruction = MetalFx<MetalFxTemporalDenoisedScalerFeature>;

    pub fn ray_reconstruction(mode: Upscale) -> RayReconstruction {
        MetalFx {
            quality_mode: match mode {
                Upscale::Native => MetalFxQualityMode::Native,
                Upscale::Quality => MetalFxQualityMode::Quality,
                Upscale::Balanced => MetalFxQualityMode::Balanced,
                Upscale::Performance => MetalFxQualityMode::Performance,
            },
            ..default()
        }
    }
}
// ANCHOR_END: metal_fx

// ANCHOR: support
/// Whether this machine can denoise: the `metal_fx` feature is built in, and
/// the GPU and the system support Apple's temporal denoised scaler (macOS 26
/// or later). Bevy's `MetalFxPlugin` decides that while the renderer starts,
/// and leaves a resource behind if so.
#[derive(Resource, Clone, Copy, Debug, PartialEq, Eq)]
pub struct DenoiserSupport(pub bool);

#[cfg(target_vendor = "apple")]
fn detect_support(
    mut commands: Commands,
    supported: Option<
        Res<bevy::anti_alias::metal_fx::MetalFxTemporalDenoisedScalerSupported>,
    >,
) {
    commands.insert_resource(DenoiserSupport(supported.is_some()));
}

#[cfg(not(target_vendor = "apple"))]
fn detect_support(mut commands: Commands) {
    commands.insert_resource(DenoiserSupport(false));
}
// ANCHOR_END: support

// ANCHOR: camera
/// A camera that renders with Solari's real-time lighting. Change its fields
/// while the app runs; `apply_denoiser` follows.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct RealtimeCamera {
    pub denoiser: Denoiser,
    /// MetalFX's quality mode; ignored without the denoiser.
    pub upscale: Upscale,
    /// Solari's spatiotemporal reuse of light samples (off by default).
    pub restir: bool,
}

impl Default for RealtimeCamera {
    fn default() -> Self {
        RealtimeCamera {
            denoiser: Denoiser::MetalFx,
            upscale: Upscale::Native,
            restir: false,
        }
    }
}
// ANCHOR_END: camera

/// What `apply_denoiser` last set up on a camera, and for which output size.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct AppliedDenoiser {
    pub denoiser: Denoiser,
    pub upscale: Upscale,
    pub output: UVec2,
}

// ANCHOR: plugin
/// Adds Solari's scene and real-time lighting, and turns every
/// `RealtimeCamera` into a camera that uses them.
pub struct RealtimePlugin;

impl Plugin for RealtimePlugin {
    fn build(&self, app: &mut App) {
        // The whole group this time: the scene for rays and the real-time
        // lighting, which switches every material to deferred rendering.
        app.add_plugins(SolariPlugins)
            .add_systems(Startup, detect_support)
            .add_systems(
                PostUpdate,
                (enter_realtime_mode, apply_denoiser)
                    .chain()
                    .after(crate::looks::apply_quality),
            );
    }
}
// ANCHOR_END: plugin

// ANCHOR: enter_realtime_mode
/// A new `RealtimeCamera` loses the rasterizer's screen-space effects, which
/// Solari replaces (and TAA's jitter would fight MetalFX's own), and gets
/// what Solari needs: no multisampling and a main texture its passes can
/// write to. `SolariLighting` brings the deferred, depth and motion-vector
/// prepasses with it.
fn enter_realtime_mode(
    mut commands: Commands,
    cameras: Query<(Entity, &RealtimeCamera), Added<RealtimeCamera>>,
) {
    for (camera, settings) in &cameras {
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
                SolariLighting {
                    restir: settings.restir,
                    ..default()
                },
                Msaa::Off,
                CameraMainTextureUsages::default().with(TextureUsages::STORAGE_BINDING),
            ));
    }
}
// ANCHOR_END: enter_realtime_mode

// ANCHOR: apply_denoiser
/// Keeps a camera's denoiser in step with its `RealtimeCamera` and its size.
/// The quality mode needs the output size, which a camera knows only once
/// its target exists, and which a window can change; a mode MetalFX would
/// refuse at that size is replaced by `usable`'s.
#[allow(clippy::type_complexity)]
fn apply_denoiser(
    mut commands: Commands,
    mut cameras: Query<(
        Entity,
        &RealtimeCamera,
        &Camera,
        Option<&AppliedDenoiser>,
        Option<&mut SolariLighting>,
    )>,
    support: Option<Res<DenoiserSupport>>,
) {
    let supported = support.is_some_and(|s| s.0);
    for (entity, settings, camera, applied, solari) in &mut cameras {
        if let Some(mut solari) = solari
            && solari.restir != settings.restir
        {
            solari.restir = settings.restir;
        }
        let Some(output) = camera.physical_target_size() else {
            continue;
        };
        let denoiser = if supported {
            settings.denoiser
        } else {
            Denoiser::None
        };
        let wanted = AppliedDenoiser {
            denoiser,
            upscale: usable(output, settings.upscale),
            output,
        };
        if applied == Some(&wanted) {
            continue;
        }
        if wanted.upscale != settings.upscale && denoiser == Denoiser::MetalFx {
            warn!(
                "MetalFX refuses {} at {}x{}; using {}",
                settings.upscale.name(),
                output.x,
                output.y,
                wanted.upscale.name()
            );
        }
        let mut camera = commands.entity(entity);
        camera.insert(wanted);
        match denoiser {
            #[cfg(target_vendor = "apple")]
            Denoiser::MetalFx => {
                camera.insert(metal_fx::ray_reconstruction(wanted.upscale));
            }
            _ => {
                // MetalFX brought the jitter and the mip bias with it; the
                // raw image needs neither.
                #[cfg(target_vendor = "apple")]
                camera.remove::<metal_fx::RayReconstruction>();
                camera.remove::<(TemporalJitter, MipBias)>();
            }
        }
    }
}
// ANCHOR_END: apply_denoiser
