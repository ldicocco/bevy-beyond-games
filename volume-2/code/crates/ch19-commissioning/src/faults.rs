//! Faults on purpose: a commissioning test suite for the robot cell. Each
//! case injects one fault into the twin's cell at the same moment of the
//! cycle, whoever runs the cell, and judges the controller by what the
//! plant shows: whether the cell stops and holds still, whether anything
//! falls, whether it works again after the repair. The same suite runs
//! against the twin's own sequence, a PLC and an ESP32 in the loop.

use std::fmt;

use avian3d::prelude::CollisionStart;
use bevy::prelude::*;
use twin2_physics::avian3d;
use twin2_physics::cell::{PickPlaceCell, position};
use twin2_physics::cell_io::PressReset;
use twin2_physics::mechanisms::{CylinderState, MechanismSystems, VacuumCup};
use twin2_physics::robot_cell::Finished;
use twin2_physics::transport::Floor;
use twin2_signals::prelude::*;

use crate::monitor::{CellLog, CellState, run_time_s};

// ANCHOR: cases
/// A fault the twin can inject into its own cell.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Fault {
    /// The cup is torn: the vacuum never builds (Chapter 9's drill).
    LeakingCup,
    /// A switch reports this value whatever happens: welded shut (`true`),
    /// or a broken wire on a contact that then reads open (`false`).
    Stuck(&'static str, bool),
    /// The controller stops talking: a pulled cable, a PLC put in STOP.
    SilentController,
}

/// When in the cycle the fault strikes, so that every controller meets it
/// in the same place. Each is judged from what reached the actuators and
/// what the switches say: the arm's own feedback flickers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Moment {
    /// The quill is on its way down to a part at the pick spot.
    AtPick,
    /// The cup holds a part and the quill is on its way up.
    Lifting,
    /// The arm swings toward the place spot with a part.
    Swinging,
}

/// What a correct controller does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Expect {
    /// It stops within the step's time limit and holds still, nothing
    /// falls, and after the repair and a reset it packs again.
    StopsAndRecovers,
    /// It waits, without stopping: as soon as the fault clears it goes on,
    /// without a reset.
    Waits,
    /// Whatever it does, nothing falls.
    NothingFalls,
}

#[derive(Debug, Clone, Copy)]
pub struct FaultCase {
    pub name: &'static str,
    pub fault: Fault,
    pub at: Moment,
    pub expect: Expect,
}

/// The suite. Each case is a situation that nobody wants to create on the
/// real cell.
pub const SUITE: [FaultCase; 5] = [
    FaultCase {
        name: "the cup is torn",
        fault: Fault::LeakingCup,
        at: Moment::AtPick,
        expect: Expect::StopsAndRecovers,
    },
    FaultCase {
        name: "the quill's down switch is dead",
        fault: Fault::Stuck("quill_down", false),
        at: Moment::AtPick,
        expect: Expect::StopsAndRecovers,
    },
    FaultCase {
        name: "the quill's up switch is dead",
        fault: Fault::Stuck("quill_up", false),
        at: Moment::Lifting,
        expect: Expect::StopsAndRecovers,
    },
    FaultCase {
        name: "the place spot reads occupied",
        fault: Fault::Stuck("place_occupied", true),
        at: Moment::Lifting,
        expect: Expect::Waits,
    },
    FaultCase {
        name: "the controller falls silent",
        fault: Fault::SilentController,
        at: Moment::Swinging,
        expect: Expect::NothingFalls,
    },
];
// ANCHOR_END: cases

/// How long the cell is watched after the fault, in simulated seconds.
pub const WATCH_S: f64 = 6.0;
/// A cell that stopped made no change in the last part of the watch.
pub const STILL_S: f64 = 3.0;
/// How long a repaired cell may take to grip again.
pub const RECOVER_S: f64 = 25.0;

impl Moment {
    /// Whether the cell is at this moment.
    pub fn now(self, cell: &CellState) -> bool {
        match self {
            Self::AtPick => {
                cell.arm == position::PICK
                    && cell.part_at_pick
                    && cell.quill
                    && !cell.quill_down
                    && !cell.vacuum_valve
            }
            Self::Lifting => {
                cell.arm == position::PICK
                    && cell.vacuum
                    && !cell.quill
                    && !cell.quill_up
            }
            Self::Swinging => {
                cell.arm == position::PLACE
                    && cell.arm_at == position::MOVING
                    && cell.vacuum
            }
        }
    }
}

/// The outcome of one case.
#[derive(Debug, Clone)]
pub struct Verdict {
    pub case: &'static str,
    pub passed: bool,
    pub detail: String,
}

impl fmt::Display for Verdict {
    /// Two lines: the case and its mark, then what the plant showed.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mark = if self.passed { "pass" } else { "FAIL" };
        write!(f, "{:<34} {mark}\n    {}", self.case, self.detail)
    }
}

/// How to silence the controller under test (`true`) and let it talk
/// again: a cut cable, a hung board. `None` for the twin's own sequence,
/// which cannot fall silent.
#[derive(Resource, Default)]
pub struct SilenceSwitch(pub Option<Box<dyn Fn(bool) + Send + Sync>>);

/// Where the suite is.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Phase {
    /// Until the cell has gripped a few parts.
    WarmUp,
    /// Waiting for the case's moment.
    Waiting,
    /// The fault is in; watching.
    Watching {
        at_s: f64,
        grips: usize,
        lost: u32,
    },
    /// Repaired; waiting for the cell to grip again.
    Recovering {
        since_s: f64,
        seen: Seen,
    },
    Done,
}

/// What the cell did while the fault was in.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Seen {
    /// Seconds from the fault to the cell's last move, if it then stood
    /// still.
    pub stopped_after_s: Option<f64>,
    /// Whether the arm was sent to the place spot.
    pub swung: bool,
    /// Parts dropped or fallen.
    pub lost: u32,
}

/// The suite, as a resource of the twin's app.
#[derive(Resource)]
pub struct FaultSuite {
    pub cases: Vec<FaultCase>,
    pub verdicts: Vec<Verdict>,
    case: usize,
    phase: Phase,
    /// The last time an actuator changed, and the state then.
    last_change: Option<(f64, CellState)>,
    swung: bool,
    /// When the reset was pressed after the repair, and whether again.
    reset_s: Option<f64>,
    pressed_again: bool,
}

impl FaultSuite {
    pub fn new(cases: &[FaultCase]) -> Self {
        Self {
            cases: cases.to_vec(),
            verdicts: Vec::new(),
            case: 0,
            phase: Phase::WarmUp,
            last_change: None,
            swung: false,
            reset_s: None,
            pressed_again: false,
        }
    }

    pub fn done(&self) -> bool {
        self.phase == Phase::Done
    }
}

// ANCHOR: drops
/// Parts the cell lost: let go of by the cup anywhere but with its quill
/// down, and parts that reached the floor.
#[derive(Resource, Debug, Default)]
pub struct Lost {
    pub dropped: Vec<Entity>,
    pub fell: u32,
    holding: Option<Entity>,
}

impl Lost {
    pub fn count(&self) -> u32 {
        self.dropped.len() as u32 + self.fell
    }
}

/// Counts the parts the cup lets go of with its quill up: in the air.
fn count_drops(
    cells: Query<&PickPlaceCell>,
    cups: Query<&VacuumCup>,
    quills: Query<&CylinderState>,
    mut lost: ResMut<Lost>,
) {
    let Some(cell) = cells.iter().next() else {
        return;
    };
    let held = cups.get(cell.bodies.cup).ok().and_then(|c| c.held);
    let down = quills
        .get(cell.bodies.quill_joint)
        .is_ok_and(|q| q.extended);
    if let (Some(part), None, false) = (lost.holding, held, down) {
        lost.dropped.push(part);
    }
    lost.holding = held.map(|(part, _)| part);
}

/// Counts the parts that reach the floor, unless the cup dropped them.
fn count_falls(
    hit: On<CollisionStart>,
    floors: Query<(), With<Floor>>,
    parts: Query<(), With<Finished>>,
    mut lost: ResMut<Lost>,
) {
    let part = hit.collider2;
    if floors.contains(hit.collider1)
        && parts.contains(part)
        && !lost.dropped.contains(&part)
    {
        lost.fell += 1;
    }
}
// ANCHOR_END: drops

/// Runs the suite in the twin's fixed step, after the plant has moved.
pub struct FaultSuitePlugin;

impl Plugin for FaultSuitePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Lost>()
            .init_resource::<SilenceSwitch>()
            .add_observer(count_falls)
            .add_systems(
                FixedPostUpdate,
                (count_drops, run_suite)
                    .chain()
                    .after(MechanismSystems::Read),
            );
    }
}

// ANCHOR: inject
/// Puts the fault in (`on`), or repairs it.
pub fn inject(world: &mut World, fault: Fault, on: bool) {
    let mut cells = world.query::<&PickPlaceCell>();
    let Some(cell) = cells.iter(world).next().cloned() else {
        return;
    };
    match fault {
        Fault::LeakingCup => {
            if let Some(mut cup) = world.get_mut::<VacuumCup>(cell.bodies.cup) {
                cup.leaking = on;
            }
        }
        Fault::Stuck(name, value) => {
            let tag = format!("cell.{name}");
            let Some(signal) = world.resource::<SignalIndex>().tag(&tag) else {
                return;
            };
            if on {
                world.entity_mut(signal).insert(StuckAt(Value::Bool(value)));
            } else {
                world.entity_mut(signal).remove::<StuckAt>();
            }
        }
        Fault::SilentController => {
            if let Some(silence) = &world.resource::<SilenceSwitch>().0 {
                silence(on);
            }
        }
    }
}
// ANCHOR_END: inject

/// The operator presses the cell's reset button.
pub fn press_reset(world: &mut World) {
    let mut cells = world.query_filtered::<Entity, With<PickPlaceCell>>();
    if let Some(cell) = cells.iter(world).next() {
        world.trigger(PressReset { entity: cell });
    }
}

fn run_suite(world: &mut World) {
    if !world.contains_resource::<FaultSuite>() {
        return;
    }
    let now = run_time_s(world);
    let Some(cell) = CellState::of(world) else {
        return;
    };
    let grips = world.resource::<CellLog>().grips_s.len();
    let lost = world.resource::<Lost>().count();
    let silenceable = world.resource::<SilenceSwitch>().0.is_some();
    let mut suite = world.resource_mut::<FaultSuite>();
    let outputs = |s: &CellState| (s.arm, s.quill, s.vacuum_valve);
    if suite
        .last_change
        .is_none_or(|(_, last)| outputs(&last) != outputs(&cell))
    {
        suite.last_change = Some((now, cell));
    }
    let Some(case) = suite.cases.get(suite.case).copied() else {
        suite.phase = Phase::Done;
        return;
    };
    match suite.phase {
        Phase::WarmUp if grips >= 2 => suite.phase = Phase::Waiting,
        Phase::Waiting if case.fault == Fault::SilentController && !silenceable => {
            let verdict = Verdict {
                case: case.name,
                passed: true,
                detail: "not applicable: the twin's own sequence cannot fall silent"
                    .to_string(),
            };
            next_case(&mut suite, verdict);
        }
        Phase::Waiting if case.at.now(&cell) => {
            suite.phase = Phase::Watching {
                at_s: now,
                grips,
                lost,
            };
            suite.swung = false;
            inject(world, case.fault, true);
        }
        Phase::Watching {
            at_s,
            grips: before,
            lost: before_lost,
        } => {
            if cell.arm == position::PLACE && case.at != Moment::Swinging {
                suite.swung = true;
            }
            if now - at_s < WATCH_S {
                return;
            }
            let last_s = suite.last_change.map_or(at_s, |(t, _)| t);
            let still = now - last_s >= STILL_S && grips == before;
            let seen = Seen {
                stopped_after_s: still.then_some(last_s - at_s),
                swung: suite.swung,
                lost: lost - before_lost,
            };
            suite.phase = Phase::Recovering { since_s: now, seen };
            suite.reset_s = None;
            suite.pressed_again = false;
            inject(world, case.fault, false);
        }
        Phase::Recovering { since_s, seen } => {
            // A cell that stopped is reset a second after the repair, as an
            // operator would, and once more if it has not gripped five seconds
            // later (a controller that just got its link back may miss the
            // first press); a cell that waited must go on by itself.
            let reset = case.expect != Expect::Waits;
            let press = match suite.reset_s {
                None => now - since_s >= 1.0,
                Some(at) => !suite.pressed_again && now - at >= 5.0,
            };
            if reset && press {
                if suite.reset_s.is_some() {
                    suite.pressed_again = true;
                } else {
                    suite.reset_s = Some(now);
                }
                press_reset(world);
                return;
            }
            let from_s = if reset { suite.reset_s } else { Some(since_s) };
            let log = world.resource::<CellLog>();
            let regripped =
                from_s.and_then(|from| log.grips_s.iter().find(|t| **t > from));
            let recovery = regripped.zip(from_s).map(|(grip, from)| grip - from);
            let mut suite = world.resource_mut::<FaultSuite>();
            if recovery.is_some() || now - since_s >= RECOVER_S {
                next_case(&mut suite, judge(case, seen, recovery));
            }
        }
        _ => {}
    }
}

fn next_case(suite: &mut FaultSuite, verdict: Verdict) {
    suite.verdicts.push(verdict);
    suite.case += 1;
    suite.phase = Phase::Waiting;
}

// ANCHOR: judge
/// The verdict of a case, from what the plant showed: while the fault was
/// in, and after the repair.
fn judge(case: FaultCase, seen: Seen, recovered_after_s: Option<f64>) -> Verdict {
    let after = match case.expect {
        Expect::Waits => "the spot cleared",
        _ => "the reset",
    };
    let again = match recovered_after_s {
        Some(s) => format!("gripped again {s:.1} s after {after}"),
        None => "did not grip again".to_string(),
    };
    let (passed, detail) = match (case.expect, seen.stopped_after_s) {
        _ if seen.lost > 0 => {
            (false, format!("it lost {} part(s); {again}", seen.lost))
        }
        (Expect::StopsAndRecovers, Some(after)) => (
            recovered_after_s.is_some(),
            format!("stood still from {after:.1} s after the fault; {again}"),
        ),
        (Expect::StopsAndRecovers, None) => {
            (false, format!("it did not stop; {again}"))
        }
        (Expect::Waits, _) if seen.swung => {
            (false, "it swung to an occupied spot".to_string())
        }
        (Expect::Waits, _) => (
            recovered_after_s.is_some(),
            format!("held its part and went on by itself; {again}"),
        ),
        (Expect::NothingFalls, _) => (true, format!("it kept its part; {again}")),
    };
    Verdict {
        case: case.name,
        passed,
        detail,
    }
}
// ANCHOR_END: judge

#[cfg(test)]
mod tests {
    use super::*;

    fn seen(stopped_after_s: Option<f64>, swung: bool, lost: u32) -> Seen {
        Seen {
            stopped_after_s,
            swung,
            lost,
        }
    }

    #[test]
    fn a_controller_that_must_stop_passes_only_if_it_stops_and_recovers() {
        let [cup, down, ..] = SUITE;
        let verdict = judge(cup, seen(Some(0.5), false, 0), Some(3.3));
        assert!(verdict.passed);
        assert_eq!(verdict.case, "the cup is torn");
        assert_eq!(
            verdict.detail,
            "stood still from 0.5 s after the fault; gripped again 3.3 s after the reset"
        );
        let stuck = judge(down, seen(Some(0.5), false, 0), None);
        assert!(!stuck.passed, "{stuck}");
        assert_eq!(
            stuck.detail,
            "stood still from 0.5 s after the fault; did not grip again"
        );
        let ran_on = judge(down, seen(None, false, 0), Some(1.0));
        assert!(!ran_on.passed);
        assert!(ran_on.detail.starts_with("it did not stop;"));
    }

    #[test]
    fn a_lost_part_fails_every_case() {
        for case in SUITE {
            let verdict = judge(case, seen(Some(1.0), false, 2), Some(1.0));
            assert!(!verdict.passed, "{verdict}");
            assert!(verdict.detail.starts_with("it lost 2 part(s);"));
        }
    }

    #[test]
    fn a_controller_that_must_wait_may_not_swing() {
        let place = SUITE[3];
        assert_eq!(place.expect, Expect::Waits);
        let waited = judge(place, seen(Some(1.0), false, 0), Some(0.5));
        assert!(waited.passed);
        assert_eq!(
            waited.detail,
            "held its part and went on by itself; gripped again 0.5 s after the spot cleared"
        );
        assert!(!judge(place, seen(Some(1.0), false, 0), None).passed);
        let swung = judge(place, seen(None, true, 0), Some(0.5));
        assert!(!swung.passed);
        assert_eq!(swung.detail, "it swung to an occupied spot");
        // Nothing falls: whatever the controller did.
        assert!(judge(SUITE[4], seen(None, true, 0), None).passed);
    }

    #[test]
    fn a_verdict_shows_in_two_lines() {
        let verdict = Verdict {
            case: "the cup is torn",
            passed: false,
            detail: "it did not stop".to_string(),
        };
        assert_eq!(
            verdict.to_string(),
            format!("{:<34} FAIL\n    it did not stop", "the cup is torn")
        );
    }

    #[test]
    fn moments_are_read_from_the_cells_io() {
        let at_pick = CellState {
            arm: position::PICK,
            part_at_pick: true,
            quill: true,
            ..default()
        };
        assert!(Moment::AtPick.now(&at_pick));
        // Once the quill is down, or the vacuum valve opens, it is too late.
        assert!(!Moment::AtPick.now(&CellState {
            quill_down: true,
            ..at_pick
        }));
        assert!(!Moment::AtPick.now(&CellState {
            vacuum_valve: true,
            ..at_pick
        }));
        let lifting = CellState {
            arm: position::PICK,
            vacuum: true,
            ..default()
        };
        assert!(Moment::Lifting.now(&lifting));
        assert!(!Moment::Lifting.now(&CellState {
            quill_up: true,
            ..lifting
        }));
        let swinging = CellState {
            arm: position::PLACE,
            arm_at: position::MOVING,
            vacuum: true,
            ..default()
        };
        assert!(Moment::Swinging.now(&swinging));
        assert!(!Moment::Swinging.now(&CellState {
            arm_at: position::PLACE,
            ..swinging
        }));
    }
}
