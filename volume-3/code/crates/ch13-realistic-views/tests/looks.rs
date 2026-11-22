//! Quality levels insert and remove the right components.

use bevy::anti_alias::taa::TemporalAntiAliasing;
use bevy::light::ShadowFilteringMethod;
use bevy::pbr::{ContactShadows, ScreenSpaceAmbientOcclusion};
use bevy::post_process::bloom::Bloom;
use bevy::prelude::*;
use ch13_realistic_views::looks::{Quality, apply_quality};
use ch13_realistic_views::sky::Sun;

#[test]
fn quality_levels_add_and_remove_effects() {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins)
        .add_systems(Update, apply_quality);
    let sun = app
        .world_mut()
        .spawn((Sun, DirectionalLight::default()))
        .id();
    let camera = app.world_mut().spawn(Quality::High).id();
    app.update();

    let has = |app: &App| {
        let e = app.world().entity(camera);
        (
            e.contains::<TemporalAntiAliasing>(),
            e.contains::<ScreenSpaceAmbientOcclusion>(),
            e.contains::<Bloom>(),
            e.contains::<ContactShadows>(),
        )
    };
    assert_eq!(has(&app), (true, true, true, true));
    assert_eq!(app.world().get::<Msaa>(camera), Some(&Msaa::Off));
    assert_eq!(
        app.world().get::<ShadowFilteringMethod>(camera),
        Some(&ShadowFilteringMethod::Temporal)
    );
    assert!(
        app.world()
            .get::<DirectionalLight>(sun)
            .unwrap()
            .soft_shadow_size
            .is_some()
    );

    *app.world_mut().get_mut::<Quality>(camera).unwrap() = Quality::Low;
    app.update();
    assert_eq!(has(&app), (false, false, false, false));
    assert_eq!(app.world().get::<Msaa>(camera), Some(&Msaa::Sample4));
    assert!(
        app.world()
            .get::<DirectionalLight>(sun)
            .unwrap()
            .soft_shadow_size
            .is_none()
    );
}

#[test]
fn medium_adds_the_screen_space_effects_but_not_the_sun_extras() {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins)
        .add_systems(Update, apply_quality);
    let sun = app
        .world_mut()
        .spawn((Sun, DirectionalLight::default()))
        .id();
    let camera = app.world_mut().spawn(Quality::Medium).id();
    app.update();

    let world = app.world();
    let e = world.entity(camera);
    assert!(e.contains::<TemporalAntiAliasing>());
    assert!(e.contains::<ScreenSpaceAmbientOcclusion>());
    assert!(e.contains::<Bloom>());
    assert!(!e.contains::<ContactShadows>());
    assert_eq!(world.get::<Msaa>(camera), Some(&Msaa::Off));
    assert_eq!(
        world.get::<ShadowFilteringMethod>(camera),
        Some(&ShadowFilteringMethod::default())
    );
    let light = world.get::<DirectionalLight>(sun).unwrap();
    assert_eq!(light.soft_shadow_size, None);
    assert!(!light.contact_shadows_enabled);
}

#[test]
fn quality_cycles_through_every_level() {
    let mut quality = Quality::Low;
    let mut seen = Vec::new();
    for _ in Quality::ALL {
        seen.push(quality);
        quality = quality.next();
    }
    assert_eq!(seen, Quality::ALL);
    assert_eq!(quality, Quality::Low);
}
