//! The stations' alarms, as operators handle them.
//!
//! Volume 2's twin logs what happens (`AlarmLog` on the line entity, the
//! newest eight entries) but keeps no state that someone could
//! acknowledge. A front end with several operators needs that state, and
//! the same on every screen, so this module keeps it on the station entity,
//! where replication carries it with the station: an alarm is raised when
//! the station breaks down and stays until it is both repaired and
//! acknowledged, the usual rule in plant alarm systems.

use bevy::prelude::*;
use serde::{Deserialize, Serialize};
use twin2_core::prelude::*;

// ANCHOR: alarm
/// On a station entity: its alarm, while there is one.
#[derive(Component, Serialize, Deserialize, Reflect, Clone, Debug, PartialEq)]
#[reflect(Component)]
#[type_path = "twin3"]
pub struct StationAlarm {
    /// When it was raised, in the run's time, like the alarm log's.
    pub raised_s: f64,
    pub text: String,
    /// Who acknowledged it, once someone has.
    pub acknowledged_by: Option<String>,
    /// The condition is gone (the station was repaired).
    pub cleared: bool,
}

impl StationAlarm {
    /// Records the acknowledgement; true when the alarm can go, because its
    /// condition is already gone.
    pub fn acknowledge(&mut self, by: &str) -> bool {
        self.acknowledged_by = Some(by.to_string());
        self.cleared
    }

    pub fn is_acknowledged(&self) -> bool {
        self.acknowledged_by.is_some()
    }
}
// ANCHOR_END: alarm

/// Raises and clears alarms from the model's own events. Where the
/// simulation runs only: a client of `twin2-net` receives the alarms with
/// the stations.
pub struct AlarmPlugin;

impl Plugin for AlarmPlugin {
    fn build(&self, app: &mut App) {
        app.register_type::<StationAlarm>()
            .add_observer(raise_alarm)
            .add_observer(clear_alarm);
    }
}

// ANCHOR: raise
fn raise_alarm(
    failed: On<StationFailed>,
    line: Single<(&SimClock, &LineRun)>,
    mut commands: Commands,
) {
    let (clock, run) = *line;
    commands.entity(failed.entity).insert(StationAlarm {
        raised_s: clock.now_s - run.started_at_s,
        text: format!("down, repair ~{:.0} min", failed.repair_s / 60.0),
        acknowledged_by: None,
        cleared: false,
    });
}

/// A repaired station keeps an alarm that nobody acknowledged yet.
fn clear_alarm(
    repaired: On<StationRepaired>,
    mut alarms: Query<&mut StationAlarm>,
    mut commands: Commands,
) {
    let Ok(mut alarm) = alarms.get_mut(repaired.entity) else {
        return;
    };
    if alarm.is_acknowledged() {
        commands.entity(repaired.entity).remove::<StationAlarm>();
    } else {
        alarm.cleared = true;
    }
}
// ANCHOR_END: raise
