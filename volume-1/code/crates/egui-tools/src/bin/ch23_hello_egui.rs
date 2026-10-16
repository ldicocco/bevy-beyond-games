// harness: window frame=90
//! The smallest useful bevy_egui program: a spinning cube and an egui window
//! that reads and writes ECS data.
//!
//! Run with: `cargo run -p egui-tools --bin ch23_hello_egui`

use bevy::prelude::*;
use bevy_egui::{EguiContexts, EguiPlugin, EguiPrimaryContextPass, egui};

// ANCHOR: app
fn main() {
    App::new()
        .add_plugins(DefaultPlugins)
        .add_plugins(EguiPlugin::default())
        .init_resource::<SpinSpeed>()
        .add_systems(Startup, setup)
        .add_systems(Update, spin)
        // UI systems go into the schedule that bevy_egui runs for the
        // primary egui context, once per frame, inside `PostUpdate`.
        .add_systems(EguiPrimaryContextPass, controls)
        .run();
}
// ANCHOR_END: app

/// Radians per second.
#[derive(Resource)]
struct SpinSpeed(f32);

impl Default for SpinSpeed {
    fn default() -> Self {
        Self(0.5)
    }
}

#[derive(Component)]
struct Spinner;

fn setup(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    // The first camera gets the primary egui context automatically.
    commands.spawn((
        Camera3d::default(),
        Transform::from_xyz(0.0, 1.5, 4.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));
    commands.spawn((
        DirectionalLight::default(),
        Transform::from_xyz(2.0, 4.0, 3.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));
    commands.spawn((
        Spinner,
        Mesh3d(meshes.add(Cuboid::from_length(1.2))),
        MeshMaterial3d(materials.add(Color::srgb_u8(59, 130, 246))),
    ));
}

fn spin(
    speed: Res<SpinSpeed>,
    time: Res<Time>,
    mut cubes: Query<&mut Transform, With<Spinner>>,
) {
    for mut transform in &mut cubes {
        transform.rotate_y(speed.0 * time.delta_secs());
    }
}

// ANCHOR: controls
fn controls(
    mut contexts: EguiContexts,
    mut speed: ResMut<SpinSpeed>,
    cubes: Query<&Transform, With<Spinner>>,
) -> Result {
    // `ctx_mut` fails if there is no primary context (e.g. no camera). With `?`
    // the error goes to Bevy's error handler, which panics by default.
    let ctx = contexts.ctx_mut()?;
    egui::Window::new("Spinner").show(ctx, |ui| {
        ui.add(egui::Slider::new(&mut speed.0, -5.0..=5.0).text("rad/s"));
        if ui.button("Stop").clicked() {
            speed.0 = 0.0;
        }
        for transform in &cubes {
            let (yaw, _, _) = transform.rotation.to_euler(EulerRot::YXZ);
            ui.label(format!("current angle: {:6.1} deg", yaw.to_degrees()));
        }
    });
    Ok(())
}
// ANCHOR_END: controls
