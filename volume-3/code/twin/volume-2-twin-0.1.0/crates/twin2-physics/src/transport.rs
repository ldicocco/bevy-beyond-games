//! The physical transport (Volume 2, Chapter 8): the twin's conveyors as
//! belts in Avian, its parts as bodies.
//!
//! The core's conveyors are a seam (refactoring 2): stations put parts on a
//! conveyor's entry and take them from its arrival end, and a transport
//! decides which parts are at that end. Here, every conveyor becomes a belt
//! along the layout's belt path, with guides, a fixed stop at its end, a
//! barrier in front of the stop and one over the entry:
//!
//! - a part put on a belt becomes a dynamic body at the entry, at rest;
//! - it has arrived while the barrier in front of the stop sees it;
//! - the entry is blocked while the entry barrier sees a part;
//! - a part a station takes leaves the simulation (its body is disabled)
//!   until it is put on the next belt;
//! - a part that falls off a belt hits the floor, an alarm says so, and it
//!   leaves the line.
//!
//! The belt runs at the speed that gives a free part the conveyor's
//! configured transit time, so both modes describe the same line. Capacity
//! stays a limit of the control: like the discrete mode, a station puts no
//! more than `capacity` parts on a belt, which could hold dozens.

use avian3d::prelude::*;
use bevy::ecs::entity::EntityHashSet;
use bevy::prelude::*;
use twin2_core::prelude::*;

use crate::flow::{Barrier, Belt, FlowLayer, barrier};

// ANCHOR: constants
/// A pump housing, as a box: length, height and width, in meters.
pub const PART_SIZE: Vec3 = Vec3::new(0.12, 0.08, 0.10);
/// The housing weighs 1.2 kg (data sheet).
pub const PART_MASS: f32 = 1.2;
/// The belts' width between their guides: the housing's 10 cm and 2 cm on
/// either side. Wider guides let a queue under pressure fold into two lanes.
pub const BELT_WIDTH: f32 = 0.14;
/// Where a part is set onto a belt: its center is this far from the start.
pub const ENTRY_M: f32 = PART_SIZE.x / 2.0 + 0.02;
// ANCHOR_END: constants

const BELT_THICKNESS: f32 = 0.04;
/// How far the guides stand above the belt's surface.
pub(crate) const GUIDE_HEIGHT: f32 = 0.04;
const SHEET: f32 = 0.01;
const BELT_FRICTION: f32 = 0.6;
const PART_FRICTION: f32 = 0.5;
const STEEL_FRICTION: f32 = 0.15;

/// What a static piece of a belt is, for views.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FixtureKind {
    Belt,
    Guide,
    Stop,
    Barrier,
    Floor,
    /// Something lying across a belt (Chapter 10's `drop_obstacle`).
    Obstacle,
}

/// A static piece of the physical line: its full size, so a view can give
/// it a mesh. Its collider has the same size.
#[derive(Component, Clone, Copy, Debug)]
pub struct Fixture {
    pub size: Vec3,
    pub kind: FixtureKind,
}

/// Relationship: this fixture belongs to that conveyor, and goes with it.
#[derive(Component, Debug)]
#[relationship(relationship_target = BeltFixtures)]
pub struct FixtureOf(pub Entity);

/// On a conveyor: the fixtures of its belt, kept by Bevy.
#[derive(Component, Debug)]
#[relationship_target(relationship = FixtureOf, linked_spawn)]
pub struct BeltFixtures(Vec<Entity>);

// ANCHOR: physical_belt
/// On a conveyor: its belt in the physics world.
#[derive(Component, Debug, Clone, Copy)]
pub struct PhysicalBelt {
    pub path: BeltPath,
    /// The belt itself, whose `Belt` speed carries the parts.
    pub belt: Entity,
    /// The barrier over the entry spot, and the one in front of the stop.
    pub entry: Entity,
    pub arrival: Entity,
}

/// On a part: it rides on this conveyor's belt, as a body.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub struct OnBelt(pub Entity);
// ANCHOR_END: physical_belt

/// On a part that hit the floor: the transport takes it off the line.
#[derive(Component, Debug)]
struct Fallen;

/// The floor under the line: it catches what falls off.
#[derive(Component, Debug)]
pub struct Floor;

/// What the physical transport counted.
#[derive(Resource, Debug, Default, Clone, PartialEq)]
pub struct TransportStats {
    /// Parts that fell off a belt.
    pub lost: u32,
    /// Jams the line's watch found (Chapter 10).
    pub jams: u32,
}

impl PhysicalBelt {
    /// The rotation that turns a fixture's `x` axis along the belt.
    pub fn rotation(&self) -> Quat {
        yaw(&self.path)
    }

    /// Where a part's center is when it is set onto the belt.
    pub fn entry_center(&self) -> Vec3 {
        self.path.at(ENTRY_M) + Vec3::Y * PART_SIZE.y / 2.0
    }
}

// ANCHOR: belt_speed
/// The speed at which a free part, set on at the entry, reaches the arrival
/// barrier in `transit_s`: from the entry spot to the spot where its front
/// meets the barrier, half a part short of the stop.
pub fn belt_speed(path: &BeltPath, transit_s: f32) -> f32 {
    let travel = path.length() - ENTRY_M - PART_SIZE.x;
    travel.max(0.0) / transit_s.max(0.1)
}
// ANCHOR_END: belt_speed

/// The physical transport. Add it next to `TwinPhysicsPlugin`, whose
/// physics plugins carry the belts' collision hooks.
pub struct PhysicalTransportPlugin;

impl Plugin for PhysicalTransportPlugin {
    fn build(&self, app: &mut App) {
        // ANCHOR: saved_physics
        // A scenario saved in the physical mode keeps where every part is
        // and how fast it moves (Chapter 11).
        app.world_mut()
            .get_resource_or_init::<SavedExtras>()
            .allow::<Position>()
            .allow::<Rotation>()
            .allow::<LinearVelocity>()
            .allow::<AngularVelocity>();
        // ANCHOR_END: saved_physics
        app.init_resource::<TransportStats>()
            .add_observer(transport_physically)
            .add_systems(Startup, spawn_floor)
            .add_systems(
                FixedUpdate,
                build_belts
                    .before(TwinSignalsSync)
                    .run_if(in_state(AppState::Ready)),
            )
            .add_systems(
                FixedUpdate,
                (take_off_fallen_parts, arrive_at_barriers)
                    .chain()
                    .in_set(SimSystems::Transport),
            )
            .add_systems(
                FixedUpdate,
                sync_bodies
                    .after(SimSystems::Transfer)
                    .before(SimSystems::Measure)
                    .run_if(in_state(SimState::Running)),
            );
    }
}

// ANCHOR: transport_physically
/// Every conveyor's parts move physically. An observer, so that a view
/// that decorates new conveyors already sees it.
fn transport_physically(add: On<Add<Conveyor>>, mut commands: Commands) {
    commands.entity(add.entity).insert(Transport::Physical);
}
// ANCHOR_END: transport_physically

/// A large static slab under the line. Parts that fall off a belt hit it,
/// and an observer takes note: a rare event, about one entity.
fn spawn_floor(mut commands: Commands) {
    let size = Vec3::new(200.0, 0.1, 200.0);
    commands
        .spawn((
            Name::new("floor"),
            Floor,
            Fixture {
                size,
                kind: FixtureKind::Floor,
            },
            RigidBody::Static,
            Collider::cuboid(size.x, size.y, size.z),
            CollisionEventsEnabled,
            Transform::from_xyz(0.0, -size.y / 2.0, 0.0),
        ))
        .observe(part_hit_the_floor);
}

// ANCHOR: part_hit_the_floor
/// A part on a belt touched the floor: it fell off. Marked here, inside
/// the physics step; taken off the line in the next tick.
fn part_hit_the_floor(
    hit: On<CollisionStart>,
    riding: Query<(), With<OnBelt>>,
    mut commands: Commands,
) {
    if riding.contains(hit.collider2) {
        commands.entity(hit.collider2).insert(Fallen);
    }
}
// ANCHOR_END: part_hit_the_floor

// ANCHOR: build_belts
/// Builds a belt for every conveyor that has none yet: when the line is
/// built or rebuilt, and when a scenario is loaded. A system rather than an
/// observer, so it sees complete entities (a loaded scenario adds their
/// components one at a time).
fn build_belts(
    mut commands: Commands,
    mut conveyors: Query<
        (Entity, &Name, &mut Conveyor, &FromStation, &ToStation),
        Without<PhysicalBelt>,
    >,
    placements: Query<&Placement>,
    saved: Query<SavedState>,
) {
    for (entity, name, mut conveyor, from, to) in &mut conveyors {
        let (Ok(from), Ok(to)) = (placements.get(from.0), placements.get(to.0)) else {
            continue;
        };
        let path = belt_path(from, to);
        let rotation = yaw(&path);
        let length = path.length();
        let up = Vec3::Y;
        let middle = path.start.midpoint(path.end);
        let fixture = |kind, size: Vec3, center: Vec3| {
            (
                Name::new(format!("{name}: {kind:?}")),
                Fixture { size, kind },
                FixtureOf(entity),
                RigidBody::Static,
                Collider::cuboid(size.x, size.y, size.z),
                Transform::from_translation(center).with_rotation(rotation),
            )
        };
        // The belt, with its `Belt` in the same bundle as its collider.
        let size = Vec3::new(length, BELT_THICKNESS, BELT_WIDTH);
        let speed = belt_speed(&path, conveyor.transit_s);
        let belt = commands
            .spawn((
                fixture(FixtureKind::Belt, size, middle - up * size.y / 2.0),
                Belt { speed },
                Friction::new(BELT_FRICTION),
            ))
            .id();
        let across = path.direction().cross(up);
        for side in [-1.0, 1.0] {
            let size = Vec3::new(length, BELT_THICKNESS + GUIDE_HEIGHT, SHEET);
            let offset = across * side * (BELT_WIDTH + SHEET) / 2.0;
            let center = middle + offset + up * (GUIDE_HEIGHT - BELT_THICKNESS) / 2.0;
            commands.spawn((
                fixture(FixtureKind::Guide, size, center),
                Friction::new(STEEL_FRICTION),
            ));
        }
        let size = Vec3::new(0.02, 0.10, BELT_WIDTH);
        let center = path.end + path.direction() * size.x / 2.0 + up * size.y / 2.0;
        commands.spawn((
            fixture(FixtureKind::Stop, size, center),
            Friction::new(STEEL_FRICTION),
        ));
        // The barriers: across the belt at the parts' mid-height, between
        // the guides. The one at the end covers the middle of a part
        // resting against the stop; the one at the entry, the entry spot.
        let mut sensor = |size: Vec3, center: Vec3| {
            commands
                .spawn((
                    Name::new(format!("{name}: barrier")),
                    Fixture {
                        size,
                        kind: FixtureKind::Barrier,
                    },
                    FixtureOf(entity),
                    barrier(size, center + up * PART_SIZE.y / 2.0, rotation),
                ))
                .id()
        };
        let beam = path.end - path.direction() * PART_SIZE.x / 2.0;
        let arrival = sensor(Vec3::new(0.01, 0.01, BELT_WIDTH - 0.02), beam);
        let entry_size = Vec3::new(PART_SIZE.x + 0.02, 0.01, BELT_WIDTH - 0.02);
        let entry = sensor(entry_size, path.at(ENTRY_M));
        let physical = PhysicalBelt {
            path,
            belt,
            entry,
            arrival,
        };
        // ANCHOR: restore_parts
        // Parts already on the conveyor: a scenario saved in the physical
        // mode put them back where they were, moving as they moved
        // (Chapter 11); the initial work in progress, or a scenario saved
        // in the discrete mode, waits in a queue at the stop. The barrier
        // decides again which of them has arrived.
        for (k, carried) in conveyor.load.iter_mut().enumerate() {
            carried.arrived_at = None;
            let mut part = commands.entity(carried.part);
            match saved.get(carried.part) {
                Ok((position, part_rotation, linear, angular)) => {
                    part.insert(part_body(entity, position.0, part_rotation.0));
                    part.insert((
                        linear.copied().unwrap_or_default(),
                        angular.copied().unwrap_or_default(),
                    ));
                }
                Err(_) => {
                    let along = length - PART_SIZE.x * (k as f32 + 0.5);
                    let center = path.at(along.max(ENTRY_M)) + up * PART_SIZE.y / 2.0;
                    part.insert(part_body(entity, center, rotation));
                }
            }
        }
        // ANCHOR_END: restore_parts
        commands.entity(entity).insert(physical);
    }
}

/// What a scenario saved in the physical mode keeps of a part.
type SavedState = (
    &'static Position,
    &'static Rotation,
    Option<&'static LinearVelocity>,
    Option<&'static AngularVelocity>,
);

/// The rotation that turns a fixture's `x` axis along a belt.
fn yaw(path: &BeltPath) -> Quat {
    let d = path.direction();
    Quat::from_rotation_y(f32::atan2(-d.z, d.x))
}
// ANCHOR_END: build_belts

// ANCHOR: part_body
/// What makes a part a body on the belt of `conveyor`: at rest at `center`.
fn part_body(conveyor: Entity, center: Vec3, rotation: Quat) -> impl Bundle {
    (
        OnBelt(conveyor),
        RigidBody::Dynamic,
        Collider::cuboid(PART_SIZE.x, PART_SIZE.y, PART_SIZE.z),
        Mass(PART_MASS),
        Friction::new(PART_FRICTION),
        FlowLayer::part(),
        Transform::from_translation(center).with_rotation(rotation),
        Position(center),
        Rotation(rotation),
        LinearVelocity::ZERO,
        AngularVelocity::ZERO,
    )
}
// ANCHOR_END: part_body

// ANCHOR: arrive_at_barriers
/// The physical transport's decisions, in `SimSystems::Transport`: a part
/// has arrived while the barrier in front of the stop sees it, and the
/// entry is blocked while a part covers it. Belts follow the configured
/// transit times, which a new line file may change.
fn arrive_at_barriers(
    clock: Single<&SimClock>,
    fixed: Res<Time<Fixed>>,
    mut conveyors: Query<(&PhysicalBelt, &mut Conveyor)>,
    barriers: Query<&CollidingEntities, With<Barrier>>,
    mut belts: Query<&mut Belt>,
) {
    // The barriers show the contacts of the last physics step, which were
    // found for the positions at its start: two steps before this tick.
    let seen_at = clock.now_s - 2.0 * fixed.timestep().as_secs_f64();
    for (physical, mut conveyor) in &mut conveyors {
        let (Ok(at_end), Ok(at_entry)) =
            (barriers.get(physical.arrival), barriers.get(physical.entry))
        else {
            continue;
        };
        let blocked = !at_entry.is_empty();
        if conveyor.entry_blocked != blocked {
            conveyor.entry_blocked = blocked;
        }
        let changes = conveyor
            .load
            .iter()
            .any(|c| at_end.contains(&c.part) != c.arrived_at.is_some());
        if changes {
            for carried in &mut conveyor.load {
                carried.arrived_at =
                    match (at_end.contains(&carried.part), carried.arrived_at) {
                        (true, None) => Some(seen_at),
                        (true, since) => since,
                        (false, _) => None,
                    };
            }
        }
        if let Ok(mut belt) = belts.get_mut(physical.belt) {
            let speed = belt_speed(&physical.path, conveyor.transit_s);
            if belt.speed != speed {
                belt.speed = speed;
            }
        }
    }
}
// ANCHOR_END: arrive_at_barriers

// ANCHOR: sync_bodies
/// After the stations' transfers: a part put on a belt becomes a body at
/// its entry, at rest; a part taken off leaves the simulation until it is
/// put on the next belt. Disabling keeps its body, collider and mass for
/// that moment.
fn sync_bodies(
    mut commands: Commands,
    conveyors: Query<(Entity, &Conveyor, &PhysicalBelt)>,
    riding: Query<(Entity, &OnBelt)>,
) {
    let mut on_belts = EntityHashSet::default();
    for (entity, conveyor, physical) in &conveyors {
        for carried in &conveyor.load {
            on_belts.insert(carried.part);
            if riding.get(carried.part).is_ok_and(|(_, on)| on.0 == entity) {
                continue;
            }
            commands
                .entity(carried.part)
                .remove::<(RigidBodyDisabled, ColliderDisabled)>()
                .insert(part_body(
                    entity,
                    physical.entry_center(),
                    physical.rotation(),
                ));
        }
    }
    for (part, _) in &riding {
        if !on_belts.contains(&part) {
            commands
                .entity(part)
                .remove::<OnBelt>()
                .insert((RigidBodyDisabled, ColliderDisabled));
        }
    }
}
// ANCHOR_END: sync_bodies

// ANCHOR: take_off_fallen_parts
/// Parts that fell off a belt leave the line, with an alarm: a loss the
/// model must not hide. The conservation of parts (released = completed +
/// scrapped + in the line) then shows it too.
fn take_off_fallen_parts(
    mut commands: Commands,
    fallen: Query<(Entity, &Part, &OnBelt), With<Fallen>>,
    mut conveyors: Query<(&mut Conveyor, &ToStation)>,
    names: Query<&Name>,
    line: Single<(&SimClock, &LineRun, &mut AlarmLog)>,
    mut stats: ResMut<TransportStats>,
) {
    let (clock, run, mut alarms) = line.into_inner();
    for (entity, part, on_belt) in &fallen {
        let Ok((mut conveyor, to)) = conveyors.get_mut(on_belt.0) else {
            continue;
        };
        conveyor.take(entity);
        let station = names.get(to.0).map_or("?".into(), Name::to_string);
        alarms.notice(
            clock.now_s - run.started_at_s,
            &station,
            format!("part {} fell off the infeed belt", part.serial),
        );
        stats.lost += 1;
        commands.entity(entity).despawn();
    }
}
// ANCHOR_END: take_off_fallen_parts
