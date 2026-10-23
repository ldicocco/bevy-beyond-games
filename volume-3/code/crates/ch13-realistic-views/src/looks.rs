//! Two looks for one world. A look is a set of components on a camera: which
//! render layer it sees, how it turns light into pixels, and which effects
//! run after the main pass. Nothing in the scene changes between them.

use bevy::anti_alias::taa::TemporalAntiAliasing;
use bevy::camera::visibility::RenderLayers;
use bevy::camera::{Exposure, Hdr};
use bevy::light::{AtmosphereEnvironmentMapLight, ShadowFilteringMethod};
use bevy::pbr::{AtmosphereSettings, ContactShadows, ScreenSpaceAmbientOcclusion};
use bevy::post_process::bloom::Bloom;
use bevy::prelude::*;
use bevy::render::view::Tonemapping;

use crate::hall::{ENGINEERING, PRESENTATION};
use crate::sky::Sun;

// ANCHOR: engineering_camera
/// The drawing: the engineering layer, unlit colors shown as they are, a
/// light background and multisampled edges.
pub fn engineering_camera() -> impl Bundle {
    (
        Camera3d::default(),
        RenderLayers::layer(ENGINEERING),
        // No tone curve: a status color on screen is the color in the code.
        Tonemapping::Linear,
        Msaa::Sample4,
    )
}
// ANCHOR_END: engineering_camera

// ANCHOR: presentation_camera
/// The view of the real hall: physical exposure, the sky's light, a neutral
/// tone curve. The effects that depend on quality come from `Quality`.
pub fn presentation_camera(quality: Quality) -> impl Bundle {
    (
        Camera3d::default(),
        RenderLayers::layer(PRESENTATION),
        // High dynamic range: values above 1.0 survive until tonemapping.
        Hdr,
        // A daylit interior: 0.7 stops brighter than Bevy's default (the
        // Blender-calibrated 9.7), 6 stops darker than a sunny day outside.
        Exposure { ev100: 9.0 },
        Tonemapping::AgX,
        // The sky: drawn behind the scene, and used as light. Indoors that
        // light must be scaled down: an environment map has no idea that a
        // roof is in the way (see `INDOOR_SKY`).
        AtmosphereSettings::default(),
        AtmosphereEnvironmentMapLight {
            intensity: INDOOR_SKY,
            ..default()
        },
        quality,
    )
}

/// The share of the sky's light an environment map may add inside the hall.
/// A crude stand-in for what the roof hides; light probes or ray tracing
/// would compute it. The intensity is read once, when the component is
/// inserted: to change it later, insert the component again.
pub const INDOOR_SKY: f32 = 0.03;
// ANCHOR_END: presentation_camera

// ANCHOR: quality
/// How much a presentation camera spends on its picture.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Quality {
    /// Shadow maps and multisampling: runs anywhere.
    Low,
    /// Adds ambient occlusion, temporal anti-aliasing and bloom.
    #[default]
    Medium,
    /// Adds contact shadows and soft sun shadows (PCSS).
    High,
}

impl Quality {
    pub const ALL: [Quality; 3] = [Quality::Low, Quality::Medium, Quality::High];

    pub fn next(self) -> Self {
        match self {
            Quality::Low => Quality::Medium,
            Quality::Medium => Quality::High,
            Quality::High => Quality::Low,
        }
    }
}

/// Inserts and removes a camera's effects when its `Quality` changes, and
/// sets the sun's soft shadows for the highest level.
pub fn apply_quality(
    mut commands: Commands,
    cameras: Query<(Entity, &Quality), Changed<Quality>>,
    mut sun: Query<&mut DirectionalLight, With<Sun>>,
) {
    for (camera, quality) in &cameras {
        let mut camera = commands.entity(camera);
        match quality {
            Quality::Low => {
                camera.insert(Msaa::Sample4).remove::<(
                    TemporalAntiAliasing,
                    ScreenSpaceAmbientOcclusion,
                    Bloom,
                )>();
            }
            Quality::Medium | Quality::High => {
                // Screen-space ambient occlusion and TAA both need the
                // camera without multisampling.
                camera.insert((
                    Msaa::Off,
                    TemporalAntiAliasing::default(),
                    ScreenSpaceAmbientOcclusion::default(),
                    Bloom::NATURAL,
                ));
            }
        }
        if *quality == Quality::High {
            camera.insert((ContactShadows::default(), ShadowFilteringMethod::Temporal));
        } else {
            camera
                .remove::<ContactShadows>()
                .insert(ShadowFilteringMethod::default());
        }
        for mut light in &mut sun {
            // PCSS widens a shadow's edge with the distance between the
            // shadow and the object that casts it. For a directional light
            // the size is not a physical one but a blur in the shadow map's
            // terms, tuned by eye (Bevy's `pcss` example uses 10).
            light.soft_shadow_size =
                (*quality == Quality::High).then_some(SUN_SOFTNESS);
            light.contact_shadows_enabled = *quality == Quality::High;
        }
    }
}
// ANCHOR_END: quality

/// The sun's PCSS size at `Quality::High`.
pub const SUN_SOFTNESS: f32 = 4.0;

/// Adds `apply_quality`.
pub struct LooksPlugin;

impl Plugin for LooksPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(PostUpdate, apply_quality);
    }
}
