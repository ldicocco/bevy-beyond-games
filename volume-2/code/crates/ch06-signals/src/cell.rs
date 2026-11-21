//! The chapter's cell: a belt that carries parts through a curing oven.
//!
//! Two light barriers watch the belt's entry and exit, an encoder counts
//! the belt's travel, and a temperature transmitter measures the oven. A
//! drive moves the belt at a commanded speed, and a heater (through a
//! contactor) heats the oven. The model below is the *plant*; it never
//! looks at readings or commands, only at what reaches its actuators and
//! what its sensors would see if they were perfect.

use bevy::prelude::*;
use bevy_common_assets::csv::LoadedCsv;
use bevy_rand::prelude::ChaCha8Rng;
use rand_distr::{Distribution, Exp};
use twin2_signals::prelude::*;
use twin2_signals::seeds::stream_rng;

/// Every stream of the cell is keyed on this run seed (Chapter 2).
pub const RUN_SEED: u64 = 7;
/// One step of the cell's simulation, in seconds.
pub const STEP_S: f64 = 0.05;

const BELT_LENGTH_M: f64 = 3.0;
const ENTRY_BARRIER_M: f64 = 0.2;
const EXIT_BARRIER_M: f64 = 2.8;
const PART_LENGTH_M: f64 = 0.25;
const BELT_ACCELERATION: f64 = 0.4; // m/s^2
const COUNTS_PER_M: f64 = 1000.0;
const AMBIENT_C: f64 = 20.0;
/// Where the oven would settle with the heater on.
const HEATED_C: f64 = 250.0;
const OVEN_TIME_CONSTANT_S: f64 = 15.0;
const MEAN_PART_GAP_S: f64 = 4.0;

/// The thermostat keeps the oven between these, and the belt runs at
/// this speed unless the oven is over its limit.
pub const HEATER_ON_BELOW_C: f64 = 178.0;
pub const HEATER_OFF_ABOVE_C: f64 = 182.0;
pub const BELT_SPEED: f64 = 0.5;

// ANCHOR: plant
/// The equipment entity the cell's signals are mounted on.
#[derive(Component)]
pub struct Cell;

/// The plant's state: what is really happening in the cell.
#[derive(Component, Debug, Clone)]
pub struct CellPlant {
    pub belt_speed: f64,
    pub belt_travel_m: f64,
    /// Where the front edge of each part on the belt is, in meters.
    pub parts: Vec<f64>,
    pub until_next_part_s: f64,
    pub oven_c: f64,
    pub contactor_closed: bool,
    /// A fault: the contactor's contacts have welded shut.
    pub welded: bool,
    pub parts_done: u32,
}

/// When parts arrive at the belt: the plant's own stream.
#[derive(Component, Deref, DerefMut)]
pub struct PartsRng(pub ChaCha8Rng);
// ANCHOR_END: plant

/// The cell's signals by role, and the source that feeds them.
#[derive(Resource, Clone, Copy, Debug)]
pub struct CellSignals {
    pub cell: Entity,
    pub simulation: Entity,
    pub entry_barrier: Entity,
    pub exit_barrier: Entity,
    pub belt_encoder: Entity,
    pub oven_temp: Entity,
    pub belt_drive: Entity,
    pub heater: Entity,
}

impl CellSignals {
    /// The six signals, sensors first, in the tag map's order.
    pub fn all(&self) -> [Entity; 6] {
        [
            self.entry_barrier,
            self.exit_barrier,
            self.belt_encoder,
            self.oven_temp,
            self.belt_drive,
            self.heater,
        ]
    }
}

/// Set by the oven's high limit, cleared when the oven is back below it.
#[derive(Resource, Default, Debug, Clone, Copy, PartialEq)]
pub struct OverTemperature(pub bool);

#[derive(Resource)]
struct TagMapFile(Handle<LoadedCsv<TagRow>>);

// ANCHOR: imperfections
/// How each simulated sensor of the cell falls short of perfect.
fn imperfections(tag: &str) -> Imperfections {
    match tag {
        // An encoder counts whole millimeters.
        "cell.belt_encoder" => Imperfections {
            resolution: 1.0,
            ..Imperfections::IDEAL
        },
        // A transmitter with a filter: noisy, coarse, half a second late,
        // and it loses one sample in fifty.
        "cell.oven_temp" => Imperfections {
            noise_sd: 0.3,
            resolution: 0.1,
            delay_s: 0.5,
            dropout: 0.02,
            ..Imperfections::IDEAL
        },
        // The drive reports its speed in mm/s, with a little ripple.
        "cell.belt_drive" => Imperfections {
            noise_sd: 0.002,
            resolution: 0.001,
            ..Imperfections::IDEAL
        },
        // Barriers and the contactor's auxiliary contact are clean switches.
        _ => Imperfections::IDEAL,
    }
}
// ANCHOR_END: imperfections

/// The cell: its plant, its signals from `cell.tags.csv`, the simulation as
/// their source, and a small controller. Needs `SignalsPlugin`,
/// `SimulationSourcePlugin`, `TagMapPlugin` and an `AssetPlugin`.
pub struct CellPlugin;

impl Plugin for CellPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<OverTemperature>()
            .insert_resource(Time::<Fixed>::from_seconds(STEP_S))
            .add_systems(Startup, load_tag_map)
            .add_systems(
                Update,
                spawn_cell.run_if(not(resource_exists::<CellSignals>)),
            )
            .add_systems(
                FixedUpdate,
                (
                    plant_step.before(SignalSystems::Acquire),
                    control_cell.in_set(SignalSystems::Control),
                )
                    .run_if(resource_exists::<CellSignals>),
            );
    }
}

/// Starts loading the tag map, and stops the clock until the cell exists,
/// so that every run starts at simulated time 0.
fn load_tag_map(
    mut commands: Commands,
    assets: Res<AssetServer>,
    mut time: ResMut<Time<Virtual>>,
) {
    commands.insert_resource(TagMapFile(assets.load("cell.tags.csv")));
    time.pause();
}

// ANCHOR: spawn_cell
/// Once the tag map has loaded: checks it, spawns the cell and its signals
/// fed by the simulation, and starts the clock.
fn spawn_cell(
    mut commands: Commands,
    file: Res<TagMapFile>,
    files: Res<Assets<LoadedCsv<TagRow>>>,
    mut time: ResMut<Time<Virtual>>,
) -> Result {
    let Some(file) = files.get(&file.0) else {
        return Ok(()); // still loading
    };
    // ANCHOR: cell_signals
    let map = TagMap::new(&file.rows)?;
    let simulation = commands
        .spawn((Name::new("simulation"), SimulationSource))
        .id();
    let plant = CellPlant {
        belt_speed: 0.0,
        belt_travel_m: 0.0,
        parts: Vec::new(),
        until_next_part_s: 1.0,
        oven_c: AMBIENT_C,
        contactor_closed: false,
        welded: false,
        parts_done: 0,
    };
    let parts = PartsRng(stream_rng(RUN_SEED, "Cell", "parts"));
    let cell = commands.spawn((Name::new("Cell"), Cell, plant, parts)).id();
    let equipment = |name: &str| (name == "Cell").then_some(cell);
    let entities = spawn_signals(&mut commands, &map, equipment, simulation)?;

    // The simulated side of each signal: its true value and imperfections.
    for (signal, &entity) in map.signals.iter().zip(&entities) {
        let initial = match signal.tag.as_str() {
            "cell.oven_temp" => Value::Number(AMBIENT_C),
            _ => signal.value.zero(),
        };
        let sim = simulated(RUN_SEED, &signal.tag, initial, imperfections(&signal.tag));
        commands.entity(entity).insert(sim);
    }
    // ANCHOR_END: cell_signals
    let find = |tag: &str| -> Result<Entity> {
        let i = map.signals.iter().position(|s| s.tag == tag);
        Ok(entities[i.ok_or_else(|| format!("no signal `{tag}` in the tag map"))?])
    };
    let signals = CellSignals {
        cell,
        simulation,
        entry_barrier: find("cell.entry_barrier")?,
        exit_barrier: find("cell.exit_barrier")?,
        belt_encoder: find("cell.belt_encoder")?,
        oven_temp: find("cell.oven_temp")?,
        belt_drive: find("cell.belt_drive")?,
        heater: find("cell.heater")?,
    };
    // An entity observer: only the oven's limit matters to the controller.
    commands.entity(signals.oven_temp).observe(watch_oven_limit);
    commands.insert_resource(signals);
    time.unpause();
    Ok(())
}
// ANCHOR_END: spawn_cell

// ANCHOR: plant_step
/// One step of the plant. The actuators follow what reached them
/// (`Actuation`); the sensors' true values (`TrueValue`) follow the plant.
fn plant_step(
    time: Res<Time>,
    signals: Res<CellSignals>,
    mut cell: Query<(&mut CellPlant, &mut PartsRng)>,
    actuations: Query<&Actuation>,
    mut truths: Query<&mut TrueValue>,
) -> Result {
    let dt = time.delta_secs_f64();
    let (mut plant, mut rng) = cell.get_mut(signals.cell)?;
    let actuated = |entity| actuations.get(entity).ok().map(|a| a.0);

    // ANCHOR: plant_actuators
    // The drive ramps toward its commanded speed; the contactor follows
    // the heater command, unless it has welded shut.
    let speed = actuated(signals.belt_drive).and_then(|v| v.as_number());
    let step = BELT_ACCELERATION * dt;
    let target = speed.unwrap_or(0.0);
    plant.belt_speed += (target - plant.belt_speed).clamp(-step, step);
    let heater = actuated(signals.heater).and_then(|v| v.as_bool());
    plant.contactor_closed = heater.unwrap_or(false) || plant.welded;
    // ANCHOR_END: plant_actuators

    // Parts ride on the belt and leave at its end; new ones arrive at
    // random, when there is room at the start.
    let travel = plant.belt_speed * dt;
    plant.belt_travel_m += travel;
    plant.parts.iter_mut().for_each(|front| *front += travel);
    let before = plant.parts.len();
    plant
        .parts
        .retain(|&front| front - PART_LENGTH_M < BELT_LENGTH_M);
    plant.parts_done += (before - plant.parts.len()) as u32;
    plant.until_next_part_s -= dt;
    let room = plant.parts.last().is_none_or(|&f| f > 2.0 * PART_LENGTH_M);
    if plant.until_next_part_s <= 0.0 && room {
        plant.parts.push(0.0);
        let gap = Exp::new(1.0 / MEAN_PART_GAP_S)?.sample(&mut rng.0);
        plant.until_next_part_s = gap;
    }

    // The oven: first order toward the heater's equilibrium or ambient.
    let settle = if plant.contactor_closed {
        HEATED_C
    } else {
        AMBIENT_C
    };
    plant.oven_c += (settle - plant.oven_c) * dt / OVEN_TIME_CONSTANT_S;

    // ANCHOR: plant_truth
    // What perfect sensors would report.
    let covered = |x: f64| {
        plant
            .parts
            .iter()
            .any(|&f| f >= x && f - PART_LENGTH_M <= x)
    };
    let truth = [
        (signals.entry_barrier, Value::Bool(covered(ENTRY_BARRIER_M))),
        (signals.exit_barrier, Value::Bool(covered(EXIT_BARRIER_M))),
        (
            signals.belt_encoder,
            Value::Number(plant.belt_travel_m * COUNTS_PER_M),
        ),
        (signals.oven_temp, Value::Number(plant.oven_c)),
        (signals.belt_drive, Value::Number(plant.belt_speed)),
        (signals.heater, Value::Bool(plant.contactor_closed)),
    ];
    for (entity, value) in truth {
        truths.get_mut(entity)?.0 = value;
    }
    // ANCHOR_END: plant_truth
    Ok(())
}
// ANCHOR_END: plant_step

// ANCHOR: control
/// The cell's control logic: it reads readings and writes commands, and
/// knows nothing about the plant behind them.
fn control_cell(
    signals: Res<CellSignals>,
    over_temperature: Res<OverTemperature>,
    readings: Query<&Reading>,
    mut actuators: Query<&mut ActuatorCommand>,
) -> Result {
    let oven = readings.get(signals.oven_temp)?;
    let [mut heater, mut belt] =
        actuators.get_many_mut([signals.heater, signals.belt_drive])?;

    // A thermostat with hysteresis on the *measured* temperature. A value
    // that cannot be trusted turns the heater off: the safe side.
    let heating = heater.value.and_then(|v| v.as_bool()).unwrap_or(false);
    let on = match oven.value {
        Value::Number(t) if oven.quality.is_good() && !over_temperature.0 => {
            if t < HEATER_ON_BELOW_C {
                true
            } else if t > HEATER_OFF_ABOVE_C {
                false
            } else {
                heating
            }
        }
        _ => false,
    };
    heater.set(Value::Bool(on));

    // Parts must not ride through an oven that is too hot.
    let speed = if over_temperature.0 { 0.0 } else { BELT_SPEED };
    belt.set(Value::Number(speed));
    Ok(())
}

/// Observes the oven's signal only: its high limit sets the alarm.
fn watch_oven_limit(crossed: On<LimitCrossed>, mut alarm: ResMut<OverTemperature>) {
    if crossed.limit == Limit::High {
        alarm.0 = crossed.beyond;
    }
}
// ANCHOR_END: control

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use bevy::ecs::system::RunSystemOnce;
    use bevy::time::TimeUpdateStrategy;

    use super::*;

    const ON: Option<Value> = Some(Value::Bool(true));
    const OFF: Option<Value> = Some(Value::Bool(false));

    /// Signals by role, on fresh entities of `world`.
    fn signals(world: &mut World) -> CellSignals {
        let mut spawn = || world.spawn_empty().id();
        CellSignals {
            cell: spawn(),
            simulation: spawn(),
            entry_barrier: spawn(),
            exit_barrier: spawn(),
            belt_encoder: spawn(),
            oven_temp: spawn(),
            belt_drive: spawn(),
            heater: spawn(),
        }
    }

    fn commanded(world: &World, actuator: Entity) -> Option<Value> {
        world.get::<ActuatorCommand>(actuator)?.value
    }

    /// One pass of the controller: the heater's and the belt's commands,
    /// for an oven reading, the heater's last command and the alarm.
    fn control(
        oven_c: f64,
        quality: Quality,
        heating: Option<bool>,
        over_temperature: bool,
    ) -> (Option<Value>, Option<Value>) {
        let mut world = World::new();
        let signals = signals(&mut world);
        let mut heater = ActuatorCommand::default();
        if let Some(on) = heating {
            heater.set(Value::Bool(on));
        }
        world.entity_mut(signals.heater).insert(heater);
        world
            .entity_mut(signals.belt_drive)
            .insert(ActuatorCommand::default());
        world.entity_mut(signals.oven_temp).insert(Reading {
            value: Value::Number(oven_c),
            at_s: 0.0,
            arrived_s: 0.0,
            quality,
        });
        world.insert_resource(signals);
        world.insert_resource(OverTemperature(over_temperature));
        let controlled: Result = world.run_system_once(control_cell).unwrap();
        controlled.unwrap();
        (
            commanded(&world, signals.heater),
            commanded(&world, signals.belt_drive),
        )
    }

    #[test]
    fn the_thermostat_switches_with_hysteresis() {
        let good = Quality::Good;
        assert_eq!(control(170.0, good, Some(false), false).0, ON);
        assert_eq!(control(190.0, good, Some(true), false).0, OFF);
        // Inside the band the heater keeps its state; with no command yet,
        // that is off.
        assert_eq!(control(180.0, good, Some(true), false).0, ON);
        assert_eq!(control(180.0, good, Some(false), false).0, OFF);
        assert_eq!(control(180.0, good, None, false).0, OFF);
        assert_eq!(
            control(170.0, good, None, false).1,
            Some(Value::Number(BELT_SPEED))
        );
    }

    #[test]
    fn an_untrusted_reading_or_the_alarm_turns_the_heater_off() {
        let stale = Quality::Uncertain(Cause::Stale);
        assert_eq!(control(170.0, stale, Some(true), false).0, OFF);
        let lost = Quality::Bad(Cause::LinkLost);
        assert_eq!(control(170.0, lost, Some(true), false).0, OFF);
        // Over its limit, the oven gets no heat and the belt stops.
        let (heater, belt) = control(170.0, Quality::Good, Some(true), true);
        assert_eq!((heater, belt), (OFF, Some(Value::Number(0.0))));
    }

    /// A world for `plant_step`: the plant, the actuators that reached it,
    /// and one step of time.
    fn plant_world(plant: CellPlant, drive: f64, heater: bool) -> (World, CellSignals) {
        let mut world = World::new();
        let signals = signals(&mut world);
        let parts = PartsRng(stream_rng(RUN_SEED, "Cell", "parts"));
        world.entity_mut(signals.cell).insert((plant, parts));
        for entity in signals.all() {
            world
                .entity_mut(entity)
                .insert(TrueValue(Value::Bool(false)));
        }
        world
            .entity_mut(signals.belt_drive)
            .insert(Actuation(Value::Number(drive)));
        world
            .entity_mut(signals.heater)
            .insert(Actuation(Value::Bool(heater)));
        let mut time = Time::<()>::default();
        time.advance_by(Duration::from_secs_f64(STEP_S));
        world.insert_resource(time);
        world.insert_resource(signals);
        (world, signals)
    }

    fn idle_plant() -> CellPlant {
        CellPlant {
            belt_speed: 0.0,
            belt_travel_m: 0.0,
            parts: Vec::new(),
            // No new part during a test.
            until_next_part_s: 1e9,
            oven_c: AMBIENT_C,
            contactor_closed: false,
            welded: false,
            parts_done: 0,
        }
    }

    fn step(world: &mut World, signals: &CellSignals, steps: usize) -> CellPlant {
        for _ in 0..steps {
            let stepped: Result = world.run_system_once(plant_step).unwrap();
            stepped.unwrap();
        }
        world.get::<CellPlant>(signals.cell).unwrap().clone()
    }

    fn truth(world: &World, entity: Entity) -> Value {
        world.get::<TrueValue>(entity).unwrap().0
    }

    #[test]
    fn the_drive_ramps_to_its_speed_and_the_encoder_counts_travel() {
        let (mut world, signals) = plant_world(idle_plant(), BELT_SPEED, false);
        let plant = step(&mut world, &signals, 1);
        let ramp = BELT_ACCELERATION * STEP_S;
        assert!((plant.belt_speed - ramp).abs() < 1e-12);
        // 0.4 m/s^2 takes 1.25 s (25 steps) to reach 0.5 m/s.
        let plant = step(&mut world, &signals, 29);
        assert!((plant.belt_speed - BELT_SPEED).abs() < 1e-9);
        let Value::Number(counts) = truth(&world, signals.belt_encoder) else {
            panic!("the encoder counts");
        };
        assert!((counts - plant.belt_travel_m * COUNTS_PER_M).abs() < 1e-9);
        assert_eq!(
            truth(&world, signals.belt_drive),
            Value::Number(plant.belt_speed)
        );
    }

    #[test]
    fn a_welded_contactor_heats_whatever_the_command() {
        let welded = CellPlant {
            welded: true,
            ..idle_plant()
        };
        let (mut world, signals) = plant_world(welded, 0.0, false);
        let plant = step(&mut world, &signals, 20);
        assert!(plant.contactor_closed);
        assert!(plant.oven_c > AMBIENT_C);
        assert_eq!(truth(&world, signals.heater), Value::Bool(true));

        let (mut world, signals) = plant_world(idle_plant(), 0.0, false);
        let plant = step(&mut world, &signals, 20);
        assert!(!plant.contactor_closed);
        assert_eq!(plant.oven_c, AMBIENT_C);
    }

    #[test]
    fn barriers_see_parts_and_parts_leave_at_the_end() {
        let plant = CellPlant {
            // One part covering the entry barrier, one just past the end.
            parts: vec![ENTRY_BARRIER_M + 0.1, BELT_LENGTH_M + PART_LENGTH_M],
            ..idle_plant()
        };
        let (mut world, signals) = plant_world(plant, 0.0, false);
        let plant = step(&mut world, &signals, 1);
        assert_eq!(plant.parts, [ENTRY_BARRIER_M + 0.1]);
        assert_eq!(plant.parts_done, 1);
        assert_eq!(truth(&world, signals.entry_barrier), Value::Bool(true));
        assert_eq!(truth(&world, signals.exit_barrier), Value::Bool(false));
    }

    /// The whole cell, from its tag map file, with the simulation.
    fn cell_app() -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default(), TagMapPlugin))
            .add_plugins((SignalsPlugin::default(), SimulationSourcePlugin, CellPlugin))
            .insert_resource(TimeUpdateStrategy::ManualDuration(
                Duration::from_secs_f64(STEP_S),
            ));
        app.finish();
        app.cleanup();
        // The clock waits for the tag map to load.
        for _ in 0..1_000_000 {
            if app.world().contains_resource::<CellSignals>() {
                return app;
            }
            app.update();
        }
        panic!("the tag map did not load");
    }

    fn run_for(app: &mut App, seconds: f64) {
        for _ in 0..(seconds / STEP_S).round() as usize {
            app.update();
        }
    }

    #[test]
    fn the_cell_holds_its_oven_and_alarms_when_the_contactor_welds() {
        let mut app = cell_app();
        run_for(&mut app, 40.0);
        let signals = *app.world().resource::<CellSignals>();
        let oven = *app.world().get::<Reading>(signals.oven_temp).unwrap();
        let Value::Number(oven_c) = oven.value else {
            panic!("the oven reads a number");
        };
        assert!(oven.quality.is_good());
        assert!((172.0..188.0).contains(&oven_c), "{oven_c}");
        assert!(
            app.world()
                .get::<CellPlant>(signals.cell)
                .unwrap()
                .parts_done
                > 0
        );
        assert_eq!(
            *app.world().resource::<OverTemperature>(),
            OverTemperature(false)
        );

        // The heater cannot switch off: the oven crosses its high limit,
        // and the controller stops the belt.
        app.world_mut()
            .get_mut::<CellPlant>(signals.cell)
            .unwrap()
            .welded = true;
        run_for(&mut app, 15.0);
        let world = app.world();
        assert_eq!(*world.resource::<OverTemperature>(), OverTemperature(true));
        assert_eq!(commanded(world, signals.heater), OFF);
        assert_eq!(
            commanded(world, signals.belt_drive),
            Some(Value::Number(0.0))
        );
    }
}
