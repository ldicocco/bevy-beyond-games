//! The sun's light follows the sky clock, in an app without a renderer.

use bevy::light::atmosphere::ScatteringMedium;
use bevy::prelude::*;
use ch13_realistic_views::sky::{SkyClock, SkyPlugin, Sun};
use ch13_realistic_views::sun::sun_transform;

fn sky() -> App {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, AssetPlugin::default()))
        .init_asset::<ScatteringMedium>()
        .add_plugins(SkyPlugin);
    app.update();
    app
}

fn sun(app: &mut App) -> Transform {
    let world = app.world_mut();
    *world
        .query_filtered::<&Transform, With<Sun>>()
        .single(world)
        .unwrap()
}

#[test]
fn the_sun_is_placed_by_the_clock_and_moves_with_it() {
    let mut app = sky();
    let clock = *app.world().resource::<SkyClock>();
    assert_eq!(sun(&mut app), sun_transform(&clock.position(), clock.north));
    // The default morning sun stands in the south-east, over the hall.
    let position = clock.position();
    assert!((90.0..180.0).contains(&position.azimuth_deg));
    assert!(position.elevation_deg > 30.0);

    // 18:00 CEST: the sun has moved to the west.
    app.world_mut().resource_mut::<SkyClock>().time.hour = 16;
    app.update();
    let clock = *app.world().resource::<SkyClock>();
    assert!(clock.position().azimuth_deg > 180.0);
    assert_eq!(sun(&mut app), sun_transform(&clock.position(), clock.north));
}
