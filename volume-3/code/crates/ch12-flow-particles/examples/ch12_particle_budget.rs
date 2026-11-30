// harness: headless timeout=150
//! How frame time grows with the number of particles: the cylinder flow's
//! update (midpoint steps and the color lookup) and its round dots, for up to
//! 4 million particles that never die. Renders offscreen at 1280 x 720,
//! without a window, and waits for the GPU at the end of every frame, so that
//! a frame's time includes the GPU's work. 120 measured frames per level,
//! and a stop after 60 s of wall-clock time whatever happens.
//!
//! Run with: `cargo run -p ch12-flow-particles --example ch12_particle_budget`

use std::time::{Duration, Instant};

use bevy::app::ScheduleRunnerPlugin;
use bevy::asset::RenderAssetUsages;
use bevy::camera::{RenderTarget, ScalingMode};
use bevy::log::{Level, LogPlugin};
use bevy::prelude::*;
use bevy::render::render_resource::{PollType, TextureFormat};
use bevy::render::renderer::RenderDevice;
use bevy::render::{Render, RenderApp, RenderSystems};
use bevy::time::TimeUpdateStrategy;
use bevy::window::ExitCondition;
use bevy::winit::WinitPlugin;
use bevy_hanabi::{
    Attribute, CompiledParticleEffect, CpuValue, EffectAsset, EffectMaterial,
    ExprWriter, HanabiPlugin, KillSphereModifier, ParticleEffect, RoundModifier,
    SetAttributeModifier, SetPositionBoxModifier, SetSizeModifier, ShapeDimension,
    SimulationSpace, SlotDimension, SpawnerSettings,
};
use ch12_flow_particles::colormap::lut_image;
use ch12_flow_particles::cylinder::CylinderFlow;
use ch12_flow_particles::effects::color_from_speed;
use ch12_flow_particles::field::{cylinder_velocity, midpoint_velocity};

/// Particles per level. Spawning takes one second (60 frames).
const LEVELS: [u32; 6] = [0, 10_000, 100_000, 1_000_000, 2_000_000, 4_000_000];
/// Frames after spawning starts and before measuring: spawning, pipelines.
const WARM_UP: u32 = 90;
/// Frames measured per level.
const MEASURE: u32 = 120;
/// The whole run stops after this much wall-clock time.
const WALL_CLOCK_LIMIT: Duration = Duration::from_secs(60);

#[derive(Resource)]
struct Bench {
    level: usize,
    frame: u32,
    started: Instant,
    last_frame: Instant,
    total: Duration,
    worst: Duration,
    lut: Handle<Image>,
}

#[derive(Component)]
struct Measured;

fn main() {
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
            .disable::<WinitPlugin>(),
    )
    .add_plugins((ScheduleRunnerPlugin::run_loop(Duration::ZERO), HanabiPlugin))
    // Every frame advances the simulation by 1/60 s, however long it takes.
    .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f64(
        1.0 / 60.0,
    )))
    .add_systems(Startup, setup)
    .add_systems(Update, step);
    // ANCHOR: wait_for_gpu
    // Without a window nothing paces the frames: wait for the GPU at the end
    // of every frame, so that the frame time includes its work.
    app.sub_app_mut(RenderApp).add_systems(
        Render,
        (|device: Res<RenderDevice>| {
            let _ = device.poll(PollType::wait_indefinitely());
        })
        .in_set(RenderSystems::Cleanup),
    );
    // ANCHOR_END: wait_for_gpu
    app.run();
}

fn setup(mut commands: Commands, mut images: ResMut<Assets<Image>>) {
    let mut target =
        Image::new_target_texture(1280, 720, TextureFormat::Rgba8UnormSrgb, None);
    target.asset_usage = RenderAssetUsages::RENDER_WORLD;
    commands.spawn((
        Camera2d,
        RenderTarget::Image(images.add(target).into()),
        Projection::Orthographic(OrthographicProjection {
            scaling_mode: ScalingMode::FixedVertical {
                viewport_height: 2.6,
            },
            ..OrthographicProjection::default_2d()
        }),
    ));
    let now = Instant::now();
    commands.insert_resource(Bench {
        level: 0,
        frame: 0,
        started: now,
        last_frame: now,
        total: Duration::ZERO,
        worst: Duration::ZERO,
        lut: images.add(lut_image()),
    });
    println!("particles   frame time: mean    worst    GPU memory");
}

// ANCHOR: budget_effect
/// `count` particles filling the panel over one second, carried by the
/// cylinder flow and wrapped from the outlet back to the inlet, so that none
/// dies; drawn as the cylinder program draws them.
fn budget_effect(flow: &CylinderFlow, count: u32) -> EffectAsset {
    let w = ExprWriter::new();
    let h = flow.half_width;
    let fill = SetPositionBoxModifier {
        center: w.lit(Vec3::ZERO).expr(),
        extent: w.lit(Vec3::new(2.0 * h, 2.0 * h, 0.0)).expr(),
        dimension: ShapeDimension::Volume,
    };
    let field =
        |x, y| cylinder_velocity(&w, x, y, w.lit(flow.free_stream), flow.radius);
    let p = w.attr(Attribute::POSITION);
    let (u, v) = field(p.clone().x(), p.clone().y());
    let (um, vm) =
        midpoint_velocity(&w, p.clone().x(), p.clone().y(), w.delta_time(), field);
    let velocity = um.vec3(vm, w.lit(0.0)).expr();
    let speed = (u.clone() * u + v.clone() * v).sqrt();
    let color = color_from_speed(&w, speed, w.lit(flow.max_speed()));
    // x in [-h, h): past the outlet, back to the inlet.
    let x = (p.clone().x() + w.lit(h)).rem(w.lit(2.0 * h)) - w.lit(h);
    let wrapped = x.vec3(p.y(), w.lit(0.0)).expr();
    let pipe = KillSphereModifier::new(
        w.lit(Vec3::ZERO).expr(),
        w.lit(flow.radius * flow.radius).expr(),
    )
    .with_kill_inside(true);
    // Without a size, a particle is a quad of one unit: here, a square meter.
    let size = SetSizeModifier {
        size: CpuValue::Single(Vec3::splat(0.008)),
    };
    let round = RoundModifier {
        roundness: w.lit(1.0).expr(),
    };
    let mut module = w.finish();
    module.add_texture_slot("color_map", SlotDimension::D2);
    // Spawn over one second: an init pass of more than 65,535 workgroups of
    // 64 particles is a validation error, and Bevy quits.
    let spawner =
        SpawnerSettings::new((count as f32).into(), 1.0.into(), 1.0.into(), 1);
    EffectAsset::new(count, spawner, module)
        .with_simulation_space(SimulationSpace::Local)
        .init(fill)
        .update(SetAttributeModifier::new(Attribute::VELOCITY, velocity))
        .update(SetAttributeModifier::new(Attribute::COLOR, color))
        .update(SetAttributeModifier::new(Attribute::POSITION, wrapped))
        .update(pipe)
        .render(size)
        .render(round)
}
// ANCHOR_END: budget_effect

fn step(
    mut commands: Commands,
    mut bench: ResMut<Bench>,
    mut effects: ResMut<Assets<EffectAsset>>,
    measured: Query<(Entity, &CompiledParticleEffect), With<Measured>>,
    mut exit: MessageWriter<AppExit>,
) {
    let now = Instant::now();
    let dt = now - bench.last_frame;
    bench.last_frame = now;
    if now - bench.started > WALL_CLOCK_LIMIT {
        println!(
            "stopped: {} s of wall-clock time",
            WALL_CLOCK_LIMIT.as_secs()
        );
        exit.write(AppExit::Success);
        return;
    }
    let count = LEVELS[bench.level];
    if bench.frame == 0 {
        for (entity, _) in &measured {
            commands.entity(entity).despawn();
        }
        if count > 0 {
            let effect = effects.add(budget_effect(&CylinderFlow::default(), count));
            commands.spawn((
                Measured,
                ParticleEffect::new(effect),
                EffectMaterial {
                    images: vec![bench.lut.clone()],
                },
            ));
        }
    }
    bench.frame += 1;
    if bench.frame > WARM_UP {
        bench.total += dt;
        bench.worst = bench.worst.max(dt);
    }
    if bench.frame == WARM_UP + MEASURE {
        let ready = count == 0 || measured.iter().all(|(_, c)| c.is_ready());
        // 48 bytes per particle (see tests/shaders.rs).
        let megabytes = count as f32 * 48.0 / 1.0e6;
        println!(
            "{count:>9}   {:9.2} ms {:8.2} ms   {megabytes:6.0} MB{}",
            bench.total.as_secs_f64() * 1000.0 / f64::from(MEASURE),
            bench.worst.as_secs_f64() * 1000.0,
            if ready { "" } else { "   (effect not ready)" }
        );
        bench.level += 1;
        bench.frame = 0;
        bench.total = Duration::ZERO;
        bench.worst = Duration::ZERO;
        if bench.level == LEVELS.len() {
            println!(
                "{} frames in {:.1} s",
                LEVELS.len() as u32 * (WARM_UP + MEASURE),
                (now - bench.started).as_secs_f64()
            );
            exit.write(AppExit::Success);
        }
    }
}
