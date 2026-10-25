//! The robot cell as remote I/O (Volume 2, Chapter 19). The line file's
//! `cell_control` decides who runs the cell's sequence: the twin (Chapter
//! 9), or a controller outside it, a PLC through a protocol server or an
//! ESP32 in the loop, which then reads the cell's sensors and writes its
//! actuators like any client. For that:
//!
//! - the cell's signals get protocol addresses, a Modbus block of their own
//!   ([`CELL_ADDRESSES`]);
//! - a cell under outside control has no [`Sequence`], since the twin cannot
//!   know in which step another controller is; it counts its grips at the
//!   cup instead ([`CupGrips`]), for the exit belt's gate;
//! - the operator's reset reaches whoever runs the cell: the twin's sequence
//!   as `ResetCell`, an outside controller as a button among its inputs
//!   ([`PressReset`]).

use bevy::prelude::*;
use twin2_core::prelude::*;
use twin2_signals::prelude::*;

use crate::cell::{PickPlaceCell, ResetCell, Sequence};
use crate::mechanisms::VacuumCup;
use crate::robot_cell::BuildCell;

// ANCHOR: addresses
/// The cell's points on Modbus: a block of their own after the standard
/// signals of up to eight stations (`di:0` to `di:63`). The encoders travel
/// as tenths of a degree, the arm's position as a signed number, -1 while
/// it moves. Reading an actuator's register gives its feedback and writing
/// it gives a command, as for the stations' coils (Chapter 13).
pub const CELL_ADDRESSES: [(&str, &str, f64); 11] = [
    ("part_at_pick", "di:64", 1.0),
    ("place_occupied", "di:65", 1.0),
    ("quill_up", "di:66", 1.0),
    ("quill_down", "di:67", 1.0),
    ("vacuum", "di:68", 1.0),
    // The operator's reset button, under outside control only.
    ("reset", "di:69", 1.0),
    ("shoulder", "ir:64:i16", 0.1),
    ("elbow", "ir:65:i16", 0.1),
    ("quill", "coil:64", 1.0),
    ("vacuum_valve", "coil:65", 1.0),
    ("arm", "hr:64:i16", 1.0),
];

/// The address and scale of the cell's signal `name` (without its prefix).
pub fn cell_address(name: &str) -> Option<(&'static str, f64)> {
    let (_, address, scale) = CELL_ADDRESSES.iter().find(|(n, ..)| *n == name)?;
    Some((address, *scale))
}
// ANCHOR_END: addresses

/// The cell's actuators: what an outside controller writes.
pub const CELL_ACTUATORS: [&str; 3] = ["arm", "quill", "vacuum_valve"];

/// On a cell under outside control: the operator's reset button, a sensor
/// among the controller's inputs.
#[derive(Component, Debug, Clone, Copy)]
pub struct CellButton {
    pub reset: Entity,
}

/// On a cell: the parts its cup has gripped, counted at the cup, whoever
/// runs the sequence.
#[derive(Component, Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct CupGrips {
    pub count: u32,
    holding: bool,
}

// ANCHOR: press_reset
/// An operator presses the cell's reset button, after clearing a fault's
/// cause. The twin's sequence takes it as `ResetCell` (Chapter 9); an
/// outside controller sees its button input go on for half a second.
#[derive(EntityEvent, Debug, Clone)]
pub struct PressReset {
    pub entity: Entity,
}

/// How long the button stays pressed, in simulated seconds: longer than a
/// few polls of any controller that reads it.
pub const PRESS_S: f64 = 0.5;
// ANCHOR_END: press_reset

/// On the reset button's signal while it is pressed: until when.
#[derive(Component, Debug, Clone, Copy)]
struct PressedUntil(f64);

/// The cell as remote I/O. `RobotCellPlugin` adds it.
pub struct CellIoPlugin;

impl Plugin for CellIoPlugin {
    fn build(&self, app: &mut App) {
        app.add_observer(press_reset).add_systems(
            FixedUpdate,
            (
                (hand_over_cell, address_cell_signals)
                    .chain()
                    .after(BuildCell)
                    .before(TwinSignalsSync)
                    .run_if(in_state(AppState::Ready)),
                (count_grips, release_buttons)
                    .before(SimSystems::Transfer)
                    .run_if(in_state(SimState::Running)),
            ),
        );
    }
}

/// A cell, whether the twin runs it, and its reset button if any.
type CellHands = (
    Entity,
    &'static Name,
    Has<Sequence>,
    Option<&'static CellButton>,
);

// ANCHOR: hand_over
/// Follows the line file's `cell_control`, also while the twin runs. A
/// cell the twin runs has its `Sequence`; a cell under outside control has
/// none, and a reset button instead. Its actuators keep the last commands
/// they received until the new controller writes its own.
fn hand_over_cell(
    mut commands: Commands,
    config: Res<LineConfig>,
    sources: Res<TwinSources>,
    cells: Query<CellHands, With<PickPlaceCell>>,
) {
    let outside = config.cell_control == CellControl::External;
    for (cell, name, twin_runs, button) in &cells {
        match (outside, twin_runs) {
            (true, true) => {
                commands.entity(cell).remove::<Sequence>();
                if button.is_none() {
                    let reset = spawn_reset_button(
                        &mut commands,
                        name,
                        cell,
                        sources.simulation,
                        config.seed,
                    );
                    commands.entity(cell).insert(CellButton { reset });
                }
            }
            (false, false) => {
                commands.entity(cell).insert(Sequence::default());
                if let Some(button) = button {
                    commands.entity(button.reset).try_despawn();
                    commands.entity(cell).remove::<CellButton>();
                }
            }
            _ => {}
        }
    }
}
// ANCHOR_END: hand_over

/// The reset button: a sensor on the cell, fed by the simulation.
fn spawn_reset_button(
    commands: &mut Commands,
    cell_name: &Name,
    cell: Entity,
    source: Entity,
    run_seed: u64,
) -> Entity {
    let (address, scale) = cell_address("reset").expect("listed");
    let signal = Signal {
        tag: format!("{cell_name}.reset"),
        kind: SignalKind::Sensor,
        value: ValueKind::Bool,
        unit: "bool".to_string(),
        address: address.to_string(),
        scale,
        offset: 0.0,
        period_s: None,
        timeout_s: None,
        deadband: 0.0,
        low: None,
        high: None,
    };
    let entity = spawn_signal(commands, &signal, cell, source);
    let off = Value::Bool(false);
    commands.entity(entity).insert(simulated(
        run_seed,
        &signal.tag,
        off,
        Imperfections::IDEAL,
    ));
    entity
}

/// Gives the cell's signals their Modbus addresses when the cell is built.
/// A `Signal` is immutable: a changed one is inserted anew, which keeps the
/// signal index in step.
fn address_cell_signals(
    mut commands: Commands,
    cells: Query<(&Name, &PickPlaceCell), Added<PickPlaceCell>>,
    signals: Query<&Signal>,
) {
    for (name, cell) in &cells {
        for entity in cell.signals.all() {
            let Ok(signal) = signals.get(entity) else {
                continue;
            };
            let local = signal.tag.strip_prefix(&format!("{name}.")).unwrap_or("");
            if let Some((address, scale)) = cell_address(local)
                && signal.address.is_empty()
            {
                commands.entity(entity).insert(Signal {
                    address: address.to_string(),
                    scale,
                    ..signal.clone()
                });
            }
        }
    }
}

/// Counts the parts the cup has gripped: a grip begins when it holds a part
/// it did not hold at the last step.
fn count_grips(
    mut commands: Commands,
    mut cells: Query<(Entity, &PickPlaceCell, Option<&mut CupGrips>)>,
    cups: Query<&VacuumCup>,
) {
    for (entity, cell, grips) in &mut cells {
        let holding = cups.get(cell.bodies.cup).is_ok_and(|c| c.held.is_some());
        match grips {
            Some(mut grips) => {
                if holding && !grips.holding {
                    grips.count += 1;
                }
                grips.holding = holding;
            }
            None => {
                commands.entity(entity).insert(CupGrips {
                    count: u32::from(holding),
                    holding,
                });
            }
        }
    }
}

// ANCHOR: press_reset_observer
/// Routes the operator's reset to whoever runs the cell.
fn press_reset(
    press: On<PressReset>,
    cells: Query<(Has<Sequence>, Option<&CellButton>)>,
    clock: Res<SignalClock>,
    mut truths: Query<&mut TrueValue>,
    mut commands: Commands,
) {
    let Ok((twin_runs, button)) = cells.get(press.entity) else {
        return;
    };
    if twin_runs {
        commands.trigger(ResetCell {
            entity: press.entity,
        });
    } else if let Some(button) = button
        && let Ok(mut truth) = truths.get_mut(button.reset)
    {
        truth.0 = Value::Bool(true);
        let until = clock.now_s + PRESS_S;
        commands.entity(button.reset).insert(PressedUntil(until));
    }
}
// ANCHOR_END: press_reset_observer

/// Lets go of the button once it has been pressed long enough.
fn release_buttons(
    clock: Res<SignalClock>,
    mut buttons: Query<(Entity, &PressedUntil, &mut TrueValue)>,
    mut commands: Commands,
) {
    for (entity, until, mut truth) in &mut buttons {
        if clock.now_s >= until.0 {
            truth.0 = Value::Bool(false);
            commands.entity(entity).remove::<PressedUntil>();
        }
    }
}
