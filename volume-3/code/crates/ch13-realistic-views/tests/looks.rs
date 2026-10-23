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
