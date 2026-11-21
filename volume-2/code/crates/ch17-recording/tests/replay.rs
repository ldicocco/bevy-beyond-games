//! Spawning a replay: the signals come from the tag map stored in the
//! recording, mounted on their equipment and fed by one replay source.

use std::collections::HashSet;

use bevy::prelude::*;
use ch17_recording::replay::{Replayed, spawn_replay};
use twin2_recording::prelude::*;
use twin2_signals::prelude::*;

const FIXTURE: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/fixtures/weld-280-360.mcap"
);

#[test]
fn a_replay_spawns_the_recorded_signals() {
    let recording = McapRecording::open(FIXTURE).unwrap();
    let mut world = World::new();
    let selection = Selection::from(300.0);
    let replayed = spawn_replay(&mut world, &recording, &selection, 2.0).unwrap();
    assert_eq!(world.resource::<Replayed>().signals, replayed.signals);

    let map = recording.tag_map().unwrap();
    assert_eq!(replayed.signals.len(), map.signals.len());
    let mut equipment = HashSet::new();
    let rows = map.signals.iter().zip(&map.stations);
    for (&entity, (signal, station)) in replayed.signals.iter().zip(rows) {
        assert_eq!(world.get::<Signal>(entity).unwrap().tag, signal.tag);
        assert_eq!(world.get::<FedBy>(entity).unwrap().0, replayed.source);
        let mount = world.get::<MountedOn>(entity).unwrap().0;
        assert_eq!(world.get::<Name>(mount).unwrap().as_str(), station);
        equipment.insert(mount);
    }
    // One entity per station, which all of its signals share.
    let stations: HashSet<&String> = map.stations.iter().collect();
    assert_eq!(equipment.len(), stations.len());

    // Recording time 300 s falls on application time 2 s.
    let source = world.get::<ReplaySource>(replayed.source).unwrap();
    assert_eq!(source.offset_s, 2.0 - 300.0);
}
