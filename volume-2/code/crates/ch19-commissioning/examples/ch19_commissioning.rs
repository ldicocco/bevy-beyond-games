// harness: window frame=1680 args="--fault cup --at 20"
//! Virtual commissioning in a window: the twin's robot cell in the
//! physical mode, at real time, run by a controller outside the twin, with
//! a panel that shows the cell's I/O as the controller sees it and injects
//! faults on purpose.
//!
//! Controllers (`--controller`):
//! - `node` (the default): the ESP32's control logic in the loop, simulated
//!   on this computer behind a pseudo-terminal;
//! - `twin`: the twin's own sequence (Chapter 9);
//! - `modbus`: served over Modbus TCP at `0.0.0.0:5020`, with a hold of
//!   0.1 s, for a PLC such as OpenPLC.
//!
//! Keys: `1` tears the cup, `2` kills the quill's down switch, `3` its up
//! switch, `4` makes the place spot read occupied, `5` silences the
//! controller (each key again undoes its fault); `0` repairs everything,
//! `R` presses the cell's reset button. Right drag orbits, wheel zooms.
//!
//! Run with: `cargo run -p ch19-commissioning --example ch19_commissioning`
//! Options:  `-- --controller twin`, `--fault cup|down|up|place|silent
//!           --at SECONDS` (inject a fault by itself),
//!           `--watchdog-hold cell.vacuum_valve,cell.arm`

// The macOS linker reports that a debug build of the physical twin's window
// has unwind tables too large for the compact encoding (as for `twin2-app`).
// Harmless: unwinding falls back to the full tables.
#![allow(linker_messages)]

use std::collections::HashSet;

use bevy::prelude::*;
use bevy_egui::{EguiContexts, EguiPlugin, EguiPrimaryContextPass, egui};
use ch19_commissioning::faults::{
    Fault, FaultSuitePlugin, Lost, SilenceSwitch, inject, press_reset,
};
use ch19_commissioning::monitor::{CellLog, CellMonitorPlugin, CellState, run_time_s};
use ch19_commissioning::twin::{PLANT, TWIN_ASSETS};
use twin2_app::in_the_loop::{CellNodeLink, SimulatedCellNode, add_cell_node};
use twin2_app::protocols::{ProtocolOptions, add_protocols};
use twin2_cell_logic::Cause;
use twin2_control::TwinControlPlugin;
use twin2_core::prelude::*;
use twin2_physics::cell::{PickPlaceCell, Sequence, position};
use twin2_scenarios::prelude::*;
use twin2_signals::prelude::{SignalIndex, StuckAt};
use twin2_viz::{PhysicalViewStart, TwinPhysicsViewPlugin, TwinVizPlugin};

/// The faults on the keys 1 to 5, with the panel's names.
const FAULTS: [(KeyCode, &str, Fault); 5] = [
    (KeyCode::Digit1, "cup torn", Fault::LeakingCup),
    (
        KeyCode::Digit2,
        "down switch dead",
        Fault::Stuck("quill_down", false),
    ),
    (
        KeyCode::Digit3,
        "up switch dead",
        Fault::Stuck("quill_up", false),
    ),
    (
        KeyCode::Digit4,
        "place reads occupied",
        Fault::Stuck("place_occupied", true),
    ),
    (
        KeyCode::Digit5,
        "controller silent",
        Fault::SilentController,
    ),
];

#[derive(Resource)]
struct Controller(String);

/// The faults that are in, and what the panel or the keys asked for.
#[derive(Resource, Default)]
struct Faults {
    active: Vec<Fault>,
    requests: Vec<Request>,
    /// `--fault NAME --at S`.
    scripted: Option<(Fault, f64)>,
}

enum Request {
    Toggle(Fault),
    RepairAll,
    Reset,
}

fn main() -> AppExit {
    let mut controller = "node".to_string();
    let mut scripted = None;
    let mut fault_name = None;
    let mut watchdog_hold = HashSet::new();
    let mut args = std::env::args().skip(1);
    while let Some(flag) = args.next() {
        let value = args.next().unwrap_or_default();
        match flag.as_str() {
            "--controller" => controller = value,
            "--fault" => fault_name = Some(value),
            "--at" => scripted = Some(value.parse::<f64>().expect("--at SECONDS")),
            "--watchdog-hold" => {
                watchdog_hold = value.split(',').map(String::from).collect()
            }
            _ => panic!("unknown option {flag}"),
        }
    }
    let scripted = fault_name.map(|name| {
        let index = ["cup", "down", "up", "place", "silent"]
            .iter()
            .position(|n| *n == name)
            .expect("--fault cup|down|up|place|silent");
        (FAULTS[index].2, scripted.unwrap_or(20.0))
    });

    let mut app = App::new();
    app.add_plugins(
        DefaultPlugins
            .set(WindowPlugin {
                primary_window: Some(Window {
                    title: "Virtual commissioning: the robot cell".into(),
                    resolution: (1280, 720).into(),
                    ..default()
                }),
                ..default()
            })
            .set(AssetPlugin {
                file_path: TWIN_ASSETS.to_string(),
                ..default()
            }),
    );
    twin2_app::add_physics(&mut app, true).expect("the physical mode");
    app.add_plugins((
        TwinPhysicsViewPlugin,
        TwinCorePlugin::default(),
        TwinScenariosPlugin {
            plant: PLANT.to_string(),
            seed: Some(42),
        },
        TwinControlPlugin,
        TwinVizPlugin,
        CellMonitorPlugin,
        FaultSuitePlugin,
    ))
    .insert_resource(PhysicalViewStart::RobotCell)
    .insert_resource(SimSpeed(1.0))
    .insert_resource(Controller(controller.clone()))
    .insert_resource(Faults {
        scripted,
        ..default()
    });
    // ANCHOR: controllers
    match controller.as_str() {
        "node" => {
            add_cell_node(&mut app, &CellNodeLink::Sim, 1.0, &watchdog_hold)
                .expect("the node");
            let node = &app.world().resource::<SimulatedCellNode>().0;
            let switch = node.silence_switch();
            app.insert_resource(SilenceSwitch(Some(Box::new(switch))));
        }
        "twin" => {
            app.add_systems(
                OnEnter(AppState::Ready),
                |mut config: ResMut<LineConfig>| {
                    config.cell_control = CellControl::Twin;
                },
            );
        }
        "modbus" => {
            let options = ProtocolOptions {
                modbus: Some("0.0.0.0:5020".parse().expect("an address")),
                modbus_watchdog_s: Some(1.0),
                hold_s: Some(0.1),
                watchdog_hold,
                ..default()
            };
            add_protocols(&mut app, &options, PLANT).expect("the server binds");
        }
        other => panic!("unknown controller {other}"),
    }
    // ANCHOR_END: controllers
    if !app.is_plugin_added::<EguiPlugin>() {
        app.add_plugins(EguiPlugin::default());
    }
    app.init_resource::<PanelData>()
        .add_systems(Update, (fault_keys, apply_requests, gather_panel).chain())
        .add_systems(
            EguiPrimaryContextPass,
            cell_panel.run_if(in_state(AppState::Ready)),
        );
    app.run()
}

fn fault_keys(keys: Res<ButtonInput<KeyCode>>, mut faults: ResMut<Faults>) {
    for (key, _, fault) in FAULTS {
        if keys.just_pressed(key) {
            faults.requests.push(Request::Toggle(fault));
        }
    }
    if keys.just_pressed(KeyCode::Digit0) {
        faults.requests.push(Request::RepairAll);
    }
    if keys.just_pressed(KeyCode::KeyR) {
        faults.requests.push(Request::Reset);
    }
}

/// Applies what the keys, the panel and the script asked for.
fn apply_requests(world: &mut World) {
    let now = run_time_s(world);
    let mut faults = world.resource_mut::<Faults>();
    if let Some((fault, at_s)) = faults.scripted
        && now >= at_s
    {
        faults.scripted = None;
        faults.requests.push(Request::Toggle(fault));
    }
    let requests = std::mem::take(&mut faults.requests);
    for request in requests {
        match request {
            Request::Toggle(fault) => {
                let mut faults = world.resource_mut::<Faults>();
                let on = !faults.active.contains(&fault);
                faults.active.retain(|f| *f != fault);
                if on {
                    faults.active.push(fault);
                }
                inject(world, fault, on);
            }
            Request::RepairAll => {
                let active = std::mem::take(&mut world.resource_mut::<Faults>().active);
                for fault in active {
                    inject(world, fault, false);
                }
            }
            Request::Reset => press_reset(world),
        }
    }
}

/// What the panel shows about who runs the cell.
fn who_runs(world: &mut World, controller: &str) -> String {
    match controller {
        "node" => {
            let status = world
                .get_resource::<SimulatedCellNode>()
                .and_then(|n| n.0.status());
            let step = match status {
                Some(s) => match s.cause {
                    Some(Cause::TimedOut(step)) => {
                        format!("Fault ({step:?} timed out)")
                    }
                    Some(Cause::InputsLost) => "Fault (inputs lost)".to_string(),
                    None => format!("{:?}", s.step),
                },
                None => "starting".to_string(),
            };
            format!("the ESP32's logic, in the loop: {step}")
        }
        "twin" => {
            let mut sequences = world.query::<&Sequence>();
            match sequences.iter(world).next() {
                Some(s) => match s.fault {
                    Some(step) => {
                        format!("the twin's sequence: Fault ({step:?} timed out)")
                    }
                    None => format!("the twin's sequence: {:?}", s.step),
                },
                None => "the twin's sequence".to_string(),
            }
        }
        _ => "a Modbus client at 0.0.0.0:5020".to_string(),
    }
}

// ANCHOR: panel
/// What the panel shows, gathered from the world each frame.
#[derive(Resource, Default)]
struct PanelData {
    now_s: f64,
    runs: String,
    cell: Option<CellState>,
    stuck: Vec<&'static str>,
    log: CellLog,
    lost: u32,
}

fn gather_panel(world: &mut World) {
    let controller = world.resource::<Controller>().0.clone();
    let data = PanelData {
        now_s: run_time_s(world),
        runs: who_runs(world, &controller),
        cell: CellState::of(world),
        stuck: stuck_switches(world),
        log: world.resource::<CellLog>().clone(),
        lost: world.resource::<Lost>().count(),
    };
    world.insert_resource(data);
}

/// The cell's I/O as its controller sees it, its counts, and the faults.
fn cell_panel(
    mut contexts: EguiContexts,
    data: Res<PanelData>,
    mut faults: ResMut<Faults>,
) -> Result {
    let Some(cell) = data.cell else {
        return Ok(());
    };
    let ctx = contexts.ctx_mut()?;
    let mut requests = Vec::new();
    egui::Window::new("Robot cell")
        .anchor(egui::Align2::RIGHT_TOP, [-10.0, 96.0])
        .resizable(false)
        .show(ctx, |ui| {
            ui.label(format!("{:.0} s, run by {}", data.now_s, data.runs));
            ui.separator();
            let switches = [
                ("part at pick", cell.part_at_pick, "part_at_pick"),
                ("place occupied", cell.place_occupied, "place_occupied"),
                ("quill up", cell.quill_up, "quill_up"),
                ("quill down", cell.quill_down, "quill_down"),
                ("vacuum", cell.vacuum, "vacuum"),
            ];
            egui::Grid::new("io").num_columns(2).show(ui, |ui| {
                for (label, on, name) in switches {
                    ui.label(label);
                    let text = if on { "on" } else { "off" };
                    let stuck = if data.stuck.contains(&name) {
                        " (stuck)"
                    } else {
                        ""
                    };
                    ui.colored_label(color(on), format!("{text}{stuck}"));
                    ui.end_row();
                }
                ui.label("arm");
                ui.label(format!(
                    "sent to {}, at {}",
                    place(cell.arm),
                    place(cell.arm_at)
                ));
                ui.end_row();
                for (label, on) in [
                    ("quill valve", cell.quill),
                    ("vacuum valve", cell.vacuum_valve),
                ] {
                    ui.label(label);
                    ui.colored_label(color(on), if on { "on" } else { "off" });
                    ui.end_row();
                }
            });
            ui.separator();
            let last = data.log.cycles_s(0.0).last().copied();
            ui.label(format!(
                "{} gripped, {} packed, {} lost; last cycle {}",
                data.log.grips_s.len(),
                data.log.packed,
                data.lost,
                last.map_or("-".to_string(), |s| format!("{s:.1} s")),
            ));
            ui.separator();
            ui.label("Faults on purpose:");
            for (_, label, fault) in FAULTS {
                let mut on = faults.active.contains(&fault);
                if ui.checkbox(&mut on, label).changed() {
                    requests.push(Request::Toggle(fault));
                }
            }
            ui.horizontal(|ui| {
                if ui.button("Repair all").clicked() {
                    requests.push(Request::RepairAll);
                }
                if ui.button("Reset").clicked() {
                    requests.push(Request::Reset);
                }
            });
        });
    faults.requests.extend(requests);
    Ok(())
}
// ANCHOR_END: panel

fn color(on: bool) -> egui::Color32 {
    if on {
        egui::Color32::from_rgb(110, 200, 140)
    } else {
        egui::Color32::from_rgb(150, 150, 150)
    }
}

fn place(at: f64) -> &'static str {
    match at {
        x if x == position::HOME => "home",
        x if x == position::PICK => "pick",
        x if x == position::PLACE => "place",
        x if x == position::MOVING => "moving",
        _ => "?",
    }
}

/// The cell's switches that are stuck, by name.
fn stuck_switches(world: &mut World) -> Vec<&'static str> {
    let names = [
        "part_at_pick",
        "place_occupied",
        "quill_up",
        "quill_down",
        "vacuum",
    ];
    let mut cells = world.query::<&PickPlaceCell>();
    if cells.iter(world).next().is_none() {
        return Vec::new();
    }
    let index = world.resource::<SignalIndex>();
    names
        .into_iter()
        .filter(|name| {
            index
                .tag(&format!("cell.{name}"))
                .is_some_and(|e| world.get::<StuckAt>(e).is_some())
        })
        .collect()
}
