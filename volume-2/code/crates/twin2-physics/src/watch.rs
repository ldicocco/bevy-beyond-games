//! The line's watch (Volume 2, Chapter 10): what spatial queries add to the
//! twin's physical mode.
//!
//! - **Stations become bodies.** Every station gets a static collider of
//!   its footprint, in a layer of its own that collides with nothing: rays,
//!   shape queries and the pointer see stations, parts never touch them.
//! - **A laser at every belt's entry** looks along the belt and measures
//!   the distance to the nearest part, or to the stop: the free length in
//!   front of the entry, as the twin's signal `<station>.infeed_distance`.
//! - **A watch for jams.** A part at rest on a running belt that has not
//!   arrived, with neither a part nor the stop right ahead of it, is
//!   jammed: the alarm says where, and what holds it. This is the model's
//!   diagnosis. A real controller sees a part that does not arrive in time.
//!
//! `drop_obstacle` lays something across a belt's guides, so that the
//! watch has something to find.
//!
//! Required: `TwinPhysicsPlugin` and `PhysicalTransportPlugin`.

use avian3d::prelude::*;
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use twin2_core::prelude::*;
use twin2_signals::prelude::*;

use crate::flow::{Belt, FlowLayer};
use crate::sensing::{BoxPose, DistanceSensor, SensingPlugin, ahead, distance_sensor};
use crate::transport::{
    Fixture, FixtureKind, FixtureOf, GUIDE_HEIGHT, OnBelt, PART_SIZE, PhysicalBelt,
    TransportStats,
};

/// A part slower than this is at rest.
const AT_REST_MPS: f32 = 0.02;
/// How long a part rests before the watch asks what holds it, and how often
/// the watch looks: four times a second is plenty for a jam.
const WATCH_AFTER_S: f64 = 1.0;
const WATCH_EVERY_S: f64 = 0.25;
/// How far ahead the watch looks, and how much slimmer its copy of the
/// part is than the part (Chapter 10's `ahead`).
const GAP_M: f32 = 0.01;
const SLIM_M: f32 = 0.004;

// ANCHOR: station_body
/// Relationship on a station's body: the station it stands for.
#[derive(Component, Debug)]
#[relationship(relationship_target = StationBody)]
pub struct BodyOf(pub Entity);

/// On a station: its body, which goes with it.
#[derive(Component, Debug)]
#[relationship_target(relationship = BodyOf, linked_spawn)]
pub struct StationBody(Entity);

impl StationBody {
    pub fn body(&self) -> Entity {
        self.0
    }
}

/// A station's footprint as a static body that queries see and nothing
/// collides with: a member of `FlowLayer::Station` that filters no layer.
fn station_body(station: Entity, placement: &Placement) -> impl Bundle {
    let size = placement.size;
    (
        Name::new("station body"),
        BodyOf(station),
        RigidBody::Static,
        Collider::cuboid(size.x, size.y, size.z),
        CollisionLayers::new(FlowLayer::Station, LayerMask::NONE),
        Transform::from_translation(placement.floor + Vec3::Y * size.y / 2.0),
    )
}
// ANCHOR_END: station_body

/// On a conveyor: the laser at its entry, and the laser's signal.
#[derive(Component, Debug, Clone, Copy)]
pub struct QueueLaser {
    pub sensor: Entity,
    pub signal: Entity,
}

/// On a part at rest on a belt: since when nothing explains its rest, on
/// the model's clock.
#[derive(Component, Debug, Clone, Copy)]
pub struct AtRest(pub f64);

/// On a part the watch found jammed: what holds it (the part itself if
/// nothing is ahead of it), and since when it rests.
#[derive(Component, Debug, Clone, Copy)]
pub struct Jammed {
    pub by: Entity,
    pub since_s: f64,
}

/// Something lying across a belt's guides: a carton, a tool, a broken
/// guide plate.
#[derive(Component, Debug)]
pub struct Obstacle;

/// A fault to drill the watch with: an obstacle across the line's first
/// belt, 1.6 m before its stop, once the run is `0` seconds old.
#[derive(Resource, Debug, Clone, Copy)]
pub struct ObstacleAt(pub f64);

/// The line's watch: station bodies, entry lasers and the jam watch.
pub struct LineWatchPlugin;

impl Plugin for LineWatchPlugin {
    fn build(&self, app: &mut App) {
        // The lasers read after every step (Chapter 10's sensors).
        if !app.is_plugin_added::<SensingPlugin>() {
            app.add_plugins(SensingPlugin);
        }
        app.add_observer(forget_the_last_belt);
        app.add_systems(
            FixedUpdate,
            (build_station_bodies, follow_placements, build_lasers)
                .before(TwinSignalsSync)
                .run_if(in_state(AppState::Ready)),
        )
        .add_systems(
            FixedUpdate,
            measure_lasers
                .after(TwinSignalsSync)
                .before(SignalSystems::Acquire)
                .run_if(in_state(AppState::Ready)),
        )
        .add_systems(
            FixedUpdate,
            (
                watch_belts
                    .in_set(SimSystems::Measure)
                    .run_if(in_state(SimState::Running)),
                drop_scheduled_obstacle
                    .in_set(SimSystems::Transfer)
                    .run_if(resource_exists::<ObstacleAt>),
            ),
        );
    }
}

/// A station that has no body yet.
type Bodiless = (With<Station>, Without<StationBody>);

/// Every station without a body gets one: at startup, after a rebuild,
/// after a scenario is loaded.
fn build_station_bodies(
    mut commands: Commands,
    stations: Query<(Entity, &Placement), Bodiless>,
) {
    for (station, placement) in &stations {
        commands.spawn(station_body(station, placement));
    }
}

/// A patched layout moves the stations' bodies with them.
fn follow_placements(
    stations: Query<(&Placement, &StationBody), Changed<Placement>>,
    mut bodies: Query<&mut Position, With<BodyOf>>,
) {
    for (placement, body) in &stations {
        if let Ok(mut position) = bodies.get_mut(body.0) {
            position.0 = placement.floor + Vec3::Y * placement.size.y / 2.0;
        }
    }
}

// ANCHOR: build_lasers
/// Every belt without a laser gets one, at its start, at the parts'
/// mid-height, looking along it; and the laser's signal, mounted on the
/// conveyor and fed by the twin's simulation. Both go with the conveyor.
fn build_lasers(
    mut commands: Commands,
    config: Res<LineConfig>,
    sources: Res<TwinSources>,
    belts: Query<(Entity, &PhysicalBelt, &ToStation), Without<QueueLaser>>,
    names: Query<&Name>,
) {
    for (conveyor, belt, to) in &belts {
        let path = belt.path;
        let origin = path.start + Vec3::Y * PART_SIZE.y / 2.0;
        let direction = Dir3::new(path.direction()).expect("a belt has a direction");
        // Parts, and the belt's fixtures: the stop ends every beam.
        let sees = SpatialQueryFilter::from_mask([FlowLayer::Part, FlowLayer::Fixture]);
        let range = path.length() + 0.05;
        let sensor = commands
            .spawn((
                Name::new("entry laser"),
                FixtureOf(conveyor),
                distance_sensor(origin, direction, range, sees),
            ))
            .id();
        let station = names.get(to.0).map_or("?".into(), |n| station_prefix(n));
        let tag = format!("{station}.infeed_distance");
        let signal = Signal {
            tag: tag.clone(),
            kind: SignalKind::Sensor,
            value: ValueKind::Number,
            unit: "m".into(),
            address: String::new(),
            scale: 1.0,
            offset: 0.0,
            period_s: Some(0.1),
            timeout_s: None,
            deadband: 0.0,
            low: None,
            high: None,
        };
        let signal = spawn_signal(&mut commands, &signal, conveyor, sources.simulation);
        // A time-of-flight laser: millimeter steps, two millimeters of noise.
        let laser = Imperfections {
            noise_sd: 0.002,
            resolution: 0.001,
            ..Imperfections::IDEAL
        };
        let initial = Value::Number(f64::from(path.length()));
        commands
            .entity(signal)
            .insert(simulated(config.seed, &tag, initial, laser));
        commands
            .entity(conveyor)
            .insert(QueueLaser { sensor, signal });
    }
}

/// What a perfect laser would report, from its last reading after the step.
fn measure_lasers(
    lasers: Query<&QueueLaser>,
    sensors: Query<&DistanceSensor>,
    mut truths: Query<&mut TrueValue>,
) {
    for laser in &lasers {
        let (Ok(sensor), Ok(mut truth)) =
            (sensors.get(laser.sensor), truths.get_mut(laser.signal))
        else {
            continue;
        };
        if let Some(distance) = sensor.distance_m {
            truth.0 = Value::Number(f64::from(distance));
        }
    }
}
// ANCHOR_END: build_lasers

/// A part on a belt as the jam watch sees it: where it is, how fast it
/// moves, and whether it rests or is jammed already.
type WatchedPart = (
    &'static Part,
    &'static Position,
    &'static Rotation,
    &'static LinearVelocity,
    Option<&'static AtRest>,
    Option<&'static Jammed>,
);

/// What the jam watch looks at: the conveyors, their belts, and the parts
/// on them.
#[derive(SystemParam)]
struct Watched<'w, 's> {
    conveyors:
        Query<'w, 's, (&'static Conveyor, &'static PhysicalBelt, &'static ToStation)>,
    belts: Query<'w, 's, &'static Belt>,
    parts: Query<'w, 's, WatchedPart, With<OnBelt>>,
}

/// What the jam watch can see ahead of a part, and what it calls it.
#[derive(SystemParam)]
struct Lookout<'w, 's> {
    spatial: SpatialQuery<'w, 's>,
    is_part: Query<'w, 's, (), With<Part>>,
    fixtures: Query<'w, 's, &'static Fixture>,
    names: Query<'w, 's, &'static Name>,
}

// ANCHOR: watch_belts
/// The jam watch, four times a second. On a running belt, every part that
/// has not arrived and rests is asked what lies right ahead of it. A part:
/// it queues. The belt's stop: it waits there. Anything else, or nothing,
/// for a second: it is jammed, and the alarm says where and by what, once.
fn watch_belts(
    mut commands: Commands,
    line: Single<(&SimClock, &LineRun, &mut AlarmLog)>,
    watched: Watched,
    lookout: Lookout,
    mut stats: ResMut<TransportStats>,
    mut last_look_s: Local<f64>,
) {
    let Watched {
        conveyors,
        belts,
        parts,
    } = watched;
    let Lookout {
        spatial,
        is_part,
        fixtures,
        names,
    } = lookout;
    let (clock, run, mut alarms) = line.into_inner();
    let now = clock.now_s;
    if now - *last_look_s < WATCH_EVERY_S && now >= *last_look_s {
        return;
    }
    *last_look_s = now;
    for (conveyor, belt, to) in &conveyors {
        if belts.get(belt.belt).is_ok_and(|b| b.speed == 0.0) {
            continue;
        }
        let direction =
            Dir3::new(belt.path.direction()).expect("a belt has a direction");
        for carried in conveyor.load.iter().filter(|c| c.arrived_at.is_none()) {
            let Ok((part, position, rotation, velocity, at_rest, jammed)) =
                parts.get(carried.part)
            else {
                continue;
            };
            let entity = carried.part;
            if velocity.length() > AT_REST_MPS {
                if at_rest.is_some() || jammed.is_some() {
                    commands.entity(entity).remove::<(AtRest, Jammed)>();
                }
                continue;
            }
            if jammed.is_some() {
                continue;
            }
            let sees =
                SpatialQueryFilter::from_mask([FlowLayer::Part, FlowLayer::Fixture])
                    .with_excluded_entities([entity]);
            let body = BoxPose {
                size: PART_SIZE,
                center: position.0,
                rotation: rotation.0,
            };
            let hit = ahead(&spatial, body, direction, GAP_M, SLIM_M, &sees);
            let explained = hit.is_some_and(|hit| {
                is_part.contains(hit.entity)
                    || fixtures
                        .get(hit.entity)
                        .is_ok_and(|f| f.kind == FixtureKind::Stop)
            });
            // `AtRest` counts the time a rest has gone unexplained: queued,
            // or at the stop, it starts again with every look.
            let since = match (explained, at_rest) {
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
            commands
                .entity(entity)
                .insert(Jammed { by, since_s: since });
            let what = if by == entity {
                "nothing ahead".to_string()
            } else {
                names.get(by).map_or("?".into(), ToString::to_string)
            };
            let before_stop = (belt.path.end - position.0).dot(*direction);
            let station = names.get(to.0).map_or("?".into(), Name::to_string);
            alarms.notice(
                now - run.started_at_s,
                &station,
                format!(
                    "part {} jammed on the infeed belt, {before_stop:.2} m before the \
                     stop, held by {what}",
                    part.serial
                ),
            );
            stats.jams += 1;
        }
    }
}
// ANCHOR_END: watch_belts

/// A part set onto a belt starts with a clean record. Its rest in the
/// last belt's queue says nothing about this belt, and the watch may look
/// in the very tick the part lands, still at rest.
fn forget_the_last_belt(set_on: On<Insert<OnBelt>>, mut commands: Commands) {
    commands
        .entity(set_on.entity)
        .try_remove::<(AtRest, Jammed)>();
}

// ANCHOR: drop_obstacle
/// Lays an obstacle across the guides of `conveyor`'s belt, `before_stop_m`
/// before its stop: a board 2 cm thick on the guides' tops, which a part's
/// upper half runs into. It goes with the conveyor.
pub fn drop_obstacle(
    commands: &mut Commands,
    conveyor: Entity,
    belt: &PhysicalBelt,
    before_stop_m: f32,
) -> Entity {
    let size = Vec3::new(0.10, 0.02, 0.20);
    let center = belt.path.at(belt.path.length() - before_stop_m)
        + Vec3::Y * (GUIDE_HEIGHT + size.y / 2.0);
    commands
        .spawn((
            Name::new("obstacle"),
            Obstacle,
            Fixture {
                size,
                kind: FixtureKind::Obstacle,
            },
            FixtureOf(conveyor),
            RigidBody::Static,
            Collider::cuboid(size.x, size.y, size.z),
            Transform::from_translation(center).with_rotation(belt.rotation()),
        ))
        .id()
}
// ANCHOR_END: drop_obstacle

/// The line's first belt: the one that starts nearest the line's start.
pub fn first_belt<'a>(
    belts: impl Iterator<Item = (Entity, &'a PhysicalBelt)>,
) -> Option<(Entity, PhysicalBelt)> {
    belts
        .min_by(|a, b| a.1.path.start.x.total_cmp(&b.1.path.start.x))
        .map(|(entity, belt)| (entity, *belt))
}

fn drop_scheduled_obstacle(
    mut commands: Commands,
    at: Res<ObstacleAt>,
    line: Single<(&SimClock, &LineRun)>,
    belts: Query<(Entity, &PhysicalBelt)>,
) {
    let (clock, run) = *line;
    if clock.now_s - run.started_at_s < at.0 {
        return;
    }
    if let Some((conveyor, belt)) = first_belt(belts.iter()) {
        drop_obstacle(&mut commands, conveyor, &belt, 1.6);
        commands.remove_resource::<ObstacleAt>();
    }
}
