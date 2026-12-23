// harness: headless
//! A curing oven with a PI temperature controller, simulated for 24 hours.
//!
//! The thermal model (oven chamber + racks of parts) is integrated with the
//! explicit Euler method in `FixedUpdate`, decoupled from the frame rate. The
//! app runs faster than real time: every frame pretends that 60 s of wall time
//! passed (`TimeUpdateStrategy::ManualDuration`) and the runner never sleeps.
//! The same day is then simulated again with a different frame length (same
//! result, bit for bit) and with a coarser time step (slightly different).
//!
//! Demonstrates: `Time<Fixed>`, the generic `Time` in `FixedUpdate`, `Timer`,
//! `Stopwatch`, `on_timer`, `TimeUpdateStrategy::ManualDuration`,
//! `Time<Virtual>::from_max_delta`, `ScheduleRunnerPlugin::run_loop`.
//!
//! Run with: `cargo run --example ch09_oven_controller`

use std::time::{Duration, Instant};

use bevy::app::FixedMainScheduleOrder;
use bevy::app::ScheduleRunnerPlugin;
use bevy::diagnostic::FrameCount;
use bevy::ecs::schedule::SingleThreadedExecutor;
use bevy::prelude::*;
use bevy::time::common_conditions::on_timer;
use bevy::time::{Stopwatch, TimeUpdateStrategy};

const HOUR: f64 = 3600.0;
const END_OF_DAY: Duration = Duration::from_secs(24 * 3600);

// ANCHOR: parameters
// Plant parameters (power in kW, heat capacity in kJ/K, so dT/dt is in K/s).
const AMBIENT_C: f64 = 20.0;
const OVEN_CAPACITY: f64 = 250.0; // chamber, walls and fixtures
const WALL_UA: f64 = 0.10; // insulation losses, kW per K above ambient
const DOOR_UA: f64 = 0.40; // extra losses while the door is open
const RACK_HA: f64 = 0.08; // convection from oven air into a rack of parts
const HEATER_MAX_KW: f64 = 30.0;
const CURE_MIN_C: f64 = 170.0; // a rack is good if its parts reached this
// ANCHOR_END: parameters

// ANCHOR: components
/// The station: one oven with a heater and a controller.
#[derive(Component)]
struct Oven;

/// Lumped temperature of a body, in °C (the oven air or a rack of parts).
#[derive(Component)]
struct Temperature(f64);

/// Heat capacity in kJ/K.
#[derive(Component)]
struct HeatCapacity(f64);

#[derive(Component)]
struct Heater {
    power_kw: f64,
    max_kw: f64,
}

/// A discrete PI controller with anti-windup.
#[derive(Component)]
struct PiController {
    setpoint_c: Option<f64>,
    kp: f64,
    ki: f64,
    integral: f64,
}

/// Present while the door is open; the timer closes it again.
#[derive(Component)]
struct DoorOpen(Timer);

/// A rack of parts curing inside the oven.
#[derive(Component)]
struct Rack {
    cure: Timer,
}
// ANCHOR_END: components

/// Product mix of the production plan: (name, heat capacity, cure time).
const PRODUCTS: [(&str, f64, f64); 2] =
    [("light", 35.0, 1500.0), ("heavy", 60.0, 2700.0)];
const PLAN: &[usize] = &[0, 0, 1, 0, 1];
const FIRST_LOAD: Duration = Duration::from_secs(6 * 3600 + 600); // 06:10
const LAST_LOAD: Duration = Duration::from_secs(21 * 3600 + 600); // 21:10

#[derive(Resource)]
struct Production {
    cadence: Timer,
    loaded: usize,
}

// ANCHOR: kpis
#[derive(Resource, Default)]
struct Kpis {
    energy_kwh: f64,
    good: u32,
    rejected: u32,
    /// Runs only while the oven is more than 15 K away from the setpoint
    /// during production.
    off_target: Stopwatch,
    // Hourly statistics, reset by the report.
    min_temp_c: f64,
    energy_at_last_report: f64,
}
// ANCHOR_END: kpis

#[derive(Resource)]
struct RunInfo {
    label: &'static str,
    started: Instant,
}

fn spawn_oven(mut commands: Commands) {
    commands.spawn((
        Oven,
        Temperature(AMBIENT_C),
        HeatCapacity(OVEN_CAPACITY),
        Heater {
            power_kw: 0.0,
            max_kw: HEATER_MAX_KW,
        },
        PiController {
            setpoint_c: None,
            kp: 2.0,
            ki: 0.004,
            integral: 0.0,
        },
    ));
}

// ANCHOR: shift_schedule
/// Setpoint by time of day, plus a heater fault from 13:00 to 15:00
/// (one of three heating elements fails).
fn shift_schedule(time: Res<Time>, oven: Single<(&mut PiController, &mut Heater)>) {
    // In FixedUpdate, `Time` is the fixed clock: elapsed grows by exactly
    // one timestep per run, independent of frames.
    let hour = time.elapsed_secs_f64() / HOUR;
    let (mut controller, mut heater) = oven.into_inner();
    controller.setpoint_c = match hour {
        h if h < 5.0 => None,         // off overnight
        h if h < 22.0 => Some(180.0), // preheat and production
        _ => Some(80.0),              // standby
    };
    heater.max_kw = if (13.0..15.0).contains(&hour) {
        HEATER_MAX_KW * 2.0 / 3.0
    } else {
        HEATER_MAX_KW
    };
}
// ANCHOR_END: shift_schedule

// ANCHOR: load_racks
fn load_racks(
    time: Res<Time>,
    mut production: ResMut<Production>,
    oven: Single<Entity, With<Oven>>,
    mut commands: Commands,
) {
    let now = time.elapsed();
    let due = if now == FIRST_LOAD {
        true
    } else if now > FIRST_LOAD && now <= LAST_LOAD {
        // A repeating timer fires every 30 minutes of *simulated* time.
        production.cadence.tick(time.delta()).just_finished()
    } else {
        false
    };
    if !due {
        return;
    }
    let (_, capacity, cure_s) = PRODUCTS[PLAN[production.loaded % PLAN.len()]];
    production.loaded += 1;
    commands.spawn((
        Rack {
            cure: Timer::from_seconds(cure_s as f32, TimerMode::Once),
        },
        Temperature(AMBIENT_C),
        HeatCapacity(capacity),
    ));
    let door = Timer::from_seconds(60.0, TimerMode::Once);
    commands.entity(*oven).insert(DoorOpen(door));
}
// ANCHOR_END: load_racks

// ANCHOR: pi_control
fn pi_control(
    time: Res<Time>,
    oven: Single<(&Temperature, &mut PiController, &mut Heater)>,
) {
    let dt = time.delta_secs_f64(); // always the fixed timestep here
    let (temperature, mut pi, mut heater) = oven.into_inner();
    let Some(setpoint) = pi.setpoint_c else {
        pi.integral = 0.0;
        heater.power_kw = 0.0;
        return;
    };
    let error = setpoint - temperature.0;
    let unclamped = pi.kp * error + pi.integral;
    // Anti-windup: stop integrating while the output is saturated in the
    // direction the error is pushing.
    let pushing_high = unclamped >= heater.max_kw && error > 0.0;
    let pushing_low = unclamped <= 0.0 && error < 0.0;
    if !(pushing_high || pushing_low) {
        pi.integral += pi.ki * error * dt;
    }
    heater.power_kw = (pi.kp * error + pi.integral).clamp(0.0, heater.max_kw);
}
// ANCHOR_END: pi_control

// ANCHOR: heat_balance
/// One explicit Euler step of the heat balance:
/// C dT/dt = P_heater - UA (T - T_ambient) - sum of heat flows into racks.
fn heat_balance(
    time: Res<Time>,
    oven: Single<(&mut Temperature, &HeatCapacity, &Heater, Has<DoorOpen>), With<Oven>>,
    mut racks: Query<(&mut Temperature, &HeatCapacity), (With<Rack>, Without<Oven>)>,
    mut kpis: ResMut<Kpis>,
) {
    let dt = time.delta_secs_f64();
    let (mut oven_temp, oven_capacity, heater, door_open) = oven.into_inner();
    let t_oven = oven_temp.0; // all rates use the state at the start of the step

    let mut into_racks = 0.0;
    for (mut rack_temp, rack_capacity) in &mut racks {
        let q = RACK_HA * (t_oven - rack_temp.0);
        rack_temp.0 += q / rack_capacity.0 * dt;
        into_racks += q;
    }
    let ua = WALL_UA + if door_open { DOOR_UA } else { 0.0 };
    let net_kw = heater.power_kw - ua * (t_oven - AMBIENT_C) - into_racks;
    oven_temp.0 = t_oven + net_kw / oven_capacity.0 * dt;

    kpis.energy_kwh += heater.power_kw * dt / HOUR;
    kpis.min_temp_c = kpis.min_temp_c.min(oven_temp.0);
}
// ANCHOR_END: heat_balance

// ANCHOR: timers
fn close_door(
    time: Res<Time>,
    mut doors: Query<(Entity, &mut DoorOpen)>,
    mut commands: Commands,
) {
    for (oven, mut door) in &mut doors {
        if door.0.tick(time.delta()).just_finished() {
            commands.entity(oven).remove::<DoorOpen>();
        }
    }
}

fn unload_racks(
    time: Res<Time>,
    mut racks: Query<(Entity, &mut Rack, &Temperature)>,
    mut kpis: ResMut<Kpis>,
    mut commands: Commands,
) {
    for (rack, mut state, temperature) in &mut racks {
        if state.cure.tick(time.delta()).just_finished() {
            if temperature.0 >= CURE_MIN_C {
                kpis.good += 1;
            } else {
                kpis.rejected += 1;
            }
            commands.entity(rack).despawn();
        }
    }
}

fn track_off_target(
    time: Res<Time>,
    oven: Single<(&Temperature, &PiController)>,
    mut kpis: ResMut<Kpis>,
) {
    let (temperature, controller) = *oven;
    let hour = time.elapsed_secs_f64() / HOUR;
    let off = controller.setpoint_c.is_some_and(|sp| {
        (6.0..22.0).contains(&hour) && (temperature.0 - sp).abs() > 15.0
    });
    // A stopwatch only accumulates while unpaused.
    if off {
        kpis.off_target.unpause();
    } else {
        kpis.off_target.pause();
    }
    kpis.off_target.tick(time.delta());
}
// ANCHOR_END: timers

// ANCHOR: hourly_report
fn hourly_report(
    time: Res<Time>,
    oven: Single<(&Temperature, &Heater, &PiController)>,
    racks: Query<(), With<Rack>>,
    mut kpis: ResMut<Kpis>,
) {
    let (temperature, heater, controller) = *oven;
    let setpoint = controller
        .setpoint_c
        .map_or("off".to_string(), |sp| format!("{sp:.0}"));
    let avg_kw = kpis.energy_kwh - kpis.energy_at_last_report; // kWh in 1 h
    println!(
        "{:>5.0}  {:>5}  {:>6.1}  {:>6.1}  {:>5.1} / {:>2.0}  \
         {:>6.1}  {:>5}  {:>4}  {:>4}",
        time.elapsed_secs_f64() / HOUR,
        setpoint,
        temperature.0,
        kpis.min_temp_c,
        avg_kw,
        heater.max_kw,
        kpis.energy_kwh,
        racks.iter().count(),
        kpis.good,
        kpis.rejected,
    );
    kpis.min_temp_c = temperature.0;
    kpis.energy_at_last_report = kpis.energy_kwh;
}
// ANCHOR_END: hourly_report

// ANCHOR: end_of_day
#[derive(SystemSet, Clone, PartialEq, Eq, Hash, Debug)]
struct OvenModel;

fn before_end_of_day(time: Res<Time>) -> bool {
    time.elapsed() <= END_OF_DAY
}

fn finish_day(
    fixed: Res<Time<Fixed>>,
    frames: Res<FrameCount>,
    oven: Single<&Temperature, With<Oven>>,
    kpis: Res<Kpis>,
    run: Res<RunInfo>,
    mut exit: MessageWriter<AppExit>,
) {
    if fixed.elapsed() < END_OF_DAY {
        return;
    }
    println!(
        "{}: {:>5} frames, oven {:.9} °C, {:.6} kWh, {}/{} racks good, \
         off target {:.1} min, wall {:.2} s",
        run.label,
        frames.0,
        oven.0,
        kpis.energy_kwh,
        kpis.good,
        kpis.good + kpis.rejected,
        kpis.off_target.elapsed_secs_f64() / 60.0,
        run.started.elapsed().as_secs_f64(),
    );
    exit.write(AppExit::Success);
}
// ANCHOR_END: end_of_day

// ANCHOR: executor
/// The model is a strict chain of tiny systems, so parallelism cannot help,
/// while the multi-threaded executor's fixed cost per schedule run would be
/// paid by every schedule in `FixedMain`, 86,400 times per simulated day.
fn single_threaded_fixed_loop(app: &mut App) {
    let labels = app
        .world()
        .resource::<FixedMainScheduleOrder>()
        .labels
        .clone();
    for label in labels {
        app.edit_schedule(label, |schedule| {
            schedule.set_executor(SingleThreadedExecutor::new());
        });
    }
}
// ANCHOR_END: executor

// ANCHOR: run_day
fn run_day(label: &'static str, step_s: f64, frame: Duration, hourly: bool) {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins.set(ScheduleRunnerPlugin::run_loop(Duration::ZERO)))
        // The simulation step: Time<Fixed> advances in increments of step_s.
        .insert_resource(Time::<Fixed>::from_seconds(step_s))
        // Each frame pretends `frame` of wall time passed, however long it took.
        .insert_resource(TimeUpdateStrategy::ManualDuration(frame))
        // Allow the virtual clock to advance that much in a single frame.
        .insert_resource(Time::<Virtual>::from_max_delta(Duration::from_secs(3600)))
        .insert_resource(Production {
            cadence: Timer::from_seconds(1800.0, TimerMode::Repeating),
            loaded: 0,
        })
        .insert_resource(Kpis {
            min_temp_c: AMBIENT_C,
            ..default()
        })
        .insert_resource(RunInfo {
            label,
            started: Instant::now(),
        })
        .add_systems(Startup, spawn_oven)
        .configure_sets(FixedUpdate, OvenModel.run_if(before_end_of_day))
        .add_systems(
            FixedUpdate,
            (
                shift_schedule,
                load_racks,
                pi_control,
                heat_balance,
                close_door,
                unload_racks,
                track_off_target,
            )
                .chain()
                .in_set(OvenModel),
        )
        .add_systems(Update, finish_day);
    single_threaded_fixed_loop(&mut app);

    if hourly {
        // `on_timer` reads `Res<Time>`: inside FixedUpdate that is the fixed
        // clock, so the report fires exactly every 3600 simulated seconds.
        app.add_systems(
            FixedUpdate,
            hourly_report
                .after(OvenModel)
                .run_if(before_end_of_day)
                .run_if(on_timer(Duration::from_secs(3600))),
        );
        println!(" hour     SP  T oven   T min  heater kW  energy  racks  good  rej.");
        println!("          °C      °C      °C   avg / max     kWh  in oven");
    }
    app.run();
}
// ANCHOR_END: run_day

fn main() {
    run_day("A  dt=1 s,  60 s/frame", 1.0, Duration::from_secs(60), true);
    run_day("B  dt=1 s,   7 s/frame", 1.0, Duration::from_secs(7), false);
    run_day(
        "C  dt=10 s, 60 s/frame",
        10.0,
        Duration::from_secs(60),
        false,
    );
}

#[cfg(test)]
mod tests {
    use bevy::ecs::system::RunSystemOnce;

    use super::*;

    /// A world whose generic `Time` has just advanced by `dt` seconds.
    fn world_with_step(dt: f64) -> World {
        let mut time = Time::<()>::default();
        time.advance_by(Duration::from_secs_f64(dt));
        let mut world = World::new();
        world.insert_resource(time);
        world
    }

    fn oven(setpoint_c: Option<f64>, celsius: f64, integral: f64) -> impl Bundle {
        (
            Oven,
            Temperature(celsius),
            HeatCapacity(OVEN_CAPACITY),
            Heater {
                power_kw: 0.0,
                max_kw: HEATER_MAX_KW,
            },
            PiController {
                setpoint_c,
                kp: 2.0,
                ki: 0.004,
                integral,
            },
        )
    }

    fn integral(world: &mut World) -> f64 {
        let mut query = world.query::<&PiController>();
        query.single(world).unwrap().integral
    }

    fn heater_kw(world: &mut World) -> f64 {
        let mut query = world.query::<&Heater>();
        query.single(world).unwrap().power_kw
    }

    #[test]
    fn integral_does_not_wind_up_while_the_heater_is_saturated() {
        // Cold oven, far below the setpoint: the output is clamped at maximum.
        let mut world = world_with_step(1.0);
        world.spawn(oven(Some(180.0), 20.0, 5.0));
        for _ in 0..100 {
            world.run_system_once(pi_control).unwrap();
        }
        assert_eq!(heater_kw(&mut world), HEATER_MAX_KW);
        assert_eq!(integral(&mut world), 5.0);
    }

    #[test]
    fn integral_accumulates_while_the_output_is_not_saturated() {
        // 2 K below the setpoint: 2.0 * 2 + 5 = 9 kW, inside the range.
        let mut world = world_with_step(1.0);
        world.spawn(oven(Some(180.0), 178.0, 5.0));
        world.run_system_once(pi_control).unwrap();
        assert!((integral(&mut world) - (5.0 + 0.004 * 2.0)).abs() < 1e-12);
        assert!((heater_kw(&mut world) - (4.0 + 5.008)).abs() < 1e-12);
    }

    #[test]
    fn switching_off_resets_the_controller() {
        let mut world = world_with_step(1.0);
        world.spawn(oven(None, 150.0, 12.0));
        world.run_system_once(pi_control).unwrap();
        assert_eq!(heater_kw(&mut world), 0.0);
        assert_eq!(integral(&mut world), 0.0);
    }

    #[test]
    fn the_shift_schedule_follows_the_time_of_day() {
        // The setpoint and the heater limit after `hours` of simulated time.
        let at = |hours: f64| {
            let mut world = world_with_step(hours * HOUR);
            world.spawn(oven(None, AMBIENT_C, 0.0));
            world.run_system_once(shift_schedule).unwrap();
            let mut query = world.query::<(&PiController, &Heater)>();
            let (controller, heater) = query.single(&world).unwrap();
            (controller.setpoint_c, heater.max_kw)
        };
        assert_eq!(at(4.0), (None, HEATER_MAX_KW));
        assert_eq!(at(12.0), (Some(180.0), HEATER_MAX_KW));
        // One of the three heating elements fails from 13:00 to 15:00.
        assert_eq!(at(14.0), (Some(180.0), 20.0));
        assert_eq!(at(15.0), (Some(180.0), HEATER_MAX_KW));
        assert_eq!(at(23.0), (Some(80.0), HEATER_MAX_KW));
    }

    #[test]
    fn heat_balance_conserves_energy_between_oven_and_racks() {
        // Heater off and door closed: what the oven loses goes into the rack
        // or through the walls.
        let mut world = world_with_step(1.0);
        world.init_resource::<Kpis>();
        world.spawn(oven(None, 180.0, 0.0));
        let rack = world
            .spawn((
                Rack {
                    cure: Timer::from_seconds(1500.0, TimerMode::Once),
                },
                Temperature(AMBIENT_C),
                HeatCapacity(35.0),
            ))
            .id();
        world.run_system_once(heat_balance).unwrap();

        let rack_gain = (world.get::<Temperature>(rack).unwrap().0 - AMBIENT_C) * 35.0;
        let mut ovens = world.query_filtered::<&Temperature, With<Oven>>();
        let oven_loss = (180.0 - ovens.single(&world).unwrap().0) * OVEN_CAPACITY;
        let wall_loss = WALL_UA * (180.0 - AMBIENT_C);
        assert!((rack_gain - RACK_HA * 160.0).abs() < 1e-9);
        assert!((oven_loss - rack_gain - wall_loss).abs() < 1e-9);
    }
}
