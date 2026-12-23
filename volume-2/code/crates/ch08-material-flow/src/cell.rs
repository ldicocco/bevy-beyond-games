//! The chapter's cell: Chapter 6's belt and barriers, with Avian as the
//! plant.
//!
//! An infeed belt carries pump housings to a right-angle transfer onto an
//! outfeed belt. On the outfeed, a pin stop holds parts back, and an
//! operator takes them off its end. Three barriers with signals watch the
//! infeed's end, the spot in front of the stop and the outfeed's end (a
//! fourth, over the infeed's entry, holds the feeder back); the outfeed's
//! drive ramps to its commanded speed, and an encoder on its drum counts
//! its travel. The plant knows nothing about readings: it writes what perfect
//! sensors would report (`TrueValue`) and follows what reached its
//! actuators (`Actuation`), as in Chapter 6. Control logic reads readings
//! and writes commands.

use std::f32::consts::FRAC_PI_2;

use avian3d::prelude::*;
use bevy::prelude::*;
use bevy_rand::prelude::ChaCha8Rng;
use rand_distr::{Distribution, Exp};
use twin2_physics::flow::{Barrier, Belt, barrier};
use twin2_signals::prelude::*;
use twin2_signals::seeds::stream_rng;

use crate::{BELT_FRICTION, Look, PART_SIZE, STEEL_FRICTION, Slab, fixture, part};

/// Every stream of the cell is keyed on this run seed (Chapter 2).
pub const RUN_SEED: u64 = 8;

/// The infeed runs along `x` and ends where the outfeed begins.
const INFEED_TOP: f32 = 0.75;
const INFEED_START: f32 = -2.4;
const INFEED_SPEED: f32 = 0.30;
/// The outfeed runs along `z`, a centimeter lower, so parts step down
/// onto it.
const OUTFEED_TOP: f32 = 0.74;
const OUTFEED_X: f32 = 0.20;
const OUTFEED_WIDTH: f32 = 0.40;
const OUTFEED_START: f32 = -0.25;
const OUTFEED_END: f32 = 2.4;
/// Where the pin rises through the outfeed, and how fast it moves.
const STOP_Z: f32 = 1.3;
const STOP_STROKE_SPEED: f32 = 0.25;
const PIN: Vec3 = Vec3::new(OUTFEED_WIDTH, 0.06, 0.02);
const PIN_RAISED_Y: f32 = OUTFEED_TOP + 0.04 - PIN.y / 2.0;
const PIN_LOWERED_Y: f32 = OUTFEED_TOP - 0.005 - PIN.y / 2.0;
/// The outfeed's drive.
pub const OUTFEED_SPEED: f64 = 0.25;
const DRIVE_ACCELERATION: f32 = 0.5;
/// Mean time between parts at the feeder, and how long the operator lets
/// a part rest at the end before taking it.
const MEAN_RELEASE_S: f64 = 2.5;
const TAKE_AFTER_S: f64 = 2.0;
const GUIDE: f32 = 0.01;

// ANCHOR: cell_components
/// The cell's equipment, for the signals to be mounted on.
#[derive(Component)]
pub struct Cell;

/// Which barrier is which.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Spot {
    /// Over the infeed's entry: the feeder waits while it is covered.
    Entry,
    /// At the infeed's end, before the transfer.
    InfeedEnd,
    /// On the outfeed, in front of the stop.
    AtStop,
    /// At the outfeed's end, where the operator takes parts.
    OutfeedEnd,
}

/// The pin of the stop: a kinematic body that rises through the outfeed.
#[derive(Component)]
pub struct Pin;

/// The outfeed belt, with its drive and the encoder on its drum.
#[derive(Component, Default)]
pub struct Outfeed {
    pub speed: f32,
    pub travel_m: f64,
}

/// Parts at the outfeed's end, and since when.
#[derive(Component)]
pub struct Waiting(pub f64);

/// What the cell counted. Parts are conserved: released = on the belts +
/// taken off + fallen.
#[derive(Resource, Default, Debug)]
pub struct CellStats {
    pub released: u32,
    pub taken_off: u32,
    pub fallen: u32,
}
// ANCHOR_END: cell_components

/// The cell's signals by role.
#[derive(Resource, Clone, Copy, Debug)]
pub struct CellSignals {
    pub infeed_end: Entity,
    pub at_stop: Entity,
    pub outfeed_end: Entity,
    pub stop: Entity,
    pub drive: Entity,
    pub encoder: Entity,
}

impl CellSignals {
    /// The six signals: the three barriers, the stop, the drive, the encoder.
    pub fn all(&self) -> [Entity; 6] {
        [
            self.infeed_end,
            self.at_stop,
            self.outfeed_end,
            self.stop,
            self.drive,
            self.encoder,
        ]
    }
}

/// What the operator of the cell asks for: keys write it, the control
/// logic turns it into commands.
#[derive(Resource, Debug)]
pub struct Requests {
    /// Hold parts at the stop (the pin rises when it can), or let them pass.
    pub hold: bool,
    /// Run the outfeed's drive.
    pub run_outfeed: bool,
}

impl Default for Requests {
    fn default() -> Self {
        Self {
            hold: true,
            run_outfeed: true,
        }
    }
}

/// When the feeder releases its next part: a stream of its own.
#[derive(Resource)]
struct Feeder {
    rng: ChaCha8Rng,
    next_s: f64,
}

/// The cell: its belts, stop and barriers, its six signals fed by the
/// simulation, its control logic, a feeder and an operator. Needs Avian with
/// the belts' hooks and `FlowPlugin` (`headless_flow_app`), `SignalsPlugin`
/// and `SimulationSourcePlugin`.
pub struct TransferCellPlugin;

impl Plugin for TransferCellPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<CellStats>()
            .init_resource::<Requests>()
            .insert_resource(Feeder {
                rng: stream_rng(RUN_SEED, "feeder", "releases"),
                next_s: 0.0,
            })
            // Signal time is the time of the physics state (see
            // `follow_physics_clock`).
            .insert_resource(SignalClock {
                now_s: 0.0,
                follow_time: false,
            })
            .add_systems(Startup, (spawn_cell, spawn_signals_of_cell).chain())
            .add_systems(
                FixedUpdate,
                (
                    (follow_physics_clock, measure_cell)
                        .chain()
                        .before(SignalSystems::Acquire),
                    control_cell.in_set(SignalSystems::Control),
                    (actuate_cell, feed_parts, take_off_parts)
                        .chain()
                        .after(SignalSystems::Dispatch),
                ),
            );
    }
}

// ANCHOR: spawn_cell
fn spawn_cell(mut commands: Commands) {
    // The infeed: a belt along x with two guides.
    let length = -INFEED_START;
    let belt = Vec3::new(length, 0.04, 0.30);
    let middle = Vec3::new(INFEED_START / 2.0, INFEED_TOP - belt.y / 2.0, 0.0);
    commands.spawn((
        fixture(
            "infeed",
            belt,
            middle,
            Quat::IDENTITY,
            BELT_FRICTION,
            Look::Belt,
        ),
        Belt {
            speed: INFEED_SPEED,
        },
    ));
    for side in [-1.0, 1.0] {
        let guide = Vec3::new(length, 0.08, GUIDE);
        let z = side * (belt.z + GUIDE) / 2.0;
        let center = Vec3::new(INFEED_START / 2.0, INFEED_TOP, z);
        commands.spawn(guide_bundle("infeed guide", guide, center, Quat::IDENTITY));
    }

    // The outfeed: a belt along z, its local x turned to the world's z.
    let along_z = Quat::from_rotation_y(-FRAC_PI_2);
    let length = OUTFEED_END - OUTFEED_START;
    let belt = Vec3::new(length, 0.04, OUTFEED_WIDTH);
    let middle_z = (OUTFEED_START + OUTFEED_END) / 2.0;
    let center = Vec3::new(OUTFEED_X, OUTFEED_TOP - belt.y / 2.0, middle_z);
    commands.spawn((
        fixture("outfeed", belt, center, along_z, BELT_FRICTION, Look::Belt),
        Belt { speed: 0.0 },
        Outfeed::default(),
    ));
    // The fence across from the transfer, a back plate behind it, and the
    // near guide after the opening the parts come through.
    let fence = Vec3::new(length, 0.08, GUIDE);
    let fence_x = OUTFEED_X + (OUTFEED_WIDTH + GUIDE) / 2.0;
    let center = Vec3::new(fence_x, OUTFEED_TOP, middle_z);
    commands.spawn(guide_bundle("fence", fence, center, along_z));
    let back = Vec3::new(OUTFEED_WIDTH, 0.08, GUIDE);
    let center = Vec3::new(OUTFEED_X, OUTFEED_TOP, OUTFEED_START - GUIDE / 2.0);
    commands.spawn(guide_bundle("back plate", back, center, Quat::IDENTITY));
    let near_from = 0.20;
    let near = Vec3::new(OUTFEED_END - near_from, 0.08, GUIDE);
    let near_x = OUTFEED_X - (OUTFEED_WIDTH + GUIDE) / 2.0;
    let center = Vec3::new(near_x, OUTFEED_TOP, (near_from + OUTFEED_END) / 2.0);
    commands.spawn(guide_bundle("near guide", near, center, along_z));
    let end = Vec3::new(OUTFEED_WIDTH, 0.10, 0.02);
    let center = Vec3::new(OUTFEED_X, OUTFEED_TOP + end.y / 2.0, OUTFEED_END + 0.01);
    commands.spawn(guide_bundle("end stop", end, center, Quat::IDENTITY));

    // The pin: kinematic, so it pushes parts and is never pushed back. It
    // starts raised.
    commands.spawn((
        Name::new("pin"),
        Pin,
        Slab {
            size: PIN,
            look: Look::Steel,
        },
        RigidBody::Kinematic,
        Collider::cuboid(PIN.x, PIN.y, PIN.z),
        Friction::new(STEEL_FRICTION),
        Transform::from_xyz(OUTFEED_X, PIN_RAISED_Y, STOP_Z),
    ));

    // Barriers, across the parts' path at their mid-height.
    let mid = PART_SIZE.y / 2.0;
    let across_x = Vec3::new(0.01, 0.01, 0.28);
    let across_z = Vec3::new(OUTFEED_WIDTH - 0.02, 0.01, 0.01);
    let entry_spot = Vec3::new(PART_SIZE.x + 0.02, 0.01, 0.28);
    let entry_x = INFEED_START + 0.09;
    // In front of the stop, a zone rather than a beam: from a part waiting
    // at the pin to just past the pin.
    let stop_zone = Vec3::new(OUTFEED_WIDTH - 0.02, 0.01, 0.13);
    let spots = [
        (
            Spot::Entry,
            entry_spot,
            Vec3::new(entry_x, INFEED_TOP + mid, 0.0),
        ),
        (
            Spot::InfeedEnd,
            across_x,
            Vec3::new(-0.15, INFEED_TOP + mid, 0.0),
        ),
        (
            Spot::AtStop,
            stop_zone,
            Vec3::new(OUTFEED_X, OUTFEED_TOP + mid, STOP_Z - 0.045),
        ),
        (
            Spot::OutfeedEnd,
            across_z,
            Vec3::new(OUTFEED_X, OUTFEED_TOP + mid, OUTFEED_END - 0.05),
        ),
    ];
    for (spot, size, center) in spots {
        commands.spawn((
            Name::new(format!("{spot:?}")),
            spot,
            Slab {
                size,
                look: Look::Barrier,
            },
            barrier(size, center, Quat::IDENTITY),
        ));
    }

    // The floor catches what falls off; an observer counts it.
    commands
        .spawn((
            fixture(
                "floor",
                Vec3::new(8.0, 0.1, 8.0),
                Vec3::new(0.0, -0.05, 0.0),
                Quat::IDENTITY,
                0.6,
                Look::Frame,
            ),
            CollisionEventsEnabled,
        ))
        .observe(part_fell);
}

fn guide_bundle(name: &str, size: Vec3, center: Vec3, rotation: Quat) -> impl Bundle {
    fixture(name, size, center, rotation, STEEL_FRICTION, Look::Steel)
}
// ANCHOR_END: spawn_cell

// ANCHOR: part_fell
/// A rare event about one entity: an observer. The part left the belts.
fn part_fell(
    hit: On<CollisionStart>,
    parts: Query<(), With<RigidBody>>,
    mut stats: ResMut<CellStats>,
    mut commands: Commands,
) {
    if parts.contains(hit.collider2) {
        stats.fallen += 1;
        commands.entity(hit.collider2).despawn();
    }
}
// ANCHOR_END: part_fell

// ANCHOR: spawn_signals
/// The cell's six signals, fed by the simulation. Chapter 6's cell read its
/// signals from a tag map file; these are written out in code.
fn spawn_signals_of_cell(mut commands: Commands) {
    let source = commands
        .spawn((Name::new("simulation"), SimulationSource))
        .id();
    let cell = commands.spawn((Name::new("Cell"), Cell)).id();
    let mut spawn = |tag: &str, kind, unit: &str, imperfections, initial| {
        let signal = Signal {
            tag: tag.to_string(),
            kind,
            value: if unit == "bool" {
                ValueKind::Bool
            } else {
                ValueKind::Number
            },
            unit: unit.to_string(),
            address: String::new(),
            scale: 1.0,
            offset: 0.0,
            // The encoder and the actuators' feedback report ten times a
            // second, as a PLC reads its inputs every scan; a feedback
            // that only reported changes could never confirm a command
            // its actuator already obeys. The barriers report changes.
            period_s: (unit == "mm" || kind == SignalKind::Actuator).then_some(0.1),
            timeout_s: (kind == SignalKind::Actuator).then_some(2.0),
            deadband: if unit == "m/s" { 0.002 } else { 0.0 },
            low: None,
            high: None,
        };
        let entity = spawn_signal(&mut commands, &signal, cell, source);
        let sim = simulated(RUN_SEED, tag, initial, imperfections);
        commands.entity(entity).insert(sim);
        entity
    };
    use SignalKind::{Actuator, Sensor};
    let ideal = Imperfections::IDEAL;
    // A light barrier answers within a few milliseconds of the beam.
    let barrier = Imperfections {
        delay_s: 0.004,
        ..ideal
    };
    let signals = CellSignals {
        infeed_end: spawn("infeed.end", Sensor, "bool", barrier, Value::Bool(false)),
        at_stop: spawn(
            "outfeed.at_stop",
            Sensor,
            "bool",
            barrier,
            Value::Bool(false),
        ),
        outfeed_end: spawn("outfeed.end", Sensor, "bool", barrier, Value::Bool(false)),
        stop: spawn("outfeed.stop", Actuator, "bool", ideal, Value::Bool(true)),
        drive: spawn("outfeed.drive", Actuator, "m/s", ideal, Value::Number(0.0)),
        encoder: spawn(
            "outfeed.encoder",
            Sensor,
            "mm",
            Imperfections {
                resolution: 1.0,
                ..ideal
            },
            Value::Number(0.0),
        ),
    };
    commands.insert_resource(signals);
}
// ANCHOR_END: spawn_signals

// ANCHOR: follow_physics_clock
/// Signal time is the time of the physics state the plant is measured on:
/// in `FixedUpdate`, the state the last step left. Not the frame's time,
/// and not the fixed clock, which is already a step ahead.
fn follow_physics_clock(physics: Res<Time<Physics>>, mut clock: ResMut<SignalClock>) {
    clock.now_s = physics.elapsed_secs_f64();
}
// ANCHOR_END: follow_physics_clock

// ANCHOR: measure_cell
/// What perfect sensors would report, from the last physics step: the
/// barriers' levels, the pin's height, the drive's speed and the drum's
/// travel.
fn measure_cell(
    signals: Res<CellSignals>,
    barriers: Query<(&Spot, &Barrier)>,
    pin: Single<&Position, With<Pin>>,
    outfeed: Single<&Outfeed>,
    mut truths: Query<&mut TrueValue>,
) -> Result {
    let level = |wanted: Spot| {
        let found = barriers.iter().find(|(spot, _)| **spot == wanted);
        Value::Bool(found.is_some_and(|(_, barrier)| barrier.interrupted))
    };
    let truth = [
        (signals.infeed_end, level(Spot::InfeedEnd)),
        (signals.at_stop, level(Spot::AtStop)),
        (signals.outfeed_end, level(Spot::OutfeedEnd)),
        (signals.stop, Value::Bool(pin.y >= PIN_RAISED_Y - 0.001)),
        (signals.drive, Value::Number(f64::from(outfeed.speed))),
        (signals.encoder, Value::Number(outfeed.travel_m * 1000.0)),
    ];
    for (entity, value) in truth {
        truths.get_mut(entity)?.0 = value;
    }
    Ok(())
}
// ANCHOR_END: measure_cell

// ANCHOR: control_cell
/// The cell's control logic. It reads readings and writes commands. The
/// pin may rise only while nothing is in front of it: a pin raised under a
/// part lifts it. A reading that cannot be trusted keeps it down.
fn control_cell(
    signals: Res<CellSignals>,
    requests: Res<Requests>,
    readings: Query<&Reading>,
    mut actuators: Query<&mut ActuatorCommand>,
) -> Result {
    let at_stop = readings.get(signals.at_stop)?;
    let clear = at_stop.quality.is_good() && at_stop.value == Value::Bool(false);
    let [mut stop, mut drive] =
        actuators.get_many_mut([signals.stop, signals.drive])?;
    let raised = stop.value == Some(Value::Bool(true));
    if !requests.hold {
        stop.set(Value::Bool(false));
    } else if !raised && clear {
        stop.set(Value::Bool(true));
    }
    let speed = if requests.run_outfeed {
        OUTFEED_SPEED
    } else {
        0.0
    };
    drive.set(Value::Number(speed));
    Ok(())
}
// ANCHOR_END: control_cell

// ANCHOR: actuate_cell
/// The actuators follow what reached them: the pin moves toward its end
/// position at its stroke speed, the drive ramps toward its speed, and the
/// drum turns with the belt.
fn actuate_cell(
    time: Res<Time>,
    signals: Res<CellSignals>,
    actuations: Query<&Actuation>,
    mut pin: Single<(&Position, &mut LinearVelocity), With<Pin>>,
    mut outfeed: Single<(&mut Outfeed, &mut Belt)>,
) {
    let dt = time.delta_secs();
    let reached = |entity| actuations.get(entity).ok().map(|a| a.0);
    let raise = reached(signals.stop)
        .and_then(|v| v.as_bool())
        .unwrap_or(true);
    let target = if raise { PIN_RAISED_Y } else { PIN_LOWERED_Y };
    // A kinematic body moves by its velocity; land exactly on the target.
    let (position, velocity) = &mut *pin;
    let remaining = target - position.y;
    let step = STOP_STROKE_SPEED * dt;
    velocity.y = remaining.clamp(-step, step) / dt;

    let wanted = reached(signals.drive).and_then(|v| v.as_number());
    let wanted = wanted.unwrap_or(0.0) as f32;
    let (state, belt) = &mut *outfeed;
    let change = DRIVE_ACCELERATION * dt;
    state.speed += (wanted - state.speed).clamp(-change, change);
    state.travel_m += f64::from(state.speed * dt);
    // Only a real change marks the belt changed, and resets its contacts.
    if belt.speed != state.speed {
        belt.speed = state.speed;
    }
}
// ANCHOR_END: actuate_cell

/// Releases a part onto the infeed's entry at random intervals, when the
/// entry is clear.
fn feed_parts(
    mut commands: Commands,
    physics: Res<Time<Physics>>,
    mut feeder: ResMut<Feeder>,
    mut stats: ResMut<CellStats>,
    barriers: Query<(&Spot, &Barrier)>,
) -> Result {
    let now = physics.elapsed_secs_f64();
    let covered = barriers
        .iter()
        .any(|(spot, barrier)| *spot == Spot::Entry && barrier.interrupted);
    if now < feeder.next_s || covered {
        return Ok(());
    }
    let gap = Exp::new(1.0 / MEAN_RELEASE_S)?.sample(&mut feeder.rng);
    feeder.next_s = now + gap.max(0.8);
    stats.released += 1;
    let center = Vec3::new(INFEED_START + 0.09, INFEED_TOP + PART_SIZE.y / 2.0, 0.0);
    let name = format!("part {}", stats.released);
    commands.spawn(part(name, center, Quat::IDENTITY));
    Ok(())
}

/// The operator takes a part that has rested at the outfeed's end for a
/// while: it leaves the simulation inside a barrier.
fn take_off_parts(
    mut commands: Commands,
    physics: Res<Time<Physics>>,
    end: Query<(&Spot, &CollidingEntities)>,
    waiting: Query<&Waiting>,
    mut stats: ResMut<CellStats>,
) {
    let now = physics.elapsed_secs_f64();
    for (spot, inside) in &end {
        if *spot != Spot::OutfeedEnd {
            continue;
        }
        for &part in inside.iter() {
            match waiting.get(part) {
                Err(_) => {
                    commands.entity(part).insert(Waiting(now));
                }
                Ok(since) if now - since.0 >= TAKE_AFTER_S => {
                    stats.taken_off += 1;
                    commands.entity(part).despawn();
                }
                Ok(_) => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use bevy::ecs::system::RunSystemOnce;
    use bevy::time::TimeUpdateStrategy;

    use super::*;
    use crate::headless_flow_app;

    const RAISED: Option<Value> = Some(Value::Bool(true));
    const LOWERED: Option<Value> = Some(Value::Bool(false));

    /// One pass of the control logic: the stop's and the drive's commands,
    /// for the barrier at the stop, the stop's last command and the
    /// operator's requests.
    fn control(
        at_stop: bool,
        quality: Quality,
        raised: bool,
        requests: Requests,
    ) -> (Option<Value>, Option<Value>) {
        let mut world = World::new();
        let mut spawn = || world.spawn_empty().id();
        let signals = CellSignals {
            infeed_end: spawn(),
            at_stop: spawn(),
            outfeed_end: spawn(),
            stop: spawn(),
            drive: spawn(),
            encoder: spawn(),
        };
        world.entity_mut(signals.at_stop).insert(Reading {
            value: Value::Bool(at_stop),
            at_s: 0.0,
            arrived_s: 0.0,
            quality,
        });
        let mut stop = ActuatorCommand::default();
        stop.set(Value::Bool(raised));
        world.entity_mut(signals.stop).insert(stop);
        world
            .entity_mut(signals.drive)
            .insert(ActuatorCommand::default());
        world.insert_resource(signals);
        world.insert_resource(requests);
        let controlled: Result = world.run_system_once(control_cell).unwrap();
        controlled.unwrap();
        let commanded = |entity| world.get::<ActuatorCommand>(entity).unwrap().value;
        (commanded(signals.stop), commanded(signals.drive))
    }

    #[test]
    fn the_pin_rises_only_over_a_clear_spot() {
        let good = Quality::Good;
        let hold = Requests::default;
        assert_eq!(control(false, good, false, hold()).0, RAISED);
        // A part in front of the pin, or a reading that cannot be trusted:
        // the pin stays down.
        assert_eq!(control(true, good, false, hold()).0, LOWERED);
        let stale = Quality::Uncertain(Cause::Stale);
        assert_eq!(control(false, stale, false, hold()).0, LOWERED);
        // A raised pin stays up while it holds a part.
        assert_eq!(control(true, good, true, hold()).0, RAISED);
    }

    #[test]
    fn the_operator_lets_parts_pass_and_stops_the_drive() {
        let pass = Requests {
            hold: false,
            run_outfeed: false,
        };
        let (stop, drive) = control(false, Quality::Good, true, pass);
        assert_eq!((stop, drive), (LOWERED, Some(Value::Number(0.0))));
        let (_, drive) = control(false, Quality::Good, true, Requests::default());
        assert_eq!(drive, Some(Value::Number(OUTFEED_SPEED)));
    }

    /// The plant on its own: the six signals on fresh entities, the pin at
    /// `pin_y`, the outfeed at rest, and a clock whose last step was a 64th
    /// of a second.
    fn plant_world(pin_y: f32) -> (World, CellSignals) {
        let mut world = World::new();
        let mut time = Time::<()>::default();
        time.advance_by(Duration::from_secs_f64(1.0 / 64.0));
        world.insert_resource(time);
        let mut spawn = || world.spawn_empty().id();
        let signals = CellSignals {
            infeed_end: spawn(),
            at_stop: spawn(),
            outfeed_end: spawn(),
            stop: spawn(),
            drive: spawn(),
            encoder: spawn(),
        };
        world.insert_resource(signals);
        world.spawn((
            Pin,
            Position(Vec3::new(OUTFEED_X, pin_y, STOP_Z)),
            LinearVelocity::ZERO,
        ));
        world.spawn((Outfeed::default(), Belt { speed: 0.0 }));
        (world, signals)
    }

    fn set_pin_height(world: &mut World, y: f32) {
        let mut pin = world.query_filtered::<&mut Position, With<Pin>>();
        pin.single_mut(world).unwrap().y = y;
    }

    fn pin_velocity(world: &mut World) -> f32 {
        let mut pin = world.query_filtered::<&LinearVelocity, With<Pin>>();
        pin.single(world).unwrap().y
    }

    #[test]
    fn the_plant_reports_its_barriers_pin_drive_and_encoder() {
        let (mut world, signals) = plant_world(PIN_RAISED_Y);
        for signal in signals.all() {
            world
                .entity_mut(signal)
                .insert(TrueValue(Value::Bool(false)));
        }
        // The entry's barrier has no signal: it must not stand in for another.
        for (spot, interrupted) in [
            (Spot::Entry, true),
            (Spot::InfeedEnd, false),
            (Spot::AtStop, true),
            (Spot::OutfeedEnd, false),
        ] {
            world.spawn((
                spot,
                Barrier {
                    interrupted,
                    ..default()
                },
            ));
        }
        let mut outfeed = world.query::<&mut Outfeed>();
        *outfeed.single_mut(&mut world).unwrap() = Outfeed {
            speed: 0.25,
            travel_m: 1.5,
        };
        let measured: Result = world.run_system_once(measure_cell).unwrap();
        measured.unwrap();
        let truth = |world: &World, signal| world.get::<TrueValue>(signal).unwrap().0;
        assert_eq!(truth(&world, signals.infeed_end), Value::Bool(false));
        assert_eq!(truth(&world, signals.at_stop), Value::Bool(true));
        assert_eq!(truth(&world, signals.outfeed_end), Value::Bool(false));
        assert_eq!(truth(&world, signals.stop), Value::Bool(true));
        assert_eq!(truth(&world, signals.drive), Value::Number(0.25));
        assert_eq!(truth(&world, signals.encoder), Value::Number(1500.0));
        // Two millimeters down, the pin no longer counts as raised.
        set_pin_height(&mut world, PIN_RAISED_Y - 0.002);
        let measured: Result = world.run_system_once(measure_cell).unwrap();
        measured.unwrap();
        assert_eq!(truth(&world, signals.stop), Value::Bool(false));
    }

    #[test]
    fn the_pin_strokes_at_its_speed_and_lands_on_its_end_position() {
        let (mut world, signals) = plant_world(PIN_RAISED_Y);
        // Nothing reached the valve yet: the pin stays raised.
        world.run_system_once(actuate_cell).unwrap();
        assert_eq!(pin_velocity(&mut world), 0.0);
        // Lowered: at the stroke speed while the end is more than a step away...
        let lower = Actuation(Value::Bool(false));
        world.entity_mut(signals.stop).insert(lower);
        world.run_system_once(actuate_cell).unwrap();
        assert_eq!(pin_velocity(&mut world), -STOP_STROKE_SPEED);
        // ...and, a millimeter above it, exactly that millimeter in one step.
        set_pin_height(&mut world, PIN_LOWERED_Y + 0.001);
        world.run_system_once(actuate_cell).unwrap();
        let moved = pin_velocity(&mut world) / 64.0;
        assert!((moved + 0.001).abs() < 1e-6, "{moved}");
    }

    #[test]
    fn the_drive_ramps_to_its_speed_and_the_encoder_counts_its_travel() {
        let (mut world, signals) = plant_world(PIN_RAISED_Y);
        let run = Actuation(Value::Number(OUTFEED_SPEED));
        world.entity_mut(signals.drive).insert(run);
        // 0.5 s to reach 0.25 m/s at 0.5 m/s², then a quarter second at speed.
        for _ in 0..48 {
            world.run_system_once(actuate_cell).unwrap();
        }
        let mut outfeed = world.query::<(&Outfeed, &Belt)>();
        let (drive, belt) = outfeed.single(&world).unwrap();
        assert_eq!(drive.speed, 0.25);
        assert_eq!(belt.speed, drive.speed);
        // Each step travels at the speed it ramped to: 6.25 cm at speed, and
        // 6.45 cm while ramping, 6.25 cm and half a step at full speed.
        let ramp = 0.0625 + 0.25 / 64.0 / 2.0;
        assert!(
            (drive.travel_m - (ramp + 0.0625)).abs() < 1e-9,
            "{}",
            drive.travel_m
        );
    }

    /// The whole cell, headless, a second of physics per update.
    fn cell_app(requests: Requests) -> App {
        let mut app = headless_flow_app();
        app.add_plugins((
            SignalsPlugin::default(),
            SimulationSourcePlugin,
            TransferCellPlugin,
        ))
        .insert_resource(requests)
        .insert_resource(TimeUpdateStrategy::FixedTimesteps(64))
        .insert_resource(Time::<Virtual>::from_max_delta(Duration::from_secs(2)));
        app.finish();
        app.cleanup();
        app
    }

    fn parts_on_belts(app: &mut App) -> u32 {
        let mut names = app.world_mut().query::<&Name>();
        let parts = names.iter(app.world()).filter(|n| n.starts_with("part "));
        parts.count() as u32
    }

    #[test]
    fn parts_pass_the_cell_and_are_conserved() {
        let mut app = cell_app(Requests {
            hold: false,
            run_outfeed: true,
        });
        for _ in 0..30 {
            app.update();
        }
        let on_belts = parts_on_belts(&mut app);
        let stats = app.world().resource::<CellStats>();
        assert!(stats.taken_off > 0, "{stats:?}");
        assert_eq!(stats.fallen, 0);
        assert_eq!(stats.released, on_belts + stats.taken_off + stats.fallen);
    }

    #[test]
    fn the_stop_holds_parts_and_its_barrier_sees_them() {
        let mut app = cell_app(Requests::default());
        for _ in 0..30 {
            app.update();
        }
        let signals = *app.world().resource::<CellSignals>();
        let world = app.world();
        let at_stop = world.get::<Reading>(signals.at_stop).unwrap();
        assert_eq!(at_stop.value, Value::Bool(true));
        assert!(at_stop.quality.is_good());
        let stop = world.get::<Reading>(signals.stop).unwrap();
        assert_eq!(stop.value, Value::Bool(true));
        assert_eq!(world.resource::<CellStats>().taken_off, 0);
    }
}
