//! A pick-and-place cell (Volume 2, Chapter 9): a SCARA arm with a
//! pneumatic quill and a vacuum cup takes parts from a pick spot and sets
//! them down at a place spot. The chapter's cell and the twin's robot cell
//! are both this one; what feeds the pick spot and what carries parts away
//! from the place spot is up to them.
//!
//! As in Chapter 6, the plant knows nothing about readings: it writes what
//! perfect sensors would report ([`TrueValue`]) and follows what reached its
//! actuators ([`Actuation`]). The cell's sequence is control logic: it reads
//! readings and writes commands, and each of its steps waits for a sensor
//! to confirm the last one.

use bevy::prelude::*;
use twin2_signals::prelude::*;

use crate::flow::Barrier;
use crate::mechanisms::{
    Cylinder, CylinderState, Elbow, Scara, ScaraBodies, ScaraSpec, VacuumCup,
    spawn_scara,
};

/// The arm's positions, as its actuator's command and feedback: a robot
/// controller is told which taught position to go to and reports when it
/// is there.
pub mod position {
    /// Between the pick and the place spot, where the arm starts.
    pub const HOME: f64 = 0.0;
    pub const PICK: f64 = 1.0;
    pub const PLACE: f64 = 2.0;
    /// The feedback while the arm is on its way.
    pub const MOVING: f64 = -1.0;
}

/// How close the encoders must be to a position's angles: half a degree.
const IN_POSITION_RAD: f32 = 0.0087;
/// How far above a part's top the cup's face is with the quill up.
const CLEARANCE: f32 = 0.10;

// ANCHOR: cell_spec
/// Where a cell stands and what it serves.
#[derive(Debug, Clone)]
pub struct CellSpec {
    /// Tag prefix of its signals: `cell` gives `cell.vacuum`, ...
    pub prefix: String,
    /// The arm, its column on the floor.
    pub arm: ScaraSpec,
    /// The tops of a part at the pick and the place spot, where the cup
    /// meets it.
    pub pick: Vec3,
    pub place: Vec3,
    /// The barriers that see a part at the pick spot, and a part still at
    /// the place spot.
    pub pick_barrier: Entity,
    pub place_barrier: Entity,
}
// ANCHOR_END: cell_spec

/// The cell's signals by role.
#[derive(Debug, Clone, Copy)]
pub struct CellSignals {
    pub part_at_pick: Entity,
    pub place_occupied: Entity,
    pub quill_up: Entity,
    pub quill_down: Entity,
    pub vacuum: Entity,
    pub shoulder: Entity,
    pub elbow: Entity,
    pub arm: Entity,
    pub quill: Entity,
    pub vacuum_valve: Entity,
}

impl CellSignals {
    pub fn all(&self) -> [Entity; 10] {
        [
            self.part_at_pick,
            self.place_occupied,
            self.arm,
            self.shoulder,
            self.elbow,
            self.quill,
            self.quill_up,
            self.quill_down,
            self.vacuum_valve,
            self.vacuum,
        ]
    }
}

/// On the cell's entity: its equipment and its taught positions.
#[derive(Component, Debug, Clone)]
pub struct PickPlaceCell {
    pub bodies: ScaraBodies,
    pub pick_barrier: Entity,
    pub place_barrier: Entity,
    pub signals: CellSignals,
    /// The angles of the taught positions: home, pick and place.
    pub taught: [[f32; 2]; 3],
    /// The position the arm was last sent to.
    pub goal: Option<f64>,
}

// ANCHOR: sequence
/// The steps of the cycle. Each waits for a sensor before the next command.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Step {
    /// The arm goes above the pick spot and waits for a part there.
    WaitPart,
    /// The quill goes down onto the part...
    Down,
    /// ...the vacuum is switched on and must be reached...
    Grip,
    /// ...and the quill comes up with the part.
    Up,
    /// The part waits above the pick spot until the place spot is clear.
    WaitPlace,
    /// The arm swings to the place spot...
    ToPlace,
    /// ...the quill goes down...
    PlaceDown,
    /// ...the vacuum is switched off and must be gone...
    Release,
    /// ...and the quill comes up empty. Then back to `WaitPart`.
    Leave,
    /// A confirmation did not come in time: the cell stops.
    Fault,
}

impl Step {
    /// How long a step may wait for its confirmation. Waiting for material
    /// is not a fault.
    pub fn timeout_s(self) -> Option<f64> {
        match self {
            Step::WaitPart | Step::WaitPlace | Step::Fault => None,
            Step::Grip | Step::Release => Some(0.5),
            Step::Down | Step::Up | Step::PlaceDown | Step::Leave => Some(1.5),
            Step::ToPlace => Some(3.0),
        }
    }
}

/// On the cell's entity: where its sequence is, since when, and what it
/// counted.
#[derive(Component, Debug, Clone)]
pub struct Sequence {
    pub step: Step,
    pub since_s: f64,
    /// The step that timed out, while in `Fault`.
    pub fault: Option<Step>,
    pub picked: u32,
    pub placed: u32,
    /// Time between the last two picks.
    pub cycle_s: Option<f64>,
    pub last_pick_s: Option<f64>,
}
// ANCHOR_END: sequence

impl Default for Sequence {
    /// A sequence that starts by waiting for a part.
    fn default() -> Self {
        Self {
            step: Step::WaitPart,
            since_s: 0.0,
            fault: None,
            picked: 0,
            placed: 0,
            cycle_s: None,
            last_pick_s: None,
        }
    }
}

/// Triggered on a cell whose step timed out.
#[derive(EntityEvent, Debug, Clone)]
pub struct CellFault {
    pub entity: Entity,
    pub step: Step,
    pub at_s: f64,
}

/// Asks a faulted cell to start again: an operator cleared the cause.
#[derive(EntityEvent, Debug, Clone)]
pub struct ResetCell {
    pub entity: Entity,
}

/// The cells' systems, in `FixedUpdate` around the signal layer's sets.
/// Requires `MechanismsPlugin` and `SignalsPlugin`.
pub struct PickPlacePlugin;

impl Plugin for PickPlacePlugin {
    fn build(&self, app: &mut App) {
        app.add_observer(reset_cell).add_systems(
            FixedUpdate,
            (
                measure_cells.before(SignalSystems::Acquire),
                control_cells.in_set(SignalSystems::Control),
                actuate_cells.after(SignalSystems::Dispatch),
            ),
        );
    }
}

// ANCHOR: spawn_cell
/// Spawns a cell: its arm and its signals, fed by `source` and seeded from
/// `run_seed`, mounted on the returned cell entity.
pub fn spawn_cell(
    commands: &mut Commands,
    spec: &CellSpec,
    source: Entity,
    run_seed: u64,
) -> (Entity, ScaraBodies) {
    // The taught positions: the forearm's tip above the spots, the elbow on
    // the same side for both, and home halfway between, where the arm
    // starts.
    let reach = |spot: Vec3| {
        spec.arm
            .angles_for(spot, Elbow::Left)
            .expect("the cell's spots are within the arm's reach")
    };
    let pick = reach(spec.pick);
    let place = reach(spec.place);
    let home = [(pick[0] + place[0]) / 2.0, (pick[1] + place[1]) / 2.0];
    let bodies = spawn_scara(
        commands,
        &ScaraSpec {
            start: home,
            ..spec.arm.clone()
        },
    );
    let cell = commands.spawn(Name::new(spec.prefix.clone())).id();
    let signals = spawn_cell_signals(commands, &spec.prefix, cell, source, run_seed);
    commands.entity(cell).insert((
        PickPlaceCell {
            bodies,
            pick_barrier: spec.pick_barrier,
            place_barrier: spec.place_barrier,
            signals,
            taught: [home, pick, place],
            goal: None,
        },
        Sequence {
            step: Step::WaitPart,
            since_s: 0.0,
            fault: None,
            picked: 0,
            placed: 0,
            cycle_s: None,
            last_pick_s: None,
        },
    ));
    (cell, bodies)
}
// ANCHOR_END: spawn_cell

/// The arm a cell is built around: its column's foot at `base`, facing
/// `facing`, with the parts' tops at `part_top` above the floor.
pub fn cell_arm(base: Vec3, facing: f32, part_top: f32) -> ScaraSpec {
    let quill_m = 0.25;
    // A pneumatic quill, 20 mm bore at 6 bar: 188 N, down and up at 0.4 m/s
    // over 11 cm. The cup meets a part 10 cm down, so a part held up clears
    // the next one that moves into the pick spot under it; the down switch
    // is set just before that, and the last centimeter is the cup's spring.
    let mut quill = Cylinder::new(0.11, 0.4, Cylinder::force_from(20.0, 6.0));
    quill.extended_at = CLEARANCE - 0.002;
    let mut spec = ScaraSpec {
        base,
        facing,
        shoulder_height: 0.0,
        upper_m: 0.40,
        fore_m: 0.35,
        fore_drop: 0.10,
        upper_kg: 4.0,
        fore_kg: 2.5,
        quill_m,
        // A guided quill: rod, bearings and the cup's bracket.
        quill_kg: 2.0,
        quill,
        start: [0.0, 0.0],
        torque: [60.0, 30.0],
    };
    // With the quill up, the cup's face is this far above the parts' tops.
    spec.shoulder_height = part_top + CLEARANCE - spec.cup_face_height();
    spec
}

fn spawn_cell_signals(
    commands: &mut Commands,
    prefix: &str,
    cell: Entity,
    source: Entity,
    run_seed: u64,
) -> CellSignals {
    let mut spawn = |name: &str, kind, unit: &str, imperfections, initial| {
        let tag = format!("{prefix}.{name}");
        let signal = Signal {
            tag: tag.clone(),
            kind,
            value: match unit {
                "bool" => ValueKind::Bool,
                _ => ValueKind::Number,
            },
            unit: unit.to_string(),
            address: String::new(),
            scale: 1.0,
            offset: 0.0,
            // The encoders report ten times a second; switches, valves and
            // the arm's position report when they change.
            period_s: (unit == "deg").then_some(0.1),
            timeout_s: match (kind, unit) {
                (SignalKind::Actuator, "position") => Some(3.0),
                (SignalKind::Actuator, _) => Some(0.5),
                _ => None,
            },
            deadband: 0.0,
            low: None,
            high: None,
        };
        let entity = spawn_signal(commands, &signal, cell, source);
        commands.entity(entity).insert(simulated(
            run_seed,
            &tag,
            initial,
            imperfections,
        ));
        entity
    };
    use SignalKind::{Actuator, Sensor};
    let ideal = Imperfections::IDEAL;
    // Reed and vacuum switches settle within a few milliseconds.
    let switch = Imperfections {
        delay_s: 0.005,
        ..ideal
    };
    let encoder = Imperfections {
        resolution: 0.01,
        ..ideal
    };
    let off = Value::Bool(false);
    CellSignals {
        part_at_pick: spawn("part_at_pick", Sensor, "bool", switch, off),
        place_occupied: spawn("place_occupied", Sensor, "bool", switch, off),
        quill_up: spawn("quill_up", Sensor, "bool", switch, Value::Bool(true)),
        quill_down: spawn("quill_down", Sensor, "bool", switch, off),
        vacuum: spawn("vacuum", Sensor, "bool", switch, off),
        shoulder: spawn("shoulder", Sensor, "deg", encoder, Value::Number(0.0)),
        elbow: spawn("elbow", Sensor, "deg", encoder, Value::Number(0.0)),
        arm: spawn(
            "arm",
            Actuator,
            "position",
            ideal,
            Value::Number(position::MOVING),
        ),
        quill: spawn("quill", Actuator, "bool", ideal, off),
        vacuum_valve: spawn("vacuum_valve", Actuator, "bool", ideal, off),
    }
}

// ANCHOR: measure_cells
/// What perfect sensors would report after the last step: the barriers,
/// the quill's reed switches, the vacuum switch, the encoders, and the arm's
/// position when it stands at its goal.
fn measure_cells(
    cells: Query<&PickPlaceCell>,
    barriers: Query<&Barrier>,
    quills: Query<&CylinderState>,
    cups: Query<&VacuumCup>,
    arms: Query<&Scara>,
    actuations: Query<&Actuation>,
    mut truths: Query<&mut TrueValue>,
) {
    let mut set = |entity: Entity, value: Value| {
        if let Ok(mut truth) = truths.get_mut(entity) {
            truth.0 = value;
        }
    };
    for cell in &cells {
        let s = &cell.signals;
        let seen = |barrier| barriers.get(barrier).is_ok_and(|b| b.interrupted);
        set(s.part_at_pick, Value::Bool(seen(cell.pick_barrier)));
        set(s.place_occupied, Value::Bool(seen(cell.place_barrier)));
        if let Ok(quill) = quills.get(cell.bodies.quill_joint) {
            set(s.quill_up, Value::Bool(quill.retracted));
            set(s.quill_down, Value::Bool(quill.extended));
        }
        if let Ok(cup) = cups.get(cell.bodies.cup) {
            set(s.vacuum, Value::Bool(cup.vacuum()));
        }
        if let Ok(arm) = arms.get(cell.bodies.arm) {
            let [shoulder, elbow] = arm.angles.map(|a| f64::from(a.to_degrees()));
            set(s.shoulder, Value::Number(shoulder));
            set(s.elbow, Value::Number(elbow));
            let there = arm.in_position(IN_POSITION_RAD);
            let reached = cell.goal.filter(|_| there).unwrap_or(position::MOVING);
            set(s.arm, Value::Number(reached));
        }
        // The valves' feedback is what reached them.
        for valve in [s.quill, s.vacuum_valve] {
            if let Ok(reached) = actuations.get(valve) {
                set(valve, reached.0);
            }
        }
    }
}
// ANCHOR_END: measure_cells

// ANCHOR: control_cells
/// The cell's sequence: reads readings and writes commands. Each step
/// gives its command once and waits for the sensor that confirms it; a
/// confirmation that does not come in time stops the cell in `Fault`.
fn control_cells(
    clock: Res<SignalClock>,
    mut cells: Query<(Entity, &PickPlaceCell, &mut Sequence)>,
    readings: Query<&Reading>,
    mut actuators: Query<&mut ActuatorCommand>,
    mut commands: Commands,
) -> Result {
    let now = clock.now_s;
    for (entity, cell, mut sequence) in &mut cells {
        let s = &cell.signals;
        // A sensor's reading, if it is good: a switch that cannot be
        // trusted confirms nothing.
        let on = |signal| {
            readings
                .get(signal)
                .is_ok_and(|r| r.quality.is_good() && r.value == Value::Bool(true))
        };
        let off = |signal| {
            readings
                .get(signal)
                .is_ok_and(|r| r.quality.is_good() && r.value == Value::Bool(false))
        };
        let arm_at = |at: f64| {
            readings
                .get(s.arm)
                .is_ok_and(|r| r.quality.is_good() && r.value == Value::Number(at))
        };
        let [mut arm, mut quill, mut vacuum] =
            actuators.get_many_mut([s.arm, s.quill, s.vacuum_valve])?;
        let step = sequence.step;
        let next = match step {
            Step::WaitPart => {
                arm.set(Value::Number(position::PICK));
                (arm_at(position::PICK) && on(s.part_at_pick) && on(s.quill_up)).then(
                    || {
                        quill.set(Value::Bool(true));
                        Step::Down
                    },
                )
            }
            Step::Down => on(s.quill_down).then(|| {
                vacuum.set(Value::Bool(true));
                Step::Grip
            }),
            Step::Grip => on(s.vacuum).then(|| {
                quill.set(Value::Bool(false));
                sequence.picked += 1;
                sequence.cycle_s = sequence.last_pick_s.map(|last| now - last);
                sequence.last_pick_s = Some(now);
                Step::Up
            }),
            Step::Up => on(s.quill_up).then_some(Step::WaitPlace),
            Step::WaitPlace => off(s.place_occupied).then(|| {
                arm.set(Value::Number(position::PLACE));
                Step::ToPlace
            }),
            Step::ToPlace => arm_at(position::PLACE).then(|| {
                quill.set(Value::Bool(true));
                Step::PlaceDown
            }),
            Step::PlaceDown => on(s.quill_down).then(|| {
                vacuum.set(Value::Bool(false));
                Step::Release
            }),
            Step::Release => off(s.vacuum).then(|| {
                quill.set(Value::Bool(false));
                sequence.placed += 1;
                Step::Leave
            }),
            Step::Leave => on(s.quill_up).then_some(Step::WaitPart),
            Step::Fault => None,
        };
        if let Some(step) = next {
            sequence.step = step;
            sequence.since_s = now;
        } else if let Some(limit) = sequence.step.timeout_s()
            && now - sequence.since_s > limit
        {
            let step = sequence.step;
            sequence.fault = Some(step);
            sequence.step = Step::Fault;
            sequence.since_s = now;
            commands.trigger(CellFault {
                entity,
                step,
                at_s: now,
            });
        }
    }
    Ok(())
}
// ANCHOR_END: control_cells

/// After a fault: the operator has cleared its cause. The quill comes up,
/// with whatever the cup holds, and the cycle goes on from there.
fn reset_cell(
    reset: On<ResetCell>,
    clock: Res<SignalClock>,
    mut cells: Query<(&PickPlaceCell, &mut Sequence)>,
    mut actuators: Query<&mut ActuatorCommand>,
) {
    let Ok((cell, mut sequence)) = cells.get_mut(reset.entity) else {
        return;
    };
    if sequence.step != Step::Fault {
        return;
    }
    let holding = sequence.fault.is_some_and(|step| {
        matches!(
            step,
            Step::Up | Step::WaitPlace | Step::ToPlace | Step::PlaceDown
        )
    });
    if let Ok(mut quill) = actuators.get_mut(cell.signals.quill) {
        quill.set(Value::Bool(false));
    }
    if !holding && let Ok(mut vacuum) = actuators.get_mut(cell.signals.vacuum_valve) {
        vacuum.set(Value::Bool(false));
    }
    sequence.step = if holding { Step::Up } else { Step::Leave };
    sequence.since_s = clock.now_s;
    sequence.fault = None;
}

// ANCHOR: actuate_cells
/// The plant follows what reached its actuators: the quill's valve, the
/// vacuum valve, and the arm's controller, which plans a move to the
/// taught position it was sent to.
fn actuate_cells(
    mut cells: Query<&mut PickPlaceCell>,
    actuations: Query<&Actuation>,
    mut quills: Query<&mut Cylinder>,
    mut cups: Query<&mut VacuumCup>,
    mut arms: Query<&mut Scara>,
) {
    for mut cell in &mut cells {
        let s = cell.signals;
        let reached = |signal| actuations.get(signal).ok().map(|a| a.0);
        let down = reached(s.quill).and_then(|v| v.as_bool()).unwrap_or(false);
        if let Ok(mut quill) = quills.get_mut(cell.bodies.quill_joint)
            && quill.extend != down
        {
            quill.extend = down;
        }
        let suck = reached(s.vacuum_valve).and_then(|v| v.as_bool());
        if let Ok(mut cup) = cups.get_mut(cell.bodies.cup) {
            cup.valve = suck.unwrap_or(false);
        }
        let goal = reached(s.arm).and_then(|v| v.as_number());
        let start = cell.goal.is_none();
        if let Some(goal) = goal.or(start.then_some(position::HOME))
            && cell.goal != Some(goal)
            && let Ok(mut arm) = arms.get_mut(cell.bodies.arm)
        {
            let index = (goal.max(0.0) as usize).min(2);
            arm.move_to(cell.taught[index]);
            cell.goal = Some(goal);
        }
    }
}
// ANCHOR_END: actuate_cells
