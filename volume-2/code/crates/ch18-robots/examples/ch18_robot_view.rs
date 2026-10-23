// harness: window frame=150
//! The robot as an entity hierarchy: Chapter 9's arm, drawn from the joint
//! readings it publishes over Zenoh, tinted by their quality.
//!
//! The robot runs its pick-and-place program on a thread of its own, as in
//! `ch18_zenoh`; the view knows nothing of the program, only the readings.
//! Stop the robot's messages and the arm freezes, turns amber, then gray:
//! the pose on screen is no longer the robot's.
//!
//! Controls: Space stops and resumes the robot's state messages; S sets
//! the speed override to 50 or 100 percent.
//!
//! Run with: `cargo run -p ch18-robots --example ch18_robot_view`

use bevy::prelude::*;
use ch18_robots::robot::{Robot, RobotKeys, connecting_peer, free_endpoint};
use ch18_robots::source::ZenohSource;
use ch18_robots::view::{
    ArmLook, drive_joints, show_held_part, show_quality, spawn_arm,
};
use ch18_robots::{quick_link, spawn_arm_signals};
use twin2_io::prelude::*;
use twin2_signals::prelude::*;

/// The stands' height: a held part's bottom with the quill down.
const STAND_HEIGHT: f32 = 0.08;

#[derive(Resource)]
struct TheRobot {
    robot: Robot,
    endpoint: String,
    publishing: bool,
}

#[derive(Component)]
struct Panel;

fn setup(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    the_robot: Res<TheRobot>,
) {
    // The link and the signals, as in `ch18_zenoh`.
    let source = ZenohSource::new(
        connecting_peer(&the_robot.endpoint),
        RobotKeys::new("lab/arm1"),
    );
    let link = commands
        .spawn_link("arm1", source, quick_link())
        .insert(DeviceSource::writable(0.5, 0.2))
        .id();
    spawn_arm_signals(&mut commands, link);

    // The arm, and the spots it works between.
    let look = ArmLook {
        links: materials.add(Color::srgb(0.85, 0.55, 0.15)),
        part: materials.add(Color::srgb(0.25, 0.45, 0.8)),
    };
    spawn_arm(&mut commands, &mut meshes, &look, Vec3::ZERO, "arm1");
    commands.insert_resource(look);
    // Two stands whose tops meet a held part with the quill down.
    let stand = meshes.add(Cylinder::new(0.08, STAND_HEIGHT));
    let stand_material = materials.add(Color::srgb(0.35, 0.37, 0.4));
    for angle in [std::f32::consts::FRAC_PI_4, -std::f32::consts::FRAC_PI_4] {
        // Angles in the arm's plane turn about `y`; its second axis is `-z`.
        let at = Quat::from_rotation_y(angle) * Vec3::X * 0.55;
        commands.spawn((
            Mesh3d(stand.clone()),
            MeshMaterial3d(stand_material.clone()),
            Transform::from_translation(at + Vec3::Y * STAND_HEIGHT / 2.0),
        ));
    }
    commands.spawn((
        Mesh3d(meshes.add(Plane3d::default().mesh().size(3.0, 3.0))),
        MeshMaterial3d(materials.add(Color::srgb(0.2, 0.21, 0.23))),
    ));
    commands.spawn((
        DirectionalLight {
            illuminance: 8_000.0,
            shadow_maps_enabled: true,
            ..default()
        },
        Transform::from_xyz(2.0, 4.0, 1.5).looking_at(Vec3::ZERO, Vec3::Y),
    ));
    commands.spawn((
        Camera3d::default(),
        Transform::from_xyz(0.75, 0.9, 1.25)
            .looking_at(Vec3::new(0.05, 0.25, 0.2), Vec3::Y),
    ));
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

fn keys(
    input: Res<ButtonInput<KeyCode>>,
    mut the_robot: ResMut<TheRobot>,
    index: Res<SignalIndex>,
    mut commands: Query<&mut ActuatorCommand>,
    readings: Query<&Reading>,
) {
    if input.just_pressed(KeyCode::Space) {
        the_robot.publishing = !the_robot.publishing;
        the_robot.robot.set_publishing(the_robot.publishing);
    }
    if input.just_pressed(KeyCode::KeyS)
        && let Some(speed) = index.tag("arm1.speed_percent")
        && let (Ok(reading), Ok(mut command)) =
            (readings.get(speed), commands.get_mut(speed))
    {
        let next = if reading.value.to_f64() > 75.0 {
            50.0
        } else {
            100.0
        };
        command.set(Value::Number(next));
    }
}

fn show_panel(
    mut text: Single<&mut Text, With<Panel>>,
    links: Query<(&Name, &LinkStatus)>,
    signals: Query<(&Signal, &Reading)>,
) {
    let mut lines: Vec<String> = links
        .iter()
        .map(|(name, status)| format!("link {name}: {}", status.state))
        .collect();
    let mut readings: Vec<String> = signals
        .iter()
        .map(|(signal, reading)| {
            let value = match reading.value {
                _ if !reading.has_value() => "-".to_string(),
                Value::Bool(b) => b.to_string(),
                Value::Number(x) => format!("{x:.3}"),
            };
            format!(
                "{:<18} {value:>7} {:<4} {}",
                signal.tag, signal.unit, reading.quality
            )
        })
        .collect();
    readings.sort();
    lines.extend(readings);
    lines.push("Space: stop/resume the robot's messages   S: speed 50/100 %".into());
    text.0 = lines.join("\n");
}

fn main() -> Result<(), zenoh::Error> {
    let endpoint = free_endpoint()?;
    let robot = Robot::start(&endpoint, RobotKeys::new("lab/arm1"))?;
    App::new()
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: "Chapter 18: the robot as an entity hierarchy".into(),
                ..default()
            }),
            ..default()
        }))
        .add_plugins(TwinIoPlugin::default())
        .add_plugins((
            SignalsPlugin::in_schedule(Update),
            DeviceSourcePlugin::default(),
        ))
        .insert_resource(TheRobot {
            robot,
            endpoint,
            publishing: true,
        })
        .add_systems(Startup, setup)
        .add_systems(Update, keys.in_set(SignalSystems::Control))
        .add_systems(
            Update,
            (drive_joints, show_quality, show_held_part, show_panel)
                .after(SignalSystems::Publish),
        )
        .run();
    Ok(())
}
