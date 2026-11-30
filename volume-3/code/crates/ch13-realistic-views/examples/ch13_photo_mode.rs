// harness: headless timeout=400
//! Photo mode: a still of the hall rendered by Solari's reference path
//! tracer, which adds one sample per pixel and frame while the camera stands
//! still. It renders without a window, reads the image back and saves it as
//! a PNG file, with the offscreen machinery of `ch13_daylight`.
//!
//! Solari needs ray-tracing hardware. The program asks the GPU first; on a
//! machine without it, it saves the rasterized view and says why.
//!
//! Run with: `cargo run -p ch13-realistic-views --example ch13_photo_mode`
//! Options:  `-- --samples <N>` (default 6000)
//!           `-- --raster` (the same view rasterized, at quality High)
//!           `-- --out <DIR>` (default: a folder in the system temp directory)

use std::path::PathBuf;
use std::time::{Duration, Instant};

use bevy::app::ScheduleRunnerPlugin;
use bevy::asset::RenderAssetUsages;
use bevy::camera::RenderTarget;
use bevy::log::{Level, LogPlugin};
use bevy::prelude::*;
use bevy::render::RenderPlugin;
use bevy::render::gpu_readback::{ReadbackComplete, ReadbackOnce};
use bevy::render::render_resource::{
    Extent3d, TextureDimension, TextureFormat, TextureUsages,
};
use bevy::render::renderer::RenderDevice;
use bevy::solari::pathtracer::Pathtracer;
use bevy::window::ExitCondition;
use bevy::winit::WinitPlugin;
use ch13_realistic_views::hall::HallPlugin;
use ch13_realistic_views::looks::{LooksPlugin, Quality, presentation_camera};
use ch13_realistic_views::photo::{PhotoCamera, PhotoModePlugin, probe_ray_tracing};
use ch13_realistic_views::sky::SkyPlugin;

const WIDTH: u32 = 1280;
const HEIGHT: u32 = 720;
/// Frames rendered before the capture of a rasterized view: pipelines,
/// shadows and temporal anti-aliasing settle.
const RASTER_FRAMES: u32 = 120;

// ANCHOR: main
fn main() {
    let args: Vec<String> = std::env::args().collect();
    let value_of = |flag: &str| {
        args.iter()
            .position(|a| a == flag)
            .and_then(|i| args.get(i + 1))
            .cloned()
    };
    let samples = value_of("--samples")
        .and_then(|n| n.parse().ok())
        .unwrap_or(6000);
    let out_dir = value_of("--out").map_or_else(
        || std::env::temp_dir().join("bevy-beyond-games-ch13"),
        PathBuf::from,
    );
    std::fs::create_dir_all(&out_dir).expect("cannot create the output directory");

    // Decide before the app exists: Solari's plugins cannot be removed once
    // added, and on some GPUs they fail while the renderer starts.
    let support = probe_ray_tracing();
    println!("Ray tracing: {support:?}");
    let traced = support.is_supported() && !args.iter().any(|a| a == "--raster");
    if !support.is_supported() {
        println!("No path tracer on this machine: saving the rasterized view.");
    }

    let mut app = App::new();
    app.add_plugins(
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
    .insert_resource(GlobalAmbientLight::NONE)
    .add_plugins((HallPlugin, SkyPlugin, LooksPlugin));
    if traced {
        app.add_plugins(PhotoModePlugin);
    }
    app.insert_resource(Photo {
        traced,
        samples,
        out_dir,
        target: Handle::default(),
        frames: 0,
        started: None,
        saving: false,
    })
    .add_systems(Startup, spawn_camera)
    .add_systems(Update, accumulate)
    .run();
}
// ANCHOR_END: main

#[derive(Resource)]
struct Photo {
    traced: bool,
    samples: u32,
    out_dir: PathBuf,
    target: Handle<Image>,
    frames: u32,
    started: Option<Instant>,
    saving: bool,
}

// ANCHOR: spawn_camera
fn spawn_camera(
    mut commands: Commands,
    mut photo: ResMut<Photo>,
    mut images: ResMut<Assets<Image>>,
) {
    let mut target =
        Image::new_target_texture(WIDTH, HEIGHT, TextureFormat::Rgba8UnormSrgb, None);
    target.texture_descriptor.usage |= TextureUsages::COPY_SRC;
    target.asset_usage = RenderAssetUsages::RENDER_WORLD;
    photo.target = images.add(target);

    // At eye height beside the Saw, looking down the line.
    let eye = Transform::from_xyz(-19.0, 1.7, 4.5)
        .looking_at(Vec3::new(0.0, 1.6, -1.0), Vec3::Y);
    let mut camera = commands.spawn((
        presentation_camera(Quality::High),
        RenderTarget::Image(photo.target.clone().into()),
        eye,
    ));
    if photo.traced {
        camera.insert(PhotoCamera);
    }
}
// ANCHOR_END: spawn_camera

// ANCHOR: accumulate
/// Frames before the scene counts as loaded: meshes are uploaded and their
/// acceleration structures built over the first frames.
const SETTLING_FRAMES: u32 = 30;

/// The path tracer keeps a running average and restarts only when its camera
/// moves. Samples taken while the scene was still loading would stay in that
/// average, so it is reset until the scene has settled; after that, every
/// frame adds one sample per pixel. When enough have been added, the image is
/// read back and saved.
fn accumulate(
    mut commands: Commands,
    mut photo: ResMut<Photo>,
    mut tracers: Query<&mut Pathtracer>,
) {
    if photo.saving {
        return;
    }
    photo.frames += 1;
    let done = if photo.traced {
        let Ok(mut tracer) = tracers.single_mut() else {
            return;
        };
        tracer.reset = photo.frames <= SETTLING_FRAMES;
        if photo.frames == SETTLING_FRAMES {
            photo.started = Some(Instant::now());
            println!(
                "Accumulating {} samples per pixel at {WIDTH}x{HEIGHT}...",
                photo.samples
            );
        }
        photo.frames == SETTLING_FRAMES + photo.samples
    } else {
        photo.frames == RASTER_FRAMES
    };
    if done {
        photo.saving = true;
        commands
            .spawn(ReadbackOnce::texture(photo.target.clone()))
            .observe(save);
    }
}
// ANCHOR_END: accumulate

fn save(
    readback: On<ReadbackComplete>,
    photo: Res<Photo>,
    mut exit: MessageWriter<AppExit>,
) {
    let pixels = remove_row_padding(&readback.data, WIDTH, HEIGHT, 4);
    let image = Image::new(
        Extent3d {
            width: WIDTH,
            height: HEIGHT,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        pixels,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::MAIN_WORLD,
    );
    let name = if photo.traced {
        "ch13_photo.png"
    } else {
        "ch13_photo_raster.png"
    };
    let path = photo.out_dir.join(name);
    image
        .try_into_dynamic()
        .expect("RGBA8 converts")
        .to_rgba8()
        .save(&path)
        .expect("cannot write the PNG file");
    if let Some(started) = photo.started {
        println!(
            "{} samples in {:.0} s ({:.1} ms per sample)",
            photo.samples,
            started.elapsed().as_secs_f64(),
            started.elapsed().as_secs_f64() * 1000.0 / f64::from(photo.samples)
        );
    }
    println!("Saved {}", path.display());
    exit.write(AppExit::Success);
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
