// harness: headless
//! `bevy_ecs` on its own: an ECS embedded in an ordinary command-line tool.
//!
//! The program reads a shift log of shop-floor events (embedded below; in
//! real life a file, a socket or stdin) and keeps the state of the machines
//! and work orders in a `World`. There is no `App`, no plugins, no window,
//! no main loop from Bevy: *our* `for` loop drives one `Schedule`, and we do
//! by hand the two chores an `App` would do for us each frame.
//!
//! Run with: `cargo run -p ecs-standalone`

use bevy_ecs::prelude::*;
use bevy_ecs::relationship::RelationshipTarget;

// ANCHOR: log
/// A shift log: `minute-of-shift event machine [argument]`.
const SHIFT_LOG: &str = "\
0 start Lathe WO-101
0 start Mill WO-102
35 done Lathe
36 start Lathe WO-103
52 fault Mill spindle-overheat
80 fixed Mill
95 done Mill
96 start Mill WO-104
118 done Lathe
125 start Lathe WO-105
140 fault Lathe chuck-jam
171 fixed Lathe
190 done Mill
215 done Lathe
240 end";
// ANCHOR_END: log

// ANCHOR: model
#[derive(Component)]
struct Machine {
    name: &'static str,
}

#[derive(Component, Debug, Clone, Copy, PartialEq, Eq, Default)]
enum MachineState {
    #[default]
    Idle,
    Running,
    Down,
}

/// Present only while a machine is down.
#[derive(Component)]
struct FaultReason(String);

/// Minutes spent in each state, filled in by a system.
#[derive(Component, Default)]
struct StateMinutes([u32; 3]);

/// A work order is an entity related to the machine that processes it.
#[derive(Component)]
struct WorkOrder {
    id: String,
    started_at: u32,
}

#[derive(Component)]
#[relationship(relationship_target = Assigned)]
struct AssignedTo(Entity);

#[derive(Component)]
#[relationship_target(relationship = AssignedTo)]
struct Assigned(Vec<Entity>);

/// One parsed line of the log, delivered to the systems as a message.
#[derive(Message, Debug, Clone)]
struct ShopEvent {
    minute: u32,
    kind: String,
    machine: String,
    argument: Option<String>,
}

#[derive(Resource, Default)]
struct Clock {
    minute: u32,
    previous: u32,
}
// ANCHOR_END: model

// ANCHOR: systems
/// Time accounting: every machine accumulates the minutes since the last
/// event in the state it was in. Runs before the events are applied.
fn account_time(
    clock: Res<Clock>,
    mut machines: Query<(&MachineState, &mut StateMinutes)>,
) {
    let elapsed = clock.minute - clock.previous;
    for (state, mut minutes) in &mut machines {
        minutes.0[*state as usize] += elapsed;
    }
}

fn apply_events(
    mut events: MessageReader<ShopEvent>,
    mut commands: Commands,
    mut machines: Query<(Entity, &Machine, &mut MachineState, Option<&Assigned>)>,
) {
    for event in events.read() {
        let Some((entity, _, mut state, assigned)) = machines
            .iter_mut()
            .find(|(_, machine, ..)| machine.name == event.machine)
        else {
            continue;
        };
        match event.kind.as_str() {
            "start" => {
                let id = event.argument.clone().unwrap_or_default();
                commands.spawn((
                    WorkOrder {
                        id,
                        started_at: event.minute,
                    },
                    AssignedTo(entity),
                ));
                *state = MachineState::Running;
            }
            "done" => {
                // Despawning the order also removes it from `Assigned`.
                for order in assigned.into_iter().flat_map(Assigned::iter) {
                    commands.entity(order).despawn();
                }
                *state = MachineState::Idle;
            }
            "fault" => {
                let reason = event.argument.clone().unwrap_or_default();
                commands.entity(entity).insert(FaultReason(reason));
                *state = MachineState::Down;
            }
            "fixed" => {
                commands.entity(entity).remove::<FaultReason>();
                *state = MachineState::Running;
            }
            _ => {}
        }
    }
}

/// Change detection works without an `App`: this system sees exactly the
/// machines whose state was written since the schedule last ran.
fn report_changes(
    clock: Res<Clock>,
    machines: Query<
        (&Machine, &MachineState, Option<&FaultReason>),
        Changed<MachineState>,
    >,
) {
    for (machine, state, fault) in &machines {
        let reason = fault.map_or(String::new(), |f| format!(" ({})", f.0));
        println!(
            "{:>4} min  {:<6} -> {state:?}{reason}",
            clock.minute, machine.name
        );
    }
}
// ANCHOR_END: systems

// ANCHOR: observer
/// Lifecycle observer: runs when a work order is despawned (completed).
fn on_order_done(
    despawned: On<Despawn<WorkOrder>>,
    orders: Query<(&WorkOrder, &AssignedTo)>,
    machines: Query<&Machine>,
    clock: Res<Clock>,
) {
    if let Ok((order, assigned)) = orders.get(despawned.entity) {
        let machine = machines.get(assigned.0).map_or("?", |m| m.name);
        println!(
            "{:>4} min  {} finished on {machine} after {} min",
            clock.minute,
            order.id,
            clock.minute - order.started_at
        );
    }
}
// ANCHOR_END: observer

// ANCHOR: main
fn main() {
    let mut world = World::new();
    world.init_resource::<Clock>();
    // Without an App there is no `add_message`: create the buffer ourselves.
    world.init_resource::<Messages<ShopEvent>>();
    world.add_observer(on_order_done);
    for name in ["Lathe", "Mill"] {
        world.spawn((
            Machine { name },
            MachineState::Idle,
            StateMinutes::default(),
        ));
    }

    let mut schedule = Schedule::default();
    schedule.add_systems((account_time, apply_events, report_changes).chain());

    // The host program's own loop: one iteration per log line.
    for line in SHIFT_LOG.lines() {
        let mut fields = line.split_whitespace();
        let minute: u32 = fields.next().and_then(|m| m.parse().ok()).expect("minute");
        let kind = fields.next().unwrap_or_default().to_string();
        let machine = fields.next().unwrap_or_default().to_string();
        let argument = fields.next().map(str::to_string);

        world.resource_mut::<Clock>().minute = minute;
        world.write_message(ShopEvent {
            minute,
            kind,
            machine,
            argument,
        });
        schedule.run(&mut world);

        // The two chores `App::update` would do for us:
        // 1. rotate the message buffers (a message lives for two updates),
        world.resource_mut::<Messages<ShopEvent>>().update();
        // 2. advance change ticks and clear the removed-components buffers.
        world.clear_trackers();
        world.resource_mut::<Clock>().previous = minute;
    }

    println!("\nShift summary (minutes)   idle  running  down  utilization");
    let mut machines = world.query::<(&Machine, &StateMinutes)>();
    for (machine, minutes) in machines.iter(&world) {
        let [idle, running, down] = minutes.0;
        let total = (idle + running + down).max(1);
        println!(
            "  {:<22} {idle:>6} {running:>8} {down:>5} {:>10.0} %",
            machine.name,
            100.0 * f64::from(running) / f64::from(total)
        );
    }
}
// ANCHOR_END: main

#[cfg(test)]
mod tests {
    use super::*;

    /// One machine, the schedule of `main`, and the same per-line chores.
    struct Shop {
        world: World,
        schedule: Schedule,
        lathe: Entity,
    }

    impl Shop {
        fn new() -> Self {
            let mut world = World::new();
            world.init_resource::<Clock>();
            world.init_resource::<Messages<ShopEvent>>();
            let lathe = world
                .spawn((
                    Machine { name: "Lathe" },
                    MachineState::Idle,
                    StateMinutes::default(),
                ))
                .id();
            let mut schedule = Schedule::default();
            schedule.add_systems((account_time, apply_events, report_changes).chain());
            Self {
                world,
                schedule,
                lathe,
            }
        }

        fn log(&mut self, minute: u32, kind: &str, argument: Option<&str>) {
            self.world.resource_mut::<Clock>().minute = minute;
            self.world.write_message(ShopEvent {
                minute,
                kind: kind.to_string(),
                machine: "Lathe".to_string(),
                argument: argument.map(str::to_string),
            });
            self.schedule.run(&mut self.world);
            self.world.resource_mut::<Messages<ShopEvent>>().update();
            self.world.clear_trackers();
            self.world.resource_mut::<Clock>().previous = minute;
        }

        fn orders(&mut self) -> Vec<String> {
            let mut orders = self.world.query::<&WorkOrder>();
            orders.iter(&self.world).map(|o| o.id.clone()).collect()
        }
    }

    #[test]
    fn minutes_are_booked_to_the_state_before_each_event() {
        let mut shop = Shop::new();
        shop.log(5, "start", Some("WO-1"));
        shop.log(30, "fault", Some("chuck-jam"));
        shop.log(40, "fixed", None);
        shop.log(55, "done", None);
        shop.log(60, "end", None);
        let minutes = shop.world.get::<StateMinutes>(shop.lathe).unwrap();
        // Idle 0-5 and 55-60, running 5-30 and 40-55, down 30-40.
        assert_eq!(minutes.0, [10, 40, 10]);
    }

    #[test]
    fn work_orders_and_faults_follow_the_log() {
        let mut shop = Shop::new();
        shop.log(0, "start", Some("WO-1"));
        assert_eq!(shop.orders(), ["WO-1"]);
        let assigned = shop.world.get::<Assigned>(shop.lathe).unwrap();
        assert_eq!(assigned.iter().count(), 1);

        shop.log(10, "fault", Some("chuck-jam"));
        let lathe = shop.world.entity(shop.lathe);
        assert_eq!(lathe.get::<MachineState>(), Some(&MachineState::Down));
        assert_eq!(lathe.get::<FaultReason>().unwrap().0, "chuck-jam");

        shop.log(20, "fixed", None);
        let lathe = shop.world.entity(shop.lathe);
        assert_eq!(lathe.get::<MachineState>(), Some(&MachineState::Running));
        assert!(!lathe.contains::<FaultReason>());

        // Despawning the order also cleans up the relationship target.
        shop.log(30, "done", None);
        assert!(shop.orders().is_empty());
        assert!(!shop.world.entity(shop.lathe).contains::<Assigned>());
    }

    #[test]
    fn events_for_unknown_machines_are_ignored() {
        let mut shop = Shop::new();
        shop.world.write_message(ShopEvent {
            minute: 0,
            kind: "start".to_string(),
            machine: "Drill".to_string(),
            argument: Some("WO-9".to_string()),
        });
        shop.schedule.run(&mut shop.world);
        assert!(shop.orders().is_empty());
        let state = shop.world.get::<MachineState>(shop.lathe);
        assert_eq!(state, Some(&MachineState::Idle));
    }
}
