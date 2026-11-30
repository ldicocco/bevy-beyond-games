//! The recording view shows what the twin recorded: its breakdowns are the
//! twin's, and a jump lands where a run of steps does.

use bevy::prelude::*;
use twin2_app::signal_files::{add_signal_files, finish_signal_files};
use twin2_core::prelude::*;
use twin2_studio::{batch_app, run_batch};
use twin2_workbench::timeline::{LAND_AFTER_S, MarkKind, RecordingTimeline};

// ANCHOR: timeline_test
#[test]
fn the_timeline_shows_what_the_twin_recorded() {
    let file = std::env::temp_dir().join(format!("twin2-{}.mcap", std::process::id()));
    let mut app = batch_app("line1", Some(7), true);
    add_signal_files(&mut app, Some(&file), None).unwrap();
    run_batch(&mut app, 4.0).unwrap();
    finish_signal_files(app.world_mut()).unwrap();
    let world = app.world_mut();
    let failures: u32 = (world.query::<&StationStats>().iter(world))
        .map(|stats| stats.failures)
        .sum();

    // Every breakdown of the run is a mark, at a station that was down.
    let mut jumped = RecordingTimeline::open(&file).unwrap();
    let breakdowns: Vec<_> = (jumped.marks.iter())
        .filter(|m| m.kind == MarkKind::Breakdown)
        .cloned()
        .collect();
    assert!(failures > 0);
    assert_eq!(breakdowns.len(), failures as usize);
    for mark in &breakdowns {
        jumped.seek(mark.at_s + LAND_AFTER_S).unwrap();
        let (status, _) = jumped.station_at(&mark.station);
        assert_eq!(
            status,
            StationStatus::Down,
            "{} at {}",
            mark.station,
            mark.at_s
        );
    }

    // A jump reads the state at the cursor from the index; steps add up
    // the samples in between. Both must land on the same state.
    let at = 0.75 * jumped.length_s();
    let mut stepped = RecordingTimeline::open(&file).unwrap();
    assert!(stepped.seek(at - 300.0).unwrap().jump);
    for second in 1..=300 {
        assert!(!stepped.seek(at - 300.0 + f64::from(second)).unwrap().jump);
    }
    assert!(jumped.seek(at).unwrap().jump);
    assert_eq!(stepped.state, jumped.state);
    std::fs::remove_file(&file).unwrap();
}
// ANCHOR_END: timeline_test
