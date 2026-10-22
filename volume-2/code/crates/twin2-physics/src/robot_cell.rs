//! The twin's robot cell (Volume 2, Chapter 9): after the last station of
//! the line, a SCARA arm takes the finished parts off a short exit belt and
//! sets them on a packing belt, which carries them to the packers.
//!
//! The cell is the pick-and-place cell of [`cell`](crate::cell), with its
//! signals fed by the twin's simulation source. Its layout follows the
//! line's: the exit belt continues the line from the last station's far
//! edge, the arm stands at its end, and the packing belt leaves at a right
//! angle, on the right-hand side of the line's direction.
//!
//! The line's measurements end where they ended in Volume 1: a part is
//! completed when the last station hands it off. Here the hand-off puts a
//! body on the exit belt, and the exit belt is a buffer of the control: the
//! last station holds its finished part (`LineExit::blocked`) while the
//! belt's entry is covered or `EXIT_CAPACITY` parts wait on it. A cell that
//! stops in a fault therefore blocks the line, and an alarm says why.

use avian3d::prelude::*;
use bevy::prelude::*;
use twin2_core::prelude::*;

use crate::cell::{
    CellFault, CellSpec, PickPlacePlugin, Sequence, cell_arm, spawn_cell,
};
use crate::cell_io::{CellIoPlugin, CupGrips};
use crate::flow::{Barrier, Belt, FlowLayer, barrier};
use crate::mechanisms::MechanismsPlugin;
use crate::transport::{Fixture, FixtureKind, Floor, PART_MASS, PART_SIZE};

// ANCHOR: constants
/// The exit belt's length, and how many finished parts it may hold.
pub const EXIT_LENGTH: f32 = 1.2;
pub const EXIT_CAPACITY: u32 = 3;
/// The pick and the place spot are this far from the arm's axis.
pub const REACH: f32 = 0.55;
/// The packing belt: its length and speed, and how long a packer lets a
/// part rest at its end before taking it.
pub const PACKING_LENGTH: f32 = 1.6;
pub const PACKING_SPEED: f32 = 0.3;
pub const PACK_AFTER_S: f64 = 1.0;
/// The exit belt's speed.
pub const EXIT_SPEED: f32 = 0.2;
// ANCHOR_END: constants

const BELT_WIDTH: f32 = 0.14;
const FRICTION: (f32, f32, f32) = (0.6, 0.5, 0.15);

/// Relationship: this entity belongs to the robot cell of that station (the
/// line's last), and goes with it when the line is rebuilt.
#[derive(Component, Debug)]
#[relationship(relationship_target = CellParts)]
pub struct CellPartOf(pub Entity);

/// On the last station: everything its robot cell is made of.
#[derive(Component, Debug)]
#[relationship_target(relationship = CellPartOf, linked_spawn)]
pub struct CellParts(Vec<Entity>);

/// On the last station: its robot cell.
#[derive(Component, Debug, Clone, Copy)]
pub struct RobotCell {
    /// The cell's entity, with `PickPlaceCell`, and `Sequence` while the
    /// twin runs it.
    pub cell: Entity,
    pub exit_entry: Entity,
    pub packing_end: Entity,
    /// Finished parts put on the exit belt, and parts packed.
    pub finished: u32,
    pub packed: u32,
}

/// A finished part, after the line: a body on the exit belt, in the cup or
/// on the packing belt. The model's part was completed and is gone.
#[derive(Component, Debug, Clone, Copy)]
pub struct Finished {
    pub serial: u64,
}

/// Parts at the packing belt's end, and since when.
#[derive(Component, Debug)]
struct WaitingForPacker(f64);

/// The system that builds the robot cell, for systems that need the cell
/// in the step it appears (Chapter 19).
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct BuildCell;

/// The robot cell. Add it next to `TwinPhysicsPlugin` and
/// `PhysicalTransportPlugin`.
pub struct RobotCellPlugin;

impl Plugin for RobotCellPlugin {
    fn build(&self, app: &mut App) {
        if !app.is_plugin_added::<MechanismsPlugin>() {
            app.add_plugins(MechanismsPlugin);
        }
        app.add_plugins((PickPlacePlugin, CellIoPlugin))
            .add_observer(alarm_on_fault)
            .add_observer(finished_part_fell)
            .add_systems(
                FixedUpdate,
                build_cell
                    .in_set(BuildCell)
                    .before(TwinSignalsSync)
                    .run_if(in_state(AppState::Ready)),
            )
            .add_systems(
                FixedUpdate,
                (gate_exit, (finish_parts, pack_parts))
                    .chain()
                    .after(SimSystems::Transfer)
                    .before(SimSystems::Measure)
                    .run_if(in_state(SimState::Running)),
            );
    }
}

// ANCHOR: layout
/// Where the cell stands: the exit belt from the last station's far edge
/// along the line's direction, the pick spot at its end, the arm beyond it,
/// and the place spot a quarter turn to the right.
#[derive(Debug, Clone, Copy)]
pub struct CellLayout {
    pub exit: BeltPath,
    pub base: Vec3,
    /// The direction in which the arm faces, as an angle about `y`.
    pub facing: f32,
    pub pick: Vec3,
    pub place: Vec3,
    pub packing: BeltPath,
}

pub fn cell_layout(previous: &Placement, last: &Placement) -> CellLayout {
    let along = (last.floor - previous.floor).normalize_or(Vec3::X);
    let right = Quat::from_rotation_y(-std::f32::consts::FRAC_PI_2) * along;
    let top = Vec3::Y * BELT_TOP_M;
    let start = last.floor + along * last.size.x / 2.0 + top;
    let exit = BeltPath {
        start,
        end: start + along * EXIT_LENGTH,
    };
    let part_top = Vec3::Y * PART_SIZE.y;
    let pick = exit.end - along * PART_SIZE.x / 2.0 + part_top;
    let base = Vec3::new(pick.x, 0.0, pick.z) + along * REACH;
    let place = Vec3::new(base.x, pick.y, base.z) + right * REACH;
    let packing_start = place - part_top - right * (PART_SIZE.x / 2.0 + 0.03);
    let packing = BeltPath {
        start: packing_start,
        end: packing_start + right * PACKING_LENGTH,
    };
    // Facing halfway between the pick spot (behind, along -along) and the
    // place spot (to the right): an eighth of a turn past the right.
    let heading = f32::atan2(-along.z, along.x);
    CellLayout {
        exit,
        base,
        facing: heading - 0.75 * std::f32::consts::PI,
        pick,
        place,
        packing,
    }
}
// ANCHOR_END: layout

/// A straight belt of the cell along `path`, with guides, a stop at its
/// end, and two barriers: over its entry spot, and at its end. Returns
/// the belt and the barriers.
fn spawn_belt(
    commands: &mut Commands,
    station: Entity,
    name: &str,
    path: BeltPath,
    speed: f32,
) -> (Entity, Entity, Entity) {
    let d = path.direction();
    let rotation = Quat::from_rotation_y(f32::atan2(-d.z, d.x));
    let across = d.cross(Vec3::Y);
    let length = path.length();
    let middle = path.start.midpoint(path.end);
    let up = Vec3::Y;
    let fixture = |kind, size: Vec3, center: Vec3| {
        (
            Name::new(format!("{name}: {kind:?}")),
            Fixture { size, kind },
            CellPartOf(station),
            RigidBody::Static,
            Collider::cuboid(size.x, size.y, size.z),
            Transform::from_translation(center).with_rotation(rotation),
        )
    };
    let size = Vec3::new(length, 0.04, BELT_WIDTH);
    let belt = commands
        .spawn((
            fixture(FixtureKind::Belt, size, middle - up * size.y / 2.0),
            Belt { speed },
            Friction::new(FRICTION.0),
        ))
        .id();
    // Guides and stop 4 cm above the belt: a part held by the arm's cup
    // clears them.
    for side in [-1.0, 1.0] {
        let size = Vec3::new(length, 0.08, 0.01);
        let center = middle + across * side * (BELT_WIDTH + size.z) / 2.0;
        commands.spawn((
            fixture(FixtureKind::Guide, size, center),
            Friction::new(FRICTION.2),
        ));
    }
    let size = Vec3::new(0.02, 0.08, BELT_WIDTH);
    commands.spawn((
        fixture(FixtureKind::Stop, size, path.end + d * size.x / 2.0),
        Friction::new(FRICTION.2),
    ));
    let mut sensor = |size: Vec3, center: Vec3| {
        commands
            .spawn((
                Name::new(format!("{name}: barrier")),
                Fixture {
                    size,
                    kind: FixtureKind::Barrier,
                },
                CellPartOf(station),
                barrier(size, center + up * PART_SIZE.y / 2.0, rotation),
            ))
            .id()
    };
    let entry_spot = PART_SIZE.x / 2.0 + 0.02;
    let entry = sensor(
        Vec3::new(PART_SIZE.x + 0.02, 0.01, 0.12),
        path.at(entry_spot),
    );
    let end = sensor(
        Vec3::new(0.06, 0.01, 0.12),
        path.end - d * PART_SIZE.x / 2.0,
    );
    (belt, entry, end)
}

// ANCHOR: build_cell
/// Builds the robot cell after the line's last station, when there is a
/// line and its last station has none: at startup, after a rebuild and
/// after a scenario is loaded.
fn build_cell(
    mut commands: Commands,
    stations: Query<(Entity, &Station, &Placement, Has<RobotCell>)>,
    config: Res<LineConfig>,
    sources: Res<TwinSources>,
) {
    let mut line: Vec<_> = stations.iter().collect();
    line.sort_by_key(|(_, station, ..)| station.index);
    let [.., (_, _, previous, _), (last, _, placement, built)] = line.as_slice() else {
        return;
    };
    if *built {
        return;
    }
    let last = *last;
    // The robot cell replaces the discrete mode's model of it, if the line
    // file has one (Chapter 11).
    commands.entity(last).remove::<(DiscreteCell, CellRng)>();
    let layout = cell_layout(previous, placement);
    let (_, exit_entry, pick_barrier) =
        spawn_belt(&mut commands, last, "exit", layout.exit, EXIT_SPEED);
    let (_, place_barrier, packing_end) = spawn_belt(
        &mut commands,
        last,
        "packing",
        layout.packing,
        PACKING_SPEED,
    );
    let spec = CellSpec {
        prefix: "cell".to_string(),
        arm: cell_arm(layout.base, layout.facing, layout.pick.y),
        pick: layout.pick,
        place: layout.place,
        pick_barrier,
        place_barrier,
    };
    let (cell, arm) = spawn_cell(&mut commands, &spec, sources.simulation, config.seed);
    // The cell, its arm's bodies and joints go with the station. (Its
    // signals are mounted on the cell, and go with it.)
    let parts = [cell, arm.arm, arm.column, arm.upper, arm.fore, arm.quill];
    for entity in parts.into_iter().chain(arm.joints).chain([arm.quill_joint]) {
        commands.entity(entity).insert(CellPartOf(last));
    }
    commands.entity(last).insert((
        LineExit::default(),
        RobotCell {
            cell,
            exit_entry,
            packing_end,
            finished: 0,
            packed: 0,
        },
    ));
}
// ANCHOR_END: build_cell

// ANCHOR: gate_exit
/// The exit belt is a buffer of the control, like a conveyor's capacity:
/// the last station may hand off a finished part only while the belt's
/// entry is clear and fewer than `EXIT_CAPACITY` parts wait on it. Runs
/// before the next tick's transfers read it.
fn gate_exit(
    mut stations: Query<(&RobotCell, &mut LineExit)>,
    cells: Query<(Option<&Sequence>, Option<&CupGrips>)>,
    barriers: Query<&Barrier>,
) {
    for (robot, mut exit) in &mut stations {
        // The twin's sequence counts its picks. A controller outside the
        // twin tells it nothing, and the cup counts its grips (Chapter 19).
        let picked = match cells.get(robot.cell) {
            Ok((Some(sequence), _)) => sequence.picked,
            Ok((None, Some(grips))) => grips.count,
            _ => 0,
        };
        let waiting = robot.finished.saturating_sub(picked);
        let covered = barriers.get(robot.exit_entry).is_ok_and(|b| b.interrupted);
        let blocked = covered || waiting >= EXIT_CAPACITY;
        if exit.blocked != blocked {
            exit.blocked = blocked;
        }
    }
}
// ANCHOR_END: gate_exit

// ANCHOR: finish_parts
/// Every part completed in this tick becomes a body at the exit belt's
/// entry, at rest.
fn finish_parts(
    mut commands: Commands,
    mut completed: MessageReader<PartCompleted>,
    mut stations: Query<(Entity, &mut RobotCell)>,
    placements: Query<(&Station, &Placement)>,
) {
    let Some((station, mut robot)) = stations.iter_mut().next() else {
        completed.clear();
        return;
    };
    let mut line: Vec<_> = placements.iter().collect();
    line.sort_by_key(|(s, _)| s.index);
    let [.., (_, previous), (_, last)] = line.as_slice() else {
        return;
    };
    let layout = cell_layout(previous, last);
    let d = layout.exit.direction();
    let rotation = Quat::from_rotation_y(f32::atan2(-d.z, d.x));
    let center = layout.exit.at(PART_SIZE.x / 2.0 + 0.02) + Vec3::Y * PART_SIZE.y / 2.0;
    for done in completed.read() {
        robot.finished += 1;
        commands.spawn((
            Name::new(format!("part {} (finished)", done.serial)),
            Finished {
                serial: done.serial,
            },
            CellPartOf(station),
            RigidBody::Dynamic,
            Collider::cuboid(PART_SIZE.x, PART_SIZE.y, PART_SIZE.z),
            Mass(PART_MASS),
            Friction::new(FRICTION.1),
            FlowLayer::part(),
            Transform::from_translation(center).with_rotation(rotation),
        ));
    }
}
// ANCHOR_END: finish_parts

// ANCHOR: pack_parts
/// The packers take a part that has rested at the packing belt's end. With
/// vehicles (Chapter 12), they pack it into the tote at the dock, and leave
/// it on the belt while there is no room.
fn pack_parts(
    mut commands: Commands,
    clock: Single<&SimClock>,
    config: Res<LineConfig>,
    mut stations: Query<(&mut RobotCell, Option<&mut ToteDock>)>,
    ends: Query<&CollidingEntities>,
    waiting: Query<&WaitingForPacker>,
) {
    let now = clock.now_s;
    for (mut robot, mut dock) in &mut stations {
        let Ok(inside) = ends.get(robot.packing_end) else {
            continue;
        };
        for &part in inside.iter() {
            let room = match (&dock, &config.vehicles) {
                (Some(dock), Some(vehicles)) => dock.has_room(vehicles),
                _ => true,
            };
            match waiting.get(part) {
                Err(_) => {
                    commands.entity(part).insert(WaitingForPacker(now));
                }
                Ok(since) if room && now - since.0 >= PACK_AFTER_S => {
                    robot.packed += 1;
                    if let (Some(dock), Some(vehicles)) =
                        (dock.as_mut(), &config.vehicles)
                    {
                        dock.pack(vehicles, now);
                    }
                    commands.entity(part).despawn();
                }
                Ok(_) => {}
            }
        }
    }
}
// ANCHOR_END: pack_parts

// ANCHOR: alarm_on_fault
/// A step of the cell's sequence timed out: an alarm, at the cell. The
/// cell stays stopped until someone resets it (`ResetCell`), and the exit
/// belt fills up and blocks the line.
fn alarm_on_fault(
    fault: On<CellFault>,
    line: Single<(&SimClock, &LineRun, &mut AlarmLog)>,
) {
    let (clock, run, mut alarms) = line.into_inner();
    alarms.notice(
        clock.now_s - run.started_at_s,
        "robot cell",
        format!("{:?} timed out", fault.step),
    );
}
// ANCHOR_END: alarm_on_fault

/// A finished part on the floor fell off the cell's belts or out of its
/// cup: an alarm, and it is gone.
fn finished_part_fell(
    hit: On<CollisionStart>,
    floors: Query<(), With<Floor>>,
    parts: Query<&Finished>,
    line: Single<(&SimClock, &LineRun, &mut AlarmLog)>,
    mut commands: Commands,
) {
    if !floors.contains(hit.collider1) {
        return;
    }
    let Ok(part) = parts.get(hit.collider2) else {
        return;
    };
    let (clock, run, mut alarms) = line.into_inner();
    alarms.notice(
        clock.now_s - run.started_at_s,
        "robot cell",
        format!("part {} fell in the robot cell", part.serial),
    );
    commands.entity(hit.collider2).despawn();
}
