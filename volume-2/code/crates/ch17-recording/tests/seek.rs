//! Jumping in a replay: after a seek, every signal shows the state the
//! recording had at the target time, and the replay goes on from there.

use std::time::Duration;

use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use ch06_signals::cell::STEP_S;
use ch17_recording::replay::{Replayed, recording_time, seek, spawn_replay};
use twin2_recording::prelude::*;
use twin2_signals::prelude::*;

const FIXTURE: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/fixtures/weld-280-360.mcap"
);

fn reading(app: &mut App, tag: &str) -> Reading {
    let mut signals = app.world_mut().query::<(&Signal, &Reading)>();
    let (_, reading) = (signals.iter(app.world()))
        .find(|(s, _)| s.tag == tag)
        .unwrap();
    *reading
}

#[test]
fn a_seek_backwards_shows_the_state_at_the_target() {
    let recording = McapRecording::open(FIXTURE).unwrap();
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, SignalsPlugin::default(), ReplaySourcePlugin))
        .insert_resource(Time::<Fixed>::from_seconds(STEP_S))
        .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f64(
            STEP_S,
        )));
    spawn_replay(app.world_mut(), &recording, &Selection::from(330.0), 0.0).unwrap();
    for _ in 0..20 {
        app.update();
    }
    // At 331 s the belt has stopped for the over-temperature.
    let belt = reading(&mut app, "cell.belt_drive")
        .value
        .as_number()
        .unwrap();
    assert!(belt.abs() < 0.01, "{belt}");

    // Back to 290 s: the belt runs again, and the replay goes on from there.
    let old_source = app.world().resource::<Replayed>().source;
    seek(app.world_mut(), &recording, 290.0).unwrap();
    assert!(app.world().get_entity(old_source).is_err());
    app.update();
    let now = recording_time(app.world()).unwrap();
    assert!((now - 290.05).abs() < 1e-6, "{now}");
    let belt = reading(&mut app, "cell.belt_drive");
    assert!(belt.value.as_number().unwrap() > 0.45, "{belt:?}");
    assert!(belt.quality.is_good());
    let expected = recording.state_at(290.0, &Selection::all()).unwrap();
    let oven = expected.iter().find(|s| s.tag == "cell.oven_temp").unwrap();
    assert_eq!(reading(&mut app, "cell.oven_temp").value, oven.value);
}
