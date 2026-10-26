//! Chapter 13's hall, made ready for Solari's real-time lighting on this
//! Bevy: the presentation's meshes in the scene for rays, the luminaires lit
//! by their rect lights, and a camera that knows the roof is there.

use bevy::camera::Exposure;
use bevy::camera::visibility::RenderLayers;
use bevy::light::AtmosphereEnvironmentMapLight;
use bevy::prelude::*;
use bevy::solari::prelude::RaytracingMesh3d;

use crate::hall::{Luminaire, PRESENTATION};
use crate::photo::make_ready_for_rays;
use crate::realtime::RealtimeCamera;
use crate::sky::Sun;

/// Chapter 13's photo position: at eye height beside the Saw, looking down
/// the line.
pub fn hall_eye() -> Transform {
    Transform::from_xyz(-19.0, 1.7, 4.5).looking_at(Vec3::new(0.0, 1.6, -1.0), Vec3::Y)
}

/// How the luminaires light the hall for Solari.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LuminaireLight {
    /// By their rect lights, which Solari reads on Bevy's main branch. The
    /// glowing panels stay on screen but out of the scene for rays, or every
    /// luminaire would shine twice.
    #[default]
    RectLights,
    /// By their glowing panels, as in Chapter 13's photo mode, with the rect
    /// lights switched off.
    Panels,
}

/// Prepares the hall for a `RealtimeCamera`. Add it with `HallPlugin`,
/// `SkyPlugin` and `RealtimePlugin`.
pub struct HallRaysPlugin;

impl Plugin for HallRaysPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<LuminaireLight>()
            .add_systems(
                PostStartup,
                (rays_for_hall, luminaires_for_rays, sun_for_rays),
            )
            .add_systems(PostUpdate, camera_for_rays);
    }
}

// ANCHOR: rays_for_hall
/// Every mesh of the presentation layer joins the scene for rays, except the
/// luminaires' panels when the rect lights do the lighting. Chapter 13's
/// `rays_for_presentation`, with that one exception.
#[allow(clippy::type_complexity)]
fn rays_for_hall(
    mut commands: Commands,
    entities: Query<
        (Entity, &Mesh3d, Option<&RenderLayers>, Has<Luminaire>),
        With<MeshMaterial3d<StandardMaterial>>,
    >,
    mut meshes: ResMut<Assets<Mesh>>,
    light: Res<LuminaireLight>,
) {
    let presentation = RenderLayers::layer(PRESENTATION);
    for (entity, mesh, layers, is_luminaire) in &entities {
        let layers = layers.unwrap_or(&RenderLayers::default()).clone();
        if !layers.intersects(&presentation) {
            continue;
        }
        if is_luminaire && *light == LuminaireLight::RectLights {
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
// ANCHOR_END: rays_for_hall

/// With the panels as the light, the rect lights go out.
fn luminaires_for_rays(light: Res<LuminaireLight>, mut rects: Query<&mut RectLight>) {
    if *light == LuminaireLight::Panels {
        for mut rect in &mut rects {
            rect.intensity = 0.0;
        }
    }
}

/// Solari computes the sun's shadows with rays; its shadow maps would only
/// cost time.
fn sun_for_rays(mut sun: Query<&mut DirectionalLight, With<Sun>>) {
    for mut light in &mut sun {
        light.shadow_maps_enabled = false;
    }
}

// ANCHOR: camera_for_rays
/// As in Chapter 13's photo mode: the sky's light at full strength, since
/// rays know where the roof is, and one stop less exposure, for the light
/// that bounces off floor, walls and roof.
fn camera_for_rays(
    mut commands: Commands,
    cameras: Query<
        Entity,
        (Added<RealtimeCamera>, With<AtmosphereEnvironmentMapLight>),
    >,
) {
    for camera in &cameras {
        commands.entity(camera).insert((
            Exposure { ev100: 10.0 },
            // Inserted again, so that its intensity is read again.
            AtmosphereEnvironmentMapLight::default(),
        ));
    }
}
// ANCHOR_END: camera_for_rays
