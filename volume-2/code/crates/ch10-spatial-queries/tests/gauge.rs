//! The gauge tells every part apart, from readings only.

use bevy::time::TimeUpdateStrategy;
use ch10_spatial_queries::gauge::{Gauge, GaugePlugin, Verdict};
use ch10_spatial_queries::headless_app;
use twin2_signals::prelude::*;

// ANCHOR: gauge_test
#[test]
fn the_gauge_names_every_part_in_two_minutes() {
    let mut app = headless_app();
    app.add_plugins((
        SignalsPlugin::default(),
        SimulationSourcePlugin,
        GaugePlugin,
    ))
    .insert_resource(TimeUpdateStrategy::FixedTimesteps(1));
    app.finish();
    app.cleanup();
    let mut verdicts = std::collections::HashMap::new();
    for _ in 0..(120 * 64) {
        app.update();
        let gauge = app.world().resource::<Gauge>();
        if let Some(last) = gauge.measured.front() {
            verdicts.insert(last.serial, (last.verdict, last.truth));
        }
    }
    let gauge = app.world().resource::<Gauge>();
    assert!(gauge.count >= 40, "only {} parts measured", gauge.count);
    assert_eq!(gauge.right, gauge.count, "{verdicts:?}");
    // Every kind came along, the housing on its side too.
    for kind in [
        Verdict::Cover,
        Verdict::Housing,
        Verdict::HousingOnItsSide,
        Verdict::PumpBody,
    ] {
        assert!(verdicts.values().any(|(v, _)| *v == kind), "no {kind:?}");
    }
}
// ANCHOR_END: gauge_test
