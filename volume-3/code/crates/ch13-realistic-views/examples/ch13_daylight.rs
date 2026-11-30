// harness: headless timeout=300
//! A day in the hall, rendered without a window: the same view at six times
//! of 21 June, by two cameras at once, one with a fixed exposure and one with
//! automatic exposure. The frames are read back from the GPU and laid out as
//! a contact sheet, a PNG file.
//!
//! The offscreen machinery (an image as render target, `ReadbackOnce`, the
//! row padding) is Volume 1, Chapter 24's.
//!
//! Run with: `cargo run -p ch13-realistic-views --example ch13_daylight`
//! Options:  `-- --out <DIR>` (default: a folder in the system temp directory)

use std::path::PathBuf;
use std::time::Duration;

use bevy::app::ScheduleRunnerPlugin;
use bevy::asset::RenderAssetUsages;
use bevy::camera::RenderTarget;
use bevy::curve::cubic_splines::LinearSpline;
use bevy::log::{Level, LogPlugin};
use bevy::post_process::auto_exposure::{
    AutoExposure, AutoExposureCompensationCurve, AutoExposurePlugin,
};
use bevy::prelude::*;
use bevy::render::RenderPlugin;
use bevy::render::gpu_readback::{ReadbackComplete, ReadbackOnce};
use bevy::render::render_resource::{
    Extent3d, TextureDimension, TextureFormat, TextureUsages,
};
use bevy::render::renderer::RenderDevice;
use bevy::ui::UiTargetCamera;
use bevy::window::ExitCondition;
use bevy::winit::WinitPlugin;
use ch13_realistic_views::hall::HallPlugin;
use ch13_realistic_views::looks::{LooksPlugin, Quality, presentation_camera};
use ch13_realistic_views::sky::{SkyClock, SkyPlugin};

/// Size of one frame of the sheet, in pixels.
const WIDTH: u32 = 480;
const HEIGHT: u32 = 270;
/// The local times (CEST, UTC+2) of the six frames.
const HOURS: [u32; 6] = [6, 9, 12, 15, 18, 21];
/// Frames rendered at each time before the capture: pipelines, the shadow
/// maps, temporal anti-aliasing and the automatic exposure all settle.
const SETTLE_FRAMES: u32 = 120;

fn main() {
    let out_dir = std::env::args()
        .skip_while(|a| a != "--out")
        .nth(1)
        .map_or_else(
            || std::env::temp_dir().join("bevy-beyond-games-ch13"),
            PathBuf::from,
        );
    std::fs::create_dir_all(&out_dir).expect("cannot create the output directory");

    App::new()
        .add_plugins(
            DefaultPlugins
                .set(WindowPlugin {
                    primary_window: None,
                    exit_condition: ExitCondition::DontExit,
                    ..default()
                })
                .set(RenderPlugin {
                    synchronous_pipeline_compilation: true,
                    ..default()
                })
                .set(LogPlugin {
                    level: Level::WARN,
                    ..default()
                })
                .disable::<WinitPlugin>(),
        )
        .add_plugins(ScheduleRunnerPlugin::run_loop(Duration::ZERO))
        // Automatic exposure is not part of `DefaultPlugins`.
        .add_plugins(AutoExposurePlugin)
        .insert_resource(GlobalAmbientLight::NONE)
        .add_plugins((HallPlugin, SkyPlugin, LooksPlugin))
        .insert_resource(Day {
            out_dir,
            hour: 0,
            frames_left: SETTLE_FRAMES,
            targets: Vec::new(),
            tiles: vec![Vec::new(); 2],
            waiting: 0,
        })
        .add_systems(Startup, spawn_cameras)
        .add_systems(Update, drive_day)
        .run();
}

/// The two cameras: the same view, two ways of choosing the exposure.
#[derive(Component, Clone, Copy)]
struct Row(usize);

#[derive(Component)]
struct TimeLabel;

#[derive(Resource)]
struct Day {
    out_dir: PathBuf,
    /// Index into `HOURS` of the frame being rendered.
    hour: usize,
    frames_left: u32,
    targets: Vec<Handle<Image>>,
    /// Captured frames per row, as RGBA8 pixels.
    tiles: Vec<Vec<Vec<u8>>>,
    /// Readbacks still on their way.
    waiting: u32,
}

// ANCHOR: spawn_cameras
fn spawn_cameras(
    mut commands: Commands,
    mut day: ResMut<Day>,
    mut images: ResMut<Assets<Image>>,
    mut curves: ResMut<Assets<AutoExposureCompensationCurve>>,
) {
    // Metering aims at an average gray; a hall full of white machines and
    // windows wants to stay brighter than that, but not by this much: one
    // and a half stops darker at every brightness.
    let darker = curves.add(
        AutoExposureCompensationCurve::from_curve(LinearSpline::new([
            vec2(-8.0, -1.5),
            vec2(8.0, -1.5),
        ]))
        .expect("a valid curve"),
    );
    let eye = Transform::from_xyz(-20.0, 4.0, -9.0)
        .looking_at(Vec3::new(2.0, 1.0, 3.0), Vec3::Y);
    for row in 0..2 {
        let mut target = Image::new_target_texture(
            WIDTH,
            HEIGHT,
            TextureFormat::Rgba8UnormSrgb,
            None,
        );
        target.texture_descriptor.usage |= TextureUsages::COPY_SRC;
        target.asset_usage = RenderAssetUsages::RENDER_WORLD;
        let target = images.add(target);
        day.targets.push(target.clone());

        let mut camera = commands.spawn((
            presentation_camera(Quality::Medium),
            RenderTarget::Image(target.into()),
            eye,
            Row(row),
        ));
        if row == 1 {
            // Metering like a photographer's camera: the exposure follows
            // the scene's average brightness, quickly here, since a frame
            // of this program takes milliseconds.
            camera.insert(AutoExposure {
                speed_brighten: 20.0,
                speed_darken: 20.0,
                compensation_curve: darker.clone(),
                ..default()
            });
        }
        let camera = camera.id();
        commands.spawn((
            TimeLabel,
            Row(row),
            Text::default(),
            TextFont::from_font_size(14.0),
            TextColor(Color::WHITE),
            BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.6)),
            Node {
                position_type: PositionType::Absolute,
                top: px(6),
                left: px(6),
                padding: px(4).all(),
                ..default()
            },
            UiTargetCamera(camera),
        ));
    }
}
// ANCHOR_END: spawn_cameras

fn drive_day(
    mut commands: Commands,
    mut day: ResMut<Day>,
    mut clock: ResMut<SkyClock>,
    mut labels: Query<(&Row, &mut Text), With<TimeLabel>>,
    mut exit: MessageWriter<AppExit>,
) {
    if day.waiting > 0 {
        return;
    }
    if day.hour == HOURS.len() {
        write_sheet(&day);
        exit.write(AppExit::Success);
        return;
    }
    let hour = HOURS[day.hour];
    if day.frames_left == SETTLE_FRAMES {
        // A new time of day: move the sun (CEST is UTC+2) and relabel.
        clock.time.hour = hour - 2;
        clock.time.minute = 0;
        for (Row(row), mut text) in &mut labels {
            let how = if *row == 0 {
                "fixed EV 9"
            } else {
                "auto exposure"
            };
            text.0 = format!("{hour:02}:00  {how}");
        }
    }
    if day.frames_left > 0 {
        day.frames_left -= 1;
        return;
    }
    // Settled: read both frames back.
    for (row, target) in day.targets.clone().into_iter().enumerate() {
        commands.spawn(ReadbackOnce::texture(target)).observe(
            move |readback: On<ReadbackComplete>, mut day: ResMut<Day>| {
                let pixels = remove_row_padding(&readback.data, WIDTH, HEIGHT, 4);
                day.tiles[row].push(pixels);
                day.waiting -= 1;
            },
        );
    }
    day.waiting = 2;
    day.hour += 1;
    day.frames_left = SETTLE_FRAMES;
}

// ANCHOR: write_sheet
/// Lays the frames out in a grid, one row per camera, and saves it. Prints
/// the mean brightness of each frame (0 to 255, from the sRGB values).
fn write_sheet(day: &Day) {
    let (columns, rows) = (HOURS.len() as u32, day.tiles.len() as u32);
    let (sheet_w, sheet_h) = (WIDTH * columns, HEIGHT * rows);
    let mut sheet = vec![0u8; (sheet_w * sheet_h * 4) as usize];
    println!("Mean brightness of each frame (0 to 255):");
    println!(
        "              {}",
        HOURS.map(|h| format!("{h:02}:00")).join("  ")
    );
    for (row, tiles) in day.tiles.iter().enumerate() {
        let mut means = Vec::new();
        for (column, tile) in tiles.iter().enumerate() {
            for y in 0..HEIGHT {
                let from = (y * WIDTH * 4) as usize;
                let to = (((row as u32 * HEIGHT + y) * sheet_w + column as u32 * WIDTH)
                    * 4) as usize;
                sheet[to..to + (WIDTH * 4) as usize]
                    .copy_from_slice(&tile[from..from + (WIDTH * 4) as usize]);
            }
            means.push(mean_brightness(tile));
        }
        let name = if row == 0 {
            "fixed EV 9"
        } else {
            "auto exposure"
        };
        println!(
            "{name:<13} {}",
            means
                .iter()
                .map(|m| format!("{m:5.0}"))
                .collect::<Vec<_>>()
                .join("  ")
        );
    }
    let image = Image::new(
        Extent3d {
            width: sheet_w,
            height: sheet_h,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        sheet,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::MAIN_WORLD,
    );
    let path = day.out_dir.join("ch13_day.png");
    image
        .try_into_dynamic()
        .expect("RGBA8 converts")
        .to_rgba8()
        .save(&path)
        .expect("cannot write the PNG file");
    println!("Saved {sheet_w}x{sheet_h} pixels to {}", path.display());
}
// ANCHOR_END: write_sheet

/// The average of the three color channels over all pixels.
fn mean_brightness(rgba: &[u8]) -> f64 {
    let (pixels, _) = rgba.as_chunks::<4>();
    let sum: u64 = pixels
        .iter()
        .map(|[r, g, b, _]| u64::from(*r) + u64::from(*g) + u64::from(*b))
        .sum();
    sum as f64 / (rgba.len() / 4 * 3) as f64
}

/// Rows in the copied buffer are padded to a multiple of 256 bytes (Volume 1,
/// Chapter 24).
fn remove_row_padding(
    data: &[u8],
    width: u32,
    height: u32,
    bytes_per_pixel: u32,
) -> Vec<u8> {
    let row_bytes = (width * bytes_per_pixel) as usize;
    let padded_row_bytes = RenderDevice::align_copy_bytes_per_row(row_bytes);
    data.chunks(padded_row_bytes)
        .take(height as usize)
        .flat_map(|row| &row[..row_bytes])
        .copied()
        .collect()
}
