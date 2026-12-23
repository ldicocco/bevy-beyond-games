//! The outfeed on Avian, without a window: a box every four seconds, the
//! pusher that shoves it off the table, and the light barrier that sees
//! it pass.

use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use ch06_developer_tooling::physics::{Outfeed, OutfeedPlugin, physics_plugins};

/// Every update runs one fixed step of 1/64 s.
fn outfeed_app() -> App {
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        TransformPlugin,
        physics_plugins(),
        OutfeedPlugin,
    ))
    .insert_resource(TimeUpdateStrategy::FixedTimesteps(1));
    app.finish();
    app.cleanup();
    app
}

#[test]
fn every_box_is_pushed_through_the_barrier_once() {
    let mut app = outfeed_app();
    // Ten simulated seconds: boxes land at 0, 4 and 8 s.
    for _ in 0..640 {
        app.update();
    }
    let outfeed = app.world().resource::<Outfeed>();
    assert_eq!(outfeed.boxes_fed, 3);
    // Each box breaks the beam once, within two seconds of landing, and
    // the pusher, which passes through the beam too, is not counted.
    assert_eq!(outfeed.detections.len(), 3, "{:?}", outfeed.detections);
    for (landed, seen) in [0.0, 4.0, 8.0].into_iter().zip(&outfeed.detections) {
        assert!(
            (landed..landed + 2.0).contains(seen),
            "a box landed at {landed} s, seen at {seen} s"
        );
    }
}
