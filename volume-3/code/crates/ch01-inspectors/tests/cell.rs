//! The cell's simulation, without the inspector: parts flow through it, the
//! oven heats to its setpoint, `Changed<Oven>` fires when the settings are
//! written, and pausing stops everything.

use std::time::Duration;

use bevy::prelude::*;
use bevy::state::app::StatesPlugin;
use bevy::time::TimeUpdateStrategy;
use ch01_inspectors::cell::{
    CellPlugin, Celsius, Heating, MachineStats, Oven, OvenTemperature, Part,
    PartSource, Press, RunState, SetpointWrites,
};

/// The cell after its first frame, at 10 frames per second: the fixed
/// steps still run at 64 Hz, several per frame.
fn cell_app() -> App {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, StatesPlugin, CellPlugin))
        .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f64(
            1.0 / 10.0,
        )));
    app.finish();
    app.cleanup();
    app.update();
    app
}

fn run_s(app: &mut App, seconds: u32) {
    for _ in 0..seconds * 10 {
        app.update();
    }
}

/// A clone of the `C` of the one entity with an `M`.
fn the<C: Component + Clone, M: Component>(app: &mut App) -> C {
    app.world_mut()
        .query_filtered::<&C, With<M>>()
        .single(app.world())
        .unwrap()
        .clone()
}

fn oven_mut(app: &mut App) -> Mut<'_, Oven> {
    let oven = app
        .world_mut()
        .query_filtered::<Entity, With<Oven>>()
        .single(app.world())
        .unwrap();
    app.world_mut().get_mut::<Oven>(oven).unwrap()
}

#[test]
fn utilization_is_the_share_of_busy_time() {
    assert_eq!(MachineStats::default().utilization(), 0.0);
    let stats = MachineStats {
        parts_done: 3,
        busy_s: 3.0,
        starved_s: 0.5,
        blocked_s: 0.5,
    };
    assert_eq!(stats.utilization(), 0.75);
}

#[test]
fn parts_flow_through_the_oven_and_the_press_and_none_is_lost() {
    let mut app = cell_app();
    run_s(&mut app, 30);
    let oven = the::<MachineStats, Oven>(&mut app);
    let press = the::<MachineStats, Press>(&mut app);
    assert!(press.parts_done >= 1, "{press:?}");
    assert!(oven.parts_done > press.parts_done, "{oven:?}");
    // Every part fed in has been pressed or is still in the cell.
    let fed = app
        .world_mut()
        .query::<&PartSource>()
        .single(app.world())
        .unwrap()
        .next_serial
        - 1;
    let in_cell = app.world_mut().query::<&Part>().iter(app.world()).count();
    assert_eq!(fed as usize, press.parts_done as usize + in_cell);
}

#[test]
fn the_oven_heats_to_its_setpoint_and_cools_when_switched_off() {
    let mut app = cell_app();
    run_s(&mut app, 30);
    let hot = the::<OvenTemperature, Oven>(&mut app);
    // From 160 °C to within the 10 degrees in which the oven works.
    assert!((hot.chamber.0 - 180.0).abs() <= 10.0, "{hot:?}");
    assert!(hot.heater_kw > 0.0);

    oven_mut(&mut app).heating = Heating::Off;
    run_s(&mut app, 5);
    let cooling = the::<OvenTemperature, Oven>(&mut app);
    assert_eq!(cooling.heater_kw, 0.0);
    assert!(cooling.chamber < hot.chamber, "{cooling:?}");
}

#[test]
fn setpoints_are_sent_when_the_oven_is_written() {
    let mut app = cell_app();
    run_s(&mut app, 2);
    // Once, for the oven's first appearance; the simulation only reads it.
    let writes = app.world().resource::<SetpointWrites>();
    assert_eq!((writes.count, writes.last), (1, Some(Celsius(180.0))));

    oven_mut(&mut app).setpoint = Celsius(200.0);
    app.update();
    let writes = app.world().resource::<SetpointWrites>();
    assert_eq!((writes.count, writes.last), (2, Some(Celsius(200.0))));

    // `Mut` cannot tell a new value from the same one written again.
    oven_mut(&mut app).setpoint = Celsius(200.0);
    app.update();
    assert_eq!(app.world().resource::<SetpointWrites>().count, 3);
}

#[test]
fn a_paused_cell_stands_still() {
    let mut app = cell_app();
    run_s(&mut app, 2);
    app.world_mut()
        .resource_mut::<NextState<RunState>>()
        .set(RunState::Paused);
    app.update();
    let temperature = the::<OvenTemperature, Oven>(&mut app).chamber;
    let stats = the::<MachineStats, Oven>(&mut app).starved_s;
    run_s(&mut app, 2);
    assert_eq!(the::<OvenTemperature, Oven>(&mut app).chamber, temperature);
    assert_eq!(the::<MachineStats, Oven>(&mut app).starved_s, stats);

    app.world_mut()
        .resource_mut::<NextState<RunState>>()
        .set(RunState::Running);
    run_s(&mut app, 1);
    assert_ne!(the::<OvenTemperature, Oven>(&mut app).chamber, temperature);
}
