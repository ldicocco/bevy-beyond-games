// harness: window frame=360 args="--demo"
//! Physics on a client: the chute, drawn from what replication delivers.
//!
//! Each part is drawn twice. The solid one is interpolated with the
//! snapshot buffer of `smooth.rs`, 120 ms behind the newest update; the
//! pale one stands where the newest update put it, as a client without
//! interpolation would draw it. Above each, a trail of its positions every
//! 1/60 s for the last 2/3 s: the interpolated trail is even, the other one
//! jumps ten times a second and stands still in between.
//!
//! The client runs no physics: the chute and the tote are drawn from the
//! same constants the server builds them from, and only the parts travel.
//!
//! With `--demo`, the client starts its own chute server, this program run
//! again with `--serve` as a separate process; without it, it connects to
//! 127.0.0.1:5715, where `--serve` listens.
//!
//! Run with: `cargo run -p ch15-multi-user --example ch15_chute_view -- --demo`

use std::collections::VecDeque;
use std::net::{Ipv4Addr, SocketAddr};
use std::time::Instant;

use bevy::prelude::*;
use ch15_multi_user::chute::*;
use ch15_multi_user::chute_trial::{self, Method, RATE_HZ, chute_rules};
use ch15_multi_user::commands::{Operator, Role};
use ch15_multi_user::local::{ChildServer, serve_forever};
use ch15_multi_user::net_replicon::{self, Backend, RepliconProtocolPlugin};
use ch15_multi_user::smooth::{SmoothPlugin, Snapshots};

const PORT: u16 = 5715;
const TRAIL: usize = 40;

fn main() -> AppExit {
    let args: Vec<String> = std::env::args().collect();
    // The demo's server: this same program, started again with `--serve`.
    if args.iter().any(|a| a == "--serve") {
        let mut server = chute_trial::server_app(Method::Buffer, Instant::now());
        net_replicon::start_server(server.world_mut(), Backend::Renet2, PORT)
            .expect("port free");
        serve_forever(&mut server, 60.0);
    }
    let mut app = App::new();
    if args.iter().any(|a| a == "--demo") {
        app.insert_resource(ChildServer::spawn(&["--serve"]).expect("server started"));
    }
    app.add_plugins(DefaultPlugins.set(WindowPlugin {
        primary_window: Some(Window {
            title: "Chute view - interpolated (solid) and as received (pale)".into(),
            resolution: (1600, 900).into(),
            ..default()
        }),
        ..default()
    }))
    .add_plugins((
        RepliconProtocolPlugin {
            backend: Backend::Renet2,
            rate_hz: RATE_HZ,
            rules: chute_rules,
        },
        SmoothPlugin {
            rate_hz: RATE_HZ,
            delay: 1.2,
        },
    ))
    .insert_resource(ClearColor(Color::srgb(0.9, 0.91, 0.93)))
    .add_systems(Startup, (connect, setup))
    .add_observer(dress_part)
    .add_observer(remove_ghost)
    .add_systems(Update, (follow_ghosts, draw_trails).chain());
    app.run()
}

fn connect(world: &mut World) -> Result {
    let server = SocketAddr::new(Ipv4Addr::LOCALHOST.into(), PORT);
    let viewer = Operator {
        name: "Vera".into(),
        role: Role::Viewer,
    };
    let token = net_replicon::issue_token(&[server], 7, &viewer);
    net_replicon::connect(world, Backend::Renet2, server, Some(token))
}

#[derive(Resource)]
struct Looks {
    part: Handle<Mesh>,
    solid: Handle<StandardMaterial>,
    pale: Handle<StandardMaterial>,
}

/// The static scene, from the same constants as the server's colliders.
fn setup(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let steel = materials.add(Color::srgb(0.55, 0.58, 0.62));
    commands.spawn((
        Mesh3d(meshes.add(Cuboid::new(CHUTE_LENGTH, 0.04, CHUTE_WIDTH))),
        MeshMaterial3d(steel.clone()),
        Transform::from_xyz(0.0, 1.0, 0.0)
            .with_rotation(Quat::from_rotation_z(-INCLINE_DEG.to_radians())),
    ));
    let (_, bottom) = chute_ends();
    let tote = Vec3::new(bottom.x + 0.45, 0.0, 0.0);
    for (offset, size) in [
        (Vec3::ZERO, Vec3::new(0.8, 0.04, 0.8)),
        (Vec3::new(-0.4, 0.15, 0.0), Vec3::new(0.04, 0.3, 0.8)),
        (Vec3::new(0.4, 0.15, 0.0), Vec3::new(0.04, 0.3, 0.8)),
        (Vec3::new(0.0, 0.15, -0.4), Vec3::new(0.8, 0.3, 0.04)),
    ] {
        commands.spawn((
            Mesh3d(meshes.add(Cuboid::from_size(size))),
            MeshMaterial3d(steel.clone()),
            Transform::from_translation(tote + offset),
        ));
    }
    commands.insert_resource(Looks {
        part: meshes.add(Cuboid::from_size(PART_SIZE)),
        solid: materials.add(Color::srgb(0.15, 0.35, 0.8)),
        pale: materials.add(StandardMaterial {
            base_color: Color::srgba(0.95, 0.4, 0.15, 0.45),
            alpha_mode: AlphaMode::Blend,
            ..default()
        }),
    });
    commands.spawn((
        DirectionalLight {
            illuminance: 9000.0,
            ..default()
        },
        Transform::from_xyz(2.0, 6.0, 4.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));
    commands.spawn((
        Camera3d::default(),
        Transform::from_xyz(0.2, 1.4, 2.6)
            .looking_at(Vec3::new(0.3, 0.75, 0.0), Vec3::Y),
    ));
    commands.spawn((
        Text::new(
            "Solid: interpolated, 120 ms behind the newest update.\n\
             Pale: where the newest update puts the part.\n\
             Dots: each one's position every 1/60 s, for 2/3 s.",
        ),
        TextColor(Color::srgb(0.15, 0.15, 0.18)),
        Node {
            position_type: PositionType::Absolute,
            bottom: px(16),
            left: px(16),
            ..default()
        },
    ));
}

/// The pale twin of a part: where the newest update put it.
#[derive(Component)]
struct Ghost(Entity);

#[derive(Component, Default)]
struct Trail(VecDeque<(Vec3, Vec3)>);

fn dress_part(add: On<Add<ChutePart>>, mut commands: Commands, looks: Res<Looks>) {
    commands.entity(add.entity).insert((
        Mesh3d(looks.part.clone()),
        MeshMaterial3d(looks.solid.clone()),
        Trail::default(),
    ));
    commands.spawn((
        Ghost(add.entity),
        Mesh3d(looks.part.clone()),
        MeshMaterial3d(looks.pale.clone()),
        Transform::default(),
    ));
}

fn remove_ghost(
    remove: On<Remove<ChutePart>>,
    mut commands: Commands,
    ghosts: Query<(Entity, &Ghost)>,
) {
    for (ghost, of) in &ghosts {
        if of.0 == remove.entity {
            commands.entity(ghost).despawn();
        }
    }
}

/// Moves each ghost to its part's newest update, and samples the trails
/// every 1/60 s of wall time, whatever the frame rate.
fn follow_ghosts(
    time: Res<Time<Real>>,
    mut last_sample: Local<f64>,
    mut ghosts: Query<(&Ghost, &mut Transform)>,
    mut parts: Query<(&Snapshots, &Transform, &mut Trail), Without<Ghost>>,
) {
    let now = time.elapsed_secs_f64();
    let sample = now - *last_sample >= 1.0 / 60.0;
    if sample {
        *last_sample = now;
    }
    for (ghost, mut transform) in &mut ghosts {
        if let Ok((snapshots, smooth, mut trail)) = parts.get_mut(ghost.0)
            && let Some(newest) = snapshots.newest()
        {
            *transform = *newest;
            if sample {
                trail.0.push_front((smooth.translation, newest.translation));
                trail.0.truncate(TRAIL);
            }
        }
    }
}

/// One dot per 1/60 s. A dot drawn on another shows a moment in which the
/// part did not move on screen.
fn draw_trails(mut gizmos: Gizmos, parts: Query<&Trail>) {
    let solid = Color::srgb(0.1, 0.3, 0.75);
    let pale = Color::srgb(0.85, 0.3, 0.1);
    // Above the parts, so that the chute does not hide the dots.
    let lift = Vec3::Y * 0.09;
    for trail in &parts {
        for (smooth, snapped) in &trail.0 {
            gizmos.sphere(Isometry3d::from_translation(*smooth + lift), 0.008, solid);
            gizmos.sphere(
                Isometry3d::from_translation(*snapped + lift * 1.6),
                0.008,
                pale,
            );
        }
    }
}
