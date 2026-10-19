//! The cell as remote I/O: its addresses, who may write it, and the
//! hand-over between the twin's sequence and a controller outside it.

use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use ch19_commissioning::monitor::run_time_s;
use ch19_commissioning::twin::{TwinOptions, cell_register_map, commissioning_twin};
use twin2_core::prelude::*;
use twin2_physics::cell::{PickPlaceCell, Sequence};
use twin2_physics::cell_io::CellButton;

fn twin() -> App {
    let options = TwinOptions {
        modbus: Some("127.0.0.1:0".parse().unwrap()),
        ..default()
    };
    let mut app = commissioning_twin(&options).unwrap();
    app.insert_resource(TimeUpdateStrategy::FixedTimesteps(16));
    app.finish();
    app.cleanup();
    app
}

fn run_until(app: &mut App, seconds: f64) {
    while run_time_s(app.world_mut()) < seconds {
        app.update();
    }
}

#[test]
fn the_cells_block_of_the_register_map_lets_the_controller_write_its_actuators() {
    let mut app = twin();
    run_until(&mut app, 1.0);
    let map = cell_register_map(app.world()).expect("a snapshot");
    println!("{map}");
    let line = |tag: &str| map.lines().find(|l| l.contains(tag)).unwrap().to_string();
    assert!(line("cell.quill ").starts_with("coil  64"));
    assert!(line("cell.quill ").contains("read/write"));
    assert!(line("cell.arm ").starts_with("hr    64"));
    assert!(line("cell.arm ").contains("i16"));
    assert!(line("cell.reset").starts_with("di    69"));
    assert!(line("cell.vacuum ").contains("read "));
    assert!(line("cell.shoulder").contains("x 0.1"));
}

#[test]
fn the_cell_changes_hands_while_the_twin_runs() {
    let mut app = twin();
    run_until(&mut app, 1.0);
    let cell = {
        let world = app.world_mut();
        let mut cells = world.query_filtered::<Entity, With<PickPlaceCell>>();
        cells.single(world).unwrap()
    };
    // `line1-commissioning` hands the cell to a controller outside: no
    // sequence, a reset button.
    assert!(app.world().get::<Sequence>(cell).is_none());
    assert!(app.world().get::<CellButton>(cell).is_some());
    // The line file changes: the twin takes the cell back.
    app.world_mut().resource_mut::<LineConfig>().cell_control = CellControl::Twin;
    run_until(&mut app, 2.0);
    assert!(app.world().get::<Sequence>(cell).is_some());
    assert!(app.world().get::<CellButton>(cell).is_none());
}
