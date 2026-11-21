// harness: headless
//! Chapter 1 - a first headless Bevy program: rooms, heaters and thermostats.
//!
//! Demonstrates the pieces every Bevy application is made of: components (data
//! attached to entities), resources (global data), systems (plain functions) and
//! an `App` that runs the systems in a loop. There is no window and no GPU.
//!
//! Run with: `cargo run --example ch01_hello_headless`

use bevy::prelude::*;

/// Each tick of the loop advances the simulation by this many minutes.
const MINUTES_PER_TICK: u32 = 5;

// ANCHOR: components
/// The air temperature of a room, in degrees Celsius.
#[derive(Component)]
struct Temperature(f32);

/// How quickly a room loses heat to the outside (fraction of the temperature
/// difference lost per minute).
#[derive(Component)]
struct Insulation {
    loss_per_minute: f32,
}

/// A heater that a thermostat switches on and off.
#[derive(Component)]
struct Heater {
    on: bool,
    gain_per_minute: f32, // degrees per minute when running
}
// ANCHOR_END: components

// ANCHOR: resources
/// Global data: the outdoor temperature shared by all rooms.
#[derive(Resource)]
struct Outdoor {
    temperature: f32,
}

/// Global data: simulated time since the start.
#[derive(Resource, Default)]
struct SimClock {
    minutes: u32,
}
// ANCHOR_END: resources

// ANCHOR: main
fn main() {
    App::new()
        // The bare minimum: task pools, time and a loop that calls our systems.
        .add_plugins(MinimalPlugins)
        .insert_resource(Outdoor { temperature: 4.0 })
        .init_resource::<SimClock>()
        // Startup systems run once, before the first tick.
        .add_systems(Startup, (spawn_rooms, print_header).chain())
        // Update systems run on every tick, here in a fixed order.
        .add_systems(
            Update,
            (
                thermostat,
                heat_flow,
                advance_clock,
                report,
                stop_after_one_hour,
            )
                .chain(),
        )
        .run();
}
// ANCHOR_END: main

// ANCHOR: spawn
fn spawn_rooms(mut commands: Commands) {
    // An entity is just an ID; what it *is* follows from its components.
    commands.spawn((
        Name::new("Office"),
        Temperature(16.0),
        Insulation {
            loss_per_minute: 0.010,
        },
        Heater {
            on: false,
            gain_per_minute: 0.45,
        },
    ));
    commands.spawn((
        Name::new("Lab"),
        Temperature(19.5),
        Insulation {
            loss_per_minute: 0.020,
        },
        Heater {
            on: false,
            gain_per_minute: 0.60,
        },
    ));
    // The corridor has no heater at all: it simply has no `Heater` component.
    commands.spawn((
        Name::new("Corridor"),
        Temperature(15.0),
        Insulation {
            loss_per_minute: 0.015,
        },
    ));
}
// ANCHOR_END: spawn

fn print_header() {
    println!(
        "time   | {:<16}| {:<16}| {:<16}",
        "Corridor", "Lab", "Office"
    );
}

// ANCHOR: thermostat
/// Switch heaters with a little hysteresis: on below 20 C, off above 21 C.
fn thermostat(mut rooms: Query<(&Temperature, &mut Heater)>) {
    for (temperature, mut heater) in &mut rooms {
        if temperature.0 < 20.0 {
            heater.on = true;
        } else if temperature.0 > 21.0 {
            heater.on = false;
        }
    }
}
// ANCHOR_END: thermostat

// ANCHOR: heat_flow
/// Newton's law of cooling plus the heater's contribution, integrated with a
/// simple explicit Euler step of one tick.
fn heat_flow(
    outdoor: Res<Outdoor>,
    mut rooms: Query<(&mut Temperature, &Insulation, Option<&Heater>)>,
) {
    let dt = MINUTES_PER_TICK as f32;
    for (mut temperature, insulation, heater) in &mut rooms {
        let loss = insulation.loss_per_minute * (temperature.0 - outdoor.temperature);
        let gain = match heater {
            Some(heater) if heater.on => heater.gain_per_minute,
            _ => 0.0,
        };
        temperature.0 += (gain - loss) * dt;
    }
}
// ANCHOR_END: heat_flow

fn advance_clock(mut clock: ResMut<SimClock>) {
    clock.minutes += MINUTES_PER_TICK;
}

// ANCHOR: report
fn report(clock: Res<SimClock>, rooms: Query<(&Name, &Temperature, Option<&Heater>)>) {
    // Query iteration order is an implementation detail: sort for a stable table.
    let mut rows: Vec<_> = rooms.iter().collect();
    rows.sort_by_key(|(name, _, _)| name.as_str());

    let mut line = format!("{:02}:{:02}  ", clock.minutes / 60, clock.minutes % 60);
    for (_name, temperature, heater) in rows {
        let status = match heater {
            Some(h) if h.on => "heating",
            Some(_) => "idle",
            None => "-",
        };
        line.push_str(&format!("| {:5.1} C {:<8}", temperature.0, status));
    }
    println!("{line}");
}
// ANCHOR_END: report

// ANCHOR: stop
fn stop_after_one_hour(clock: Res<SimClock>, mut exit: MessageWriter<AppExit>) {
    if clock.minutes >= 60 {
        exit.write(AppExit::Success);
    }
}
// ANCHOR_END: stop

#[cfg(test)]
mod tests {
    use bevy::ecs::system::RunSystemOnce;

    use super::*;

    /// Spawns one heated room and runs the thermostat once.
    fn heater_after_thermostat(celsius: f32, was_on: bool) -> bool {
        let mut world = World::new();
        let room = world
            .spawn((
                Temperature(celsius),
                Heater {
                    on: was_on,
                    gain_per_minute: 0.5,
                },
            ))
            .id();
        world.run_system_once(thermostat).unwrap();
        world.get::<Heater>(room).unwrap().on
    }

    #[test]
    fn thermostat_switches_with_hysteresis() {
        assert!(heater_after_thermostat(19.9, false));
        assert!(!heater_after_thermostat(21.1, true));
        // Inside the 20..21 band the heater keeps its previous state.
        assert!(heater_after_thermostat(20.5, true));
        assert!(!heater_after_thermostat(20.5, false));
    }

    #[test]
    fn unheated_room_cools_toward_outdoor_without_overshooting() {
        let mut world = World::new();
        world.insert_resource(Outdoor { temperature: 4.0 });
        let corridor = world
            .spawn((
                Temperature(15.0),
                Insulation {
                    loss_per_minute: 0.015,
                },
            ))
            .id();
        let mut previous = 15.0;
        for _ in 0..100 {
            world.run_system_once(heat_flow).unwrap();
            let now = world.get::<Temperature>(corridor).unwrap().0;
            assert!(now < previous && now > 4.0);
            previous = now;
        }
    }
}
