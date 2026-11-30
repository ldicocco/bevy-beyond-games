//! A small production cell to inspect: an infeed conveyor, an oven, a
//! transfer conveyor and a press. Parts ride the infeed, bake in the oven
//! once it is hot enough, ride the transfer conveyor and are pressed.
//!
//! The model knows nothing about egui or inspectors. Every type derives
//! `Reflect`, as any model should (Volume 1, Chapter 15); the
//! `registration` module teaches the inspector about them, as a tool does
//! for a model crate it does not own. `CellSpeed` is the exception that
//! shows the derive.

use bevy::prelude::*;
#[cfg(feature = "inspector")]
use bevy_inspector_egui::{inspector_options::std_options::NumberDisplay, prelude::*};

// ANCHOR: celsius
/// A temperature in degrees Celsius. The newtype gives the unit a type of
/// its own, so a tool can show it wherever a temperature appears.
#[derive(Reflect, Clone, Copy, Debug, Default, PartialEq, PartialOrd)]
#[reflect(Default, Debug, PartialEq)]
pub struct Celsius(pub f32);
// ANCHOR_END: celsius

// ANCHOR: oven
/// The oven's settings: what an operator chose. Only users change them.
#[derive(Component, Reflect, Clone, Debug)]
#[reflect(Component)]
pub struct Oven {
    /// The chamber temperature the heater holds.
    pub setpoint: Celsius,
    /// How the heater approaches the setpoint.
    pub heating: Heating,
    /// How long a part stays in the hot chamber, in seconds.
    pub bake_s: f32,
}

#[derive(Reflect, Clone, Copy, Debug, Default, PartialEq)]
#[reflect(Default)]
pub enum Heating {
    Off,
    #[default]
    Full,
    /// Heat up by at most this many degrees per minute.
    Ramp {
        c_per_min: f32,
    },
}

/// What the oven measures. The simulation writes it in every tick.
#[derive(Component, Reflect, Clone, Debug, Default)]
#[reflect(Component)]
pub struct OvenTemperature {
    /// The temperature in the chamber.
    pub chamber: Celsius,
    /// Heater power, in kilowatts.
    pub heater_kw: f32,
    /// The controller's integral term: internal state, not a measurement.
    /// `ignore` hides it from reflection, and so from every inspector.
    #[reflect(ignore)]
    pub integral: f32,
}
// ANCHOR_END: oven

/// The press's settings.
#[derive(Component, Reflect, Clone, Debug)]
#[reflect(Component)]
pub struct Press {
    /// Pressing force, in kilonewtons.
    pub force_kn: f32,
    /// Seconds per stroke.
    pub cycle_s: f32,
}

/// A belt that carries parts from one end to the other, in order.
#[derive(Component, Reflect, Clone, Debug)]
#[reflect(Component)]
pub struct Conveyor {
    /// Belt speed, in meters per second.
    pub speed_m_s: f32,
    /// Belt length, in meters.
    pub length_m: f32,
    /// The gap the belt keeps between parts, in meters.
    pub spacing_m: f32,
}

// ANCHOR: references
/// Where a machine takes its parts from, and where it puts them.
#[derive(Component, Reflect, Clone, Debug)]
#[reflect(Component)]
pub struct Routing {
    pub input: Entity,
    pub output: Option<Entity>,
}

/// The part a machine is working on, and how long it still needs.
#[derive(Component, Reflect, Clone, Debug, Default)]
#[reflect(Component)]
pub struct WorkSlot {
    pub part: Option<Entity>,
    pub remaining_s: f32,
}
// ANCHOR_END: references

// ANCHOR: state_stats
/// What a machine is doing. The simulation decides; nobody else should.
#[derive(Component, Reflect, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[reflect(Component, Default)]
pub enum MachineState {
    #[default]
    Starved,
    Heating,
    Running,
    Blocked,
}

/// Counters the simulation keeps for each machine.
#[derive(Component, Reflect, Clone, Debug, Default)]
#[reflect(Component)]
pub struct MachineStats {
    pub parts_done: u32,
    pub busy_s: f32,
    pub starved_s: f32,
    pub blocked_s: f32,
}

impl MachineStats {
    /// The share of time the machine worked: a method, not a field, so no
    /// reflection-based tool can show it.
    pub fn utilization(&self) -> f32 {
        let total = self.busy_s + self.starved_s + self.blocked_s;
        if total > 0.0 {
            self.busy_s / total
        } else {
            0.0
        }
    }
}
// ANCHOR_END: state_stats

/// Where the view draws a machine or a belt: its left end along the line,
/// in meters.
#[derive(Component, Reflect, Clone, Copy, Debug)]
#[reflect(Component)]
pub struct Placement {
    pub x_m: f32,
}

/// How long a machine is along the line, in meters.
pub const MACHINE_LENGTH_M: f32 = 2.0;

// ANCHOR: parts
/// A part, numbered in the order it entered the cell.
#[derive(Component, Reflect, Clone, Copy, Debug)]
#[reflect(Component)]
pub struct Part {
    pub serial: u32,
}

/// The conveyor a part rides on: a relationship (Volume 1, Chapter 8).
#[derive(Component, Reflect, Debug)]
#[reflect(Component)]
#[relationship(relationship_target = Load)]
pub struct OnConveyor(pub Entity);

/// The parts on a conveyor, from the first to arrive to the last.
#[derive(Component, Reflect, Debug, Default)]
#[reflect(Component)]
#[relationship_target(relationship = OnConveyor)]
pub struct Load(Vec<Entity>);

/// How far a part has traveled along its conveyor, in meters.
#[derive(Component, Reflect, Clone, Copy, Debug, Default)]
#[reflect(Component)]
pub struct Travel {
    pub position_m: f32,
}

/// The infeed's part source. It does not derive `Reflect`, so the
/// inspector can name it but not show it.
#[derive(Component)]
pub struct PartSource {
    pub every_s: f32,
    pub next_in_s: f32,
    pub next_serial: u32,
}
// ANCHOR_END: parts

// ANCHOR: resources
/// How fast the cell runs: simulated seconds per real second.
#[derive(Resource, Reflect, Clone, Debug)]
#[reflect(Resource)]
#[cfg_attr(
    feature = "inspector",
    derive(InspectorOptions),
    reflect(InspectorOptions)
)]
pub struct CellSpeed {
    #[cfg_attr(
        feature = "inspector",
        inspector(min = 0.0, max = 8.0, display = NumberDisplay::Slider)
    )]
    pub factor: f32,
}

/// Whether the cell runs. A state, so systems can be switched on and off
/// with it (Volume 1, Chapter 6).
#[derive(States, Reflect, Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum RunState {
    #[default]
    Running,
    Paused,
}
// ANCHOR_END: resources

// ANCHOR: setpoint_writes
/// Setpoints sent to the oven's controller. In a real cell, every change of
/// `Oven` is a write to a device (Volume 2, Chapter 13), so a change that
/// nobody made is a write that should not happen.
#[derive(Resource, Default, Debug)]
pub struct SetpointWrites {
    pub count: u32,
    pub last: Option<Celsius>,
}

fn send_setpoints(
    ovens: Query<&Oven, Changed<Oven>>,
    mut writes: ResMut<SetpointWrites>,
) {
    for oven in &ovens {
        writes.count += 1;
        writes.last = Some(oven.setpoint);
    }
}
// ANCHOR_END: setpoint_writes

/// The model and its simulation. Needs `StatesPlugin` (part of
/// `DefaultPlugins`).
pub struct CellPlugin;

impl Plugin for CellPlugin {
    fn build(&self, app: &mut App) {
        app.init_state::<RunState>()
            .insert_resource(CellSpeed { factor: 1.0 })
            .init_resource::<SetpointWrites>()
            .add_systems(Startup, spawn_cell)
            .add_systems(
                Update,
                (
                    apply_speed.run_if(resource_changed::<CellSpeed>),
                    send_setpoints,
                ),
            )
            .add_systems(OnEnter(RunState::Paused), pause)
            .add_systems(OnExit(RunState::Paused), unpause)
            .add_systems(
                FixedUpdate,
                (
                    feed_parts,
                    move_parts,
                    load_machines,
                    heat_ovens,
                    work,
                    unload_machines,
                    count_time,
                )
                    .chain()
                    .run_if(in_state(RunState::Running)),
            );
    }
}

fn apply_speed(speed: Res<CellSpeed>, mut time: ResMut<Time<Virtual>>) {
    time.set_relative_speed(speed.factor.max(0.0));
}

fn pause(mut time: ResMut<Time<Virtual>>) {
    time.pause();
}

fn unpause(mut time: ResMut<Time<Virtual>>) {
    time.unpause();
}

const INFEED_LENGTH_M: f32 = 4.0;
const TRANSFER_LENGTH_M: f32 = 3.0;

/// The cell, left to right: infeed, oven, transfer, press.
pub fn spawn_cell(mut commands: Commands) {
    let infeed = commands
        .spawn((
            Name::new("Infeed"),
            Conveyor {
                speed_m_s: 0.4,
                length_m: INFEED_LENGTH_M,
                spacing_m: 0.7,
            },
            Placement { x_m: -7.5 },
            PartSource {
                every_s: 4.0,
                next_in_s: 0.0,
                next_serial: 1,
            },
        ))
        .id();
    let transfer = commands
        .spawn((
            Name::new("Transfer"),
            Conveyor {
                speed_m_s: 0.5,
                length_m: TRANSFER_LENGTH_M,
                spacing_m: 0.7,
            },
            Placement { x_m: -1.5 },
        ))
        .id();
    commands.spawn((
        Name::new("Oven"),
        Oven {
            setpoint: Celsius(180.0),
            heating: Heating::Full,
            bake_s: 6.0,
        },
        OvenTemperature {
            chamber: Celsius(160.0),
            ..default()
        },
        Routing {
            input: infeed,
            output: Some(transfer),
        },
        machine_parts(-3.5),
    ));
    commands.spawn((
        Name::new("Press"),
        Press {
            force_kn: 250.0,
            cycle_s: 3.0,
        },
        Routing {
            input: transfer,
            output: None,
        },
        machine_parts(1.5),
    ));
}

fn machine_parts(x_m: f32) -> impl Bundle {
    (
        WorkSlot::default(),
        MachineState::default(),
        MachineStats::default(),
        Placement { x_m },
    )
}

/// A new part on the infeed every few seconds, if the belt has room.
fn feed_parts(
    time: Res<Time>,
    mut sources: Query<(Entity, &mut PartSource, &Conveyor, Option<&Load>)>,
    travel: Query<&Travel>,
    mut commands: Commands,
) {
    for (conveyor_entity, mut source, conveyor, load) in &mut sources {
        source.next_in_s -= time.delta_secs();
        let last_position = load
            .and_then(|load| load.0.last())
            .and_then(|&part| travel.get(part).ok())
            .map(|t| t.position_m);
        let room = last_position.is_none_or(|p| p >= conveyor.spacing_m);
        if source.next_in_s <= 0.0 && room {
            source.next_in_s = source.every_s;
            let serial = source.next_serial;
            source.next_serial += 1;
            commands.spawn((
                Name::new(format!("Part {serial:04}")),
                Part { serial },
                OnConveyor(conveyor_entity),
                Travel::default(),
            ));
        }
    }
}

/// Parts move with the belt, and queue behind each other at its end.
fn move_parts(
    time: Res<Time>,
    conveyors: Query<(&Conveyor, &Load)>,
    mut travel: Query<&mut Travel>,
) {
    for (conveyor, load) in &conveyors {
        // The first part may go to the end; each other part stops one
        // spacing behind the part ahead of it.
        let mut limit = conveyor.length_m;
        for &part in &load.0 {
            if let Ok(mut t) = travel.get_mut(part) {
                let moved = t.position_m + conveyor.speed_m_s * time.delta_secs();
                t.position_m = moved.min(limit).max(t.position_m);
                limit = t.position_m - conveyor.spacing_m;
            }
        }
    }
}

/// An empty machine takes the part waiting at the end of its input belt.
fn load_machines(
    mut machines: Query<(&Routing, &mut WorkSlot, Option<&Oven>, Option<&Press>)>,
    conveyors: Query<(&Conveyor, &Load)>,
    travel: Query<&Travel>,
    mut commands: Commands,
) {
    for (routing, mut slot, oven, press) in &mut machines {
        if slot.part.is_some() {
            continue;
        }
        let Ok((conveyor, load)) = conveyors.get(routing.input) else {
            continue;
        };
        let Some(&first) = load.0.first() else {
            continue;
        };
        if travel
            .get(first)
            .is_ok_and(|t| t.position_m >= conveyor.length_m)
        {
            commands.entity(first).remove::<(OnConveyor, Travel)>();
            slot.part = Some(first);
            slot.remaining_s = match (oven, press) {
                (Some(oven), _) => oven.bake_s,
                (_, Some(press)) => press.cycle_s,
                _ => 1.0,
            };
        }
    }
}

// ANCHOR: heat_ovens
/// A PI controller drives the heater toward the setpoint; the chamber loses
/// heat to the hall. The oven's settings are only read here.
fn heat_ovens(time: Res<Time>, mut ovens: Query<(&Oven, &mut OvenTemperature)>) {
    const AMBIENT_C: f32 = 22.0;
    const MAX_KW: f32 = 30.0;
    let dt = time.delta_secs();
    for (oven, mut temperature) in &mut ovens {
        let error = oven.setpoint.0 - temperature.chamber.0;
        let demand = match oven.heating {
            Heating::Off => 0.0,
            Heating::Full => 1.5 * error + temperature.integral,
            Heating::Ramp { c_per_min } => {
                1.5 * error.min(c_per_min / 6.0) + temperature.integral
            }
        };
        let power = demand.clamp(0.0, MAX_KW);
        if power > 0.0 && power < MAX_KW {
            temperature.integral += 0.05 * error * dt;
        }
        temperature.heater_kw = power;
        let loss = 0.02 * (temperature.chamber.0 - AMBIENT_C);
        temperature.chamber.0 += (0.15 * power - loss) * dt;
    }
}
// ANCHOR_END: heat_ovens

/// Machines work on their part; the oven only while it is within 10 degrees
/// of its setpoint.
fn work(
    time: Res<Time>,
    mut machines: Query<(&mut WorkSlot, Option<(&Oven, &OvenTemperature)>)>,
) {
    for (mut slot, oven) in &mut machines {
        let hot =
            oven.is_none_or(|(oven, t)| (t.chamber.0 - oven.setpoint.0).abs() <= 10.0);
        if slot.part.is_some() && slot.remaining_s > 0.0 && hot {
            slot.remaining_s -= time.delta_secs();
        }
    }
}

/// A finished part goes onto the output belt, if it has room, or leaves the
/// cell after the press.
fn unload_machines(
    mut machines: Query<(&Routing, &mut WorkSlot, &mut MachineStats)>,
    conveyors: Query<(&Conveyor, Option<&Load>)>,
    travel: Query<&Travel>,
    mut commands: Commands,
) {
    for (routing, mut slot, mut stats) in &mut machines {
        let Some(part) = slot.part else { continue };
        if slot.remaining_s > 0.0 {
            continue;
        }
        match routing.output {
            Some(output) => {
                let Ok((conveyor, load)) = conveyors.get(output) else {
                    continue;
                };
                let last = load
                    .and_then(|load| load.0.last())
                    .and_then(|&p| travel.get(p).ok());
                if last.is_none_or(|t| t.position_m >= conveyor.spacing_m) {
                    commands
                        .entity(part)
                        .insert((OnConveyor(output), Travel::default()));
                    slot.part = None;
                    stats.parts_done += 1;
                }
            }
            None => {
                commands.entity(part).despawn();
                slot.part = None;
                stats.parts_done += 1;
            }
        }
    }
}

/// A machine's slot, state and statistics, and its oven if it is one.
type MachineClock = (
    &'static WorkSlot,
    &'static mut MachineState,
    &'static mut MachineStats,
    Option<(&'static Oven, &'static OvenTemperature)>,
);

/// Each machine's state, and the time it spent in it.
fn count_time(time: Res<Time>, mut machines: Query<MachineClock>) {
    let dt = time.delta_secs();
    for (slot, mut state, mut stats, oven) in &mut machines {
        let cold =
            oven.is_some_and(|(oven, t)| (t.chamber.0 - oven.setpoint.0).abs() > 10.0);
        let new_state = match (slot.part, slot.remaining_s > 0.0) {
            (None, _) => MachineState::Starved,
            (Some(_), true) if cold => MachineState::Heating,
            (Some(_), true) => MachineState::Running,
            (Some(_), false) => MachineState::Blocked,
        };
        // Write only real changes, so `Changed<MachineState>` means something.
        state.set_if_neq(new_state);
        match new_state {
            MachineState::Running | MachineState::Heating => stats.busy_s += dt,
            MachineState::Starved => stats.starved_s += dt,
            MachineState::Blocked => stats.blocked_s += dt,
        }
    }
}
