//! The monitor sees what the cell does, whoever runs it.

use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use ch19_commissioning::monitor::{CellLog, CellMonitorPlugin, run_time_s};
use ch19_commissioning::twin::{TwinOptions, commissioning_twin};

/// The twin's own cell, on the fast line, for two simulated minutes.
#[test]
fn the_monitor_counts_the_twins_own_cycles() {
    let options = TwinOptions {
        plant: "line1-fast".to_string(),
        watchdog_s: None,
        ..default()
    };
    let mut app = commissioning_twin(&options).unwrap();
    app.add_plugins(CellMonitorPlugin)
        .insert_resource(TimeUpdateStrategy::FixedTimesteps(64));
    app.finish();
    app.cleanup();
    while run_time_s(app.world_mut()) < 120.0 {
        app.update();
    }
    let log = app.world().resource::<CellLog>().clone();
    println!("{:?}", log.grips_s);
    assert!(log.grips_s.len() > 10, "{log:?}");
    assert!(log.stalls.is_empty(), "{log:?}");
}
