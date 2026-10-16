// harness: window frame=100 args="--demo"
//! Bevy's built-in pan-orbit camera with touch input, around a pillow block
//! bearing on a table.
//!
//! One finger, or the left mouse button: orbit. Two fingers: pan, and pinch
//! to zoom; the right or middle mouse button: pan. Wheel, or a trackpad
//! pinch on macOS: zoom. Tap or click a part to select it. The panel on the
//! right switches between orbiting the point under the finger and orbiting
//! the bearing, turns the pitch limit on and off, and shows what the camera
//! does; the Views window turns the camera to the front, right and top
//! views, and Home puts it back.
//!
//! Options: `--demo` plays scripted touches, with the fingers drawn as
//! circles; `--pivot` starts with the camera orbiting the bearing.
//!
//! Run with: `cargo run -p ch04-cameras --example ch04_touch_orbit`

use bevy::camera_controller::pan_orbit_camera::DefaultPanOrbitCameraPlugins;
use bevy::prelude::*;
use bevy_egui::EguiPlugin;
use ch04_cameras::input::CameraInputPlugin;
use ch04_cameras::scene::BenchPlugin;

mod demo;
mod ui;

// ANCHOR: main
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let option = |name: &str| args.iter().any(|a| a == name);

    let mut app = App::new();
    app.add_plugins(DefaultPlugins.set(WindowPlugin {
        primary_window: Some(Window {
            title: "Inspection camera".into(),
            resolution: (1600, 900).into(),
            ..default()
        }),
        ..default()
    }))
    .add_plugins((
        EguiPlugin::default(),
        // The controller, its anchor indicator, LookTo and DollyZoom...
        DefaultPanOrbitCameraPlugins,
        // ...and the input it does not have.
        CameraInputPlugin,
        BenchPlugin,
        ui::CameraUiPlugin {
            pivot: option("--pivot"),
        },
    ));
    if option("--demo") {
        app.add_plugins(demo::DemoPlugin);
    }
    app.run();
}
// ANCHOR_END: main
