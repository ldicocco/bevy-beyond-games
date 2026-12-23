//! Two looks for one twin (Chapter 13): the engineering drawing, with the
//! stations in their status colors, and the presentation, with the models'
//! own materials under the sky and a sun placed for the site and the time.
//!
//! A look is a set of components on the scene camera and the render layers
//! it sees; nothing in the model changes. Volume 2's scene (floor, belts,
//! parts) is on layer 0, which both looks show. Volume 2's light lights the
//! drawing, the sun the presentation. Two of Chapter 13's Bevy 0.20 bugs
//! shape this module: the twin's camera renders into a viewport (the
//! workbench's tab), where TAA draws wrong, so the higher qualities use
//! SMAA; and the camera is inactive while no tab shows it, so the
//! atmosphere's light is on the camera only while it is active.

use std::str::FromStr;

use bevy::anti_alias::smaa::Smaa;
use bevy::camera::visibility::RenderLayers;
use bevy::camera::{Exposure, Hdr};
use bevy::ecs::system::SystemParam;
use bevy::light::atmosphere::ScatteringMedium;
use bevy::light::{
    Atmosphere, AtmosphereEnvironmentMapLight, CascadeShadowConfigBuilder,
    ShadowFilteringMethod, SunDisk, light_consts::lux,
};
use bevy::pbr::{AtmosphereSettings, ContactShadows, ScreenSpaceAmbientOcclusion};
use bevy::post_process::bloom::Bloom;
use bevy::prelude::*;
use bevy::render::view::Tonemapping;

use crate::camera::TwinSceneCamera;
use crate::config::{TwinView, TwinViewConfig};
use crate::models::{ENGINEERING, PRESENTATION};
use crate::sun::{Site, UtcTime, solar_position, sun_transform};

// ANCHOR: look
/// Which look the scene camera shows.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Look {
    #[default]
    Engineering,
    Presentation,
}

impl Look {
    pub fn next(self) -> Self {
        match self {
            Look::Engineering => Look::Presentation,
            Look::Presentation => Look::Engineering,
        }
    }
}

/// How much the presentation spends on its picture (Chapter 13).
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Quality {
    /// Shadow maps and multisampling: runs anywhere.
    Low,
    /// Adds ambient occlusion, SMAA and bloom.
    #[default]
    Medium,
    /// Adds contact shadows and soft sun shadows (PCSS).
    High,
}

/// `low`, `medium` or `high`, as the view configuration names them.
impl FromStr for Quality {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, String> {
        match text {
            "low" => Ok(Quality::Low),
            "medium" => Ok(Quality::Medium),
            "high" => Ok(Quality::High),
            _ => Err(format!("quality {text}")),
        }
    }
}
// ANCHOR_END: look

/// Where and when the twin stands, from the view configuration's
/// `[lighting]`. Changing it moves the sun.
#[derive(Resource, Clone, Copy, Debug)]
pub struct SkyClock {
    pub site: Site,
    pub time: UtcTime,
    /// Geographic north on the floor.
    pub north: Dir3,
}

impl Default for SkyClock {
    fn default() -> Self {
        Self {
            site: Site::MUNICH,
            time: UtcTime::new(2026, 6, 21, 8, 30),
            north: Dir3::NEG_Z,
        }
    }
}

/// The directional light that stands for the sun.
#[derive(Component, Debug)]
pub struct Sun;

pub struct LooksPlugin;

impl Plugin for LooksPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Look>()
            .init_resource::<Quality>()
            .init_resource::<SkyClock>()
            .add_systems(Startup, spawn_sky)
            .add_systems(
                Update,
                (read_lighting, layer_volume2_lights, place_sun, apply_look).chain(),
            )
            .add_systems(Last, guard_environment_light);
    }
}

fn spawn_sky(
    mut commands: Commands,
    mut media: ResMut<Assets<ScatteringMedium>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    commands.spawn(Atmosphere::earth(
        media.add(ScatteringMedium::earth(256, 256)),
    ));
    // A concrete floor for the presentation, 2 mm above Volume 2's floor,
    // which both looks show.
    commands.spawn((
        Name::new("Concrete floor"),
        Mesh3d(meshes.add(Plane3d::default().mesh().size(400.0, 400.0))),
        MeshMaterial3d(materials.add(StandardMaterial {
            base_color: Color::srgb(0.56, 0.56, 0.54),
            perceptual_roughness: 0.9,
            ..default()
        })),
        Transform::from_xyz(0.0, 0.002, 0.0),
        RenderLayers::layer(PRESENTATION),
        Pickable::IGNORE,
    ));
    commands.spawn((
        Name::new("Sun"),
        Sun,
        DirectionalLight {
            illuminance: lux::RAW_SUNLIGHT,
            shadow_maps_enabled: true,
            ..default()
        },
        SunDisk::EARTH,
        CascadeShadowConfigBuilder {
            first_cascade_far_bound: 15.0,
            maximum_distance: 90.0,
            ..default()
        }
        .build(),
        RenderLayers::from_layers(&[0, PRESENTATION]),
        // Until the presentation look turns it on.
        Visibility::Hidden,
    ));
}

/// The view configuration's `[lighting]`, once it is loaded or changed.
fn read_lighting(
    view: Option<Res<TwinView>>,
    mut events: MessageReader<AssetEvent<TwinViewConfig>>,
    configs: Res<Assets<TwinViewConfig>>,
    mut clock: ResMut<SkyClock>,
    mut quality: ResMut<Quality>,
) {
    let Some(view) = view else {
        return;
    };
    let changed = events.read().any(|event| match event {
        AssetEvent::LoadedWithDependencies { id } | AssetEvent::Modified { id } => {
            *id == view.0.id()
        }
        _ => false,
    });
    let Some(config) = configs.get(&view.0).filter(|_| changed) else {
        return;
    };
    let lighting = &config.config.lighting;
    let time = lighting.time.parse().unwrap_or_else(|error| {
        warn!("view configuration: {error}");
        clock.time
    });
    let north = Quat::from_rotation_y(-lighting.north_deg.to_radians()) * Vec3::NEG_Z;
    *clock = SkyClock {
        site: Site {
            latitude_deg: lighting.latitude_deg,
            longitude_deg: lighting.longitude_deg,
        },
        time,
        north: Dir3::new(north).unwrap_or(Dir3::NEG_Z),
    };
    match lighting.quality.parse() {
        Ok(q) => *quality = q,
        Err(error) => warn!("view configuration: {error}"),
    }
}

/// One of Volume 2's lights, not on a render layer yet.
type UnlayeredLight = (With<DirectionalLight>, Without<Sun>, Without<RenderLayers>);

/// Volume 2's light lights the drawing: the scene's layer and the
/// engineering layer.
fn layer_volume2_lights(lights: Query<Entity, UnlayeredLight>, mut commands: Commands) {
    for light in &lights {
        commands
            .entity(light)
            .insert(RenderLayers::from_layers(&[0, ENGINEERING]));
    }
}

fn place_sun(clock: Res<SkyClock>, mut sun: Single<&mut Transform, With<Sun>>) {
    if clock.is_changed() {
        **sun = sun_transform(&solar_position(clock.site, clock.time), clock.north);
    }
}

/// The lights a look switches: the sun, Volume 2's lights, and the ambient
/// light, with the brightness it had before the presentation dimmed it.
#[derive(SystemParam)]
struct LookLights<'w, 's> {
    sun: Single<
        'w,
        's,
        (&'static mut Visibility, &'static mut DirectionalLight),
        With<Sun>,
    >,
    volume2_lights:
        Query<'w, 's, &'static mut Visibility, (With<DirectionalLight>, Without<Sun>)>,
    ambient: ResMut<'w, GlobalAmbientLight>,
    saved_ambient: Local<'s, Option<f32>>,
}

// ANCHOR: apply_look
/// Puts the look on the camera and switches the lights, whenever the look
/// or the quality changes.
fn apply_look(
    look: Res<Look>,
    quality: Res<Quality>,
    camera: Single<(Entity, Ref<TwinSceneCamera>), With<Camera3d>>,
    lights: LookLights,
    mut commands: Commands,
) {
    let LookLights {
        mut sun,
        mut volume2_lights,
        mut ambient,
        mut saved_ambient,
    } = lights;
    let (camera, added) = *camera;
    if !(look.is_changed() || quality.is_changed() || added.is_added()) {
        return;
    }
    let presentation = *look == Look::Presentation;
    let saved = *saved_ambient.get_or_insert(ambient.brightness);
    let mut entity = commands.entity(camera);
    let (sun_visibility, sun_light) = &mut *sun;
    if presentation {
        entity.insert((
            RenderLayers::from_layers(&[0, PRESENTATION]),
            Hdr,
            // The line stands in daylight, with no roof over it.
            Exposure::SUNLIGHT,
            Tonemapping::AgX,
            AtmosphereSettings::default(),
        ));
        **sun_visibility = Visibility::Inherited;
        ambient.brightness = 0.0;
        for mut visibility in &mut volume2_lights {
            *visibility = Visibility::Hidden;
        }
    } else {
        entity
            .insert((
                RenderLayers::from_layers(&[0, ENGINEERING]),
                Tonemapping::default(),
                Exposure::default(),
            ))
            .remove::<(Hdr, AtmosphereSettings, AtmosphereEnvironmentMapLight)>();
        **sun_visibility = Visibility::Hidden;
        ambient.brightness = saved;
        for mut visibility in &mut volume2_lights {
            *visibility = Visibility::Inherited;
        }
    }
    // The quality's effects, in the presentation only.
    let quality = if presentation { *quality } else { Quality::Low };
    match quality {
        Quality::Low => {
            entity
                .insert(Msaa::Sample4)
                .remove::<(Smaa, ScreenSpaceAmbientOcclusion, Bloom)>();
        }
        Quality::Medium | Quality::High => {
            // Ambient occlusion needs the camera without multisampling;
            // SMAA smooths the edges instead.
            entity.insert((
                Msaa::Off,
                Smaa::default(),
                ScreenSpaceAmbientOcclusion::default(),
                Bloom::NATURAL,
            ));
        }
    }
    let high = quality == Quality::High;
    if high {
        entity.insert((ContactShadows::default(), ShadowFilteringMethod::Gaussian));
    } else {
        entity
            .remove::<ContactShadows>()
            .insert(ShadowFilteringMethod::default());
    }
    sun_light.soft_shadow_size = high.then_some(4.0);
    sun_light.contact_shadows_enabled = high;
}
// ANCHOR_END: apply_look

// ANCHOR: guard
/// The atmosphere's light on the camera only while the camera is active and
/// shows the presentation: in Bevy 0.20, an inactive camera with it panics.
fn guard_environment_light(
    look: Res<Look>,
    camera: Single<
        (Entity, &Camera, Has<AtmosphereEnvironmentMapLight>),
        With<TwinSceneCamera>,
    >,
    mut commands: Commands,
) {
    let (entity, camera, has) = *camera;
    let wanted = *look == Look::Presentation && camera.is_active;
    if wanted && !has {
        commands
            .entity(entity)
            .insert(AtmosphereEnvironmentMapLight::default());
    } else if !wanted && has {
        commands
            .entity(entity)
            .remove::<AtmosphereEnvironmentMapLight>();
    }
}
// ANCHOR_END: guard
