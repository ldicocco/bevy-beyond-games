// harness: window frame=150
//! Screenshots on a hotkey, an automatic startup screenshot, and a minimap that
//! is rendered into a texture and shown in the UI.
//!
//! A small production line (conveyor, four machines, moving parts) is viewed by
//! the main camera. A second, orthographic camera looks straight down and renders
//! into an `Image`; that image is displayed in a UI panel as a live minimap. Status
//! markers above the machines live on render layer 1, so only the minimap shows them.
//!
//! Demonstrates: `Screenshot::primary_window()`, `Screenshot::image(..)`,
//! `save_to_disk`, the `ScreenshotCaptured` event, render-to-texture with
//! `RenderTarget::Image` and `ImageNode`, `RenderLayers`, camera ordering.
//!
//! Controls:
//! - `S`: save a screenshot of the window to `screenshots/window-NNN.png`
//! - `M`: save only the minimap texture to `screenshots/minimap-NNN.png`
//!
//! Run with: `cargo run --example ch24_screenshot_hotkey`

use bevy::{
    asset::RenderAssetUsages,
    camera::{RenderTarget, ScalingMode, visibility::RenderLayers},
    diagnostic::FrameCount,
    input::common_conditions::input_just_pressed,
    prelude::*,
    render::{
        render_resource::TextureFormat,
        view::screenshot::{Screenshot, ScreenshotCaptured, save_to_disk},
    },
};

/// Folder (relative to the working directory) that receives all screenshots.
const SCREENSHOT_DIR: &str = "screenshots";
/// The startup screenshot is taken at this frame, once the scene is on screen.
const STARTUP_SCREENSHOT_FRAME: u32 = 30;
/// Resolution of the minimap texture (shown at half size, so it stays sharp
/// on high-DPI screens).
const MINIMAP_PIXELS: u32 = 512;
const CONVEYOR_LENGTH: f32 = 12.0;

fn main() {
    std::fs::create_dir_all(SCREENSHOT_DIR)
        .expect("cannot create the screenshot folder");
    App::new()
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: "Screenshots and a render-to-texture minimap".into(),
                resolution: (1280, 720).into(),
                ..default()
            }),
            ..default()
        }))
        .insert_resource(ClearColor(Color::srgb(0.12, 0.13, 0.16)))
        .insert_resource(GlobalAmbientLight {
            brightness: 400.0,
            ..default()
        })
        .init_resource::<ScreenshotCounter>()
        .add_systems(Startup, (setup_scene, setup_minimap, setup_ui).chain())
        .add_systems(
            Update,
            (
                move_parts,
                startup_screenshot.run_if(|frames: Res<FrameCount>| {
                    frames.0 == STARTUP_SCREENSHOT_FRAME
                }),
                window_screenshot.run_if(input_just_pressed(KeyCode::KeyS)),
                minimap_screenshot.run_if(input_just_pressed(KeyCode::KeyM)),
            ),
        )
        .run();
}

// ---------------------------------------------------------------------------
// Screenshots
// ---------------------------------------------------------------------------

#[derive(Resource, Default)]
struct ScreenshotCounter(u32);

#[derive(Component)]
struct StatusText;

// ANCHOR: window_screenshot
/// `S`: capture the whole window, exactly as it was presented.
fn window_screenshot(mut commands: Commands, mut counter: ResMut<ScreenshotCounter>) {
    let path = format!("{SCREENSHOT_DIR}/window-{:03}.png", counter.0);
    counter.0 += 1;
    commands
        .spawn(Screenshot::primary_window())
        .observe(save_to_disk(path.clone()))
        .observe(report_saved(path));
}
// ANCHOR_END: window_screenshot

// ANCHOR: startup_screenshot
/// Runs once, at frame `STARTUP_SCREENSHOT_FRAME` (see the run condition).
fn startup_screenshot(mut commands: Commands) {
    let path = format!("{SCREENSHOT_DIR}/startup.png");
    commands
        .spawn(Screenshot::primary_window())
        .observe(save_to_disk(path.clone()))
        .observe(report_saved(path));
}
// ANCHOR_END: startup_screenshot

// ANCHOR: minimap_screenshot
/// `M`: capture the minimap's render target image, not the window.
fn minimap_screenshot(
    mut commands: Commands,
    minimap: Res<MinimapImage>,
    mut counter: ResMut<ScreenshotCounter>,
) {
    let path = format!("{SCREENSHOT_DIR}/minimap-{:03}.png", counter.0);
    counter.0 += 1;
    commands
        .spawn(Screenshot::image(minimap.0.clone()))
        .observe(save_to_disk(path.clone()))
        .observe(report_saved(path));
}
// ANCHOR_END: minimap_screenshot

// ANCHOR: report_saved
/// Builds an observer that shows the saved file in the status line.
/// Several observers can watch the same screenshot entity.
fn report_saved(
    path: String,
) -> impl FnMut(On<ScreenshotCaptured>, Single<&mut Text, With<StatusText>>) {
    move |captured, mut status| {
        let size = captured.image.size();
        status.0 = format!("Saved {path} ({} x {} px)", size.x, size.y);
    }
}
// ANCHOR_END: report_saved

// ---------------------------------------------------------------------------
// The minimap: a second camera that renders into an image
// ---------------------------------------------------------------------------

#[derive(Resource)]
struct MinimapImage(Handle<Image>);

// ANCHOR: minimap
fn setup_minimap(mut commands: Commands, mut images: ResMut<Assets<Image>>) {
    // A texture that a camera can render into and the UI can sample from.
    let mut image = Image::new_target_texture(
        MINIMAP_PIXELS,
        MINIMAP_PIXELS,
        TextureFormat::Rgba8UnormSrgb,
        None,
    );
    image.asset_usage = RenderAssetUsages::RENDER_WORLD; // GPU-only pixels
    let handle = images.add(image);

    commands.spawn((
        Camera3d::default(),
        Camera {
            // Render before the main camera (order 0), so the texture is
            // up to date when the UI samples it in the same frame.
            order: -1,
            clear_color: ClearColorConfig::Custom(Color::srgb(0.20, 0.22, 0.26)),
            ..default()
        },
        RenderTarget::Image(handle.clone().into()),
        // Straight down, with -Z pointing "up" in the image.
        Projection::from(OrthographicProjection {
            scaling_mode: ScalingMode::FixedVertical {
                viewport_height: 14.0,
            },
            ..OrthographicProjection::default_3d()
        }),
        Transform::from_xyz(0.0, 20.0, 0.0).looking_at(Vec3::ZERO, Vec3::NEG_Z),
        // Sees the normal scene (layer 0) and the minimap-only markers (layer 1).
        RenderLayers::from_layers(&[0, 1]),
    ));
    commands.insert_resource(MinimapImage(handle));
}
// ANCHOR_END: minimap

// ---------------------------------------------------------------------------
// Scene and UI
// ---------------------------------------------------------------------------

#[derive(Component)]
struct Part;

fn setup_scene(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    commands.spawn((
        Camera3d::default(),
        Transform::from_xyz(-3.0, 7.5, 11.0)
            .looking_at(Vec3::new(0.5, 0.0, 0.0), Vec3::Y),
    ));
    commands.spawn((
        DirectionalLight {
            illuminance: 8_000.0,
            shadow_maps_enabled: true,
            ..default()
        },
        Transform::from_xyz(4.0, 10.0, 6.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));

    let floor = materials.add(Color::srgb(0.32, 0.34, 0.37));
    commands.spawn((
        Mesh3d(meshes.add(Plane3d::default().mesh().size(18.0, 14.0))),
        MeshMaterial3d(floor),
    ));

    let belt = materials.add(Color::srgb(0.08, 0.08, 0.09));
    commands.spawn((
        Mesh3d(meshes.add(Cuboid::new(CONVEYOR_LENGTH, 0.4, 1.0))),
        MeshMaterial3d(belt),
        Transform::from_xyz(0.0, 0.2, 0.0),
    ));

    // Four machines beside the belt, each with a status marker that only the
    // minimap camera can see (render layer 1).
    let machine_mesh = meshes.add(Cuboid::new(1.4, 1.6, 1.4));
    let machine_material = materials.add(Color::srgb(0.85, 0.55, 0.15));
    let marker_mesh = meshes.add(Cylinder::new(0.55, 0.05));
    let status_colors = [
        Color::srgb(0.2, 0.8, 0.3),
        Color::srgb(0.2, 0.8, 0.3),
        Color::srgb(0.95, 0.75, 0.1),
        Color::srgb(0.9, 0.2, 0.2),
    ];
    for (i, status) in status_colors.into_iter().enumerate() {
        let x = -4.5 + 3.0 * i as f32;
        commands.spawn((
            Mesh3d(machine_mesh.clone()),
            MeshMaterial3d(machine_material.clone()),
            Transform::from_xyz(x, 0.8, -1.4),
        ));
        commands.spawn((
            Mesh3d(marker_mesh.clone()),
            MeshMaterial3d(materials.add(StandardMaterial {
                base_color: status,
                unlit: true,
                ..default()
            })),
            Transform::from_xyz(x, 2.0, -1.4),
            RenderLayers::layer(1),
        ));
    }

    // Parts traveling along the conveyor.
    let part_mesh = meshes.add(Cuboid::new(0.4, 0.3, 0.4));
    let part_material = materials.add(Color::srgb(0.55, 0.75, 0.95));
    for i in 0..8 {
        commands.spawn((
            Part,
            Mesh3d(part_mesh.clone()),
            MeshMaterial3d(part_material.clone()),
            Transform::from_xyz(-CONVEYOR_LENGTH / 2.0 + 1.5 * i as f32, 0.55, 0.0),
        ));
    }
}

/// Moves parts along +X and wraps them around at the end of the belt.
fn move_parts(time: Res<Time>, mut parts: Query<&mut Transform, With<Part>>) {
    for mut transform in &mut parts {
        transform.translation.x += 1.2 * time.delta_secs();
        if transform.translation.x > CONVEYOR_LENGTH / 2.0 {
            transform.translation.x -= CONVEYOR_LENGTH;
        }
    }
}

fn setup_ui(mut commands: Commands, minimap: Res<MinimapImage>) {
    let small = TextFont::from_font_size(FontSize::Px(16.0));
    commands.spawn((
        Node {
            position_type: PositionType::Absolute,
            top: px(12),
            left: px(12),
            flex_direction: FlexDirection::Column,
            row_gap: px(4),
            ..default()
        },
        children![
            (
                Text::new("S: save window screenshot    M: save minimap image"),
                small.clone(),
            ),
            (
                StatusText,
                Text::new("No screenshot saved yet"),
                small.clone(),
                TextColor(Color::srgb(0.6, 0.9, 0.6)),
            ),
        ],
    ));

    // ANCHOR: minimap_ui
    // The minimap panel: an ImageNode that samples the camera's target texture.
    let shown = (MINIMAP_PIXELS / 2) as f32;
    commands.spawn((
        Node {
            position_type: PositionType::Absolute,
            right: px(16),
            bottom: px(16),
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::Center,
            padding: UiRect::all(px(6)),
            row_gap: px(4),
            border: UiRect::all(px(1)),
            ..default()
        },
        BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.6)),
        BorderColor::all(Color::srgb(0.5, 0.5, 0.55)),
        children![
            (Text::new("Top view (render to texture)"), small),
            (
                ImageNode::new(minimap.0.clone()),
                Node {
                    width: px(shown),
                    height: px(shown),
                    ..default()
                },
            ),
        ],
    ));
    // ANCHOR_END: minimap_ui
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use bevy::ecs::system::RunSystemOnce;

    use super::*;

    #[test]
    fn parts_wrap_around_at_the_end_of_the_belt() {
        let mut world = World::new();
        let mut time = Time::<()>::default();
        time.advance_by(Duration::from_secs(1));
        world.insert_resource(time);
        let middle = world
            .spawn((Part, Transform::from_xyz(0.0, 0.55, 0.0)))
            .id();
        let near_end = world
            .spawn((Part, Transform::from_xyz(5.5, 0.55, 0.0)))
            .id();

        world.run_system_once(move_parts).unwrap();

        let x = |part| world.get::<Transform>(part).unwrap().translation.x;
        assert_eq!(x(middle), 1.2);
        // 5.5 + 1.2 lies past the end of the belt (6.0): back to the start.
        assert!((x(near_end) - (6.7 - CONVEYOR_LENGTH)).abs() < 1e-5);
    }

    #[test]
    fn the_status_line_names_the_saved_file_and_its_size() {
        let mut world = World::new();
        let status = world.spawn((StatusText, Text::new("Nothing saved"))).id();
        let screenshot = world
            .spawn_empty()
            .observe(report_saved("screenshots/window-000.png".into()))
            .id();
        let image =
            Image::new_target_texture(64, 48, TextureFormat::Rgba8UnormSrgb, None);

        world.trigger(ScreenshotCaptured {
            entity: screenshot,
            image,
        });

        assert_eq!(
            world.get::<Text>(status).unwrap().0,
            "Saved screenshots/window-000.png (64 x 48 px)"
        );
    }
}
