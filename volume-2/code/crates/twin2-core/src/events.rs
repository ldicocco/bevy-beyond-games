//! What the simulation tells the rest of the application.
//!
//! Two channels, chosen by frequency and by who needs to react:
//! - **Messages** (`PartCompleted`, `PartScrapped`) are a high-volume stream
//!   that systems consume in batches (KPIs, CSV export, visual effects).
//! - **Entity events** (`StationFailed`, `StationRepaired`) are rare and
//!   targeted at one station; observers react to them immediately.

use std::collections::VecDeque;

use bevy::prelude::*;

use crate::control::{LineRun, SimClock};

// ANCHOR: messages
/// A good part left the end of the line.
#[derive(Message, Debug, Clone)]
pub struct PartCompleted {
    pub part: Entity,
    pub serial: u64,
    /// Time from release at the first station to completion.
    pub lead_time_s: f64,
    /// How late the part was for its due date; zero for a part on time or
    /// without a due date (Volume 2, Chapter 4).
    pub late_s: f64,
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

/// A station stopped for preventive maintenance, because its controller
/// decided so (Volume 2, Chapter 4).
#[derive(EntityEvent, Debug, Clone)]
pub struct StationServiced {
    pub entity: Entity,
    /// How long the service takes.
    pub service_s: f32,
}

/// One line of the alarm list shown on dashboards.
#[derive(Reflect, Debug, Clone)]
#[type_path = "twin"]
pub struct Alarm {
    /// Simulated time of the alarm since the start of the run, in seconds.
    pub at_s: f64,
    pub station: String,
    pub text: String,
}

/// On the line entity: the most recent alarms (newest first) plus running
/// counters.
#[derive(Component, Reflect, Debug, Default, Clone)]
#[reflect(Component, Default)]
#[type_path = "twin"]
pub struct AlarmLog {
    pub recent: VecDeque<Alarm>,
    pub failures: u32,
    pub repairs: u32,
    /// Alarms raised by other plugins (a failing rule, Volume 2, Chapter 4).
    /// Older scenario files load as zero.
    #[reflect(default)]
    pub notices: u32,
}

impl AlarmLog {
    const CAPACITY: usize = 8;

    fn push(&mut self, alarm: Alarm) {
        self.recent.push_front(alarm);
        self.recent.truncate(Self::CAPACITY);
    }

    /// Adds an alarm from outside the core, such as a rule that failed.
    pub fn notice(&mut self, at_s: f64, station: &str, text: impl Into<String>) {
        self.notices += 1;
        self.push(Alarm {
            at_s,
            station: station.to_string(),
            text: text.into(),
        });
    }
}

/// The name of a station, for an alarm: `?` if it has none.
fn station_name(names: &Query<&Name>, station: Entity) -> String {
    names
        .get(station)
        .map_or_else(|_| "?".to_string(), ToString::to_string)
}

// ANCHOR: alarm_observers
/// Global observer: runs for every `StationFailed`, whichever station.
pub(crate) fn log_failure(
    failed: On<StationFailed>,
    line: Single<(&LineRun, &SimClock, &mut AlarmLog)>,
    names: Query<&Name>,
) {
    let station = station_name(&names, failed.entity);
    let (run, clock, mut log) = line.into_inner();
    log.failures += 1;
    log.push(Alarm {
        at_s: clock.now_s - run.started_at_s,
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
    line: Single<(&LineRun, &SimClock, &mut AlarmLog)>,
    names: Query<&Name>,
) {
    let station = station_name(&names, repaired.entity);
    let (run, clock, mut log) = line.into_inner();
    log.repairs += 1;
    log.push(Alarm {
        at_s: clock.now_s - run.started_at_s,
        text: "back in operation".to_string(),
        station,
    });
}

pub(crate) fn log_service(
    serviced: On<StationServiced>,
    line: Single<(&LineRun, &SimClock, &mut AlarmLog)>,
    names: Query<&Name>,
) {
    let station = station_name(&names, serviced.entity);
    let (run, clock, mut log) = line.into_inner();
    log.push(Alarm {
        at_s: clock.now_s - run.started_at_s,
        text: format!("SERVICE, ~{:.0} min", serviced.service_s / 60.0),
        station,
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_alarm_log_keeps_the_newest_alarms_first() {
        let mut log = AlarmLog::default();
        for i in 0..10 {
            log.notice(f64::from(i), "Mill", format!("notice {i}"));
        }
        assert_eq!(log.notices, 10);
        assert_eq!(log.recent.len(), AlarmLog::CAPACITY);
        let texts: Vec<&str> = log.recent.iter().map(|a| a.text.as_str()).collect();
        assert_eq!(texts.first(), Some(&"notice 9"));
        assert_eq!(texts.last(), Some(&"notice 2"));
        assert_eq!((log.failures, log.repairs), (0, 0));
    }
}
