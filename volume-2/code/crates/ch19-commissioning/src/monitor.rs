//! The robot cell seen from the plant: what an engineer watches while an
//! outside controller runs it. The twin cannot ask the controller in which
//! step it is, so everything here is measured on the cell: grips at the
//! cup, packed parts, the switches and what reached the actuators.

use std::fmt;

use bevy::prelude::*;
use twin2_core::prelude::*;
use twin2_physics::cell::{PickPlaceCell, position};
use twin2_physics::cell_io::CupGrips;
use twin2_physics::robot_cell::RobotCell;
use twin2_signals::prelude::*;

/// A cell that has not gripped for this long while a part waits at the
/// pick spot has stopped, whatever its controller thinks.
pub const STALL_S: f64 = 10.0;

// ANCHOR: cell_state
/// The cell's I/O at one instant: its switches as the sensors read them,
/// and what reached its actuators.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct CellState {
    pub part_at_pick: bool,
    pub place_occupied: bool,
    pub quill_up: bool,
    pub quill_down: bool,
    pub vacuum: bool,
    /// The arm's command, and the position it reports (-1 while moving).
    pub arm: f64,
    pub arm_at: f64,
    pub quill: bool,
    pub vacuum_valve: bool,
    /// The arm's encoders, in degrees.
    pub shoulder: f64,
    pub elbow: f64,
}
// ANCHOR_END: cell_state

impl CellState {
    /// The cell's state in `world`, if it has a cell.
    pub fn of(world: &mut World) -> Option<Self> {
        let mut cells = world.query::<&PickPlaceCell>();
        let signals = cells.iter(world).next()?.signals;
        let reading = |world: &World, entity| {
            world
                .get::<Reading>(entity)
                .map_or(Value::Bool(false), |r| r.value)
        };
        let reached = |world: &World, entity| {
            world
                .get::<Actuation>(entity)
                .map_or(Value::Bool(false), |a| a.0)
        };
        let bit = |value: Value| value.as_bool().unwrap_or(false);
        let number = |value: Value| value.as_number().unwrap_or(f64::NAN);
        Some(Self {
            part_at_pick: bit(reading(world, signals.part_at_pick)),
            place_occupied: bit(reading(world, signals.place_occupied)),
            quill_up: bit(reading(world, signals.quill_up)),
            quill_down: bit(reading(world, signals.quill_down)),
            vacuum: bit(reading(world, signals.vacuum)),
            arm: number(reached(world, signals.arm)),
            arm_at: number(reading(world, signals.arm)),
            quill: bit(reached(world, signals.quill)),
            vacuum_valve: bit(reached(world, signals.vacuum_valve)),
            shoulder: number(reading(world, signals.shoulder)),
            elbow: number(reading(world, signals.elbow)),
        })
    }
}

/// The name of an arm position (`twin2_physics::cell::position`): `pick`,
/// `place`, ..., or `?`.
pub fn place_name(at: f64) -> &'static str {
    match at {
        x if x == position::HOME => "home",
        x if x == position::PICK => "pick",
        x if x == position::PLACE => "place",
        x if x == position::MOVING => "moving",
        _ => "?",
    }
}

impl fmt::Display for CellState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let switches = [
            (self.part_at_pick, "part at pick"),
            (self.place_occupied, "place occupied"),
            (self.quill_up, "quill up"),
            (self.quill_down, "quill down"),
            (self.vacuum, "vacuum"),
        ];
        let on: Vec<&str> = switches
            .iter()
            .filter(|(b, _)| *b)
            .map(|(_, n)| *n)
            .collect();
        write!(
            f,
            "arm sent to {}, at {} ({:.1}, {:.1} deg); quill valve {}, vacuum valve {}; \
             switches: {}",
            place_name(self.arm),
            place_name(self.arm_at),
            self.shoulder,
            self.elbow,
            if self.quill { "on" } else { "off" },
            if self.vacuum_valve { "on" } else { "off" },
            if on.is_empty() {
                "none".to_string()
            } else {
                on.join(", ")
            },
        )
    }
}

// ANCHOR: cell_log
/// What the cell did, measured at the cup and the packing belt.
#[derive(Resource, Debug, Default, Clone)]
pub struct CellLog {
    /// When each grip began, in simulated seconds since the start of the run.
    pub grips_s: Vec<f64>,
    pub packed: u32,
    /// Since when the cell has not gripped while a part waits.
    pub waiting_since_s: Option<f64>,
    /// Stalls: when they began, and the cell's state then.
    pub stalls: Vec<(f64, CellState)>,
}

impl CellLog {
    /// Time between grips, for every grip after the first since `from_s`.
    pub fn cycles_s(&self, from_s: f64) -> Vec<f64> {
        let grips: Vec<f64> = self
            .grips_s
            .iter()
            .copied()
            .filter(|t| *t >= from_s)
            .collect();
        grips.windows(2).map(|w| w[1] - w[0]).collect()
    }
}
// ANCHOR_END: cell_log

/// Keeps the `CellLog`, in the fixed step after the plant has moved.
pub struct CellMonitorPlugin;

impl Plugin for CellMonitorPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<CellLog>().add_systems(
            FixedPostUpdate,
            watch_cell.run_if(in_state(SimState::Running)),
        );
    }
}

/// The run's time: simulated seconds since it started.
pub fn run_time_s(world: &mut World) -> f64 {
    let mut lines =
        world.query_filtered::<(&SimClock, &LineRun), With<ProductionLine>>();
    lines
        .iter(world)
        .next()
        .map_or(0.0, |(clock, run)| clock.now_s - run.started_at_s)
}

fn watch_cell(world: &mut World) {
    let now = run_time_s(world);
    // The robot cell is on the line's last station; its grips on the cell.
    let mut stations = world.query::<&RobotCell>();
    let Some(robot) = stations.iter(world).next().copied() else {
        return;
    };
    let count = world.get::<CupGrips>(robot.cell).map_or(0, |g| g.count);
    let packed = robot.packed;
    let Some(state) = CellState::of(world) else {
        return;
    };
    let mut log = world.resource_mut::<CellLog>();
    log.packed = packed;
    while (log.grips_s.len() as u32) < count {
        log.grips_s.push(now);
        log.waiting_since_s = None;
    }
    if !state.part_at_pick {
        log.waiting_since_s = None;
        return;
    }
    let since = *log.waiting_since_s.get_or_insert(now);
    let stalled_now = now - since >= STALL_S;
    let reported = log.stalls.last().is_some_and(|(at, _)| *at >= since);
    if stalled_now && !reported {
        log.stalls.push((since, state));
    }
}

/// One line about the cell since `from_s`: grips, packed parts, cycle times.
pub fn cell_line(log: &CellLog, from_s: f64, now_s: f64) -> String {
    let cycles = log.cycles_s(from_s);
    let grips = log.grips_s.iter().filter(|t| **t >= from_s).count();
    let cycle = if cycles.is_empty() {
        "no cycle yet".to_string()
    } else {
        let (mean, _, min, max) = twin2_app::summary(&cycles);
        format!("cycle {mean:.2} s ({min:.2} to {max:.2})")
    };
    format!(
        "{now_s:6.1} s: {grips:3} grips, {:3} packed, {cycle}",
        log.packed
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cycles_are_the_times_between_grips_since_a_moment() {
        let log = CellLog {
            grips_s: vec![1.0, 6.0, 10.5, 15.0, 21.0],
            packed: 3,
            ..default()
        };
        assert_eq!(log.cycles_s(0.0), [5.0, 4.5, 4.5, 6.0]);
        assert_eq!(log.cycles_s(10.0), [4.5, 6.0]);
        assert!(log.cycles_s(20.0).is_empty());
        assert_eq!(
            cell_line(&log, 10.0, 30.0),
            "  30.0 s:   3 grips,   3 packed, cycle 5.25 s (4.50 to 6.00)"
        );
        assert_eq!(
            cell_line(&log, 20.0, 30.0),
            "  30.0 s:   1 grips,   3 packed, no cycle yet"
        );
    }

    #[test]
    fn a_cell_state_reads_as_a_sentence() {
        let state = CellState {
            part_at_pick: true,
            vacuum: true,
            arm: position::PLACE,
            arm_at: position::MOVING,
            vacuum_valve: true,
            shoulder: 45.0,
            elbow: -90.0,
            ..default()
        };
        assert_eq!(
            state.to_string(),
            "arm sent to place, at moving (45.0, -90.0 deg); quill valve off, vacuum \
             valve on; switches: part at pick, vacuum"
        );
        let idle = CellState {
            arm_at: 7.0,
            ..default()
        };
        assert!(idle.to_string().contains("at ? "));
        assert!(idle.to_string().ends_with("switches: none"));
        assert_eq!(place_name(position::HOME), "home");
        assert_eq!(place_name(position::PICK), "pick");
    }
}
