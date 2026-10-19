//! The robot cell after the line: it packs every finished part, and a cell
//! in a fault blocks the line.

use std::time::Duration;

use bevy::prelude::*;
use bevy::state::app::StatesPlugin;
use bevy::time::TimeUpdateStrategy;
use twin2_core::prelude::*;
use twin2_physics::cell::{PickPlaceCell, Sequence, Step};
use twin2_physics::mechanisms::VacuumCup;
use twin2_physics::robot_cell::{Finished, RobotCell};
use twin2_physics::{
    PHYSICS_STEP_S, PhysicalTransportPlugin, RobotCellPlugin, TwinPhysicsPlugin,
};

const MINUTE: Duration = Duration::from_secs(60);

fn twin(seed: u64) -> App {
    let core = TwinCorePlugin {
        config: Some(LineConfig {
            seed,
            step_s: PHYSICS_STEP_S,
            ..default()
        }),
    };
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, StatesPlugin, core))
        .add_plugins((TwinPhysicsPlugin, PhysicalTransportPlugin, RobotCellPlugin));
    let steps = (60.0 / PHYSICS_STEP_S).round() as u32;
    app.insert_resource(TimeUpdateStrategy::FixedTimesteps(steps))
        .insert_resource(Time::<Virtual>::from_max_delta(MINUTE * 2));
    app.finish();
    app.cleanup();
    app
}

fn run_minutes(app: &mut App, minutes: f64) {
    let target = app.world().resource::<LineKpis>().sim_seconds + minutes * 60.0;
    while app.world().resource::<LineKpis>().sim_seconds < target - 1e-6 {
        app.update();
    }
}

fn robot(app: &mut App) -> (RobotCell, Sequence) {
    let world = app.world_mut();
    let mut cells = world.query::<&RobotCell>();
    let robot = *cells.single(world).expect("one robot cell");
    let sequence = world
        .get::<Sequence>(robot.cell)
        .expect("a sequence")
        .clone();
    (robot, sequence)
}

fn inspect_blocked_s(app: &mut App) -> f64 {
    let world = app.world_mut();
    let mut stations = world.query::<(&Name, &StationStats)>();
    stations
        .iter(world)
        .find(|(name, _)| name.as_str() == "Inspect")
        .map_or(0.0, |(_, stats)| stats.blocked_s)
}

// ANCHOR: packs_test
#[test]
fn the_cell_packs_every_finished_part() {
    let mut app = twin(42);
    run_minutes(&mut app, 30.0);
    let completed = app.world().resource::<LineKpis>().completed;
    let (robot, sequence) = robot(&mut app);
    let world = app.world_mut();
    let in_cell = world.query::<&Finished>().iter(world).count() as u32;
    // Every completed part became a body after the line, and every one of
    // them was picked, placed and packed, or is still on its way.
    assert_eq!(u64::from(robot.finished), completed);
    assert_eq!(robot.finished, robot.packed + in_cell);
    assert!(in_cell <= 3, "{in_cell} parts in the cell");
    assert!(sequence.placed + 1 >= sequence.picked);
    assert_ne!(sequence.step, Step::Fault);
    let alarms = app.world().resource::<AlarmLog>();
    assert!(
        alarms
            .recent
            .iter()
            .all(|alarm| alarm.station != "robot cell"),
        "{:?}",
        alarms.recent
    );
    // The cell never held the line up.
    assert_eq!(inspect_blocked_s(&mut app), 0.0);
}
// ANCHOR_END: packs_test

// ANCHOR: fault_test
#[test]
fn a_cell_in_a_fault_blocks_the_line() {
    let mut app = twin(42);
    run_minutes(&mut app, 5.0);
    // The cup tears: the next grip never reaches its vacuum.
    let world = app.world_mut();
    let cell = world
        .query::<&RobotCell>()
        .single(world)
        .expect("a cell")
        .cell;
    let cup = world.get::<PickPlaceCell>(cell).expect("a cell").bodies.cup;
    world.get_mut::<VacuumCup>(cup).expect("a cup").leaking = true;
    run_minutes(&mut app, 25.0);
    let (robot, sequence) = robot(&mut app);
    assert_eq!(sequence.step, Step::Fault);
    assert_eq!(sequence.fault, Some(Step::Grip));
    let alarms = app.world().resource::<AlarmLog>();
    assert!(
        alarms
            .recent
            .iter()
            .any(|alarm| alarm.station == "robot cell" && alarm.text.contains("Grip")),
        "{:?}",
        alarms.recent
    );
    // The exit belt filled up, and Inspect held its finished part since.
    let waiting = robot.finished - sequence.picked;
    assert!(waiting >= 3, "{waiting} parts on the exit belt");
    assert!(inspect_blocked_s(&mut app) > 600.0);
}
// ANCHOR_END: fault_test
