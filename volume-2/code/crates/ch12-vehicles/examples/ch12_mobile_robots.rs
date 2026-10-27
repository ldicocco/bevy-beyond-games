// harness: window frame=1500 args="--pallet"
//! Two mobile robots on a navigation mesh, between the line ends and the
//! warehouse.
//!
//! The hall of `ch12_track_agvs`, with the two blocks of shelving inside the
//! loop, and its floor as Recast's navigation mesh: the mesh's outline in
//! blue, the edges between its polygons fainter. AMR1 carries totes from
//! the line end P1 to the drop dock D4, AMR2 from P2 to D1, and each stands
//! 15 s at a dock. The path each robot follows is drawn in white, its
//! target as a yellow ball, and in front of it its scanner's fields, as for
//! the AGVs.
//!
//! With `--pallet`, a pallet is dropped across the top aisle eight seconds
//! after the start, a few meters in front of AMR1: the mesh is rebuilt
//! around it, and AMR1 drives round it, where an AGV would stop.
//!
//! Controls:
//! - `P`: a pallet across the top aisle, or none
//! - `M`: the navigation mesh and paths shown or hidden
//! - `1` to `4`: 1, 4, 16 or 64 times real time (default 4)
//!
//! Run with: `cargo run -p ch12-vehicles --example ch12_mobile_robots`

use avian3d::prelude::*;
use bevy::color::palettes::tailwind;
use bevy::light::light_consts::lux;
use bevy::prelude::*;
use bevy_landmass::debug::{
    EnableLandmassDebug, Landmass3dDebugPlugin, LandmassGizmos,
};
use bevy_landmass::prelude::*;
use ch12_vehicles::amr::{
    Amr, AmrPlugin, AmrStats, HallNavmesh, Obstacle, PALLET, PALLET_AT, TRANSFER_S,
    pallet,
};
use ch12_vehicles::hall::{BLOCK_HEIGHT_M, Block, DROP, PICKUP, Wall, at};
use ch12_vehicles::hall_amr;
use twin2_physics::LENGTH_UNIT;
use twin2_physics::sensing::SensingPlugin;
use twin2_physics::vehicles::body::{VehicleBody, VehicleBodyPlugin, world_at};
use twin2_physics::vehicles::fields::FieldState;
use twin2_physics::vehicles::{FloorPose, Vehicle, VehiclesPlugin};

/// With `--pallet`, the pallet comes this long after the start, s.
const PALLET_AFTER_S: f64 = 8.0;

const COLORS: [Srgba; 2] = [tailwind::EMERALD_400, tailwind::FUCHSIA_400];

fn main() {
    let mut app = App::new();
    app.add_plugins(DefaultPlugins.set(WindowPlugin {
        primary_window: Some(Window {
            title: "Mobile robots on a navigation mesh".into(),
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
        AmrPlugin,
        Landmass3dDebugPlugin::default(),
    ))
    .insert_resource(Time::<Virtual>::from_max_delta(
        std::time::Duration::from_secs(1),
    ))
    .add_systems(Startup, (spawn_view, spawn_panel, start_speed, mesh_colors))
    .add_systems(
        Update,
        (
            decorate,
            keys,
            drop_pallet.run_if(|| std::env::args().any(|arg| arg == "--pallet")),
            draw_docks,
            draw_fields,
            show_totes,
            show_panel,
        ),
    );
    hall_amr(
        &mut app,
        &[
            ("AMR1", vec![at("P1"), at("D4")]),
            ("AMR2", vec![at("P2"), at("D1")]),
        ],
    );
    app.run();
}

fn start_speed(mut time: ResMut<Time<Virtual>>) {
    time.set_relative_speed(4.0);
}

/// The mesh's outline and inner edges, the robots' paths and targets; not
/// their corridors or positions, which the bodies show.
fn mesh_colors(mut store: ResMut<GizmoConfigStore>) {
    let (_, colors) = store.config_mut::<LandmassGizmos>();
    *colors = LandmassGizmos {
        agent_position: None,
        agent_corridor: None,
        waypoint_position: None,
        target_line: None,
        boundary_edge: Some(tailwind::BLUE_400.into()),
        connectivity_edge: Some(tailwind::BLUE_400.with_alpha(0.3).into()),
        waypoint_line: Some(Color::WHITE.with_alpha(0.9)),
        target_position: Some(tailwind::YELLOW_300.into()),
        ..*colors
    };
}

fn spawn_view(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    commands.spawn((
        Camera3d::default(),
        // Steeper than the AGVs' view: the shelving would hide the top aisle.
        Transform::from_xyz(14.0, 27.0, 2.5)
            .looking_at(Vec3::new(14.0, 0.0, -6.6), Vec3::Y),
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

#[derive(Component)]
struct ToteMesh;

/// Meshes for walls, blocks, pallets and robots; each robot carries a tote
/// that shows from its pickup dock to its drop dock.
fn decorate(
    mut commands: Commands,
    walls: Query<(Entity, &Wall), Added<Wall>>,
    blocks: Query<(Entity, &Block), Added<Block>>,
    pallets: Query<Entity, Added<Obstacle>>,
    robots: Query<(Entity, &Name, &Vehicle), Added<VehicleBody>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    for (entity, wall) in &walls {
        commands.entity(entity).insert((
            Mesh3d(meshes.add(Cuboid::new(wall.0.x, 1.2, wall.0.y))),
            MeshMaterial3d(materials.add(Color::from(tailwind::STONE_400))),
        ));
    }
    for (entity, block) in &blocks {
        commands.entity(entity).insert((
            Mesh3d(meshes.add(Cuboid::new(block.0.x, BLOCK_HEIGHT_M, block.0.y))),
            MeshMaterial3d(materials.add(Color::from(tailwind::STONE_500))),
        ));
    }
    for entity in &pallets {
        commands.entity(entity).insert((
            Mesh3d(meshes.add(Cuboid::new(PALLET.x, PALLET.y, PALLET.z))),
            MeshMaterial3d(materials.add(Color::from(tailwind::AMBER_700))),
        ));
    }
    for (entity, name, vehicle) in &robots {
        let color = COLORS[robot_index(name) % COLORS.len()];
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

fn robot_index(name: &Name) -> usize {
    name.as_str()
        .trim_start_matches("AMR")
        .parse::<usize>()
        .map_or(0, |n| n - 1)
}

fn keys(
    mut commands: Commands,
    input: Res<ButtonInput<KeyCode>>,
    mut time: ResMut<Time<Virtual>>,
    mut debug: ResMut<EnableLandmassDebug>,
    pallets: Query<Entity, With<Obstacle>>,
) {
    if input.just_pressed(KeyCode::KeyP) {
        match pallets.single() {
            Ok(pallet) => commands.entity(pallet).despawn(),
            Err(_) => {
                commands.spawn(pallet(PALLET_AT));
            }
        }
    }
    if input.just_pressed(KeyCode::KeyM) {
        debug.0 = !debug.0;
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

/// With `--pallet`: the pallet, once, `PALLET_AFTER_S` after the start.
fn drop_pallet(
    mut commands: Commands,
    time: Res<Time<Virtual>>,
    mut done: Local<bool>,
) {
    if !*done && time.elapsed_secs_f64() >= PALLET_AFTER_S {
        commands.spawn(pallet(PALLET_AT));
        *done = true;
    }
}

/// The pickup docks as orange squares, the drop docks as blue ones.
fn draw_docks(mut gizmos: Gizmos) {
    let flat = Quat::from_rotation_x(std::f32::consts::FRAC_PI_2);
    for (docks, color) in [
        (&PICKUP[..], tailwind::ORANGE_400),
        (&DROP[..], tailwind::BLUE_400),
    ] {
        for dock in docks {
            let at = world_at(at(dock), 0.01);
            gizmos.rect(Isometry3d::new(at, flat), Vec2::splat(0.7), color);
        }
    }
}

/// Both fields in front of every robot, from its front edge.
fn draw_fields(mut gizmos: Gizmos, robots: Query<(&Vehicle, &FloorPose, &FieldState)>) {
    for (vehicle, pose, fields) in &robots {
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

/// A robot carries a tote on its way to the drop dock, and while it stands
/// there.
fn show_totes(
    robots: Query<(&Amr, &Children)>,
    mut totes: Query<&mut Visibility, With<ToteMesh>>,
) {
    for (amr, children) in &robots {
        let carrying = amr.next == 1;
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
    fixed: Res<Time<Fixed>>,
    mesh: Res<HallNavmesh>,
    robots: Query<(&Name, &Amr, &AmrStats, &AgentState, &FieldState)>,
) {
    let elapsed = time.elapsed_secs();
    let mut lines = vec![
        format!(
            "{:.0}:{:02.0}  ({:.0} times real time)",
            (elapsed / 60.0).floor(),
            elapsed % 60.0,
            time.relative_speed()
        ),
        format!(
            "navigation mesh: {} polygons, built {} time(s), last in {:.1} ms",
            mesh.polygons,
            mesh.builds.len(),
            mesh.builds.last().map_or(0.0, |d| d.as_secs_f64() * 1000.0)
        ),
        String::new(),
    ];
    let mut robots: Vec<_> = robots.iter().collect();
    robots.sort_by(|a, b| a.0.cmp(b.0));
    let now = fixed.elapsed_secs_f64();
    for (name, amr, stats, state, fields) in robots {
        let stop = if amr.next == 0 {
            "the line end"
        } else {
            "the warehouse"
        };
        let doing = match amr.dwell_until {
            Some(until) => format!(
                "at a dock, {:.0} of {TRANSFER_S:.0} s left",
                (until - now).max(0.0)
            ),
            None => format!("to {stop}: {state:?}"),
        };
        let field = if fields.protective {
            "  STOPPED: protective field"
        } else if fields.warning {
            "  slowed: warning field"
        } else {
            ""
        };
        let mean = if stats.legs_s.is_empty() {
            String::new()
        } else {
            let mean = stats.legs_s.iter().sum::<f64>() / stats.legs_s.len() as f64;
            format!(", {} legs, {mean:.1} s each", stats.legs_s.len())
        };
        lines.push(format!("{name}: {doing}{field}{mean}"));
    }
    lines.push(String::new());
    lines.push("P: pallet in the top aisle   M: mesh   1-4: speed".into());
    text.0 = lines.join("\n");
}
