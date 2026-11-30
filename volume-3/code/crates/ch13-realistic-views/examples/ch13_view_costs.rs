// harness: headless timeout=300
//! What realism costs: the hall rendered with one feature after another, and
//! the mean frame time of each step.
//!
//! It renders into an image, without a window: on macOS, a window that is
//! covered or on another desktop is paced at the display's rate, whatever its
//! present mode. Frame times depend on the GPU, the image's size and the
//! drivers; compare the steps with each other, not with another machine's
//! numbers.
//!
//! Run with: `cargo run -p ch13-realistic-views --example ch13_view_costs`

use std::time::{Duration, Instant};

use bevy::anti_alias::taa::TemporalAntiAliasing;
use bevy::app::ScheduleRunnerPlugin;
use bevy::camera::RenderTarget;
use bevy::ecs::system::SystemParam;
use bevy::light::{AtmosphereEnvironmentMapLight, ShadowFilteringMethod};
use bevy::log::{Level, LogPlugin};
use bevy::pbr::{AtmosphereSettings, ContactShadows, ScreenSpaceAmbientOcclusion};
use bevy::post_process::bloom::Bloom;
use bevy::prelude::*;
use bevy::render::RenderPlugin;
use bevy::render::render_resource::TextureFormat;
use bevy::render::renderer::RenderAdapterInfo;
use bevy::window::ExitCondition;
use bevy::winit::WinitPlugin;
use ch13_realistic_views::hall::HallPlugin;
use ch13_realistic_views::looks::{
    Quality, SUN_SOFTNESS, engineering_camera, presentation_camera,
};
use ch13_realistic_views::sky::{SkyPlugin, Sun};

/// Frames rendered after a change before measuring: pipelines compile and
/// the temporal effects settle.
const WARMUP: u32 = 120;
/// Frames measured per step.
const MEASURED: u32 = 600;
/// The size of the image rendered into.
const SIZE: UVec2 = UVec2::new(1280, 720);

// ANCHOR: steps
/// The steps, each adding to the one before; the last three take away.
const STEPS: [&str; 9] = [
    "presentation: sun shadows, 24 rect lights, sky, MSAA",
    "+ ambient occlusion (SSAO, MSAA off)",
    "+ temporal anti-aliasing",
    "+ bloom (= Quality::Medium)",
    "+ contact shadows",
    "+ soft sun shadows, PCSS (= Quality::High)",
    "High without the 24 rect lights",
    "High without the atmosphere",
    "engineering drawing (unlit, edges)",
];
// ANCHOR_END: steps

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
        // As fast as the frames come: nothing waits for a display. The GPU
        // sets the pace, since the CPU can only queue so much work ahead.
        .add_plugins(ScheduleRunnerPlugin::run_loop(Duration::ZERO))
        .insert_resource(GlobalAmbientLight::NONE)
        .add_plugins((HallPlugin, SkyPlugin))
        .insert_resource(Bench {
            step: 0,
            frame: 0,
            started: None,
            results: Vec::new(),
        })
        .add_systems(Startup, spawn_cameras)
        .add_systems(Last, bench)
        .run();
}

#[derive(Resource)]
struct Bench {
    step: usize,
    frame: u32,
    started: Option<Instant>,
    results: Vec<f64>,
}

#[derive(Component)]
struct View;

/// The image both cameras render into.
#[derive(Resource)]
struct Target(Handle<Image>);

fn eye() -> Transform {
    Transform::from_xyz(-20.0, 4.0, -9.0).looking_at(Vec3::new(2.0, 1.0, 3.0), Vec3::Y)
}

/// The presentation camera starts without effects; the steps add them.
fn spawn_cameras(mut commands: Commands, mut images: ResMut<Assets<Image>>) {
    let target = images.add(Image::new_target_texture(
        SIZE.x,
        SIZE.y,
        TextureFormat::Rgba8UnormSrgb,
        None,
    ));
    commands.spawn((
        presentation_camera(Quality::Low),
        Msaa::Sample4,
        RenderTarget::Image(target.clone().into()),
        View,
        eye(),
    ));
    commands.insert_resource(Target(target));
}

// ANCHOR: apply_step
/// Changes the scene for a step: what the presentation camera adds, or
/// which camera draws.
fn apply_step(
    step: usize,
    commands: &mut Commands,
    view: Entity,
    target: &Handle<Image>,
    sun: &mut DirectionalLight,
    rect_lights: &mut Query<&mut Visibility, With<RectLight>>,
) {
    let mut camera = commands.entity(view);
    match step {
        1 => {
            camera.insert((Msaa::Off, ScreenSpaceAmbientOcclusion::default()));
        }
        2 => {
            camera.insert(TemporalAntiAliasing::default());
        }
        3 => {
            camera.insert(Bloom::NATURAL);
        }
        4 => {
            camera.insert(ContactShadows::default());
            sun.contact_shadows_enabled = true;
        }
        5 => {
            camera.insert(ShadowFilteringMethod::Temporal);
            sun.soft_shadow_size = Some(SUN_SOFTNESS);
        }
        6 => {
            for mut visibility in rect_lights.iter_mut() {
                *visibility = Visibility::Hidden;
            }
        }
        7 => {
            for mut visibility in rect_lights.iter_mut() {
                *visibility = Visibility::Inherited;
            }
            camera.remove::<(AtmosphereSettings, AtmosphereEnvironmentMapLight)>();
        }
        8 => {
            // The presentation camera goes, the drawing's camera comes. (An
            // inactive camera would be cheaper to keep, but in Bevy 0.20 an
            // inactive camera with the atmosphere's environment light makes
            // the renderer panic.)
            camera.despawn();
            commands.spawn((
                engineering_camera(),
                RenderTarget::Image(target.clone().into()),
                eye(),
            ));
        }
        _ => {}
    }
}
// ANCHOR_END: apply_step

/// What the steps change: the presentation camera, the sun, the rectangular
/// lights, and the image the cameras render into.
#[derive(SystemParam)]
struct StepScene<'w, 's> {
    view: Query<'w, 's, Entity, With<View>>,
    sun: Single<'w, 's, &'static mut DirectionalLight, With<Sun>>,
    rect_lights: Query<'w, 's, &'static mut Visibility, With<RectLight>>,
    target: Res<'w, Target>,
}

fn bench(
    mut commands: Commands,
    mut bench: ResMut<Bench>,
    scene: StepScene,
    adapter: Res<RenderAdapterInfo>,
    mut exit: MessageWriter<AppExit>,
) {
    let StepScene {
        view,
        mut sun,
        mut rect_lights,
        target,
    } = scene;
    if bench.frame == 0
        && let Some(view) = view.iter().next()
    {
        apply_step(
            bench.step,
            &mut commands,
            view,
            &target.0,
            &mut sun,
            &mut rect_lights,
        );
    }
    bench.frame += 1;
    if bench.frame == WARMUP {
        bench.started = Some(Instant::now());
    }
    if bench.frame < WARMUP + MEASURED {
        return;
    }
    let elapsed = bench.started.take().unwrap().elapsed().as_secs_f64();
    let millis = elapsed * 1000.0 / f64::from(MEASURED);
    bench.results.push(millis);
    bench.step += 1;
    bench.frame = 0;
    if bench.step < STEPS.len() {
        return;
    }

    println!(
        "Mean frame time of {MEASURED} frames at {}x{} on {}\n",
        SIZE.x, SIZE.y, adapter.name
    );
    println!("{:<54} {:>6} {:>6}", "View", "ms", "fps");
    for (name, ms) in STEPS.iter().zip(&bench.results) {
        println!("{name:<54} {ms:>6.2} {:>6.0}", 1000.0 / ms);
    }
    exit.write(AppExit::Success);
}
