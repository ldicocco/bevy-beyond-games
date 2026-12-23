//! The sorter: a stop and a pusher on a belt, two pneumatic cylinders.
//!
//! Housings come along a belt. A stop pin, raised by a cylinder from
//! below the belt, holds each one at the sorting spot, where a barrier sees
//! it and a sensor reads its mark: parts marked as rejects by an upstream
//! inspection are pushed sideways onto a reject chute by a second cylinder,
//! the others pass when the pin goes down. Each cylinder has two reed
//! switches. As in Chapter 6, the plant writes what perfect sensors would
//! report and follows what reached its valves; the sequence reads readings
//! and writes commands, and stops in a fault when a confirmation does not
//! come in time.

use std::f32::consts::FRAC_PI_2;

use avian3d::prelude::*;
use bevy::prelude::*;
use bevy_rand::prelude::ChaCha8Rng;
use rand::RngExt;
use rand_distr::{Distribution, Exp};
use twin2_physics::flow::{Barrier, Belt, FlowLayer, barrier};
use twin2_physics::mechanisms::{Cylinder, CylinderState, cylinder_joint};
use twin2_signals::prelude::*;
use twin2_signals::seeds::stream_rng;

use crate::{
    BELT_FRICTION, BELT_TOP, Look, PART_SIZE, STEEL_FRICTION, Slab, fixture, part,
};

/// Every stream of the sorter is keyed on this run seed (Chapter 2).
pub const RUN_SEED: u64 = 1;
const BELT_START: f32 = -2.0;
const BELT_END: f32 = 1.6;
const BELT_SPEED: f32 = 0.25;
const WIDTH: f32 = 0.14;
/// Where the pin stops parts: the front of a held part touches it.
pub const STOP_X: f32 = 0.0;
/// The sorting spot: the center of a part held at the pin.
const SPOT_X: f32 = STOP_X - 0.01 - PART_SIZE.x / 2.0;
/// How far the pusher travels: from the near guide's line to past the far
/// one, so that a part leaves the belt. Its head is a block as deep as the
/// stroke: extended, it fills the spot, so the next part cannot slip in
/// behind it and be pushed back off the belt's near side as it returns.
const PUSH_STROKE: f32 = 0.24;
const HEAD: Vec3 = Vec3::new(0.14, 0.05, PUSH_STROKE);
/// The pin, and its stroke: from below the belt to 4 cm above it.
const PIN: Vec3 = Vec3::new(0.02, 0.06, WIDTH - 0.01);
const PIN_STROKE: f32 = 0.06;
/// A share of the parts are marked as rejects; the feeder's mean interval.
const REJECT_SHARE: f64 = 0.3;
const MEAN_RELEASE_S: f64 = 3.0;
const TAKE_AFTER_S: f64 = 1.0;

// ANCHOR: components
/// Which barrier is which.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Spot {
    /// Over the belt's entry: the feeder waits while it is covered.
    Entry,
    /// At the pin: a part waits to be sorted.
    AtStop,
    /// The end of the belt, where good parts are taken off.
    End,
    /// The end of the reject chute.
    Rejects,
}

/// A part the upstream inspection marked as a reject.
#[derive(Component)]
pub struct Reject;

/// The two cylinders, by their joints' entities.
#[derive(Resource, Clone, Copy, Debug)]
pub struct Cylinders {
    pub stop: Entity,
    pub pusher: Entity,
}

/// The sorter's signals by role.
#[derive(Resource, Clone, Copy, Debug)]
pub struct SorterSignals {
    pub at_stop: Entity,
    pub reject: Entity,
    pub stop_raised: Entity,
    pub stop_lowered: Entity,
    pub pusher_extended: Entity,
    pub pusher_retracted: Entity,
    pub stop: Entity,
    pub pusher: Entity,
}

impl SorterSignals {
    /// The eight signals, each valve before its two switches.
    pub fn all(&self) -> [Entity; 8] {
        [
            self.at_stop,
            self.reject,
            self.stop,
            self.stop_raised,
            self.stop_lowered,
            self.pusher,
            self.pusher_extended,
            self.pusher_retracted,
        ]
    }
}
// ANCHOR_END: components

// ANCHOR: sequence
/// The sorter's steps. Each waits for a sensor to confirm its command.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Sort {
    /// The pin is up; waiting for a part at the stop.
    #[default]
    Wait,
    /// A reject: the pusher extends...
    Push,
    /// ...and retracts.
    Return,
    /// A good part: the pin goes down...
    Lower,
    /// ...the part leaves the spot...
    Pass,
    /// ...and the pin comes up again.
    Raise,
    /// A confirmation did not come in time.
    Fault,
}

impl Sort {
    fn timeout_s(self) -> Option<f64> {
        match self {
            Sort::Wait | Sort::Fault => None,
            Sort::Push | Sort::Return | Sort::Lower | Sort::Raise => Some(1.0),
            Sort::Pass => Some(3.0),
        }
    }
}

/// Where the sequence is, since when, and what it counted.
#[derive(Resource, Debug, Default)]
pub struct Sorter {
    pub step: Sort,
    pub since_s: f64,
    /// The step that timed out, while in `Fault`.
    pub fault: Option<Sort>,
    pub passed: u32,
    pub rejected: u32,
    /// How long the pusher took from its command to its extended switch.
    pub last_push_s: Option<f64>,
}
// ANCHOR_END: sequence

/// What the scene counted.
#[derive(Resource, Default, Debug)]
pub struct SorterStats {
    pub released: u32,
    pub taken_off: u32,
    pub rejects_out: u32,
    pub fallen: u32,
}

/// What the operator asks for: keys write it.
#[derive(Resource, Debug)]
pub struct Operator {
    pub feeding: bool,
    /// The supply pressure, in bar.
    pub pressure_bar: f32,
    /// Something jams the reject chute.
    pub jammed: bool,
    /// A request to leave `Fault`, cleared when the sequence takes it.
    pub reset: bool,
}

impl Default for Operator {
    fn default() -> Self {
        Self {
            feeding: true,
            pressure_bar: 6.0,
            jammed: false,
            reset: false,
        }
    }
}

/// The block that jams the chute (`J`).
#[derive(Component)]
pub struct Jam;

#[derive(Resource)]
struct Feeder {
    rng: ChaCha8Rng,
    next_s: f64,
}

#[derive(Component)]
struct Waiting(f64);

/// The sorter: its belts, cylinders, barriers and signals, its sequence, a
/// feeder and an operator. Needs `headless_app`'s plugins (or the same in a
/// window), `SignalsPlugin` and `SimulationSourcePlugin`.
pub struct SorterPlugin;

impl Plugin for SorterPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<SorterStats>()
            .init_resource::<Operator>()
            .init_resource::<Sorter>()
            .insert_resource(Feeder {
                rng: stream_rng(RUN_SEED, "feeder", "releases"),
                next_s: 0.0,
            })
            .insert_resource(SignalClock {
                now_s: 0.0,
                follow_time: false,
            })
            .add_systems(Startup, (spawn_sorter, spawn_sorter_signals).chain())
            .add_systems(
                FixedUpdate,
                (
                    (follow_physics_clock, measure_sorter)
                        .chain()
                        .before(SignalSystems::Acquire),
                    control_sorter.in_set(SignalSystems::Control),
                    (actuate_sorter, operate, feed_parts, take_off_parts)
                        .chain()
                        .after(SignalSystems::Dispatch),
                ),
            );
    }
}

fn spawn_sorter(mut commands: Commands) {
    let top = BELT_TOP;
    // Two belts, split at the pin: the one after it runs twice as fast, so
    // a part that passes pulls away from the one behind it, and the barrier
    // at the pin sees the gap between them (Chapter 8's first exercise). It
    // is 5 mm lower: a box sliding from one box onto another of the same
    // height catches on the second one's edge.
    for (name, from, to, speed, drop) in [
        ("belt", BELT_START, STOP_X, BELT_SPEED, 0.0),
        ("outfeed belt", STOP_X, BELT_END, 2.0 * BELT_SPEED, 0.005),
    ] {
        let belt = Vec3::new(to - from, 0.04, WIDTH);
        let center = Vec3::new((from + to) / 2.0, top - drop - belt.y / 2.0, 0.0);
        commands.spawn((
            fixture(
                name,
                belt,
                center,
                Quat::IDENTITY,
                BELT_FRICTION,
                Look::Belt,
            ),
            Belt { speed },
        ));
    }
    // Guides on both sides, open where the pusher's head passes.
    let gap = (SPOT_X - HEAD.x / 2.0 - 0.01, SPOT_X + HEAD.x / 2.0 + 0.01);
    for side in [-1.0, 1.0] {
        let z = side * (WIDTH + 0.01) / 2.0;
        for (from, to) in [(BELT_START, gap.0), (gap.1, BELT_END)] {
            let size = Vec3::new(to - from, 0.08, 0.01);
            let center = Vec3::new((from + to) / 2.0, top, z);
            commands.spawn(guide("guide", size, center, Quat::IDENTITY));
        }
    }
    let end = Vec3::new(0.02, 0.08, WIDTH);
    let center = Vec3::new(BELT_END + 0.01, top, 0.0);
    commands.spawn(guide("end stop", end, center, Quat::IDENTITY));

    // The reject chute: a belt across, a centimeter lower, beyond the far
    // guide's opening, with guides of its own.
    let chute_length = 1.2;
    let south = Quat::from_rotation_y(-FRAC_PI_2);
    let chute_z0 = WIDTH / 2.0 + 0.01;
    let chute_mid = chute_z0 + chute_length / 2.0;
    let chute_top = top - 0.01;
    let chute = Vec3::new(chute_length, 0.04, 0.20);
    commands.spawn((
        fixture(
            "reject chute",
            chute,
            Vec3::new(SPOT_X, chute_top - chute.y / 2.0, chute_mid),
            south,
            BELT_FRICTION,
            Look::Belt,
        ),
        Belt { speed: 0.3 },
    ));
    for side in [-1.0, 1.0] {
        let size = Vec3::new(chute_length, 0.08, 0.01);
        let x = SPOT_X + side * (chute.z + 0.01) / 2.0;
        let center = Vec3::new(x, chute_top, chute_mid);
        commands.spawn(guide("chute guide", size, center, south));
    }
    let center = Vec3::new(SPOT_X, chute_top, chute_z0 + chute_length + 0.01);
    commands.spawn(guide(
        "chute end",
        Vec3::new(0.02, 0.08, 0.20),
        center,
        south,
    ));

    // The frame both cylinders are mounted on.
    let frame = commands
        .spawn((
            Name::new("frame"),
            RigidBody::Static,
            Transform::from_xyz(SPOT_X, 0.0, 0.0),
        ))
        .id();

    // The stop: a pin raised from below the belt by a 16 mm cylinder. The
    // pin passes through a slot in the belt: it touches only parts.
    let pin_up = top + 0.04 - PIN.y / 2.0;
    let pin_center = Vec3::new(STOP_X + PIN.x / 2.0, pin_up, 0.0);
    let pin = commands
        .spawn((
            Name::new("pin"),
            Slab {
                size: PIN,
                look: Look::Steel,
            },
            RigidBody::Dynamic,
            Collider::cuboid(PIN.x, PIN.y, PIN.z),
            CollisionLayers::new(FlowLayer::Fixture, FlowLayer::Part),
            Friction::new(STEEL_FRICTION),
            Mass(1.0),
            Transform::from_translation(pin_center),
        ))
        .id();
    let mut stop = Cylinder::new(PIN_STROKE, 0.6, Cylinder::force_from(16.0, 6.0));
    // Extended is up: the cylinder extends upward from its lowest point.
    stop.extend = true;
    let stop_joint = commands
        .spawn((
            Name::new("stop cylinder"),
            cylinder_joint(
                frame,
                pin,
                Vec3::Y,
                (
                    pin_center - Vec3::Y * PIN_STROKE - Vec3::X * SPOT_X,
                    Vec3::ZERO,
                ),
                &stop,
            ),
            stop,
            JointForces::new(),
        ))
        .id();

    // ANCHOR: pusher
    // The pusher: a 16 mm cylinder on the near side, its head pushing
    // across the belt (+z). Head and rod weigh 1.5 kg.
    let head_center = Vec3::new(SPOT_X, top + 0.035, -(WIDTH + HEAD.z) / 2.0);
    let head = commands
        .spawn((
            Name::new("pusher head"),
            Slab {
                size: HEAD,
                look: Look::Steel,
            },
            RigidBody::Dynamic,
            Collider::cuboid(HEAD.x, HEAD.y, HEAD.z),
            CollisionLayers::new(FlowLayer::Fixture, FlowLayer::Part),
            // A slippery plastic face. A head that drags the next part
            // sideways as it returns pulls the part's corner onto the end
            // of the near guide, where it catches.
            Friction::new(0.02).with_combine_rule(CoefficientCombine::Min),
            Mass(1.5),
            Transform::from_translation(head_center),
        ))
        .id();
    let pusher = Cylinder::new(PUSH_STROKE, 0.5, Cylinder::force_from(16.0, 6.0));
    let pusher_joint = commands
        .spawn((
            Name::new("pusher cylinder"),
            cylinder_joint(
                frame,
                head,
                Vec3::Z,
                (head_center - Vec3::X * SPOT_X, Vec3::ZERO),
                &pusher,
            ),
            pusher,
            JointForces::new(),
        ))
        .id();
    // ANCHOR_END: pusher
    commands.insert_resource(Cylinders {
        stop: stop_joint,
        pusher: pusher_joint,
    });

    let mid = top + PART_SIZE.y / 2.0;
    let spots = [
        (
            Spot::Entry,
            Vec3::new(0.14, 0.01, 0.12),
            Vec3::new(BELT_START + 0.08, mid, 0.0),
            Quat::IDENTITY,
        ),
        // Just in front of the pin: it sees a part only once the part has
        // reached the pin, not while it is still on its way.
        (
            Spot::AtStop,
            Vec3::new(0.01, 0.01, 0.12),
            Vec3::new(STOP_X - 0.02, mid, 0.0),
            Quat::IDENTITY,
        ),
        (
            Spot::End,
            Vec3::new(0.06, 0.01, 0.12),
            Vec3::new(BELT_END - 0.05, mid, 0.0),
            Quat::IDENTITY,
        ),
        (
            Spot::Rejects,
            Vec3::new(0.06, 0.01, 0.18),
            Vec3::new(
                SPOT_X,
                chute_top + PART_SIZE.y / 2.0,
                chute_z0 + chute_length - 0.07,
            ),
            south,
        ),
    ];
    for (spot, size, center, rotation) in spots {
        commands.spawn((
            Name::new(format!("{spot:?}")),
            spot,
            Slab {
                size,
                look: Look::Barrier,
            },
            barrier(size, center, rotation),
        ));
    }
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

fn guide(name: &str, size: Vec3, center: Vec3, rotation: Quat) -> impl Bundle {
    fixture(name, size, center, rotation, STEEL_FRICTION, Look::Steel)
}

/// A part on the floor fell off: counted and removed.
fn part_fell(
    hit: On<CollisionStart>,
    slabs: Query<&Slab>,
    mut stats: ResMut<SorterStats>,
    mut commands: Commands,
) {
    let fallen = slabs.get(hit.collider2);
    if fallen.is_ok_and(|slab| matches!(slab.look, Look::Part | Look::Reject)) {
        stats.fallen += 1;
        commands.entity(hit.collider2).despawn();
    }
}

fn spawn_sorter_signals(mut commands: Commands) {
    let source = commands
        .spawn((Name::new("simulation"), SimulationSource))
        .id();
    let sorter = commands.spawn(Name::new("sorter")).id();
    let mut spawn = |tag: &str, kind, initial: bool| {
        let signal = Signal {
            tag: tag.to_string(),
            kind,
            value: ValueKind::Bool,
            unit: "bool".to_string(),
            address: String::new(),
            scale: 1.0,
            offset: 0.0,
            period_s: None,
            timeout_s: (kind == SignalKind::Actuator).then_some(1.0),
            deadband: 0.0,
            low: None,
            high: None,
        };
        let entity = spawn_signal(&mut commands, &signal, sorter, source);
        // Reed switches and barriers answer within a few milliseconds.
        let imperfections = Imperfections {
            delay_s: if kind == SignalKind::Sensor {
                0.005
            } else {
                0.0
            },
            ..Imperfections::IDEAL
        };
        let sim = simulated(RUN_SEED, tag, Value::Bool(initial), imperfections);
        commands.entity(entity).insert(sim);
        entity
    };
    use SignalKind::{Actuator, Sensor};
    let signals = SorterSignals {
        at_stop: spawn("sorter.at_stop", Sensor, false),
        reject: spawn("sorter.reject", Sensor, false),
        stop_raised: spawn("stop.raised", Sensor, true),
        stop_lowered: spawn("stop.lowered", Sensor, false),
        pusher_extended: spawn("pusher.extended", Sensor, false),
        pusher_retracted: spawn("pusher.retracted", Sensor, true),
        stop: spawn("stop.valve", Actuator, true),
        pusher: spawn("pusher.valve", Actuator, false),
    };
    commands.insert_resource(signals);
}

fn follow_physics_clock(physics: Res<Time<Physics>>, mut clock: ResMut<SignalClock>) {
    clock.now_s = physics.elapsed_secs_f64();
}

// ANCHOR: measure_sorter
/// What perfect sensors would report after the last step: the barrier at
/// the stop, the mark of the part in it, and the four reed switches. A
/// valve's feedback is what reached it.
fn measure_sorter(
    signals: Res<SorterSignals>,
    cylinders: Res<Cylinders>,
    barriers: Query<(&Spot, &Barrier, &CollidingEntities)>,
    rejects: Query<(), With<Reject>>,
    states: Query<&CylinderState>,
    actuations: Query<&Actuation>,
    mut truths: Query<&mut TrueValue>,
) -> Result {
    let at_stop = barriers.iter().find(|(spot, ..)| **spot == Spot::AtStop);
    let (present, marked) = at_stop.map_or((false, false), |(_, barrier, inside)| {
        let marked = inside.iter().any(|&part| rejects.contains(part));
        (barrier.interrupted, marked)
    });
    let stop = states.get(cylinders.stop)?;
    let pusher = states.get(cylinders.pusher)?;
    let truth = [
        (signals.at_stop, present),
        (signals.reject, marked),
        (signals.stop_raised, stop.extended),
        (signals.stop_lowered, stop.retracted),
        (signals.pusher_extended, pusher.extended),
        (signals.pusher_retracted, pusher.retracted),
    ];
    for (entity, value) in truth {
        truths.get_mut(entity)?.0 = Value::Bool(value);
    }
    for valve in [signals.stop, signals.pusher] {
        if let Ok(reached) = actuations.get(valve) {
            truths.get_mut(valve)?.0 = reached.0;
        }
    }
    Ok(())
}
// ANCHOR_END: measure_sorter

// ANCHOR: control_sorter
/// The sorter's sequence: commands once per step, then waits for the
/// switch that confirms it, with a timeout. A switch whose reading is not
/// good confirms nothing.
fn control_sorter(
    clock: Res<SignalClock>,
    signals: Res<SorterSignals>,
    mut sorter: ResMut<Sorter>,
    mut operator: ResMut<Operator>,
    readings: Query<&Reading>,
    mut actuators: Query<&mut ActuatorCommand>,
) -> Result {
    let now = clock.now_s;
    let is = |signal, wanted: bool| {
        readings
            .get(signal)
            .is_ok_and(|r| r.quality.is_good() && r.value == Value::Bool(wanted))
    };
    let [mut stop, mut pusher] =
        actuators.get_many_mut([signals.stop, signals.pusher])?;
    let step = sorter.step;
    let next = match step {
        Sort::Wait => (is(signals.at_stop, true) && is(signals.stop_raised, true))
            .then(|| {
                if is(signals.reject, true) {
                    pusher.set(Value::Bool(true));
                    Sort::Push
                } else {
                    stop.set(Value::Bool(false));
                    Sort::Lower
                }
            }),
        Sort::Push => is(signals.pusher_extended, true).then(|| {
            sorter.last_push_s = Some(now - sorter.since_s);
            pusher.set(Value::Bool(false));
            Sort::Return
        }),
        Sort::Return => is(signals.pusher_retracted, true).then(|| {
            sorter.rejected += 1;
            Sort::Wait
        }),
        Sort::Lower => is(signals.stop_lowered, true).then_some(Sort::Pass),
        Sort::Pass => is(signals.at_stop, false).then(|| {
            stop.set(Value::Bool(true));
            sorter.passed += 1;
            Sort::Raise
        }),
        Sort::Raise => is(signals.stop_raised, true).then_some(Sort::Wait),
        // An operator cleared the cause: retract the pusher, let a part
        // over the lowered pin pass, raise the pin once nothing is over it,
        // and start again.
        Sort::Fault => operator.reset.then(|| {
            operator.reset = false;
            pusher.set(Value::Bool(false));
            if is(signals.at_stop, false) {
                stop.set(Value::Bool(true));
                Sort::Raise
            } else if stop.value == Some(Value::Bool(false)) {
                Sort::Pass
            } else {
                Sort::Return
            }
        }),
    };
    if let Some(next) = next {
        if step == Sort::Fault {
            sorter.fault = None;
        }
        sorter.step = next;
        sorter.since_s = now;
    } else if let Some(limit) = step.timeout_s()
        && now - sorter.since_s > limit
    {
        sorter.fault = Some(step);
        sorter.step = Sort::Fault;
        sorter.since_s = now;
    }
    Ok(())
}
// ANCHOR_END: control_sorter

/// The valves follow what reached them; the supply pressure sets both
/// cylinders' force.
fn actuate_sorter(
    signals: Res<SorterSignals>,
    cylinders: Res<Cylinders>,
    operator: Res<Operator>,
    actuations: Query<&Actuation>,
    mut valves: Query<&mut Cylinder>,
) -> Result {
    let reached = |signal| actuations.get(signal).ok().and_then(|a| a.0.as_bool());
    let force = Cylinder::force_from(16.0, operator.pressure_bar);
    for (joint, signal, default) in [
        (cylinders.stop, signals.stop, true),
        (cylinders.pusher, signals.pusher, false),
    ] {
        let mut cylinder = valves.get_mut(joint)?;
        let extend = reached(signal).unwrap_or(default);
        if cylinder.extend != extend || cylinder.force != force {
            cylinder.extend = extend;
            cylinder.force = force;
        }
    }
    Ok(())
}

/// The jam: a block across the chute's mouth, while `J` says so.
fn operate(
    mut commands: Commands,
    operator: Res<Operator>,
    jams: Query<Entity, With<Jam>>,
) {
    if !operator.is_changed() {
        return;
    }
    match (operator.jammed, jams.iter().next()) {
        (true, None) => {
            let size = Vec3::new(0.30, 0.10, 0.04);
            let center = Vec3::new(SPOT_X, BELT_TOP + 0.04, WIDTH / 2.0 + 0.16);
            commands.spawn((
                Jam,
                fixture("jam", size, center, Quat::IDENTITY, 0.6, Look::Frame),
            ));
        }
        (false, Some(jam)) => commands.entity(jam).despawn(),
        _ => {}
    }
}

fn feed_parts(
    mut commands: Commands,
    physics: Res<Time<Physics>>,
    operator: Res<Operator>,
    mut feeder: ResMut<Feeder>,
    mut stats: ResMut<SorterStats>,
    barriers: Query<(&Spot, &Barrier)>,
) -> Result {
    let now = physics.elapsed_secs_f64();
    let covered = barriers
        .iter()
        .any(|(spot, barrier)| *spot == Spot::Entry && barrier.interrupted);
    if !operator.feeding || now < feeder.next_s || covered {
        return Ok(());
    }
    let gap = Exp::new(1.0 / MEAN_RELEASE_S)?.sample(&mut feeder.rng);
    feeder.next_s = now + gap.max(1.0);
    let reject = feeder.rng.random_bool(REJECT_SHARE);
    stats.released += 1;
    let center = Vec3::new(BELT_START + 0.08, BELT_TOP + PART_SIZE.y / 2.0, 0.0);
    let name = format!("part {}", stats.released);
    let mut entity = commands.spawn(part(name, center, Quat::IDENTITY));
    if reject {
        entity.insert((
            Reject,
            Slab {
                size: PART_SIZE,
                look: Look::Reject,
            },
        ));
    }
    Ok(())
}

/// An operator takes good parts off the belt's end, and rejects off the
/// chute's end, after they rested there for a moment.
fn take_off_parts(
    mut commands: Commands,
    physics: Res<Time<Physics>>,
    ends: Query<(&Spot, &CollidingEntities)>,
    waiting: Query<&Waiting>,
    mut stats: ResMut<SorterStats>,
) {
    let now = physics.elapsed_secs_f64();
    for (spot, inside) in &ends {
        if !matches!(spot, Spot::End | Spot::Rejects) {
            continue;
        }
        for &part in inside.iter() {
            match waiting.get(part) {
                Err(_) => {
                    commands.entity(part).insert(Waiting(now));
                }
                Ok(since) if now - since.0 >= TAKE_AFTER_S => {
                    match spot {
                        Spot::End => stats.taken_off += 1,
                        _ => stats.rejects_out += 1,
                    }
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
    use crate::headless_app;

    /// The sequence's world: its signals on fresh entities, every switch
    /// reading `false` with good quality, the valves without a command.
    fn sequence_world() -> (World, SorterSignals) {
        let mut world = World::new();
        let mut spawn = || world.spawn_empty().id();
        let signals = SorterSignals {
            at_stop: spawn(),
            reject: spawn(),
            stop_raised: spawn(),
            stop_lowered: spawn(),
            pusher_extended: spawn(),
            pusher_retracted: spawn(),
            stop: spawn(),
            pusher: spawn(),
        };
        for signal in signals.all() {
            let mut signal_entity = world.entity_mut(signal);
            if signal == signals.stop || signal == signals.pusher {
                signal_entity.insert(ActuatorCommand::default());
            } else {
                signal_entity.insert(reading(false, Quality::Good));
            }
        }
        world.insert_resource(signals);
        world.init_resource::<Sorter>();
        world.insert_resource(Operator::default());
        world.insert_resource(SignalClock {
            now_s: 0.0,
            follow_time: false,
        });
        (world, signals)
    }

    fn reading(value: bool, quality: Quality) -> Reading {
        Reading {
            value: Value::Bool(value),
            at_s: 0.0,
            arrived_s: 0.0,
            quality,
        }
    }

    /// Sets switches, then runs the sequence once at `now_s`; returns its step.
    fn tick(world: &mut World, now_s: f64, switches: &[(Entity, bool)]) -> Sort {
        for &(switch, value) in switches {
            world
                .entity_mut(switch)
                .insert(reading(value, Quality::Good));
        }
        world.resource_mut::<SignalClock>().now_s = now_s;
        let ran: Result = world.run_system_once(control_sorter).unwrap();
        ran.unwrap();
        world.resource::<Sorter>().step
    }

    fn valve(world: &World, valve: Entity) -> Option<Value> {
        world.get::<ActuatorCommand>(valve).unwrap().value
    }

    const ON: Option<Value> = Some(Value::Bool(true));
    const OFF: Option<Value> = Some(Value::Bool(false));

    #[test]
    fn a_reject_is_pushed_off_and_the_pusher_returns() {
        let (mut world, s) = sequence_world();
        let w = &mut world;
        let present = [(s.at_stop, true), (s.stop_raised, true), (s.reject, true)];
        assert_eq!(tick(w, 0.0, &[(s.pusher_retracted, true)]), Sort::Wait);
        assert_eq!(tick(w, 1.0, &present), Sort::Push);
        assert_eq!(valve(w, s.pusher), ON);
        assert_eq!(tick(w, 1.2, &[(s.pusher_retracted, false)]), Sort::Push);
        assert_eq!(tick(w, 1.5, &[(s.pusher_extended, true)]), Sort::Return);
        assert_eq!(valve(w, s.pusher), OFF);
        let gone = [(s.pusher_extended, false), (s.at_stop, false)];
        assert_eq!(tick(w, 1.6, &gone), Sort::Return);
        assert_eq!(tick(w, 2.0, &[(s.pusher_retracted, true)]), Sort::Wait);
        let sorter = world.resource::<Sorter>();
        assert_eq!((sorter.rejected, sorter.passed), (1, 0));
        assert_eq!(sorter.last_push_s, Some(0.5));
    }

    #[test]
    fn a_good_part_passes_under_the_lowered_pin() {
        let (mut world, s) = sequence_world();
        let w = &mut world;
        assert_eq!(
            tick(w, 1.0, &[(s.at_stop, true), (s.stop_raised, true)]),
            Sort::Lower
        );
        assert_eq!(valve(w, s.stop), OFF);
        let lowered = [(s.stop_raised, false), (s.stop_lowered, true)];
        assert_eq!(tick(w, 1.2, &lowered), Sort::Pass);
        assert_eq!(tick(w, 1.4, &[]), Sort::Pass);
        assert_eq!(tick(w, 2.0, &[(s.at_stop, false)]), Sort::Raise);
        assert_eq!(valve(w, s.stop), ON);
        let raised = [(s.stop_lowered, false), (s.stop_raised, true)];
        assert_eq!(tick(w, 2.3, &raised), Sort::Wait);
        assert_eq!(world.resource::<Sorter>().passed, 1);
    }

    #[test]
    fn a_switch_that_is_not_good_confirms_nothing() {
        let (mut world, s) = sequence_world();
        world
            .entity_mut(s.stop_raised)
            .insert(reading(true, Quality::Good));
        let stale = reading(true, Quality::Uncertain(Cause::Stale));
        world.entity_mut(s.at_stop).insert(stale);
        assert_eq!(tick(&mut world, 1.0, &[]), Sort::Wait);
        assert_eq!(valve(&world, s.stop), None);
    }

    #[test]
    fn a_late_confirmation_faults_and_a_reset_starts_again() {
        let (mut world, s) = sequence_world();
        let w = &mut world;
        assert_eq!(
            tick(w, 2.0, &[(s.at_stop, true), (s.stop_raised, true)]),
            Sort::Lower
        );
        // The pin's lowered switch never comes: a second is allowed.
        assert_eq!(tick(w, 3.0, &[]), Sort::Lower);
        assert_eq!(tick(w, 3.1, &[]), Sort::Fault);
        assert_eq!(w.resource::<Sorter>().fault, Some(Sort::Lower));
        assert_eq!(tick(w, 9.0, &[]), Sort::Fault);
        // A reset with the part still over the lowered pin: retract the
        // pusher and let the part pass; the pin rises once it has gone.
        w.resource_mut::<Operator>().reset = true;
        assert_eq!(tick(w, 10.0, &[]), Sort::Pass);
        assert_eq!(valve(w, s.pusher), OFF);
        assert!(!w.resource::<Operator>().reset);
        assert_eq!(w.resource::<Sorter>().fault, None);
        assert_eq!(tick(w, 10.5, &[(s.at_stop, false)]), Sort::Raise);
        assert_eq!(valve(w, s.stop), ON);
        assert_eq!(w.resource::<Sorter>().passed, 1);
    }

    #[test]
    fn a_reset_after_a_jammed_push_retracts_and_sorts_the_part_again() {
        let (mut world, s) = sequence_world();
        let w = &mut world;
        let present = [
            (s.at_stop, true),
            (s.stop_raised, true),
            (s.reject, true),
            (s.pusher_retracted, true),
        ];
        assert_eq!(tick(w, 1.0, &present), Sort::Push);
        // The jammed pusher leaves its retracted switch and never reaches
        // the extended one.
        assert_eq!(tick(w, 1.5, &[(s.pusher_retracted, false)]), Sort::Push);
        assert_eq!(tick(w, 2.1, &[]), Sort::Fault);
        assert_eq!(w.resource::<Sorter>().fault, Some(Sort::Push));
        // A reset with the reject still over the raised pin: the pusher
        // retracts, and the sequence takes the part from the start.
        w.resource_mut::<Operator>().reset = true;
        assert_eq!(tick(w, 5.0, &[]), Sort::Return);
        assert_eq!((valve(w, s.pusher), valve(w, s.stop)), (OFF, None));
        assert_eq!(tick(w, 5.4, &[(s.pusher_retracted, true)]), Sort::Wait);
        assert_eq!(tick(w, 5.5, &[]), Sort::Push);
        assert_eq!(valve(w, s.pusher), ON);
    }

    #[test]
    fn a_reset_with_the_spot_clear_raises_the_pin() {
        let (mut world, s) = sequence_world();
        let w = &mut world;
        let present = [(s.at_stop, true), (s.stop_raised, true)];
        assert_eq!(tick(w, 2.0, &present), Sort::Lower);
        let lowered = [(s.stop_raised, false), (s.stop_lowered, true)];
        assert_eq!(tick(w, 2.2, &lowered), Sort::Pass);
        // The part does not leave: three seconds are allowed.
        assert_eq!(tick(w, 5.0, &[]), Sort::Pass);
        assert_eq!(tick(w, 5.3, &[]), Sort::Fault);
        assert_eq!(w.resource::<Sorter>().fault, Some(Sort::Pass));
        // Someone takes the part off and resets: the pin rises.
        w.resource_mut::<Operator>().reset = true;
        assert_eq!(tick(w, 8.0, &[(s.at_stop, false)]), Sort::Raise);
        assert_eq!(valve(w, s.stop), ON);
        let raised = [(s.stop_lowered, false), (s.stop_raised, true)];
        assert_eq!(tick(w, 8.3, &raised), Sort::Wait);
        assert_eq!(w.resource::<Sorter>().passed, 0);
    }

    #[test]
    fn the_sorter_sorts_and_conserves_parts() {
        let mut app = headless_app();
        app.add_plugins((
            SignalsPlugin::default(),
            SimulationSourcePlugin,
            SorterPlugin,
        ))
        .insert_resource(TimeUpdateStrategy::FixedTimesteps(64))
        .insert_resource(Time::<Virtual>::from_max_delta(Duration::from_secs(2)));
        app.finish();
        app.cleanup();
        for _ in 0..20 {
            app.update();
        }
        let mut names = app.world_mut().query::<&Name>();
        let on_belts = names
            .iter(app.world())
            .filter(|name| name.starts_with("part "))
            .count() as u32;
        let world = app.world();
        let sorter = world.resource::<Sorter>();
        assert_ne!(sorter.step, Sort::Fault, "{sorter:?}");
        assert!(sorter.passed > 0 && sorter.rejected > 0, "{sorter:?}");
        let stats = world.resource::<SorterStats>();
        assert_eq!(stats.fallen, 0, "{stats:?}");
        let out = stats.taken_off + stats.rejects_out + stats.fallen;
        assert_eq!(stats.released, on_belts + out, "{stats:?}");
    }
}
