//! A funnel where oversized parts jam, and two ways to notice.
//!
//! A belt carries housings in a lane 24 cm wide into a funnel that centers
//! them into a lane 12 cm wide. Every sixth part is a housing of the next
//! size up, 15 cm wide, which wedges in the funnel; the parts behind it
//! queue up. Two things notice:
//!
//! - **The control logic**, as a real line would: a light barrier in the
//!   funnel's throat, a beam read through Chapter 6's signal layer, stays
//!   blocked longer than a part needs to pass. It knows that something is
//!   wrong at the funnel, not what.
//! - **The model's diagnosis**, which only a simulation can make: a part at
//!   rest on a running belt, with nothing ahead of it but a fixture. A cast
//!   of a slimmer copy of the part says what holds it.
//!
//! Both raise an entity event on the funnel, which the alarm list observes.

use std::collections::VecDeque;

use avian3d::prelude::*;
use bevy::prelude::*;
use bevy_rand::prelude::ChaCha8Rng;
use rand_distr::{Distribution, Exp};
use twin2_physics::flow::{Belt, FlowLayer};
use twin2_physics::sensing::{BoxPose, RayBarrier, ahead, ray_barrier, spot_is_free};
use twin2_signals::prelude::*;
use twin2_signals::seeds::stream_rng;

use crate::{BELT_FRICTION, BELT_TOP, Look, PartKind, STEEL_FRICTION, fixture, part};

pub const RUN_SEED: u64 = 11;

const BELT_START: f32 = -1.8;
const BELT_END: f32 = 1.4;
pub const BELT_SPEED: f32 = 0.25;
/// The wide lane, the funnel between `FUNNEL_START` and `FUNNEL_END`, and
/// the narrow lane after it.
const WIDE: f32 = 0.24;
const NARROW: f32 = 0.12;
pub const FUNNEL_START: f32 = -0.35;
pub const FUNNEL_END: f32 = -0.05;
/// The light barrier across the funnel's throat, where the funnel is 16 cm
/// wide: every part passes it, and a part that wedges sits in it.
pub const EYE_X: f32 = -0.15;
/// A part passes the barrier in half a second; blocked for longer than this
/// is a jam.
const EYE_JAM_S: f64 = 2.0;
/// A part slower than this is at rest; at rest for this long, it is
/// watched.
const AT_REST_MPS: f32 = 0.02;
const WATCH_AFTER_S: f64 = 1.0;
const ENTRY_X: f32 = -1.65;
const TAKE_OFF_X: f32 = 1.25;
const MEAN_RELEASE_S: f64 = 2.0;
const FEEDER_CYCLE_S: f64 = 0.8;
/// Every sixth part is oversized.
const ODD_EVERY: u32 = 6;

/// The funnel: the place where jams happen and alarms are raised.
#[derive(Component)]
pub struct Funnel;

/// On a part at rest: since when nothing explains its rest, on the physics
/// clock.
#[derive(Component, Debug, Clone, Copy)]
pub struct AtRest(pub f64);

/// On a part the watch found stuck, and what holds it.
#[derive(Component, Debug, Clone, Copy)]
pub struct Stuck {
    pub by: Entity,
    pub since_s: f64,
}

// ANCHOR: jam_events
/// Triggered on the funnel. `part` is `None` when the control logic raised
/// it: a barrier knows that something blocks it, not which part.
#[derive(EntityEvent, Debug, Clone)]
pub struct JamDetected {
    pub entity: Entity,
    pub at_s: f64,
    pub part: Option<Entity>,
    pub text: String,
}
// ANCHOR_END: jam_events

/// The alarm list: newest first.
#[derive(Resource, Default)]
pub struct Alarms(pub VecDeque<(f64, String)>);

/// The barrier's signal, and the control logic's memory.
#[derive(Resource, Debug)]
pub struct EyeLogic {
    pub signal: Entity,
    blocked_since: Option<f64>,
    raised: bool,
}

/// The feeder: how many parts it released, and when the next one is due.
#[derive(Resource)]
pub struct JamFeeder {
    pub on: bool,
    pub released: u32,
    next_s: f64,
    last_s: f64,
    rng: ChaCha8Rng,
}

/// What the operator asks for.
#[derive(Resource, Default)]
pub struct Operator {
    /// Pull the stuck parts out of the funnel.
    pub clear: bool,
}

/// The jam cell's systems. Requires `SensingPlugin`, `SignalsPlugin` and
/// `SimulationSourcePlugin`.
pub struct JamCellPlugin;

impl Plugin for JamCellPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Alarms>()
            .init_resource::<Operator>()
            .insert_resource(JamFeeder {
                on: true,
                released: 0,
                next_s: 0.5,
                last_s: f64::NEG_INFINITY,
                rng: stream_rng(RUN_SEED, "feeder", "parts"),
            })
            .add_systems(Startup, spawn_cell)
            .add_systems(
                FixedUpdate,
                (
                    (follow_physics_clock, measure_eye)
                        .chain()
                        .before(SignalSystems::Acquire),
                    watch_eye.in_set(SignalSystems::Control),
                    (watch_parts, feed, take_off, clear_jams)
                        .chain()
                        .after(SignalSystems::Publish),
                ),
            );
    }
}

fn spawn_cell(mut commands: Commands) {
    // The belt, wide enough for the wide lane, with its surface moving.
    let length = BELT_END - BELT_START;
    let size = Vec3::new(length, 0.04, WIDE + 0.02);
    let middle = Vec3::new((BELT_START + BELT_END) / 2.0, BELT_TOP - size.y / 2.0, 0.0);
    commands.spawn((
        fixture(
            "belt",
            size,
            middle,
            Quat::IDENTITY,
            BELT_FRICTION,
            Look::Belt,
        ),
        Belt { speed: BELT_SPEED },
    ));
    let guide = |name: &str, from: Vec2, to: Vec2| {
        // A plate 6 cm tall standing on the belt from `from` to `to` (x, z).
        let along = to - from;
        let size = Vec3::new(along.length(), 0.06, 0.01);
        let middle = (from + to) / 2.0;
        let yaw = -along.y.atan2(along.x);
        fixture(
            name,
            size,
            Vec3::new(middle.x, BELT_TOP + size.y / 2.0, middle.y),
            Quat::from_rotation_y(yaw),
            STEEL_FRICTION,
            Look::Steel,
        )
    };
    let funnel = commands
        .spawn((
            Name::new("funnel"),
            Funnel,
            Transform::default(),
            Visibility::default(),
        ))
        .id();
    for side in [-1.0, 1.0] {
        let wide = side * (WIDE / 2.0 + 0.005);
        let narrow = side * (NARROW / 2.0 + 0.005);
        commands.spawn(guide(
            "wide guide",
            Vec2::new(BELT_START, wide),
            Vec2::new(FUNNEL_START, wide),
        ));
        commands.spawn((
            guide(
                if side < 0.0 {
                    "funnel plate (right)"
                } else {
                    "funnel plate (left)"
                },
                Vec2::new(FUNNEL_START, wide),
                Vec2::new(FUNNEL_END, narrow),
            ),
            ChildOf(funnel),
        ));
        commands.spawn(guide(
            "narrow guide",
            Vec2::new(FUNNEL_END, narrow),
            Vec2::new(BELT_END, narrow),
        ));
    }
    // The light barrier across the funnel's throat, and its signal.
    let y = BELT_TOP + 0.04;
    commands.spawn((
        Name::new("funnel eye"),
        ray_barrier(
            Vec3::new(EYE_X, y, -WIDE / 2.0),
            Vec3::new(EYE_X, y, WIDE / 2.0),
            FlowLayer::sees_parts(),
        ),
    ));
    let source = commands
        .spawn((Name::new("simulation"), SimulationSource))
        .id();
    let signal = Signal {
        tag: "funnel.eye".into(),
        kind: SignalKind::Sensor,
        value: ValueKind::Bool,
        unit: "bool".into(),
        address: String::new(),
        scale: 1.0,
        offset: 0.0,
        period_s: None,
        timeout_s: None,
        deadband: 0.0,
        low: None,
        high: None,
    };
    let eye = spawn_signal(&mut commands, &signal, funnel, source);
    let response = Imperfections {
        delay_s: 0.004,
        ..Imperfections::IDEAL
    };
    commands.entity(eye).insert(simulated(
        RUN_SEED,
        "funnel.eye",
        Value::Bool(false),
        response,
    ));
    commands.insert_resource(EyeLogic {
        signal: eye,
        blocked_since: None,
        raised: false,
    });
    commands.entity(funnel).observe(note_jam);
}

fn follow_physics_clock(physics: Res<Time<Physics>>, mut clock: ResMut<SignalClock>) {
    clock.now_s = physics.elapsed_secs_f64();
}

fn measure_eye(
    logic: Res<EyeLogic>,
    eye: Single<&RayBarrier>,
    mut truths: Query<&mut TrueValue>,
) -> Result {
    truths.get_mut(logic.signal)?.0 = Value::Bool(eye.interrupted);
    Ok(())
}

// ANCHOR: watch_eye
/// The control logic's jam detection, from the barrier's reading: blocked
/// for longer than a part takes to pass. The barrier reports changes only,
/// so the time it has been blocked comes from the controller's own clock,
/// as a PLC's timer would.
fn watch_eye(
    mut logic: ResMut<EyeLogic>,
    clock: Res<SignalClock>,
    readings: Query<&Reading>,
    funnel: Single<Entity, With<Funnel>>,
    mut commands: Commands,
) -> Result {
    let eye = readings.get(logic.signal)?;
    let blocked = eye.quality.is_good() && eye.value == Value::Bool(true);
    match (blocked, logic.blocked_since) {
        (true, None) => logic.blocked_since = Some(eye.at_s),
        (false, Some(_)) => {
            logic.blocked_since = None;
            logic.raised = false;
        }
        _ => {}
    }
    if let Some(since) = logic.blocked_since
        && !logic.raised
        && clock.now_s - since > EYE_JAM_S
    {
        logic.raised = true;
        commands.trigger(JamDetected {
            entity: *funnel,
            at_s: clock.now_s,
            part: None,
            text: format!("funnel eye blocked for more than {EYE_JAM_S:.0} s"),
        });
    }
    Ok(())
}
// ANCHOR_END: watch_eye

// ANCHOR: watch_parts
/// The model's diagnosis, in every tick. A part at rest on the running belt
/// is asked what lies within a centimeter ahead of it. Another part: it
/// queues behind that one. Anything else, or nothing at all, for a second:
/// it is stuck, and the event says by what.
fn watch_parts(
    mut commands: Commands,
    physics: Res<Time<Physics>>,
    spatial: SpatialQuery,
    parts: Query<
        (
            Entity,
            &PartKind,
            &Position,
            &Rotation,
            &LinearVelocity,
            Option<&AtRest>,
            Option<&Stuck>,
        ),
        Without<Funnel>,
    >,
    is_part: Query<(), With<PartKind>>,
    names: Query<&Name>,
    funnel: Single<Entity, With<Funnel>>,
) {
    let now = physics.elapsed_secs_f64();
    for (entity, kind, position, rotation, velocity, at_rest, stuck) in &parts {
        if velocity.length() > AT_REST_MPS {
            if at_rest.is_some() || stuck.is_some() {
                commands.entity(entity).remove::<(AtRest, Stuck)>();
            }
            continue;
        }
        if stuck.is_some() {
            continue;
        }
        let sees = SpatialQueryFilter::from_excluded_entities([entity]);
        let body = BoxPose {
            size: kind.size(),
            center: position.0,
            rotation: rotation.0,
        };
        let hit = ahead(&spatial, body, Dir3::X, 0.01, 0.004, &sees);
        // `AtRest` counts the time a rest has gone unexplained: behind
        // another part, it starts again with every look.
        let queued = hit.is_some_and(|hit| is_part.contains(hit.entity));
        let since = match (queued, at_rest) {
            (true, _) | (false, None) => {
                commands.entity(entity).insert(AtRest(now));
                continue;
            }
            (false, Some(&AtRest(since))) => since,
        };
        if now - since < WATCH_AFTER_S {
            continue;
        }
        let by = hit.map_or(entity, |hit| hit.entity);
        commands.entity(entity).insert(Stuck { by, since_s: since });
        let what = if by == entity {
            "nothing ahead".to_string()
        } else {
            names.get(by).map_or("?".into(), ToString::to_string)
        };
        let name = names.get(entity).map_or("?".into(), ToString::to_string);
        commands.trigger(JamDetected {
            entity: *funnel,
            at_s: now,
            part: Some(entity),
            text: format!(
                "{name} ({kind:?}) stuck at x = {:.2} m, by {what}",
                position.x
            ),
        });
    }
}
// ANCHOR_END: watch_parts

/// The alarm list observes the funnel.
fn note_jam(jam: On<JamDetected>, mut alarms: ResMut<Alarms>) {
    alarms.0.push_front((jam.at_s, jam.text.clone()));
    alarms.0.truncate(6);
}

/// Sets the next part down when it is due and the entry spot is free.
fn feed(
    mut commands: Commands,
    physics: Res<Time<Physics>>,
    spatial: SpatialQuery,
    mut feeder: ResMut<JamFeeder>,
) {
    let now = physics.elapsed_secs_f64();
    if !feeder.on || now < feeder.next_s || now - feeder.last_s < FEEDER_CYCLE_S {
        return;
    }
    let spot = Vec3::new(0.16, 0.06, 0.16);
    let at = Vec3::new(ENTRY_X, BELT_TOP + 0.04, 0.0);
    if !spot_is_free(&spatial, spot, at, Quat::IDENTITY, &FlowLayer::sees_parts()) {
        return;
    }
    feeder.released += 1;
    let kind = if feeder.released.is_multiple_of(ODD_EVERY) {
        PartKind::Oversized
    } else {
        PartKind::Housing
    };
    let center = Vec3::new(ENTRY_X, BELT_TOP + kind.size().y / 2.0, 0.0);
    let name = format!("part {}", feeder.released);
    commands.spawn(part(kind, name, center, Quat::IDENTITY));
    feeder.last_s = now;
    let wait = Exp::new(1.0 / MEAN_RELEASE_S)
        .unwrap()
        .sample(&mut feeder.rng);
    feeder.next_s = now + wait;
}

fn take_off(mut commands: Commands, parts: Query<(Entity, &Position), With<PartKind>>) {
    for (entity, position) in &parts {
        if position.x > TAKE_OFF_X || position.y < BELT_TOP - 0.2 {
            commands.entity(entity).despawn();
        }
    }
}

/// The operator pulls the stuck parts out of the funnel.
fn clear_jams(
    mut commands: Commands,
    mut operator: ResMut<Operator>,
    stuck: Query<Entity, With<Stuck>>,
) {
    if std::mem::take(&mut operator.clear) {
        for entity in &stuck {
            commands.entity(entity).despawn();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A world with the funnel, its alarm list and the barrier's signal,
    /// and a schedule that runs the control logic.
    fn eye_world() -> (World, Schedule, Entity) {
        let mut world = World::new();
        world.init_resource::<Alarms>();
        world.init_resource::<SignalClock>();
        world.spawn(Funnel).observe(note_jam);
        let signal = world.spawn(Reading::none(ValueKind::Bool)).id();
        world.insert_resource(EyeLogic {
            signal,
            blocked_since: None,
            raised: false,
        });
        let mut schedule = Schedule::default();
        schedule.add_systems(watch_eye);
        (world, schedule, signal)
    }

    /// The barrier reports `blocked` at `at_s`, with `quality`.
    fn report(
        world: &mut World,
        signal: Entity,
        blocked: bool,
        at_s: f64,
        quality: Quality,
    ) {
        *world.get_mut::<Reading>(signal).unwrap() = Reading {
            value: Value::Bool(blocked),
            at_s,
            arrived_s: at_s,
            quality,
        };
    }

    /// Runs the control logic at `now_s` on the controller's clock, and
    /// returns how many alarms it has raised so far.
    fn look(world: &mut World, schedule: &mut Schedule, now_s: f64) -> usize {
        world.resource_mut::<SignalClock>().now_s = now_s;
        schedule.run(world);
        world.resource::<Alarms>().0.len()
    }

    #[test]
    fn the_eye_raises_one_alarm_per_blockage_on_the_controllers_clock() {
        let (mut world, mut schedule, eye) = eye_world();
        report(&mut world, eye, false, 0.0, Quality::Good);
        assert_eq!(look(&mut world, &mut schedule, 0.5), 0);
        // Blocked at 1 s: the reading keeps that time stamp while the
        // controller's clock runs on.
        report(&mut world, eye, true, 1.0, Quality::Good);
        assert_eq!(look(&mut world, &mut schedule, 1.0), 0);
        assert_eq!(look(&mut world, &mut schedule, 3.0), 0);
        assert_eq!(look(&mut world, &mut schedule, 3.1), 1);
        assert_eq!(look(&mut world, &mut schedule, 10.0), 1, "raised once");
        let (at_s, text) = &world.resource::<Alarms>().0[0];
        assert_eq!(
            (*at_s, text.as_str()),
            (3.1, "funnel eye blocked for more than 2 s")
        );
        // Clear, then blocked again: a new blockage, a new alarm.
        report(&mut world, eye, false, 11.0, Quality::Good);
        assert_eq!(look(&mut world, &mut schedule, 11.0), 1);
        report(&mut world, eye, true, 12.0, Quality::Good);
        assert_eq!(look(&mut world, &mut schedule, 13.9), 1);
        assert_eq!(look(&mut world, &mut schedule, 14.5), 2);
    }

    #[test]
    fn a_bad_reading_is_no_blockage() {
        let (mut world, mut schedule, eye) = eye_world();
        report(&mut world, eye, true, 1.0, Quality::Bad(Cause::LinkLost));
        assert_eq!(look(&mut world, &mut schedule, 1.0), 0);
        assert_eq!(look(&mut world, &mut schedule, 60.0), 0);
        assert_eq!(world.resource::<EyeLogic>().blocked_since, None);
    }

    #[test]
    fn the_operator_pulls_out_the_stuck_parts_once_asked() {
        let mut world = World::new();
        world.init_resource::<Operator>();
        let stuck = Stuck {
            by: Entity::PLACEHOLDER,
            since_s: 0.0,
        };
        let jammed = [world.spawn(stuck).id(), world.spawn(stuck).id()];
        let queued = world.spawn(AtRest(0.0)).id();
        let mut schedule = Schedule::default();
        schedule.add_systems(clear_jams);
        schedule.run(&mut world);
        assert!(jammed.iter().all(|&part| world.get_entity(part).is_ok()));
        world.resource_mut::<Operator>().clear = true;
        schedule.run(&mut world);
        assert!(jammed.iter().all(|&part| world.get_entity(part).is_err()));
        assert!(world.get_entity(queued).is_ok());
        // The request is taken: a part stuck later stays until asked again.
        assert!(!world.resource::<Operator>().clear);
        let later = world.spawn(stuck).id();
        schedule.run(&mut world);
        assert!(world.get_entity(later).is_ok());
    }
}
