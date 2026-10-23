//! The sky over the hall: Bevy's atmosphere, and a sun placed by
//! `sun::solar_position` for a site, a date and a time.

use bevy::light::atmosphere::ScatteringMedium;
use bevy::light::{Atmosphere, CascadeShadowConfigBuilder, SunDisk, light_consts::lux};
use bevy::prelude::*;

use crate::sun::{Site, SolarPosition, UtcTime, solar_position, sun_transform};

// ANCHOR: sky_clock
/// Where and when the hall stands. Changing it moves the sun.
#[derive(Resource, Clone, Copy, Debug)]
pub struct SkyClock {
    pub site: Site,
    pub time: UtcTime,
    /// Geographic north on the hall's floor. The line runs along x, from
    /// west to east, so north is -z: the windows in the +z wall face south.
    pub north: Dir3,
}

impl Default for SkyClock {
    fn default() -> Self {
        Self {
            site: Site::MUNICH,
            // 21 June, 10:30 in Munich (CEST, UTC+2).
            time: UtcTime::new(2026, 6, 21, 8, 30),
            north: Dir3::NEG_Z,
        }
    }
}

impl SkyClock {
    pub fn position(&self) -> SolarPosition {
        solar_position(self.site, self.time)
    }
}

/// The directional light that stands for the sun.
#[derive(Component)]
pub struct Sun;
// ANCHOR_END: sky_clock

pub struct SkyPlugin;

impl Plugin for SkyPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<SkyClock>()
            .add_systems(Startup, spawn_sky)
            .add_systems(PostUpdate, place_sun.before(TransformSystems::Propagate));
    }
}

// ANCHOR: spawn_sky
fn spawn_sky(
    mut commands: Commands,
    clock: Res<SkyClock>,
    mut media: ResMut<Assets<ScatteringMedium>>,
) {
    // The planet's atmosphere: Earth's air and aerosols. Placed at its
    // default, the planet's center lies one Earth radius below the origin,
    // so the floor is at sea level and the sky is overhead.
    commands.spawn(Atmosphere::earth(
        media.add(ScatteringMedium::earth(256, 256)),
    ));

    // The sun, with the illuminance it has above the atmosphere. The
    // atmosphere dims and reddens it along the way, as low as the sun is.
    commands.spawn((
        Sun,
        DirectionalLight {
            illuminance: lux::RAW_SUNLIGHT,
            shadow_maps_enabled: true,
            ..default()
        },
        SunDisk::EARTH,
        // Shadow cascades sized for a hall: sharp shadows near the camera,
        // nothing beyond 80 m.
        CascadeShadowConfigBuilder {
            first_cascade_far_bound: 12.0,
            maximum_distance: 80.0,
            ..default()
        }
        .build(),
        sun_transform(&clock.position(), clock.north),
    ));
}
// ANCHOR_END: spawn_sky

fn place_sun(clock: Res<SkyClock>, mut sun: Single<&mut Transform, With<Sun>>) {
    if clock.is_changed() {
        **sun = sun_transform(&clock.position(), clock.north);
    }
}
