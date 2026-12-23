// harness: headless
//! A fleet of automated guided vehicles (AGVs) in a factory hall, simulated by
//! systems that a `Schedule` runs in a plain `for` loop. There is no `App`.
//!
//! Demonstrates: systems as plain functions; `Query<D, F>` with `&T`, `&mut T`,
//! `Option<&T>`, `Has<T>` and tuples; the filters `With`, `Without` and `Or`;
//! `Single` and `query.single()`; `get_many_mut`; `iter_combinations` and
//! `iter_combinations_mut`; `Schedule::run`; `World::run_system_once(_with)`;
//! disjoint queries with `Without`; `ParamSet`; systems that return `Result`.
//!
//! Run with: `cargo run --example ch03_fleet_telemetry`

use bevy::ecs::system::RunSystemOnce;
use bevy::prelude::*;

// ANCHOR: constants
/// Simulated seconds per tick.
const DT: f32 = 0.5;
/// Ticks to simulate: 120 ticks of 0.5 s are one minute.
const TICKS: u32 = 120;
const REPORT_EVERY: u32 = 40;
const TRANSFER_TICK: u32 = 50;
/// The hall extends this far from the charging dock in x and y, in meters.
const HALL_HALF_SIZE: Vec2 = Vec2::new(12.0, 6.0);
const LOW_BATTERY: f32 = 30.0; // percent
const FULL_BATTERY: f32 = 90.0; // percent
const CHARGE_RATE: f32 = 8.0; // percent per second
const RETURN_SPEED: f32 = 2.0; // meters per second
const DOCK_RADIUS: f32 = 0.6; // meters
const NEAR_MISS: f32 = 1.5; // meters
// ANCHOR_END: constants

// ANCHOR: components
/// Every vehicle automatically gets a velocity, a battery and a status.
#[derive(Component)]
#[require(Velocity, Battery, Status)]
struct Vehicle;

#[derive(Component)]
struct Forklift;

#[derive(Component)]
struct Tugger;

#[derive(Component, Debug, Clone, Copy)]
struct Position(Vec2);

#[derive(Component, Default)]
struct Velocity(Vec2);

/// The velocity a vehicle patrols with while it is working.
#[derive(Component)]
struct Cruise(Vec2);

#[derive(Component)]
struct Battery {
    percent: f32,
}

impl Default for Battery {
    fn default() -> Self {
        Self { percent: 100.0 }
    }
}

#[derive(Component, Debug, Default, Clone, Copy, PartialEq, Eq)]
enum Status {
    #[default]
    Working,
    Returning,
    Charging,
}

/// Parts on board. Only forklifts carry parts.
#[derive(Component)]
struct Payload(u32);

#[derive(Component)]
struct ChargingDock;

/// Simulated time in seconds, advanced by the loop in `main`.
#[derive(Resource)]
struct SimTime(f32);
// ANCHOR_END: components

// ANCHOR: spawn
/// Builds the fleet with the plain `World` API from Chapter 2. Coordinates come
/// from the plant survey, in meters.
fn spawn_fleet(world: &mut World) -> Vec<Entity> {
    world.spawn((
        Name::new("Dock"),
        ChargingDock,
        Position(Vec2::new(50.0, 30.0)),
    ));
    let fleet = [
        // name, forklift?, position, cruise velocity, battery %
        ("FL-1", true, [44.0, 28.0], [1.2, 0.4], 85.0),
        ("FL-2", true, [58.0, 33.0], [-1.0, -0.3], 48.0),
        ("TG-1", false, [40.0, 26.0], [0.8, 0.2], 62.0),
        ("TG-2", false, [57.0, 26.0], [-0.9, 0.5], 40.0),
    ];
    fleet
        .into_iter()
        .map(|(name, is_forklift, position, cruise, percent)| {
            let mut vehicle = world.spawn((
                Vehicle,
                Name::new(name),
                Position(Vec2::from_array(position)),
                Cruise(Vec2::from_array(cruise)),
                Battery { percent },
            ));
            if is_forklift {
                vehicle.insert((Forklift, Payload(10)));
            } else {
                vehicle.insert(Tugger);
            }
            vehicle.id()
        })
        .collect()
}
// ANCHOR_END: spawn

// ANCHOR: rebase
/// Re-expresses every position relative to the charging dock, which becomes the
/// origin. The dock's position is read and then written along with all the
/// others: two overlapping accesses, which a `ParamSet` hands out one at a time.
fn rebase_to_dock(
    mut positions: ParamSet<(
        Single<&Position, With<ChargingDock>>,
        Query<&mut Position>,
    )>,
) {
    let origin = positions.p0().0;
    let mut moved = 0;
    for mut position in &mut positions.p1() {
        position.0 -= origin;
        moved += 1;
    }
    println!("Re-based {moved} positions: the dock at {origin} is the new origin");
}
// ANCHOR_END: rebase

// ANCHOR: census
/// A system run with `run_system_once` can return a value to the caller.
fn census(
    vehicles: Query<(), With<Vehicle>>,
    typed: Query<&Name, Or<(With<Forklift>, With<Tugger>)>>,
) -> usize {
    let names: Vec<&str> = typed.iter().map(Name::as_str).collect();
    println!("Forklifts and tuggers: {}", names.join(", "));
    vehicles.count()
}
// ANCHOR_END: census

// ANCHOR: update_status
/// Switches vehicles between working, returning to the dock and charging.
fn update_status(
    time: Res<SimTime>,
    mut vehicles: Query<(&Name, &Battery, &mut Status)>,
) {
    for (name, battery, mut status) in &mut vehicles {
        let next = match *status {
            Status::Working if battery.percent < LOW_BATTERY => Status::Returning,
            Status::Charging if battery.percent >= FULL_BATTERY => Status::Working,
            current => current,
        };
        if next != *status {
            println!(
                "[t={:>4.1}s] {name}: {:?} -> {next:?} (battery {:.0}%)",
                time.0, *status, battery.percent
            );
            *status = next;
        }
    }
}
// ANCHOR_END: update_status

// ANCHOR: avoid_near_misses
/// When two working vehicles approach each other closer than `NEAR_MISS`, both
/// reverse. `iter_combinations_mut` visits every unordered pair exactly once.
fn avoid_near_misses(
    time: Res<SimTime>,
    mut vehicles: Query<(&Name, &Position, &mut Cruise, &Status)>,
) {
    let mut pairs = vehicles.iter_combinations_mut();
    while let Some([a, b]) = pairs.fetch_next() {
        let (name_a, pos_a, mut cruise_a, status_a) = a;
        let (name_b, pos_b, mut cruise_b, status_b) = b;
        if *status_a != Status::Working || *status_b != Status::Working {
            continue;
        }
        let offset = pos_b.0 - pos_a.0;
        let distance = offset.length();
        let closing = (cruise_b.0 - cruise_a.0).dot(offset) < 0.0;
        if distance < NEAR_MISS && closing {
            cruise_a.0 = -cruise_a.0;
            cruise_b.0 = -cruise_b.0;
            println!(
                "[t={:>4.1}s] near miss: {name_a} and {name_b} at {distance:.1} m, \
                 both reverse",
                time.0
            );
        }
    }
}
// ANCHOR_END: avoid_near_misses

// ANCHOR: steer
/// Sets each vehicle's velocity from its status. Returns a `Result`: if there is
/// not exactly one dock, `single()` fails and `?` hands the error to Bevy.
fn steer(
    docks: Query<&Position, With<ChargingDock>>,
    mut vehicles: Query<(&Position, &mut Velocity, &mut Cruise, &Status)>,
) -> Result {
    let dock = docks.single()?.0;
    for (position, mut velocity, mut cruise, status) in &mut vehicles {
        velocity.0 = match status {
            Status::Working => {
                // Bounce off the walls of the hall.
                let p = position.0;
                if p.x.abs() > HALL_HALF_SIZE.x {
                    cruise.0.x = -p.x.signum() * cruise.0.x.abs();
                }
                if p.y.abs() > HALL_HALF_SIZE.y {
                    cruise.0.y = -p.y.signum() * cruise.0.y.abs();
                }
                cruise.0
            }
            Status::Returning => (dock - position.0).normalize_or_zero() * RETURN_SPEED,
            Status::Charging => Vec2::ZERO,
        };
    }
    Ok(())
}
// ANCHOR_END: steer

// ANCHOR: integrate
/// Explicit Euler integration. The dock has no `Velocity`, so it is not matched.
fn integrate_motion(mut movers: Query<(&mut Position, &Velocity)>) {
    for (mut position, velocity) in &mut movers {
        position.0 += velocity.0 * DT;
    }
}
// ANCHOR_END: integrate

// ANCHOR: drain
/// Batteries drain with speed; forklifts (heavier) drain 50% faster.
fn drain_batteries(mut vehicles: Query<(&Velocity, &mut Battery, Has<Forklift>)>) {
    for (velocity, mut battery, is_forklift) in &mut vehicles {
        let load = if is_forklift { 1.5 } else { 1.0 };
        let drain = (0.2 + 0.6 * velocity.0.length()) * load; // percent per second
        battery.percent = (battery.percent - drain * DT).max(0.0);
    }
}
// ANCHOR_END: drain

// ANCHOR: dock_and_charge
/// Parks returning vehicles that reach the dock and charges parked ones.
/// `Without<ChargingDock>` proves to Bevy that the `&mut Position` below can
/// never point at the dock's `Position`, which `dock` reads.
fn dock_and_charge(
    dock: Single<&Position, With<ChargingDock>>,
    mut vehicles: Query<
        (&mut Position, &mut Battery, &mut Status),
        Without<ChargingDock>,
    >,
) {
    for (mut position, mut battery, mut status) in &mut vehicles {
        match *status {
            Status::Returning if position.0.distance(dock.0) < DOCK_RADIUS => {
                position.0 = dock.0; // park exactly on the dock
                *status = Status::Charging;
            }
            Status::Charging => {
                battery.percent = (battery.percent + CHARGE_RATE * DT).min(100.0);
            }
            _ => {}
        }
    }
}
// ANCHOR_END: dock_and_charge

// ANCHOR: transfer
/// Moves all parts from one forklift to another. The two entities arrive as the
/// system's input. `get_many_mut` borrows both at once and returns an error if
/// an entity is missing, does not match, or is requested twice.
fn transfer_payload(
    In((from, to)): In<(Entity, Entity)>,
    mut loads: Query<(&Name, &mut Payload)>,
) -> Result {
    let [(from_name, mut from_load), (to_name, mut to_load)] =
        loads.get_many_mut([from, to])?;
    to_load.0 += from_load.0;
    from_load.0 = 0;
    println!(
        "  moved parts from {from_name} to {to_name}: {to_name} now carries {}",
        to_load.0
    );
    Ok(())
}
// ANCHOR_END: transfer

// ANCHOR: report
/// A read-only snapshot of the fleet, run on demand from the main loop.
fn report(
    time: Res<SimTime>,
    vehicles: Query<(&Name, &Position, &Battery, &Status, Option<&Payload>)>,
    positions: Query<(&Name, &Position), With<Vehicle>>,
) {
    println!("--- fleet report at t={:.1}s", time.0);
    // Query order is an implementation detail: sort when order matters.
    let mut rows: Vec<_> = vehicles.iter().collect();
    rows.sort_by_key(|(name, ..)| name.as_str());
    for (name, position, battery, status, payload) in rows {
        let parts = payload.map_or("-".to_string(), |p| p.0.to_string());
        let status = format!("{status:?}");
        let (x, y, charge) = (position.0.x, position.0.y, battery.percent);
        println!(
            "  {name}  pos ({x:>5.1}, {y:>4.1})  battery {charge:>3.0}%  \
             {status:<9}  parts {parts}"
        );
    }
    // `iter_combinations` yields every unordered pair as an array.
    let closest = positions
        .iter_combinations()
        .map(|[(a, pa), (b, pb)]| (a, b, pa.0.distance(pb.0)))
        .min_by(|x, y| x.2.total_cmp(&y.2));
    if let Some((a, b, distance)) = closest {
        println!("  closest pair: {a} and {b}, {distance:.1} m apart");
    }
}
// ANCHOR_END: report

fn main() {
    let mut world = World::new();
    world.insert_resource(SimTime(0.0));
    let fleet = spawn_fleet(&mut world);

    // ANCHOR: one_shots
    // Run single systems right now, without building a schedule.
    world.run_system_once(rebase_to_dock).unwrap();
    let count = world.run_system_once(census).unwrap();
    println!("{count} vehicles ready");
    // ANCHOR_END: one_shots

    // ANCHOR: schedule
    let mut schedule = Schedule::default();
    schedule.add_systems(
        (
            update_status,
            avoid_near_misses,
            steer,
            integrate_motion,
            drain_batteries,
            dock_and_charge,
        )
            .chain(), // run in exactly this order (Chapter 6 has the details)
    );
    // ANCHOR_END: schedule

    // ANCHOR: main_loop
    for tick in 1..=TICKS {
        // Code outside systems can still touch the World directly.
        world.resource_mut::<SimTime>().0 = tick as f32 * DT;
        schedule.run(&mut world);

        if tick == TRANSFER_TICK {
            let (fl_1, fl_2, tg_1) = (fleet[0], fleet[1], fleet[2]);
            println!("[t={:>4.1}s] transfer requests:", tick as f32 * DT);
            for (from, to) in [(fl_2, fl_1), (fl_1, fl_1), (fl_1, tg_1)] {
                let outcome = world.run_system_once_with(transfer_payload, (from, to));
                if let Ok(Err(error)) = outcome {
                    println!("  refused: {}", error.to_string().trim_end());
                }
            }
        }
        if tick.is_multiple_of(REPORT_EVERY) {
            world.run_system_once(report).unwrap();
        }
    }
    // ANCHOR_END: main_loop
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A world with the dock at the origin and the schedule from `main`.
    fn hall() -> (World, Schedule) {
        let mut world = World::new();
        world.insert_resource(SimTime(0.0));
        world.spawn((ChargingDock, Position(Vec2::ZERO)));
        let mut schedule = Schedule::default();
        schedule.add_systems(
            (
                update_status,
                avoid_near_misses,
                steer,
                integrate_motion,
                drain_batteries,
                dock_and_charge,
            )
                .chain(),
        );
        (world, schedule)
    }

    #[test]
    fn low_battery_vehicle_returns_charges_and_resumes_work() {
        let (mut world, mut schedule) = hall();
        let vehicle = world
            .spawn((
                Vehicle,
                Name::new("TG-9"),
                Position(Vec2::new(3.0, 0.0)),
                Cruise(Vec2::new(1.0, 0.0)),
                Battery { percent: 29.0 },
            ))
            .id();
        let mut seen = vec![Status::Working];
        for _ in 0..40 {
            schedule.run(&mut world);
            let status = *world.get::<Status>(vehicle).unwrap();
            if seen.last() != Some(&status) {
                seen.push(status);
            }
        }
        let expected = [
            Status::Working,
            Status::Returning,
            Status::Charging,
            Status::Working,
        ];
        assert_eq!(seen, expected);
    }

    #[test]
    fn working_vehicle_bounces_off_the_hall_walls() {
        let (mut world, mut schedule) = hall();
        let outside = Vec2::new(HALL_HALF_SIZE.x + 0.5, 0.0);
        let vehicle = world
            .spawn((
                Vehicle,
                Name::new("FL-9"),
                Position(outside),
                Cruise(Vec2::new(1.0, 0.0)),
            ))
            .id();
        schedule.run(&mut world);
        assert_eq!(
            world.get::<Cruise>(vehicle).unwrap().0,
            Vec2::new(-1.0, 0.0)
        );
        assert!(world.get::<Position>(vehicle).unwrap().0.x < outside.x);
    }

    #[test]
    fn steer_reports_a_missing_dock_as_an_error() {
        let mut world = World::new();
        world.spawn((Vehicle, Position(Vec2::ZERO), Cruise(Vec2::X)));
        let outcome: Result = world.run_system_once(steer).unwrap();
        assert!(outcome.is_err());
    }

    #[test]
    fn only_approaching_working_vehicles_reverse() {
        let (mut world, _) = hall();
        let mut spawn = |x: f32, cruise: f32, status: Status| {
            let position = Position(Vec2::new(x, 0.0));
            let cruise = Cruise(Vec2::new(cruise, 0.0));
            world
                .spawn((Vehicle, Name::new("AGV"), position, cruise, status))
                .id()
        };
        // Three pairs, each 1 m apart: closing, separating, and closing with
        // one vehicle on its way to the dock.
        let closing = [
            spawn(0.0, 1.0, Status::Working),
            spawn(1.0, -1.0, Status::Working),
        ];
        let parting = [
            spawn(10.0, -1.0, Status::Working),
            spawn(11.0, 1.0, Status::Working),
        ];
        let docking = [
            spawn(20.0, 1.0, Status::Working),
            spawn(21.0, -1.0, Status::Returning),
        ];

        world.run_system_once(avoid_near_misses).unwrap();

        let cruise = |vehicles: [Entity; 2]| {
            vehicles.map(|v| world.get::<Cruise>(v).unwrap().0.x)
        };
        assert_eq!(cruise(closing), [-1.0, 1.0]);
        assert_eq!(cruise(parting), [-1.0, 1.0]);
        assert_eq!(cruise(docking), [1.0, -1.0]);
    }

    #[test]
    fn transfers_move_every_part_and_refuse_impossible_pairs() {
        let mut world = World::new();
        let fl_1 = world.spawn((Name::new("FL-1"), Payload(10))).id();
        let fl_2 = world.spawn((Name::new("FL-2"), Payload(4))).id();
        let tugger = world.spawn(Name::new("TG-1")).id();
        let mut transfer = |from: Entity, to: Entity| -> Result {
            world
                .run_system_once_with(transfer_payload, (from, to))
                .unwrap()
        };
        transfer(fl_2, fl_1).unwrap();
        // The same vehicle twice, and a vehicle without a payload, are errors.
        assert!(transfer(fl_1, fl_1).is_err());
        assert!(transfer(fl_1, tugger).is_err());

        let payload = |entity| world.get::<Payload>(entity).unwrap().0;
        assert_eq!((payload(fl_1), payload(fl_2)), (14, 0));
    }
}
