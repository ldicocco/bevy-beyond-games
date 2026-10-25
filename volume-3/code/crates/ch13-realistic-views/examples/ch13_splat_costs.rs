// harness: headless timeout=600
//! What a scan costs: the stand-in hall at five sizes, from a quarter of a
//! million Gaussians to four million, each drawn with the GPU's radix sort,
//! with a sort on the CPU, and without sorting, while the camera walks.
//! Unsorted, the picture is wrong; the row shows what the drawing alone
//! costs.
//!
//! It renders into an image, without a window, as `ch13_view_costs` does, and
//! moves the camera every frame: the sorts on the CPU run only after the
//! camera has moved. Frame times depend on the GPU and the image's size;
//! compare the rows with each other, not with another machine's numbers.
//!
//! Run with: `cargo run -p ch13-realistic-views --example ch13_splat_costs`

use std::time::{Duration, Instant};

use bevy::app::ScheduleRunnerPlugin;
use bevy::camera::{Exposure, Hdr, RenderTarget};
use bevy::log::{Level, LogPlugin};
use bevy::prelude::*;
use bevy::render::RenderPlugin;
use bevy::render::render_resource::TextureFormat;
use bevy::render::renderer::RenderAdapterInfo;
use bevy::render::view::Tonemapping;
use bevy::window::ExitCondition;
use bevy::winit::WinitPlugin;
use bevy_gaussian_splatting::sort::SortMode;
use bevy_gaussian_splatting::{
    CloudSettings, Gaussian3d, GaussianCamera, GaussianSplattingPlugin,
    PlanarGaussian3d, PlanarGaussian3dHandle,
};
use ch13_realistic_views::capture::stand_in_hall;
use ch13_realistic_views::hall::spawn_line_and_luminaires;

/// Frames rendered after a change before measuring: the cloud is uploaded,
/// pipelines compile, the first sort runs.
const WARMUP: u32 = 60;
/// Frames measured per step.
const MEASURED: u32 = 300;
/// The size of the image rendered into.
const SIZE: UVec2 = UVec2::new(1280, 720);
/// Spacings of the stand-in's Gaussians, in meters: about 0.25, 0.5, 1, 2
/// and 4 million Gaussians.
const SPACINGS: [f32; 5] = [0.116, 0.082, 0.058, 0.041, 0.029];

fn main() {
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
        .add_plugins(GaussianSplattingPlugin)
        .insert_resource(GlobalAmbientLight {
            brightness: 300.0,
            ..default()
        })
        .insert_resource(Bench::default())
        .add_systems(Startup, (spawn_line_and_luminaires, spawn_camera))
        .add_systems(Update, walk)
        .add_systems(Last, bench)
        .run();
}

/// One step: a size and a sort. `None` is the line without a scan.
#[derive(Clone)]
struct Step {
    spacing: Option<f32>,
    sort: SortMode,
}

fn steps() -> Vec<Step> {
    let mut steps = vec![Step {
        spacing: None,
        sort: SortMode::Radix,
    }];
    for spacing in SPACINGS {
        for sort in [SortMode::Radix, SortMode::Rayon, SortMode::None] {
            steps.push(Step {
                spacing: Some(spacing),
                sort,
            });
        }
    }
    steps
}

#[derive(Resource, Default)]
struct Bench {
    step: usize,
    frame: u32,
    last: Option<Instant>,
    times: Vec<f64>,
    /// Per step: Gaussians, mean and worst frame time in milliseconds.
    results: Vec<(usize, f64, f64)>,
    count: usize,
}

#[derive(Component)]
struct Cloud;

fn spawn_camera(mut commands: Commands, mut images: ResMut<Assets<Image>>) {
    let target = images.add(Image::new_target_texture(
        SIZE.x,
        SIZE.y,
        TextureFormat::Rgba8UnormSrgb,
        None,
    ));
    commands.spawn((
        Camera3d::default(),
        Hdr,
        Exposure { ev100: 9.0 },
        Tonemapping::AgX,
        GaussianCamera::default(),
        RenderTarget::Image(target.into()),
        eye(0.0),
    ));
}

/// The camera walks back and forth along the north side of the line,
/// looking at the same point: 2 m in 4 s.
fn eye(seconds: f32) -> Transform {
    let x = -20.0 + 2.0 * (seconds * std::f32::consts::PI / 4.0).sin();
    Transform::from_xyz(x, 4.0, -9.0).looking_at(Vec3::new(2.0, 1.0, 3.0), Vec3::Y)
}

fn walk(time: Res<Time>, mut camera: Single<&mut Transform, With<GaussianCamera>>) {
    **camera = eye(time.elapsed_secs());
}

/// Replaces the cloud for a step.
fn apply_step(
    step: Step,
    commands: &mut Commands,
    clouds: &mut Assets<PlanarGaussian3d>,
    old: &Query<Entity, With<Cloud>>,
) -> usize {
    for entity in old {
        commands.entity(entity).despawn();
    }
    let Some(spacing) = step.spacing else {
        return 0;
    };
    let gaussians = stand_in_hall(spacing, 1);
    let count = gaussians.len();
    commands.spawn((
        Cloud,
        PlanarGaussian3dHandle(clouds.add(PlanarGaussian3d::from(gaussians))),
        CloudSettings {
            sort_mode: step.sort,
            ..default()
        },
        Transform::IDENTITY,
    ));
    count
}

fn bench(
    mut commands: Commands,
    mut bench: ResMut<Bench>,
    mut clouds: ResMut<Assets<PlanarGaussian3d>>,
    old: Query<Entity, With<Cloud>>,
    adapter: Res<RenderAdapterInfo>,
    mut exit: MessageWriter<AppExit>,
) {
    let steps = steps();
    if bench.frame == 0 {
        bench.count =
            apply_step(steps[bench.step].clone(), &mut commands, &mut clouds, &old);
        bench.times.clear();
    }
    bench.frame += 1;
    let now = Instant::now();
    if bench.frame > WARMUP
        && let Some(last) = bench.last
    {
        bench.times.push((now - last).as_secs_f64() * 1000.0);
    }
    bench.last = Some(now);
    if bench.frame <= WARMUP + MEASURED {
        return;
    }
    let mean = bench.times.iter().sum::<f64>() / bench.times.len() as f64;
    let worst = bench.times.iter().cloned().fold(0.0, f64::max);
    let count = bench.count;
    bench.results.push((count, mean, worst));
    bench.step += 1;
    bench.frame = 0;
    bench.last = None;
    if bench.step < steps.len() {
        return;
    }

    println!(
        "Frame time over {MEASURED} frames at {}x{} on {}, the camera walking\n",
        SIZE.x, SIZE.y, adapter.name
    );
    println!(
        "{:>10} {:>9}   {:>20}   {:>20}   {:>9}",
        "Gaussians", "cloud", "radix sort, GPU", "rayon sort, CPU", "unsorted"
    );
    println!(
        "{:>10} {:>9}   {:>9} {:>10}   {:>9} {:>10}   {:>9}",
        "", "", "mean", "worst", "mean", "worst", "mean"
    );
    let bytes = std::mem::size_of::<Gaussian3d>();
    let (_, mean, worst) = bench.results[0];
    println!(
        "{:>10} {:>6} MB   {mean:>6.2} ms {worst:>7.2} ms",
        "none", 0
    );
    for row in bench.results[1..].chunks(3) {
        let (count, gpu_mean, gpu_worst) = row[0];
        let (_, cpu_mean, cpu_worst) = row[1];
        let (_, unsorted, _) = row[2];
        println!(
            "{count:>10} {:>6} MB   {gpu_mean:>6.2} ms {gpu_worst:>7.2} ms   \
             {cpu_mean:>6.2} ms {cpu_worst:>7.2} ms   {unsorted:>6.2} ms",
            count * bytes / 1_000_000
        );
    }
    println!(
        "\n{bytes} bytes per Gaussian (third-degree spherical harmonics, 32-bit floats)"
    );
    exit.write(AppExit::Success);
}
