// harness: window frame=300
//! A scanned hall behind the twin's line. The building is the stand-in
//! capture, registered from its six survey targets, cleaned of what lies
//! outside the walls and of faint floaters, and cropped where the twin draws
//! its own machines. The line, its stack lamps and the luminaires' light are
//! the twin's own meshes and lights.
//!
//! Controls:
//! - mouse and WASD: walk (Bevy's free camera)
//! - C: crop the scan's copy of the line, or keep it
//! - S: the scan on or off
//! - M: the twin's meshes on or off
//!
//! Run with: `cargo run -p ch13-realistic-views --example ch13_scanned_hall`
//! Options:  `-- --spacing 0.04` (meters between Gaussians, 0.06 by default),
//!           `-- --no-crop` (start with the scan's copy of the line),
//!           `-- --no-meshes` (start with the twin's meshes hidden)

use bevy::camera::{Exposure, Hdr};
use bevy::camera_controller::free_camera::{FreeCamera, FreeCameraPlugin};
use bevy::prelude::*;
use bevy::render::view::Tonemapping;
use bevy_gaussian_splatting::{
    CloudSettings, GaussianCamera, GaussianSplattingPlugin, PlanarGaussian3d,
    PlanarGaussian3dHandle,
};
use ch13_realistic_views::capture::{
    capture_frame, crop, inside_conveyor, inside_hall, inside_station, picked_targets,
    stand_in_hall, transform_gaussians,
};
use ch13_realistic_views::hall::spawn_line_and_luminaires;
use ch13_realistic_views::register::register;

fn main() {
    App::new()
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: "A scanned hall".into(),
                resolution: (1600, 900).into(),
                ..default()
            }),
            ..default()
        }))
        .add_plugins((FreeCameraPlugin, GaussianSplattingPlugin))
        .insert_resource(GlobalAmbientLight {
            brightness: 300.0,
            ..default()
        })
        .add_systems(
            Startup,
            (
                spawn_line_and_luminaires,
                spawn_scan,
                spawn_camera,
                spawn_text,
            ),
        )
        .add_systems(PostStartup, hide_meshes_if_asked)
        .add_systems(Update, (controls, show_state))
        .run();
}

/// The two versions of the scan, and what was done to it.
#[derive(Resource)]
struct Scan {
    cleaned: Handle<PlanarGaussian3d>,
    cropped: Handle<PlanarGaussian3d>,
    counts: [usize; 3],
    rms: f64,
    crop_on: bool,
}

#[derive(Component)]
struct ScanCloud;

#[derive(Component)]
struct StateText;

fn spawn_scan(mut commands: Commands, mut clouds: ResMut<Assets<PlanarGaussian3d>>) {
    // The capture as a training tool would deliver it: in a frame of its own.
    let frame = capture_frame();
    let mut capture = stand_in_hall(spacing_from_args(), 1);
    transform_gaussians(&mut capture, &frame.inverse());
    let captured = capture.len();

    // ANCHOR: place_scan
    // Register it from the targets picked in it.
    let targets = picked_targets(&frame, 0.015, 7);
    let fit = register(&targets).expect("six targets, not on one line");
    let to_hall = fit.similarity;
    // Clean it: what lies outside the building, and faint floaters.
    crop(&mut capture, &to_hall, |p| inside_hall(p, 0.3));
    capture.retain(|g| g.scale_opacity.opacity >= 0.25);
    // Crop it where the twin draws the machines and the conveyor itself.
    let mut cropped = capture.clone();
    crop(&mut cropped, &to_hall, |p| {
        !inside_station(p, 0.15) && !inside_conveyor(p, 0.1)
    });
    let counts = [captured, capture.len(), cropped.len()];
    let (cropped, cleaned) = (clouds.add(cropped), clouds.add(capture));
    let crop_on = !std::env::args().any(|a| a == "--no-crop");
    commands.spawn((
        ScanCloud,
        PlanarGaussian3dHandle(if crop_on { &cropped } else { &cleaned }.clone()),
        CloudSettings::default(),
        // The registration is the cloud's transform: the Gaussians stay in
        // the scan's frame, as in its file.
        to_hall.transform(),
    ));
    // ANCHOR_END: place_scan
    commands.insert_resource(Scan {
        cleaned,
        cropped,
        counts,
        rms: fit.rms(),
        crop_on,
    });
}

// ANCHOR: scan_camera
fn spawn_camera(mut commands: Commands) {
    commands.spawn((
        Camera3d::default(),
        Hdr,
        // Calibrated against the scan. Exposure scales the light on the
        // meshes and leaves the scan's recorded colors alone: at the
        // presentation's EV 9, the twin's housings render at 0.50, their copy
        // in the scan at 0.70; at EV 7.5 both come out at about 0.70.
        Exposure { ev100: 7.5 },
        Tonemapping::AgX,
        // Only cameras with this component draw clouds; without it, the
        // cloud is not drawn and nothing says so.
        GaussianCamera::default(),
        FreeCamera::default(),
        Transform::from_xyz(-20.0, 4.0, -9.0)
            .looking_at(Vec3::new(2.0, 1.0, 3.0), Vec3::Y),
    ));
}
// ANCHOR_END: scan_camera

fn spawn_text(mut commands: Commands) {
    commands.spawn((
        StateText,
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

/// `--spacing METERS`, 0.06 by default.
fn spacing_from_args() -> f32 {
    let args: Vec<String> = std::env::args().collect();
    args.iter()
        .position(|a| a == "--spacing")
        .and_then(|i| args.get(i + 1))
        .and_then(|v| v.parse().ok())
        .unwrap_or(0.06)
}

fn hide_meshes_if_asked(mut meshes: Query<&mut Visibility, With<Mesh3d>>) {
    if std::env::args().any(|a| a == "--no-meshes") {
        for mut visibility in &mut meshes {
            *visibility = Visibility::Hidden;
        }
    }
}

fn controls(
    keys: Res<ButtonInput<KeyCode>>,
    mut scan: ResMut<Scan>,
    mut cloud: Single<(&mut PlanarGaussian3dHandle, &mut Visibility), With<ScanCloud>>,
    mut meshes: Query<&mut Visibility, (With<Mesh3d>, Without<ScanCloud>)>,
) {
    if keys.just_pressed(KeyCode::KeyC) {
        scan.crop_on = !scan.crop_on;
        let handle = if scan.crop_on {
            &scan.cropped
        } else {
            &scan.cleaned
        };
        cloud.0.0 = handle.clone();
    }
    if keys.just_pressed(KeyCode::KeyS) {
        cloud.1.toggle_visible_hidden();
    }
    if keys.just_pressed(KeyCode::KeyM) {
        for mut visibility in &mut meshes {
            visibility.toggle_visible_hidden();
        }
    }
}

fn show_state(
    scan: Res<Scan>,
    cloud: Single<&Visibility, With<ScanCloud>>,
    mut text: Single<&mut Text, With<StateText>>,
) {
    let [captured, cleaned, cropped] = scan.counts;
    let on = |b: bool| if b { "on" } else { "off" };
    text.0 = format!(
        "Scan (stand-in): {captured} Gaussians captured, {cleaned} after cleaning, \
         {cropped} after cropping the line\n\
         Registered on 6 targets, RMS {:.1} cm\n\
         [C] crop: {}   [S] scan: {}   [M] the twin's meshes",
        scan.rms * 100.0,
        on(scan.crop_on),
        on(**cloud != Visibility::Hidden),
    );
}
