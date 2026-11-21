//! Vehicles and routing (Chapter 12): what the chapter's programs share.
//!
//! - `hall`: the chapter's hall, its track network, and the tote jobs that
//!   a dispatcher hands to vehicles.
//! - `corridor`: a corridor where two vehicles meet head-on.
//! - `floor2d`: the same vehicles on `avian2d` bodies, for the fleet study.
//! - `amr`: mobile robots that plan their own paths on a navigation mesh.
//! - `headless_app` and `headless_app_2d`: the hall without a window, in 3D
//!   with `avian3d` (the twin's physics) or as a 2D floor plan.
//!
//! The vehicles themselves, their drive, track network, traffic rules and
//! scanner fields, are in `twin2_physics::vehicles`, because the twin's
//! physical mode uses them too.

use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use twin2_physics::LENGTH_UNIT;
use twin2_physics::sensing::SensingPlugin;
use twin2_physics::vehicles::body::{VehicleBodyPlugin, vehicle_body, world_at};
use twin2_physics::vehicles::traffic::ReservePolicy;
use twin2_physics::vehicles::{Vehicle, VehicleStats, VehiclesPlugin, parked_at};

pub mod amr;
pub mod corridor;
pub mod floor2d;
pub mod hall;

use hall::{HallJobsPlugin, HallNodes, PARKING, ToteCount, WALLS};
use twin2_physics::vehicles::jobs::{Jobs, Task};

/// The parking places face the loop: the spurs run north, toward `+y`.
pub const PARKED_HEADING: f32 = std::f32::consts::FRAC_PI_2;

// ANCHOR: headless_app
/// The hall in 3D without a window: Avian, the scanners of Chapter 10, the
/// vehicles and their jobs. Every `update` is one fixed step of 1/64 s.
pub fn headless_app(policy: ReservePolicy) -> App {
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        TransformPlugin,
        AssetPlugin::default(),
        bevy::mesh::MeshPlugin,
        bevy::scene::ScenePlugin,
        avian3d::prelude::PhysicsPlugins::default().with_length_unit(LENGTH_UNIT),
        SensingPlugin,
        VehiclesPlugin { policy },
        VehicleBodyPlugin,
    ))
    .insert_resource(TimeUpdateStrategy::FixedTimesteps(1));
    single_threaded(&mut app);
    app
}
// ANCHOR_END: headless_app

/// Every schedule on the single-threaded executor, as the twin does for
/// its fixed ones: with a few small systems, handing them to other threads
/// costs more than it saves (Chapter 7). Here it cuts an empty hall's step
/// from about 220 to 50 to 65 µs.
pub fn single_threaded(app: &mut App) {
    use bevy::ecs::schedule::SingleThreadedExecutor;
    let labels: Vec<_> = app
        .world()
        .resource::<Schedules>()
        .iter()
        .map(|(_, schedule)| schedule.label())
        .collect();
    for label in labels {
        app.edit_schedule(label, |schedule| {
            schedule.set_executor(SingleThreadedExecutor::new());
        });
    }
}

/// The hall as a 2D floor plan without a window, with `avian2d`.
pub fn headless_app_2d(policy: ReservePolicy) -> App {
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        TransformPlugin,
        AssetPlugin::default(),
        bevy::mesh::MeshPlugin,
        bevy::scene::ScenePlugin,
        avian2d::prelude::PhysicsPlugins::default().with_length_unit(LENGTH_UNIT),
        VehiclesPlugin { policy },
        floor2d::Floor2dPlugin,
    ))
    .insert_resource(TimeUpdateStrategy::FixedTimesteps(1));
    single_threaded(&mut app);
    app
}

// ANCHOR: hall_3d
/// The hall in 3D with `vehicles` vehicles parked in K1, K2 and so on. With
/// `totes_every_s`, a full tote waits at P1 that often (at P2, 1.25 times
/// that), and a dispatcher hands the totes to the vehicles; without, the
/// vehicles stay where they are until a program sends them.
pub fn hall_3d(app: &mut App, vehicles: usize, totes_every_s: Option<f64>) {
    if totes_every_s.is_some() {
        app.add_plugins(HallJobsPlugin);
    }
    let world = app.world_mut();
    let mut commands = world.commands();
    let nodes = hall::spawn_hall(&mut commands, totes_every_s.unwrap_or(f64::INFINITY));
    for (center, size) in WALLS {
        use avian3d::prelude::*;
        commands.spawn((
            Name::new("wall"),
            hall::Wall(size),
            RigidBody::Static,
            Collider::cuboid(size.x, 1.2, size.y),
            Transform::from_translation(world_at(center, 0.6)),
        ));
    }
    spawn_fleet(&mut commands, &nodes, vehicles, |vehicle, at| {
        vehicle_body(vehicle, at, PARKED_HEADING)
    });
    commands.insert_resource(nodes);
    world.flush();
}
// ANCHOR_END: hall_3d

/// The same hall on `avian2d` bodies.
pub fn hall_2d(app: &mut App, vehicles: usize, totes_every_s: Option<f64>) {
    if totes_every_s.is_some() {
        app.add_plugins(HallJobsPlugin);
    }
    let world = app.world_mut();
    let mut commands = world.commands();
    let nodes = hall::spawn_hall(&mut commands, totes_every_s.unwrap_or(f64::INFINITY));
    for (center, size) in WALLS {
        use avian2d::prelude::*;
        commands.spawn((
            Name::new("wall"),
            hall::Wall(size),
            RigidBody::Static,
            Collider::rectangle(size.x, size.y),
            Transform::from_translation(center.extend(0.0)),
        ));
    }
    spawn_fleet(&mut commands, &nodes, vehicles, |vehicle, at| {
        floor2d::vehicle_body_2d(vehicle, at, PARKED_HEADING)
    });
    commands.insert_resource(nodes);
    world.flush();
}

// ANCHOR: hall_amr
/// The hall for mobile robots: its floor, walls and the blocks inside the
/// loop as static bodies, for Recast, and one robot for each list of stops,
/// standing at its first stop and heading for its second. Needs
/// `amr::AmrPlugin` besides what `hall_3d` needs. Returns the robots.
pub fn hall_amr(app: &mut App, robots: &[(&str, Vec<Vec2>)]) -> Vec<Entity> {
    use avian3d::prelude::*;
    let world = app.world_mut();
    let mut commands = world.commands();
    commands.spawn(amr::floor(Vec2::new(14.0, 7.0), Vec2::new(31.0, 19.0)));
    for (center, size) in WALLS {
        commands.spawn((
            Name::new("wall"),
            hall::Wall(size),
            RigidBody::Static,
            Collider::cuboid(size.x, 1.2, size.y),
            Transform::from_translation(world_at(center, 0.6)),
        ));
    }
    for (center, size) in hall::BLOCKS {
        commands.spawn((
            Name::new("block"),
            hall::Block(size),
            amr::block(center, size, hall::BLOCK_HEIGHT_M),
        ));
    }
    let archipelago = commands.spawn(amr::archipelago()).id();
    let vehicle = Vehicle::TOTE_CARRIER;
    let robots = robots
        .iter()
        .map(|(name, stops)| {
            let mut robot = amr::Amr::new(stops.clone());
            robot.next = 1;
            let agent = amr::amr_agent(archipelago, &robot, &vehicle);
            commands
                .spawn((
                    Name::new(name.to_string()),
                    vehicle,
                    vehicle_body(&vehicle, stops[0], 0.0),
                    robot,
                    agent,
                ))
                .id()
        })
        .collect();
    world.flush();
    robots
}
// ANCHOR_END: hall_amr

/// `count` tote carriers, parked in K1, K2 and so on.
fn spawn_fleet<B: Bundle>(
    commands: &mut Commands,
    nodes: &HallNodes,
    count: usize,
    body: impl Fn(&Vehicle, Vec2) -> B,
) {
    assert!(
        count <= PARKING.len(),
        "the hall parks {} vehicles",
        PARKING.len()
    );
    let plan = hall::plan();
    for (i, place) in PARKING.iter().take(count).enumerate() {
        let node = nodes.get(place);
        let at = plan.nodes.iter().find(|(n, ..)| n == place).unwrap().1;
        let vehicle = Vehicle::TOTE_CARRIER;
        commands.spawn((
            parked_at(format!("AGV{}", i + 1), vehicle, node),
            Task::default(),
            body(&vehicle, at),
        ));
    }
}

// ANCHOR: report
/// What a run of the hall gives: totes delivered, how long they waited for
/// a vehicle, and how each vehicle spent its time.
pub fn report(world: &mut World, hours: f64) {
    let totes = world.get_resource::<ToteCount>().map_or(0, |count| count.0);
    let jobs = world.resource::<Jobs>();
    let waits = &jobs.tote_waits_s;
    let mean = waits.iter().sum::<f64>() / waits.len().max(1) as f64;
    let worst = waits.iter().copied().fold(0.0, f64::max);
    println!(
        "  totes {:>4}  delivered {:>4} ({:>5.1} per hour)  wait for a vehicle: mean {:>5.1} s, worst {:>5.1} s",
        totes,
        jobs.delivered,
        f64::from(jobs.delivered) / hours,
        mean,
        worst
    );
    let mut vehicles: Vec<(String, VehicleStats)> = world
        .query::<(&Name, &VehicleStats)>()
        .iter(world)
        .map(|(name, stats)| (name.to_string(), *stats))
        .collect();
    vehicles.sort_by(|a, b| a.0.cmp(&b.0));
    let total = hours * 3600.0;
    for (name, stats) in vehicles {
        println!(
            "  {name}: moving {:>4.1}%  waiting for track {:>4.1}%  stopped by its field {:>4.1}%",
            100.0 * stats.moving_s / total,
            100.0 * stats.waiting_s / total,
            100.0 * stats.stopped_s / total,
        );
    }
}
// ANCHOR_END: report
