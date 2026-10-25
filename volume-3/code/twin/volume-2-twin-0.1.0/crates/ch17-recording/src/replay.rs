//! Replaying a recording into the signal layer: the signals come from the
//! recording's own tag map, and a replay source feeds all of them. There is
//! no plant and no device in a replay app, so nothing it does can reach
//! the plant.

use std::collections::HashMap;

use bevy::prelude::*;
use twin2_recording::prelude::*;
use twin2_signals::prelude::*;

/// What [`spawn_replay`] created.
#[derive(Resource, Clone, Debug)]
pub struct Replayed {
    /// The replay source, and the signals it feeds, in tag map order.
    pub source: Entity,
    pub signals: Vec<Entity>,
}

// ANCHOR: spawn_replay
/// Spawns the recording's signals, from the tag map stored in it, and a
/// replay of `selection` that feeds them. Recording time `from_s` (the
/// selection's start, or 0) falls on application time `now_s`.
pub fn spawn_replay(
    world: &mut World,
    recording: &McapRecording,
    selection: &Selection,
    now_s: f64,
) -> Result<Replayed> {
    let map = recording.tag_map()?;
    let from_s = selection.from_s.unwrap_or(0.0);
    let reader = recording.reader(selection)?;
    let source = world
        .spawn((
            Name::new("replay"),
            ReplaySource::new(reader, from_s, now_s),
        ))
        .id();
    // The equipment the signals are mounted on, by name.
    let mut equipment = HashMap::new();
    for station in &map.stations {
        if !equipment.contains_key(station) {
            let entity = world.spawn(Name::new(station.clone())).id();
            equipment.insert(station.clone(), entity);
        }
    }
    let mut commands = world.commands();
    let signals = spawn_signals(
        &mut commands,
        &map,
        |name| equipment.get(name).copied(),
        source,
    )?;
    world.flush();
    let replayed = Replayed { source, signals };
    world.insert_resource(replayed.clone());
    Ok(replayed)
}
// ANCHOR_END: spawn_replay

// ANCHOR: seek
/// Jumps to recording time `to_s`: a new replay source that starts with the
/// state of every signal at that moment, and signals that forget what they
/// showed before (their readings would otherwise look newer than the
/// replayed ones, and the layer would keep them).
pub fn seek(world: &mut World, recording: &McapRecording, to_s: f64) -> Result<()> {
    let old = world.resource::<Replayed>().clone();
    let now = world.resource::<SignalClock>().now_s;
    let reader = recording.reader(&Selection::from(to_s))?;
    let source = world
        .spawn((Name::new("replay"), ReplaySource::new(reader, to_s, now)))
        .id();
    for &signal in &old.signals {
        let kind = world.get::<Signal>(signal).map(|s| s.value);
        let mut entity = world.entity_mut(signal);
        entity.insert((FedBy(source), History::default(), LimitState::default()));
        if let Some(kind) = kind {
            entity.insert(Reading::none(kind));
        }
        if entity.contains::<ActuatorCommand>() {
            entity.insert(ActuatorCommand::default());
        }
    }
    world.despawn(old.source);
    world.insert_resource(Replayed {
        source,
        signals: old.signals,
    });
    Ok(())
}
// ANCHOR_END: seek

/// Recording time now: application time minus the replay's offset.
pub fn recording_time(world: &World) -> Option<f64> {
    let replayed = world.get_resource::<Replayed>()?;
    let source = world.get::<ReplaySource>(replayed.source)?;
    Some(world.resource::<SignalClock>().now_s - source.offset_s)
}
