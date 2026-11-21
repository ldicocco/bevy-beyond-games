//! What the simulation tells the rest of the application.
//!
//! Two channels, chosen by frequency and by who needs to react:
//! - **Messages** (`PartCompleted`, `PartScrapped`) are a high-volume stream
//!   that systems consume in batches (KPIs, CSV export, visual effects).
//! - **Entity events** (`StationFailed`, `StationRepaired`) are rare and
//!   targeted at one station; observers react to them immediately.

use std::collections::VecDeque;

use bevy::prelude::*;

// ANCHOR: messages
/// A good part left the end of the line.
#[derive(Message, Debug, Clone)]
pub struct PartCompleted {
    pub part: Entity,
    pub serial: u64,
    /// Time from release at the first station to completion.
    pub lead_time_s: f64,
}

/// A part failed the quality check at `station` and was removed.
#[derive(Message, Debug, Clone)]
pub struct PartScrapped {
    pub part: Entity,
    pub station: Entity,
    /// Time the part spent in the line before it was scrapped.
    pub time_in_line_s: f64,
}
// ANCHOR_END: messages

// ANCHOR: entity_events
/// A station broke down. Targets the station entity, so observers can
/// watch one specific machine or all of them.
#[derive(EntityEvent, Debug, Clone)]
pub struct StationFailed {
    pub entity: Entity,
    /// How long the repair will take (sampled when the failure happens).
    pub repair_s: f32,
}

/// A station is back in operation after a repair.
#[derive(EntityEvent, Debug, Clone)]
pub struct StationRepaired {
    pub entity: Entity,
}
// ANCHOR_END: entity_events

/// One line of the alarm list shown on dashboards.
#[derive(Reflect, Debug, Clone)]
pub struct Alarm {
    /// Simulated time of the alarm, in seconds.
    pub at_s: f64,
    pub station: String,
    pub text: String,
}

/// The most recent alarms (newest first) plus running counters.
#[derive(Resource, Reflect, Debug, Default, Clone)]
#[reflect(Resource)]
pub struct AlarmLog {
    pub recent: VecDeque<Alarm>,
    pub failures: u32,
    pub repairs: u32,
}

impl AlarmLog {
    const CAPACITY: usize = 8;

    fn push(&mut self, alarm: Alarm) {
        self.recent.push_front(alarm);
        self.recent.truncate(Self::CAPACITY);
    }
}

// ANCHOR: alarm_observers
/// Global observer: runs for every `StationFailed`, whichever station.
pub(crate) fn log_failure(
    failed: On<StationFailed>,
    time: Res<Time>,
    names: Query<&Name>,
    mut log: ResMut<AlarmLog>,
) {
    let station = names
        .get(failed.entity)
        .map_or("?".to_string(), |name| name.to_string());
    log.failures += 1;
    log.push(Alarm {
        at_s: time.elapsed_secs_f64(),
        text: if failed.repair_s < 60.0 {
            format!("DOWN, repair ~{:.0} s", failed.repair_s)
        } else {
            format!("DOWN, repair ~{:.0} min", failed.repair_s / 60.0)
        },
        station,
    });
}
// ANCHOR_END: alarm_observers

pub(crate) fn log_repair(
    repaired: On<StationRepaired>,
    time: Res<Time>,
    names: Query<&Name>,
    mut log: ResMut<AlarmLog>,
) {
    let station = names
        .get(repaired.entity)
        .map_or("?".to_string(), |name| name.to_string());
    log.repairs += 1;
    log.push(Alarm {
        at_s: time.elapsed_secs_f64(),
        text: "back in operation".to_string(),
        station,
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_alarm_log_keeps_the_newest_alarms_first() {
        let mut world = World::new();
        world.init_resource::<Time>();
        world.init_resource::<AlarmLog>();
        world.add_observer(log_failure);
        world.add_observer(log_repair);
        let mill = world.spawn(Name::new("Mill")).id();
        let unnamed = world.spawn_empty().id();

        world.trigger(StationFailed {
            entity: mill,
            repair_s: 30.0,
        });
        world.trigger(StationFailed {
            entity: unnamed,
            repair_s: 600.0,
        });
        let log = world.resource::<AlarmLog>();
        let texts: Vec<_> = log.recent.iter().map(|a| a.text.as_str()).collect();
        assert_eq!(texts, ["DOWN, repair ~10 min", "DOWN, repair ~30 s"]);
        assert_eq!(log.recent[0].station, "?");
        assert_eq!(log.recent[1].station, "Mill");

        for _ in 0..AlarmLog::CAPACITY {
            world.trigger(StationRepaired { entity: mill });
        }
        let log = world.resource::<AlarmLog>();
        assert_eq!(log.recent.len(), AlarmLog::CAPACITY);
        assert!(log.recent.iter().all(|a| a.text == "back in operation"));
        assert_eq!((log.failures, log.repairs), (2, AlarmLog::CAPACITY as u32));
    }
}
