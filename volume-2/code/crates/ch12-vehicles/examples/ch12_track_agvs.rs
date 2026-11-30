// harness: window frame=1500 args="--pallet"
//! Three tote carriers on a track network, between two line ends and a
//! warehouse.
//!
//! Full totes wait at P1 and P2, the ends of two lines; a dispatcher hands
//! each to the idle vehicle that can reach it first, which carries it to
//! one of the warehouse's drop docks, D1 to D4, in turn. Vehicles reserve
//! the track up to the next waiting point before they drive it; the zones
//! each one holds are drawn in its color. In front of each vehicle, its
//! scanner's fields: the warning field (amber) slows it down, the
//! protective field (red) stops it.
//!
//! With `--pallet`, a pallet lies in the top aisle from the start: the
//! first vehicle to meet it stops, and the vehicles behind wait for the
//! track it holds.
//!
//! Controls:
//! - `P`: a pallet in the top aisle, or none
//! - `1` to `4`: 1, 4, 16 or 64 times real time (default 4)
//!
//! Run with: `cargo run -p ch12-vehicles --example ch12_track_agvs`

use avian3d::prelude::*;
use bevy::color::palettes::tailwind;
use bevy::light::light_consts::lux;
use bevy::prelude::*;
use ch12_vehicles::hall::{ToteCount, Wall};
use ch12_vehicles::hall_3d;
use twin2_physics::LENGTH_UNIT;
use twin2_physics::sensing::SensingPlugin;
use twin2_physics::vehicles::body::{VehicleBody, VehicleBodyPlugin, world_at};
use twin2_physics::vehicles::fields::FieldState;
use twin2_physics::vehicles::jobs::{Dock, Jobs, Task};
use twin2_physics::vehicles::track::{SegmentFrom, SegmentTo, TrackNode, TrackSegment};
use twin2_physics::vehicles::traffic::{Holds, Reservations, WaitingFor, Zone};
use twin2_physics::vehicles::{FloorPose, Vehicle, VehiclesPlugin};

/// Totes at P1 every this many seconds (P2: 1.25 times that).
const TOTES_EVERY_S: f64 = 90.0;
const FLEET: usize = 3;
/// Where the pallet lies: in the top aisle, between the cross aisle and
/// the corner C4.
const PALLET_AT: Vec2 = Vec2::new(10.0, 14.0);
const PALLET: Vec3 = Vec3::new(1.2, 0.144, 0.8);

const COLORS: [Srgba; 3] = [
    tailwind::SKY_400,
    tailwind::EMERALD_400,
    tailwind::FUCHSIA_400,
];

fn main() {
    let mut app = App::new();
    app.add_plugins(DefaultPlugins.set(WindowPlugin {
        primary_window: Some(Window {
            title: "Tote carriers on a track network".into(),
            resolution: (1600, 1000).into(),
            ..default()
        }),
        ..default()
    }))
    .add_plugins((
        PhysicsPlugins::default().with_length_unit(LENGTH_UNIT),
        SensingPlugin,
        VehiclesPlugin::default(),
        VehicleBodyPlugin,
    ))
    .insert_resource(Time::<Virtual>::from_max_delta(
        std::time::Duration::from_secs(1),
    ))
    .add_systems(Startup, (spawn_view, spawn_panel, start_speed))
    .add_systems(
        Update,
        (
            decorate,
            keys,
            draw_track,
            draw_holds,
            draw_fields,
            draw_totes,
            show_panel,
        ),
    );
    hall_3d(&mut app, FLEET, Some(TOTES_EVERY_S));
    if std::env::args().any(|arg| arg == "--pallet") {
        app.world_mut().spawn(pallet());
    }
    app.run();
}

fn start_speed(mut time: ResMut<Time<Virtual>>) {
    time.set_relative_speed(4.0);
}

fn spawn_view(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    commands.spawn((
        Camera3d::default(),
        Transform::from_xyz(14.0, 21.0, 9.5)
            .looking_at(Vec3::new(14.0, 0.0, -6.2), Vec3::Y),
    ));
    commands.spawn((
        DirectionalLight {
            illuminance: lux::OVERCAST_DAY * 3.0,
            shadow_maps_enabled: true,
            ..default()
        },
        Transform::from_xyz(4.0, 20.0, 6.0)
            .looking_at(Vec3::new(14.0, 0.0, -7.0), Vec3::Y),
    ));
    commands.insert_resource(GlobalAmbientLight {
        brightness: 600.0,
        ..default()
    });
    commands.spawn((
        Mesh3d(meshes.add(Plane3d::default().mesh().size(31.0, 19.0))),
        MeshMaterial3d(materials.add(Color::from(tailwind::SLATE_700))),
        Transform::from_translation(world_at(Vec2::new(14.0, 7.0), 0.0)),
    ));
}

/// A pallet on the floor, static: the scanners see it, and a kinematic
/// vehicle would drive through it.
fn pallet() -> impl Bundle {
    (
        Name::new("pallet"),
        PalletMarker,
        RigidBody::Static,
        Collider::cuboid(PALLET.x, PALLET.y, PALLET.z),
        Transform::from_translation(world_at(PALLET_AT, PALLET.y / 2.0)),
    )
}

#[derive(Component)]
struct PalletMarker;

/// Meshes for walls, the pallet and vehicles; each vehicle carries a tote
/// that shows while it has one.
fn decorate(
    mut commands: Commands,
    walls: Query<(Entity, &Wall), Added<Wall>>,
    pallets: Query<Entity, Added<PalletMarker>>,
    vehicles: Query<(Entity, &Name, &Vehicle), Added<VehicleBody>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    for (entity, wall) in &walls {
        commands.entity(entity).insert((
            Mesh3d(meshes.add(Cuboid::new(wall.0.x, 1.2, wall.0.y))),
            MeshMaterial3d(materials.add(Color::from(tailwind::STONE_400))),
        ));
    }
    for entity in &pallets {
        commands.entity(entity).insert((
            Mesh3d(meshes.add(Cuboid::new(PALLET.x, PALLET.y, PALLET.z))),
            MeshMaterial3d(materials.add(Color::from(tailwind::AMBER_700))),
        ));
    }
    for (entity, name, vehicle) in &vehicles {
        let color = COLORS[vehicle_index(name) % COLORS.len()];
        let body = Cuboid::new(vehicle.length_m, 0.35, vehicle.width_m);
        commands.entity(entity).insert((
            Mesh3d(meshes.add(body)),
            MeshMaterial3d(materials.add(Color::from(color))),
            // Glide between physics steps.
            TransformInterpolation,
            children![(
                ToteMesh,
                Mesh3d(meshes.add(Cuboid::new(0.6, 0.3, 0.4))),
                MeshMaterial3d(materials.add(Color::from(tailwind::ORANGE_500))),
                Transform::from_xyz(0.0, 0.33, 0.0),
                Visibility::Hidden,
            )],
        ));
    }
}

#[derive(Component)]
struct ToteMesh;

fn vehicle_index(name: &Name) -> usize {
    name.as_str()
        .trim_start_matches("AGV")
        .parse::<usize>()
        .map_or(0, |n| n - 1)
}

fn keys(
    mut commands: Commands,
    input: Res<ButtonInput<KeyCode>>,
    mut time: ResMut<Time<Virtual>>,
    pallets: Query<Entity, With<PalletMarker>>,
) {
    if input.just_pressed(KeyCode::KeyP) {
        match pallets.single() {
            Ok(pallet) => commands.entity(pallet).despawn(),
            Err(_) => {
                commands.spawn(pallet());
            }
        }
    }
    for (key, speed) in [
        (KeyCode::Digit1, 1.0),
        (KeyCode::Digit2, 4.0),
        (KeyCode::Digit3, 16.0),
        (KeyCode::Digit4, 64.0),
    ] {
        if input.just_pressed(key) {
            time.set_relative_speed(speed);
        }
    }
}

/// The network: lanes in gray, an arrow on each one-way lane, waiting
/// points as circles, docks as squares.
fn draw_track(
    mut gizmos: Gizmos,
    nodes: Query<(&TrackNode, Option<&Dock>)>,
    segments: Query<(&SegmentFrom, &SegmentTo), With<TrackSegment>>,
) {
    let lane = Color::from(tailwind::SLATE_400);
    for (from, to) in &segments {
        let (Ok((a, _)), Ok((b, _))) = (nodes.get(from.0), nodes.get(to.0)) else {
            continue;
        };
        let (a, b) = (world_at(a.at, 0.01), world_at(b.at, 0.01));
        gizmos.line(a, b, lane);
        let both_ways = segments.iter().any(|(f, t)| f.0 == to.0 && t.0 == from.0);
        if !both_ways {
            let middle = a.lerp(b, 0.5);
            let d = (b - a).normalize() * 0.25;
            gizmos.arrow(middle - d, middle + d, lane);
        }
    }
    let flat = Quat::from_rotation_x(std::f32::consts::FRAC_PI_2);
    for (node, dock) in &nodes {
        let at = world_at(node.at, 0.01);
        match dock {
            Some(Dock::Pickup) => gizmos.rect(
                Isometry3d::new(at, flat),
                Vec2::splat(0.7),
                tailwind::ORANGE_400,
            ),
            Some(Dock::Drop) => gizmos.rect(
                Isometry3d::new(at, flat),
                Vec2::splat(0.7),
                tailwind::BLUE_400,
            ),
            Some(Dock::Parking) => gizmos.rect(
                Isometry3d::new(at, flat),
                Vec2::splat(0.7),
                tailwind::SLATE_300,
            ),
            None if node.waits => {
                gizmos.circle(Isometry3d::new(at, flat), 0.12, tailwind::LIME_400);
            }
            None => {}
        }
    }
}

/// Every zone a vehicle holds, in its color: lanes as three parallel lines,
/// nodes as a ring.
fn draw_holds(
    mut gizmos: Gizmos,
    nodes: Query<&TrackNode>,
    vehicles: Query<(&Name, &Holds)>,
) {
    let flat = Quat::from_rotation_x(std::f32::consts::FRAC_PI_2);
    for (name, holds) in &vehicles {
        let color = COLORS[vehicle_index(name) % COLORS.len()];
        for &(zone, _) in &holds.0 {
            match zone {
                Zone::Node(node) => {
                    if let Ok(node) = nodes.get(node) {
                        let at = world_at(node.at, 0.02);
                        gizmos.circle(Isometry3d::new(at, flat), 0.4, color);
                    }
                }
                Zone::Lane(a, b) => {
                    let (Ok(a), Ok(b)) = (nodes.get(a), nodes.get(b)) else {
                        continue;
                    };
                    let side = (b.at - a.at).normalize_or_zero().perp() * 0.06;
                    for offset in [-side, Vec2::ZERO, side] {
                        gizmos.line(
                            world_at(a.at + offset, 0.02),
                            world_at(b.at + offset, 0.02),
                            color,
                        );
                    }
                }
            }
        }
    }
}

/// Both fields in front of every vehicle, from its front edge.
fn draw_fields(
    mut gizmos: Gizmos,
    vehicles: Query<(&Vehicle, &FloorPose, &FieldState)>,
) {
    for (vehicle, pose, fields) in &vehicles {
        let forward = Vec2::from_angle(pose.heading);
        let left = forward.perp() * (vehicle.width_m / 2.0 + 0.1);
        let front = pose.at + forward * vehicle.length_m / 2.0;
        for (length, color, hit) in [
            (fields.warning_m, tailwind::AMBER_400, fields.warning),
            (fields.protective_m, tailwind::RED_500, fields.protective),
        ] {
            let far = front + forward * length;
            let corners = [
                front + left,
                far + left,
                far - left,
                front - left,
                front + left,
            ]
            .map(|p| world_at(p, 0.1));
            let color = if hit { color } else { color.with_alpha(0.35) };
            gizmos.linestrip(corners, color);
        }
    }
}

/// Totes waiting at the pickup docks, stacked; the tote on a vehicle that
/// carries one.
fn draw_totes(
    mut gizmos: Gizmos,
    jobs: Res<Jobs>,
    nodes: Query<&TrackNode>,
    vehicles: Query<(&Task, &Children)>,
    mut totes: Query<&mut Visibility, With<ToteMesh>>,
) {
    let mut stacked = Vec::new();
    for job in &jobs.waiting {
        let Ok(node) = nodes.get(job.pickup) else {
            continue;
        };
        let level = stacked.iter().filter(|&&p| p == job.pickup).count();
        stacked.push(job.pickup);
        let at = world_at(node.at - Vec2::X * 0.9, 0.15 + 0.32 * level as f32);
        gizmos.cube(
            Transform::from_translation(at).with_scale(Vec3::new(0.6, 0.3, 0.4)),
            tailwind::ORANGE_400,
        );
    }
    for (task, children) in &vehicles {
        let carrying = matches!(
            task,
            Task::Loading(..) | Task::ToDrop(..) | Task::Unloading(..)
        );
        for child in children.iter() {
            if let Ok(mut visibility) = totes.get_mut(child) {
                visibility.set_if_neq(if carrying {
                    Visibility::Inherited
                } else {
                    Visibility::Hidden
                });
            }
        }
    }
}

#[derive(Component)]
struct Panel;

fn spawn_panel(mut commands: Commands) {
    commands.spawn((
        Panel,
        Text::new(""),
        TextFont::from_font_size(FontSize::Px(15.0)),
        Node {
            position_type: PositionType::Absolute,
            top: px(12),
            left: px(12),
            padding: UiRect::all(px(10)),
            ..default()
        },
        BackgroundColor(Color::srgba(0.06, 0.07, 0.09, 0.85)),
    ));
}

fn show_panel(
    mut text: Single<&mut Text, With<Panel>>,
    time: Res<Time<Virtual>>,
    totes: Res<ToteCount>,
    jobs: Res<Jobs>,
    reservations: Res<Reservations>,
    names: Query<&Name>,
    vehicles: Query<(&Name, &Task, &WaitingFor, &FieldState)>,
) {
    let elapsed = time.elapsed_secs();
    let hours = f64::from(elapsed) / 3600.0;
    let waits = &jobs.tote_waits_s;
    let name = |entity: Entity| {
        names
            .get(entity)
            .map_or("?".to_string(), ToString::to_string)
    };
    let mut lines = vec![
        format!(
            "{:.0}:{:02.0}  ({:.0} times real time)",
            (elapsed / 60.0).floor(),
            elapsed % 60.0,
            time.relative_speed()
        ),
        format!(
            "totes {}, waiting {}, delivered {} ({:.0} per hour)",
            totes.0,
            jobs.waiting.len(),
            jobs.delivered,
            if hours > 0.0 {
                f64::from(jobs.delivered) / hours
            } else {
                0.0
            }
        ),
        if waits.is_empty() {
            "no tote loaded yet".to_string()
        } else {
            let mean = waits.iter().sum::<f64>() / waits.len() as f64;
            format!("a tote waits {mean:.0} s for a vehicle, on average")
        },
        String::new(),
    ];
    let mut vehicles: Vec<_> = vehicles.iter().collect();
    vehicles.sort_by(|a, b| a.0.cmp(b.0));
    for (vehicle, task, waiting, fields) in vehicles {
        let doing = match task {
            Task::Idle => "idle".to_string(),
            Task::ToPickup(job) => {
                format!("to {} for tote {}", name(job.pickup), job.tote)
            }
            Task::Loading(job, _) => format!("loading tote {}", job.tote),
            Task::ToDrop(job, dock) => format!("tote {} to {}", job.tote, name(*dock)),
            Task::Unloading(job, _) => format!("unloading tote {}", job.tote),
        };
        let state = if fields.protective {
            "  STOPPED: protective field".to_string()
        } else if let (Some(zone), Some(holder)) = (waiting.zone, waiting.holder) {
            let zone = match zone {
                Zone::Node(node) => name(node),
                Zone::Lane(a, b) => format!("{}-{}", name(a), name(b)),
            };
            format!("  waits for {zone} ({})", name(holder))
        } else if fields.warning {
            "  slowed: warning field".to_string()
        } else {
            String::new()
        };
        lines.push(format!("{vehicle}: {doing}{state}"));
    }
    lines.push(format!("zones held: {}", reservations.held.len()));
    lines.push(String::new());
    lines.push("P: pallet in the top aisle   1-4: speed".into());
    text.0 = lines.join("\n");
}
