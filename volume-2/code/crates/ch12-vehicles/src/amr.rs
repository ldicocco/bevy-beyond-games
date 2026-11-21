//! Autonomous mobile robots (AMRs): vehicles that plan their own paths
//! across the floor, on a navigation mesh.
//!
//! Recast (`bevy_rerecast`, with `avian_rerecast` as its backend) builds the
//! mesh from the hall's static Avian colliders: the floor, the walls, the
//! blocks inside the loop and anything dropped into an aisle. `landmass`
//! (`bevy_landmass`, with `landmass_rerecast` between the two) finds a path
//! across it and turns the path into a desired velocity every step, which
//! `steer` turns into commands for the vehicle's differential drive. The
//! drive, the body and the scanner are the AGVs' own.

use std::time::{Duration, Instant};

use avian_rerecast::prelude::*;
use avian3d::prelude::*;
use bevy::prelude::*;
use bevy_landmass::TargetReachedCondition;
use bevy_landmass::prelude::*;
use bevy_rerecast::prelude::*;
use bevy_rerecast::rerecast::{AreaType, ConvexVolume};
use landmass_rerecast::{Island3dBundle, LandmassRerecastPlugin, NavMeshHandle3d};
use twin2_physics::vehicles::body::world_at;

use crate::hall::{BLOCK_HEIGHT_M, BLOCKS};
use twin2_physics::vehicles::drive::Drive;
use twin2_physics::vehicles::fields::{FieldState, SLOW_M_S};
use twin2_physics::vehicles::follow::{self, K_HEADING, PLAN_BRAKE_SHARE, wrap};
use twin2_physics::vehicles::{FloorPose, Vehicle, VehicleSystems};

/// The circle a tote carrier sweeps when it turns on the spot (its corners
/// are 0.58 m from its center), and a margin: Recast keeps the mesh this far
/// from every obstacle.
pub const AMR_RADIUS_M: f32 = 0.7;
/// The robot with a tote on top, and a little headroom, m.
pub const AMR_HEIGHT_M: f32 = 0.8;
/// How close to a stop counts as there, m.
pub const REACHED_M: f32 = 0.1;
/// A heading error above this turns the robot on the spot before it drives,
/// rad.
pub const TURN_FIRST_RAD: f32 = 0.6;
/// How long a robot stands at a dock while a tote is moved on or off, s: the
/// AGVs' `Jobs::transfer_s`.
pub const TRANSFER_S: f64 = 15.0;

// ANCHOR: settings
/// What Recast needs to know about the robots and the hall.
pub fn navmesh_settings() -> NavmeshSettings {
    NavmeshSettings {
        // Cells of 0.1 m across and 0.05 m high: fine enough for aisles a
        // few meters wide and for a pallet's 144 mm.
        cell_size_fraction: AMR_RADIUS_M / 0.1,
        cell_height_fraction: AMR_RADIUS_M / 0.05,
        // Recast's defaults are for people, who step over 0.9 m. A tote
        // carrier climbs nothing: a pallet must be an obstacle, not a step.
        walkable_climb: 0.02,
        // Recast rasterizes surfaces, not solids: inside a closed box it
        // finds a floor with 2 m of headroom, and another on top. Each block
        // is marked as no floor, from below the floor to above its top.
        // (Pallets need no such rule: they are lower than a robot, and
        // narrower.)
        area_volumes: BLOCKS
            .iter()
            .map(|&(center, size)| not_floor(center, size))
            .collect(),
        ..NavmeshSettings::from_agent_3d(AMR_RADIUS_M, AMR_HEIGHT_M)
    }
}

/// A volume that marks a rectangle of the floor plan (center, size) as no
/// floor, at any height. Recast's volumes take the world's x and z.
fn not_floor(center: Vec2, size: Vec2) -> ConvexVolume {
    let (min, max) = (center - size / 2.0, center + size / 2.0);
    ConvexVolume {
        vertices: [
            (min.x, min.y),
            (max.x, min.y),
            (max.x, max.y),
            (min.x, max.y),
        ]
        .map(|(x, y)| Vec2::new(x, -y))
        .to_vec(),
        min_y: -1.0,
        max_y: BLOCK_HEIGHT_M + 1.0,
        area: AreaType::NOT_WALKABLE,
    }
}
// ANCHOR_END: settings

/// A robot that drives its stops in turn, standing `TRANSFER_S` at each.
#[derive(Component, Clone, Debug)]
#[require(AmrStats)]
pub struct Amr {
    pub stops: Vec<Vec2>,
    pub next: usize,
    /// Standing at a stop until then, s.
    pub dwell_until: Option<f64>,
}

impl Amr {
    /// A robot that heads for the first of `stops`.
    pub fn new(stops: Vec<Vec2>) -> Self {
        Self {
            stops,
            next: 0,
            dwell_until: None,
        }
    }

    /// The stop it is heading for, or standing at.
    pub fn target(&self) -> Vec2 {
        self.stops[self.next]
    }
}

/// What a robot did: stops reached, the time between them, and the distance
/// it drove.
#[derive(Component, Clone, Debug, Default)]
pub struct AmrStats {
    pub arrivals: u32,
    pub legs_s: Vec<f64>,
    pub driven_m: f32,
    left_s: f64,
}

/// The navigation mesh of the hall, and how its builds went.
#[derive(Resource, Debug, Default)]
pub struct HallNavmesh {
    pub handle: Option<Handle<Navmesh>>,
    /// An obstacle came or went since the last request.
    pub stale: bool,
    pub requested: Option<Instant>,
    /// Wall-clock time from each request to the mesh being ready.
    pub builds: Vec<Duration>,
    /// The last mesh's polygons and vertices. `landmass_rerecast` takes
    /// Recast's mesh out of its assets once it has converted it, so they are
    /// counted when it is ready.
    pub polygons: usize,
    pub vertices: usize,
}

/// Marks a static body that may come and go, such as a pallet: the mesh is
/// rebuilt when one does.
#[derive(Component, Debug, Default)]
pub struct Obstacle;

// ANCHOR: plugin
/// Mobile robots on a navigation mesh. Requires `VehiclesPlugin`,
/// `VehicleBodyPlugin` and `SensingPlugin`, as the AGVs do.
pub struct AmrPlugin;

impl Plugin for AmrPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((
            NavmeshPlugins::default(),
            AvianBackendPlugin::default(),
            Landmass3dPlugin::default(),
            LandmassRerecastPlugin::default(),
        ))
        .init_resource::<HallNavmesh>()
        .add_observer(navmesh_ready)
        .add_observer(|_: On<Add<Obstacle>>, mut mesh: ResMut<HallNavmesh>| {
            mesh.stale = true;
        })
        .add_observer(|_: On<Remove<Obstacle>>, mut mesh: ResMut<HallNavmesh>| {
            mesh.stale = true;
        })
        // Recast's plugin takes requests in `PostUpdate`, the same frame.
        .add_systems(Update, request_navmesh)
        .add_systems(
            FixedUpdate,
            (
                next_stop.before(follow::follow),
                steer.after(follow::follow).before(follow::run_drives),
            )
                .in_set(VehicleSystems::Plan),
        )
        .add_systems(FixedUpdate, report_velocity.in_set(VehicleSystems::Act));
    }
}
// ANCHOR_END: plugin

// ANCHOR: request
/// Builds the mesh once, and again whenever an obstacle came or went. The
/// island that holds it for landmass is spawned with the first request.
fn request_navmesh(
    mut commands: Commands,
    mut generator: NavmeshGenerator,
    mut mesh: ResMut<HallNavmesh>,
    archipelagos: Query<Entity, With<Archipelago3d>>,
) {
    match mesh.handle.clone() {
        None => {
            let Ok(archipelago) = archipelagos.single() else {
                return;
            };
            let handle = generator.generate(navmesh_settings());
            commands.spawn((
                Name::new("hall floor"),
                Island3dBundle {
                    island: Island,
                    archipelago_ref: ArchipelagoRef3d::new(archipelago),
                    nav_mesh: NavMeshHandle3d(handle.clone()),
                },
            ));
            mesh.handle = Some(handle);
        }
        Some(handle) if mesh.stale => {
            if !generator.regenerate(&handle, navmesh_settings()) {
                // A build is under way: ask again when it is done.
                return;
            }
        }
        Some(_) => return,
    }
    mesh.stale = false;
    mesh.requested = Some(Instant::now());
}
// ANCHOR_END: request

fn navmesh_ready(
    ready: On<NavmeshReady>,
    navmeshes: Res<Assets<Navmesh>>,
    mut mesh: ResMut<HallNavmesh>,
) {
    if let Some(requested) = mesh.requested.take() {
        mesh.builds.push(requested.elapsed());
    }
    if let Some(navmesh) = navmeshes.get(ready.0) {
        mesh.polygons = navmesh.polygon.polygon_count();
        mesh.vertices = navmesh.polygon.vertices.len();
    }
}

// ANCHOR: finish_builds
/// Waits for a build that is under way, in a headless run. Recast builds on
/// another thread, in about 10 ms: within a step of a real-time run, but a
/// headless loop runs a hundred steps in that time, and the robots would
/// drive on the old mesh all along. Bevy's `PostUpdate` collects a finished
/// build.
pub fn finish_builds(app: &mut App) {
    while app.world().resource::<HallNavmesh>().requested.is_some() {
        std::thread::sleep(Duration::from_millis(1));
        app.world_mut().run_schedule(PostUpdate);
    }
}
// ANCHOR_END: finish_builds

// ANCHOR: archipelago
/// The archipelago that plans for the robots: one island, the hall's floor,
/// once the first mesh is built.
pub fn archipelago() -> impl Bundle {
    (
        Name::new("archipelago"),
        Archipelago3d::new(ArchipelagoOptions::from_agent_radius(AMR_RADIUS_M)),
    )
}

/// What a robot needs besides its vehicle and body: a landmass agent with
/// the robot's size and speed, heading for its first stop.
pub fn amr_agent(archipelago: Entity, amr: &Amr, vehicle: &Vehicle) -> impl Bundle {
    (
        Agent3dBundle {
            agent: default(),
            settings: AgentSettings {
                radius: AMR_RADIUS_M,
                desired_speed: vehicle.limits.speed,
                max_speed: vehicle.limits.speed,
            },
            archipelago_ref: ArchipelagoRef3d::new(archipelago),
        },
        AgentTarget3d::Point(world_at(amr.target(), 0.0)),
        TargetReachedCondition::Distance(Some(REACHED_M)),
    )
}
// ANCHOR_END: archipelago

// ANCHOR: next_stop
/// A robot that reached its stop and stopped stands there for the transfer,
/// then heads for its next stop.
fn next_stop(
    time: Res<Time>,
    mut amrs: Query<(
        &mut Amr,
        &mut AmrStats,
        &FloorPose,
        &Drive,
        &mut AgentTarget3d,
    )>,
) {
    let now = time.elapsed_secs_f64();
    for (mut amr, mut stats, pose, drive, mut target) in &mut amrs {
        match amr.dwell_until {
            None => {
                let there = pose.at.distance(amr.target()) <= REACHED_M;
                if there && drive.speed == 0.0 {
                    stats.arrivals += 1;
                    let left_s = stats.left_s;
                    stats.legs_s.push(now - left_s);
                    amr.dwell_until = Some(now + TRANSFER_S);
                }
            }
            Some(until) if now >= until => {
                amr.dwell_until = None;
                amr.next = (amr.next + 1) % amr.stops.len();
                stats.left_s = now;
                *target = AgentTarget3d::Point(world_at(amr.target(), 0.0));
            }
            Some(_) => {}
        }
    }
}
// ANCHOR_END: next_stop

// ANCHOR: steer
/// Turns landmass's desired velocity into drive commands. A differential
/// drive cannot move sideways: a robot facing far from where it should go
/// turns on the spot first; otherwise it drives at the desired speed, less
/// the part that points off its heading, and steers toward it. It slows to
/// stop at its target, and to a creep while something is in its warning
/// field; the protective field brakes it through `Drive::emergency`, as it
/// does the AGVs.
fn steer(
    mut amrs: Query<(
        &Amr,
        &Vehicle,
        &FloorPose,
        &FieldState,
        &AgentDesiredVelocity3d,
        &mut Drive,
    )>,
) {
    for (amr, vehicle, pose, fields, desired, mut drive) in &mut amrs {
        let v = desired.velocity();
        let wanted = Vec2::new(v.x, -v.z);
        if amr.dwell_until.is_some() || wanted.length() < 0.01 {
            (drive.command_speed, drive.command_turn) = (0.0, 0.0);
            continue;
        }
        let limits = &vehicle.limits;
        let error = wrap(wanted.to_angle() - pose.heading);
        if error.abs() > TURN_FIRST_RAD {
            let rate = (2.0 * limits.turn_accel * error.abs()).sqrt();
            drive.command_speed = 0.0;
            drive.command_turn = error.signum() * rate.min(limits.turn_rate);
            continue;
        }
        let to_target = pose.at.distance(amr.target());
        let mut speed = (wanted.length() * error.cos())
            .min((2.0 * PLAN_BRAKE_SHARE * limits.brake * to_target).sqrt());
        if fields.warning {
            speed = speed.min(SLOW_M_S);
        }
        drive.command_speed = speed;
        drive.command_turn = K_HEADING * error;
    }
}
// ANCHOR_END: steer

/// Tells landmass how fast each robot moves, for its avoidance, and counts
/// the distance driven.
fn report_velocity(
    time: Res<Time>,
    mut amrs: Query<(&FloorPose, &Drive, &mut Velocity3d, &mut AmrStats), With<Amr>>,
) {
    for (pose, drive, mut velocity, mut stats) in &mut amrs {
        let (sin, cos) = pose.heading.sin_cos();
        velocity.velocity = Vec3::new(cos, 0.0, -sin) * drive.speed;
        stats.driven_m += drive.speed * time.delta_secs();
    }
}

/// The floor as a static body, for Recast: it needs a surface to walk on.
/// Its top is at the floor plan's height 0.
pub fn floor(center: Vec2, size: Vec2) -> impl Bundle {
    (
        Name::new("floor"),
        RigidBody::Static,
        Collider::cuboid(size.x, 0.2, size.y),
        Transform::from_translation(world_at(center, -0.1)),
    )
}

/// A static block on the floor plan (center, size), `height` meters high.
pub fn block(center: Vec2, size: Vec2, height: f32) -> impl Bundle {
    (
        RigidBody::Static,
        Collider::cuboid(size.x, height, size.y),
        Transform::from_translation(world_at(center, height / 2.0)),
    )
}

/// A Euro pallet, 1.2 m by 0.8 m and 144 mm high.
pub const PALLET: Vec3 = Vec3::new(1.2, 0.144, 0.8);
/// Where the programs drop a pallet: in the top aisle, across the robots'
/// path from the line end P1 to the warehouse.
pub const PALLET_AT: Vec2 = Vec2::new(11.0, 13.0);

// ANCHOR: pallet
/// A pallet on the floor at `at`, its long side along the aisle: a static
/// body, which the scanners see and Recast cuts out of the mesh, and an
/// `Obstacle`, so that the mesh is rebuilt when it comes and goes.
pub fn pallet(at: Vec2) -> impl Bundle {
    (
        Name::new("pallet"),
        Obstacle,
        RigidBody::Static,
        Collider::cuboid(PALLET.x, PALLET.y, PALLET.z),
        Transform::from_translation(world_at(at, PALLET.y / 2.0)),
    )
}
// ANCHOR_END: pallet

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use bevy::ecs::system::RunSystemOnce;

    use super::*;

    #[test]
    fn a_no_floor_volume_covers_its_rectangle_in_world_coordinates() {
        let (center, size) = BLOCKS[0];
        let volume = not_floor(center, size);
        let corners = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]
            .map(|(x, y)| center + size / 2.0 * Vec2::new(x, y));
        for (vertex, corner) in volume.vertices.iter().zip(corners) {
            let point = world_at(corner, 0.0);
            assert_eq!(*vertex, Vec2::new(point.x, point.z));
        }
        assert!(volume.min_y < 0.0 && volume.max_y > BLOCK_HEIGHT_M);
    }

    /// A robot standing at the first of two stops, and the time `at_s`.
    fn robot_at(world: &mut World, at_s: f64, speed: f32) -> Entity {
        let stops = vec![Vec2::new(2.0, 10.0), Vec2::new(26.5, 13.0)];
        world.insert_resource(Time::<()>::default());
        set_time(world, at_s);
        let at = stops[0];
        world
            .spawn((
                Amr::new(stops),
                FloorPose { at, heading: 0.0 },
                Drive { speed, ..default() },
                AgentTarget3d::Point(world_at(at, 0.0)),
            ))
            .id()
    }

    fn set_time(world: &mut World, at_s: f64) {
        let mut time = world.resource_mut::<Time>();
        time.advance_to(Duration::from_secs_f64(at_s));
    }

    fn target(world: &World, robot: Entity) -> Vec3 {
        match world.get::<AgentTarget3d>(robot).unwrap() {
            AgentTarget3d::Point(point) => *point,
            _ => panic!("the target is a point"),
        }
    }

    #[test]
    fn a_robot_arrives_only_when_it_stopped_at_its_stop() {
        let mut world = World::new();
        let robot = robot_at(&mut world, 30.0, 0.2);
        world.run_system_once(next_stop).unwrap();
        assert_eq!(world.get::<AmrStats>(robot).unwrap().arrivals, 0);
        world.get_mut::<Drive>(robot).unwrap().speed = 0.0;
        world.run_system_once(next_stop).unwrap();
        let stats = world.get::<AmrStats>(robot).unwrap();
        assert_eq!((stats.arrivals, stats.legs_s.clone()), (1, vec![30.0]));
        let amr = world.get::<Amr>(robot).unwrap();
        assert_eq!(amr.dwell_until, Some(30.0 + TRANSFER_S));
        // Standing, it does not arrive again.
        world.run_system_once(next_stop).unwrap();
        assert_eq!(world.get::<AmrStats>(robot).unwrap().arrivals, 1);
    }

    #[test]
    fn after_the_transfer_it_heads_for_the_next_stop_and_round_again() {
        let mut world = World::new();
        let robot = robot_at(&mut world, 30.0, 0.0);
        world.run_system_once(next_stop).unwrap();
        let stops = world.get::<Amr>(robot).unwrap().stops.clone();
        set_time(&mut world, 30.0 + TRANSFER_S - 0.5);
        world.run_system_once(next_stop).unwrap();
        assert_eq!(world.get::<Amr>(robot).unwrap().next, 0);
        set_time(&mut world, 30.0 + TRANSFER_S);
        world.run_system_once(next_stop).unwrap();
        let amr = world.get::<Amr>(robot).unwrap();
        assert_eq!((amr.next, amr.dwell_until), (1, None));
        assert_eq!(target(&world, robot), world_at(stops[1], 0.0));
        // There 40 s after it left, and back to the first stop after that.
        world.get_mut::<FloorPose>(robot).unwrap().at = stops[1];
        set_time(&mut world, 30.0 + TRANSFER_S + 40.0);
        world.run_system_once(next_stop).unwrap();
        assert_eq!(world.get::<AmrStats>(robot).unwrap().legs_s[1], 40.0);
        set_time(&mut world, 30.0 + 2.0 * TRANSFER_S + 40.0);
        world.run_system_once(next_stop).unwrap();
        assert_eq!(world.get::<Amr>(robot).unwrap().next, 0);
        assert_eq!(target(&world, robot), world_at(stops[0], 0.0));
    }
}
