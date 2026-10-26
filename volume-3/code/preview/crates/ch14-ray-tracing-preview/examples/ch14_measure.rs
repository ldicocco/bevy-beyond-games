// harness: headless timeout=300 args="--frames 300 --warmup 6"
//! Frame times of Solari's real-time lighting, with and without MetalFX ray
//! reconstruction, measured offscreen; or a path-traced still to compare
//! with. One configuration per run, or all of them with `--all`.
//!
//! Run with: `cargo run -p ch14-ray-tracing-preview --example ch14_measure`
//! Options:  `-- --scene room|hall` (default room)
//!           `-- --size WxH` (default 1280x720)
//!           `-- --denoiser none|native|quality|balanced|performance`
//!              (default native: MetalFX at the output's size)
//!           `-- --restir` (Solari's ReSTIR on)
//!           `-- --panels` (the hall's luminaires light by their panels)
//!           `-- --frames N` (default 1000) `-- --warmup SECONDS` (default 8)
//!           `-- --pathtracer` (a path-traced still of N frames instead)
//!           `-- --out FILE.png` (save the last frame)
//!           `-- --all` (every scene, size and denoiser, one process each)

use std::path::PathBuf;
use std::process::Command;
use std::time::Duration;

use bevy::app::ScheduleRunnerPlugin;
use bevy::asset::io::web::WebAssetPlugin;
use bevy::camera::{CameraMainTextureUsages, RenderTarget};
use bevy::log::{Level, LogPlugin};
use bevy::prelude::*;
use bevy::render::render_resource::TextureUsages;
use bevy::render::view::screenshot::{Screenshot, ScreenshotCaptured, save_to_disk};
use bevy::solari::pathtracer::{Pathtracer, PathtracingPlugin};
use bevy::solari::scene::RaytracingScenePlugin;
use bevy::window::ExitCondition;
use bevy::winit::WinitPlugin;
use ch14_ray_tracing_preview::denoise::{Denoiser, Upscale, usable};
use ch14_ray_tracing_preview::hall::HallPlugin;
use ch14_ray_tracing_preview::hall_rays::{HallRaysPlugin, LuminaireLight, hall_eye};
use ch14_ray_tracing_preview::looks::{LooksPlugin, Quality, presentation_camera};
use ch14_ray_tracing_preview::measure::{
    FrameTimer, FrameTimerPlugin, WaitForGpuPlugin, offscreen_target,
};
use ch14_ray_tracing_preview::photo::{
    PhotoCamera, PhotoModePlugin, probe_ray_tracing,
};
use ch14_ray_tracing_preview::realtime::{
    DenoiserSupport, RealtimeCamera, RealtimePlugin,
};
use ch14_ray_tracing_preview::room::{RoomPlugin, room_camera_transform};
use ch14_ray_tracing_preview::sky::SkyPlugin;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Scene {
    Room,
    Hall,
}

/// One run's configuration, from the command line.
#[derive(Resource, Clone, Debug)]
struct Run {
    scene: Scene,
    size: UVec2,
    /// `None` for the path tracer.
    camera: Option<RealtimeCamera>,
    panels: bool,
    frames: usize,
    warmup: f32,
    out: Option<PathBuf>,
}

fn main() {
    let support = probe_ray_tracing();
    if !support.is_supported() {
        println!("No real-time ray tracing on this machine: {support:?}");
        return;
    }
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--all") {
        run_all(args.iter().any(|a| a == "--restir"));
        return;
    }
    let run = parse(&args);
    measure(run);
}

fn parse(args: &[String]) -> Run {
    let value_of = |flag: &str| {
        args.iter()
            .position(|a| a == flag)
            .and_then(|i| args.get(i + 1))
            .cloned()
    };
    let has = |flag: &str| args.iter().any(|a| a == flag);
    let scene = match value_of("--scene").as_deref() {
        Some("hall") => Scene::Hall,
        _ => Scene::Room,
    };
    let size = value_of("--size")
        .and_then(|s| {
            let (w, h) = s.split_once('x')?;
            Some(UVec2::new(w.parse().ok()?, h.parse().ok()?))
        })
        .unwrap_or(UVec2::new(1280, 720));
    let denoiser = value_of("--denoiser").unwrap_or_else(|| "native".into());
    let camera = (!has("--pathtracer")).then(|| RealtimeCamera {
        denoiser: if denoiser == "none" {
            Denoiser::None
        } else {
            Denoiser::MetalFx
        },
        upscale: Upscale::from_name(&denoiser).unwrap_or_default(),
        restir: has("--restir"),
    });
    Run {
        scene,
        size,
        camera,
        panels: has("--panels"),
        frames: value_of("--frames")
            .and_then(|n| n.parse().ok())
            .unwrap_or(1000),
        warmup: value_of("--warmup")
            .and_then(|n| n.parse().ok())
            .unwrap_or(8.0),
        out: value_of("--out").map(PathBuf::from),
    }
}

// ANCHOR: app
fn measure(run: Run) {
    let mut app = App::new();
    app.add_plugins(
        DefaultPlugins
            .set(WindowPlugin {
                primary_window: None,
                exit_condition: ExitCondition::DontExit,
                ..default()
            })
            .set(LogPlugin {
                level: Level::WARN,
                ..default()
            })
            .set(WebAssetPlugin {
                silence_startup_warning: true,
            })
            .disable::<WinitPlugin>(),
    )
    .add_plugins(ScheduleRunnerPlugin::run_loop(Duration::ZERO))
    .add_plugins((WaitForGpuPlugin, FrameTimerPlugin))
    .insert_resource(FrameTimer::new(
        Duration::from_secs_f32(run.warmup),
        run.frames,
    ));
    match run.scene {
        Scene::Room => {
            app.add_plugins(RoomPlugin);
        }
        Scene::Hall => {
            app.insert_resource(GlobalAmbientLight::NONE)
                .insert_resource(if run.panels || run.camera.is_none() {
                    LuminaireLight::Panels
                } else {
                    LuminaireLight::RectLights
                })
                .add_plugins((HallPlugin, SkyPlugin, LooksPlugin, HallRaysPlugin));
        }
    }
    match (run.camera, run.scene) {
        (Some(_), _) => {
            app.add_plugins(RealtimePlugin);
        }
        // Chapter 13's photo mode, unchanged, with the panels as the light.
        (None, Scene::Hall) => {
            app.add_plugins(PhotoModePlugin);
        }
        (None, Scene::Room) => {
            app.add_plugins((RaytracingScenePlugin, PathtracingPlugin));
        }
    }
    app.insert_resource(run)
        .add_systems(Startup, spawn_camera)
        .add_systems(Update, (hold_path_tracer, finish))
        .run();
}
// ANCHOR_END: app

#[derive(Resource)]
struct Target(Handle<Image>);

fn spawn_camera(
    mut commands: Commands,
    mut images: ResMut<Assets<Image>>,
    mut time: ResMut<Time<Virtual>>,
    run: Res<Run>,
) {
    let target = offscreen_target(&mut images, run.size);
    commands.insert_resource(Target(target.clone()));
    let mut camera = match run.scene {
        Scene::Room => commands.spawn((
            Camera3d::default(),
            Camera {
                clear_color: ClearColorConfig::Custom(Color::BLACK),
                ..default()
            },
            room_camera_transform(),
        )),
        Scene::Hall => commands.spawn((presentation_camera(Quality::High), hall_eye())),
    };
    camera.insert(RenderTarget::Image(target.into()));
    match (run.camera, run.scene) {
        (Some(settings), _) => {
            camera.insert(settings);
        }
        (None, Scene::Hall) => {
            camera.insert(PhotoCamera);
        }
        (None, Scene::Room) => {
            camera.insert((
                Pathtracer::default(),
                Msaa::Off,
                CameraMainTextureUsages::default().with(TextureUsages::STORAGE_BINDING),
            ));
        }
    }
    // A still has no time: the robot stands where it starts.
    if run.camera.is_none() {
        time.pause();
    }
}

/// The path tracer's running average restarts until the warm-up is over,
/// so that nothing from the loading frames stays in it.
fn hold_path_tracer(timer: Res<FrameTimer>, mut tracers: Query<&mut Pathtracer>) {
    for mut tracer in &mut tracers {
        tracer.reset = timer.started_at().is_none();
    }
}

fn finish(
    mut commands: Commands,
    timer: Res<FrameTimer>,
    run: Res<Run>,
    target: Res<Target>,
    support: Option<Res<DenoiserSupport>>,
    mut done: Local<bool>,
    mut exit: MessageWriter<AppExit>,
) {
    if *done || !timer.is_done() {
        return;
    }
    *done = true;
    let stats = timer.stats().expect("frames were recorded");
    let scene = match run.scene {
        Scene::Room => "room",
        Scene::Hall => "hall",
    };
    let what = match run.camera {
        None => "path tracer".to_string(),
        Some(c) if c.denoiser == Denoiser::None || support.is_some_and(|s| !s.0) => {
            "no denoiser".to_string()
        }
        Some(c) => {
            let mode = usable(run.size, c.upscale);
            let render = mode.render_size(run.size);
            format!("MetalFX {} ({}x{})", mode.name(), render.x, render.y)
        }
    };
    let restir = if run.camera.is_some_and(|c| c.restir) {
        ", ReSTIR"
    } else {
        ""
    };
    println!(
        "{scene} {}x{} {what}{restir}: mean {:.2} ms, median {:.2}, p10 {:.2}, p90 {:.2} \
         ({} frames)",
        run.size.x,
        run.size.y,
        stats.mean_ms,
        stats.median_ms,
        stats.p10_ms,
        stats.p90_ms,
        stats.frames
    );
    match &run.out {
        Some(path) => {
            commands
                .spawn(Screenshot::image(target.0.clone()))
                .observe(save_to_disk(path.clone()))
                .observe(
                    |_: On<ScreenshotCaptured>, mut exit: MessageWriter<AppExit>| {
                        exit.write(AppExit::Success);
                    },
                );
        }
        None => {
            exit.write(AppExit::Success);
        }
    }
}

// ANCHOR: run_all
/// Every scene, size and denoiser, each in a process of its own, so that no
/// run inherits another's pipelines, caches or GPU clocks. Prints a table of
/// the mean frame times.
fn run_all(restir: bool) {
    let me = std::env::current_exe().expect("the program's own path");
    let sizes = ["1280x720", "1920x1080", "2560x1440"];
    let modes = ["none", "native", "quality", "balanced", "performance"];
    println!(
        "{:<6} {:<10} {:>8} {:>8} {:>8} {:>9} {:>12}",
        "scene", "size", "none", "native", "quality", "balanced", "performance"
    );
    for scene in ["room", "hall"] {
        for size in sizes {
            let mut row = format!("{scene:<6} {size:<10}");
            for (i, mode) in modes.iter().enumerate() {
                let mut command = Command::new(&me);
                command.args(["--scene", scene, "--size", size, "--denoiser", mode]);
                if restir {
                    command.arg("--restir");
                }
                let output = command.output().expect("cannot run a measurement");
                let line = String::from_utf8_lossy(&output.stdout);
                let mean = line
                    .split("mean ")
                    .nth(1)
                    .and_then(|rest| rest.split(' ').next())
                    .unwrap_or("failed");
                // A mode MetalFX refused at this size ran as the next finer.
                let fell_back = *mode != "none"
                    && *mode != "native"
                    && !line.contains(&format!("MetalFX {mode} "));
                let cell = if fell_back {
                    format!("{mean}*")
                } else {
                    mean.to_string()
                };
                let width = [8, 8, 8, 9, 12][i];
                row.push_str(&format!(" {cell:>width$}"));
            }
            println!("{row}");
        }
    }
    println!(
        "Mean frame time in ms; * ran as the next finer mode, which MetalFX accepts."
    );
}
// ANCHOR_END: run_all
