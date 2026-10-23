// harness: window frame=240
//! The hall of Volume 2's line, seen by two cameras side by side: the
//! presentation view (sky, sun, luminaires, materials) and the engineering
//! drawing (flat status colors, edges). One world, two looks.
//!
//! Each camera renders into an image of its own, and the window shows the
//! two images. (Viewports would be the usual way to split a window, but in
//! Bevy 0.20 temporal anti-aliasing draws a viewport's picture wrong.)
//!
//! Controls:
//! - mouse and WASD: walk the presentation camera (Bevy's free camera); the
//!   engineering camera follows it
//! - Q: cycle the presentation's quality (low, medium, high)
//! - S: cycle the status of the Drill
//! - left and right arrows: one hour earlier or later
//!
//! Run with: `cargo run -p ch13-realistic-views --example ch13_two_views`
//! Options:  `-- --quality low|medium|high` (medium by default)

use bevy::camera::RenderTarget;
use bevy::camera_controller::free_camera::{FreeCamera, FreeCameraPlugin};
use bevy::prelude::*;
use bevy::render::render_resource::TextureFormat;
use ch13_realistic_views::hall::{HallPlugin, Station, StationStatus};
use ch13_realistic_views::looks::{
    LooksPlugin, Quality, engineering_camera, presentation_camera,
};
use ch13_realistic_views::sky::{SkyClock, SkyPlugin};

/// The size of each view, in pixels.
const VIEW: UVec2 = UVec2::new(800, 800);

fn main() {
    App::new()
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: "Two views of one hall".into(),
                resolution: (1600, 800).into(),
                ..default()
            }),
            ..default()
        }))
        // Indoors, the environment map lights the scene; no ambient term.
        .insert_resource(GlobalAmbientLight::NONE)
        .add_plugins((FreeCameraPlugin, HallPlugin, SkyPlugin, LooksPlugin))
        .add_systems(Startup, spawn_cameras)
        .add_systems(Update, (follow, controls, show_settings))
        .run();
}

/// The engineering camera copies the presentation camera's pose.
#[derive(Component)]
struct Follower;

#[derive(Component)]
struct SettingsText;

// ANCHOR: spawn_cameras
fn spawn_cameras(mut commands: Commands, mut images: ResMut<Assets<Image>>) {
    // On a platform in the north-west corner, looking down the line toward
    // the windows in the south wall.
    let eye = Transform::from_xyz(-20.0, 4.0, -9.0)
        .looking_at(Vec3::new(2.0, 1.0, 3.0), Vec3::Y);
    let mut target = || {
        images.add(Image::new_target_texture(
            VIEW.x,
            VIEW.y,
            TextureFormat::Rgba8UnormSrgb,
            None,
        ))
    };
    let (real, drawn) = (target(), target());

    commands.spawn((
        presentation_camera(quality_from_args()),
        RenderTarget::Image(real.clone().into()),
        eye,
        FreeCamera::default(),
    ));
    commands.spawn((
        engineering_camera(),
        Camera {
            clear_color: ClearColorConfig::Custom(Color::srgb(0.98, 0.98, 0.99)),
            ..default()
        },
        RenderTarget::Image(drawn.clone().into()),
        eye,
        Follower,
    ));
    // The window's own camera draws only the user interface: the two
    // images, side by side.
    commands.spawn(Camera2d);
    // ANCHOR_END: spawn_cameras

    let half = |image: Handle<Image>, title: &str| {
        (
            ImageNode::new(image),
            Node {
                width: percent(50),
                height: percent(100),
                ..default()
            },
            children![(
                Text::new(title),
                TextColor(Color::srgb(0.1, 0.1, 0.1)),
                BackgroundColor(Color::srgba(1.0, 1.0, 1.0, 0.75)),
                Node {
                    position_type: PositionType::Absolute,
                    top: px(10),
                    left: px(10),
                    padding: px(6).all(),
                    ..default()
                },
            )],
        )
    };
    commands.spawn((
        Node {
            width: percent(100),
            height: percent(100),
            ..default()
        },
        children![
            half(real, "Presentation view"),
            half(drawn, "Engineering view")
        ],
    ));
    commands.spawn((
        SettingsText,
        Text::default(),
        TextFont::from_font_size(14.0),
        TextColor(Color::WHITE),
        BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.55)),
        Node {
            position_type: PositionType::Absolute,
            bottom: px(10),
            left: px(10),
            padding: px(6).all(),
            ..default()
        },
    ));
}

/// `--quality low|medium|high`, medium by default.
fn quality_from_args() -> Quality {
    let args: Vec<String> = std::env::args().collect();
    let value = args
        .iter()
        .position(|a| a == "--quality")
        .and_then(|i| args.get(i + 1));
    match value.map(String::as_str) {
        Some("low") => Quality::Low,
        Some("high") => Quality::High,
        _ => Quality::Medium,
    }
}

fn follow(
    leader: Single<&Transform, With<FreeCamera>>,
    mut followers: Query<&mut Transform, (With<Follower>, Without<FreeCamera>)>,
) {
    for mut transform in &mut followers {
        *transform = **leader;
    }
}

fn controls(
    keys: Res<ButtonInput<KeyCode>>,
    mut quality: Single<&mut Quality>,
    mut stations: Query<(&Station, &mut StationStatus)>,
    mut clock: ResMut<SkyClock>,
) {
    if keys.just_pressed(KeyCode::KeyQ) {
        **quality = quality.next();
    }
    if keys.just_pressed(KeyCode::KeyS) {
        for (station, mut status) in &mut stations {
            if station.name == "Drill" {
                *status = status.next();
            }
        }
    }
    let step = match (
        keys.just_pressed(KeyCode::ArrowLeft),
        keys.just_pressed(KeyCode::ArrowRight),
    ) {
        (true, false) => -1,
        (false, true) => 1,
        _ => 0,
    };
    if step != 0 {
        let hour = (clock.time.hour as i32 + step).clamp(0, 23);
        clock.time.hour = hour as u32;
    }
}

fn show_settings(
    clock: Res<SkyClock>,
    quality: Single<&Quality>,
    mut text: Single<&mut Text, With<SettingsText>>,
) {
    let sun = clock.position();
    text.0 = format!(
        "Quality {:?} (Q)   21 June {:02}:{:02} CEST (arrows)   sun at azimuth {:.0}, elevation {:.0} deg   S: Drill status",
        **quality,
        clock.time.hour + 2,
        clock.time.minute,
        sun.azimuth_deg,
        sun.elevation_deg,
    );
}
