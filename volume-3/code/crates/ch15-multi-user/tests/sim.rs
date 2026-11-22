//! The line's simulation on its own, in line time: the same seed runs the
//! same line, and the model stays consistent while it runs.

use std::time::Duration;

use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use ch15_multi_user::model::*;
use ch15_multi_user::sim::LineSimPlugin;

fn line(seed: u64) -> App {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, LineSimPlugin { seed }))
        .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
            250,
        )))
        // One step per update, a quarter of a second of line time: coarser
        // than the chapter's 64 Hz, and as deterministic.
        .insert_resource(Time::<Fixed>::from_seconds(0.25));
    spawn_line(&mut app.world_mut().commands());
    app.world_mut().flush();
    app
}

/// What can be compared between two runs: the clock, the parts finished,
/// and every station's state and count, in line order.
fn summary(app: &mut App) -> (f64, u32, Vec<(String, u32)>) {
    let world = app.world_mut();
    let (clock, kpis) = world
        .query::<(&SimClock, &LineKpis)>()
        .single(world)
        .unwrap();
    let (seconds, produced) = (clock.seconds, kpis.produced);
    let mut stations: Vec<_> = world
        .query::<(&Station, &StationStatus, &StationStats)>()
        .iter(world)
        .map(|(s, status, stats)| (s.index, format!("{status:?}"), stats.completed))
        .collect();
    stations.sort_by_key(|(index, ..)| *index);
    let stations = stations.into_iter().map(|(_, s, c)| (s, c)).collect();
    (seconds, produced, stations)
}

/// Every station holds a part exactly when it is not starved, no conveyor
/// carries more than its capacity, and a faulted station has an alarm.
fn assert_consistent(app: &mut App) {
    let world = app.world_mut();
    let alarmed: Vec<Entity> = world
        .query::<&Alarm>()
        .iter(world)
        .map(|alarm| alarm.station)
        .collect();
    for (entity, status, slot) in world
        .query::<(Entity, &StationStatus, &WorkSlot)>()
        .iter(world)
    {
        let starved = *status == StationStatus::Starved;
        assert_eq!(slot.part.is_none(), starved, "{status:?}");
        if *status == StationStatus::Faulted {
            assert!(alarmed.contains(&entity));
        }
    }
    for (conveyor, load) in world.query::<(&Conveyor, &Load)>().iter(world) {
        assert!(load.parts.len() <= usize::from(conveyor.capacity));
    }
}

#[test]
fn the_same_seed_runs_the_same_line() {
    let (mut a, mut b) = (line(12), line(12));
    for update in 1..=480 {
        a.update();
        b.update();
        if update % 50 == 0 {
            assert_consistent(&mut a);
        }
    }
    let summary_a = summary(&mut a);
    assert_eq!(summary_a, summary(&mut b));
    // Parts went all the way down the line in two minutes of line time.
    assert!(summary_a.0 > 110.0, "{summary_a:?}");
    assert!(summary_a.1 > 0, "{summary_a:?}");
}

#[test]
fn a_paused_line_stands_still() {
    let mut app = line(12);
    let world = app.world_mut();
    *world.query::<&mut RunState>().single_mut(world).unwrap() = RunState::Paused;
    for _ in 0..40 {
        app.update();
    }
    let (seconds, produced, _) = summary(&mut app);
    assert_eq!((seconds, produced), (0.0, 0));
    let world = app.world_mut();
    assert_eq!(world.query::<&Part>().iter(world).count(), 0);
}
