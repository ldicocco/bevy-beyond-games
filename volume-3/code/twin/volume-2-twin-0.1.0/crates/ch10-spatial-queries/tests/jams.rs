//! The oversized part jams in the funnel, and both detections notice it;
//! the housings queued behind it are not reported.

use bevy::time::TimeUpdateStrategy;
use ch10_spatial_queries::jams::{Alarms, JamCellPlugin, Stuck};
use ch10_spatial_queries::{PartKind, headless_app};
use twin2_signals::prelude::*;

// ANCHOR: jams_test
#[test]
fn the_oversized_part_jams_and_both_detections_notice() {
    let mut app = headless_app();
    app.add_plugins((
        SignalsPlugin::default(),
        SimulationSourcePlugin,
        JamCellPlugin,
    ))
    .insert_resource(TimeUpdateStrategy::FixedTimesteps(1));
    app.finish();
    app.cleanup();
    for _ in 0..(60 * 64) {
        app.update();
    }
    let alarms: Vec<String> = app
        .world()
        .resource::<Alarms>()
        .0
        .iter()
        .map(|(_, text)| text.clone())
        .collect();
    assert!(
        alarms.iter().any(|a| a.contains("funnel eye blocked")),
        "{alarms:?}"
    );
    assert!(
        alarms
            .iter()
            .any(|a| a.contains("Oversized") && a.contains("funnel plate")),
        "{alarms:?}"
    );
    // Only oversized parts are stuck; the housings behind them queue.
    let world = app.world_mut();
    let mut stuck = world.query::<(&PartKind, &Stuck)>();
    let kinds: Vec<_> = stuck.iter(world).map(|(kind, _)| *kind).collect();
    assert!(!kinds.is_empty());
    assert!(kinds.iter().all(|k| *k == PartKind::Oversized), "{kinds:?}");
}
// ANCHOR_END: jams_test
