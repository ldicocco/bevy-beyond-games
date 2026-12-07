// harness: headless timeout=240
//! What a frame costs with many symbols and labels, drawn as meshes and by
//! Vello: 100, 1,000 and 5,000 symbols, 100 and 1,000 labels, in a grid
//! that fills the view. Renders offscreen at 1280 x 720 with 4x
//! multisampling, without a window, and waits for the GPU at the end of
//! every frame, so that a frame's time includes the GPU's work (Chapter 12's
//! particle budget measures the same way). 120 measured frames per level.
//!
//! Run with: `cargo run -p ch09-symbols --example ch09_vello_costs`

use std::time::{Duration, Instant};

use bevy::app::ScheduleRunnerPlugin;
use bevy::asset::{RenderAssetUsages, UntypedAssetId};
use bevy::camera::RenderTarget;
use bevy::log::{Level, LogPlugin};
use bevy::prelude::*;
use bevy::render::render_resource::{PollType, TextureFormat};
use bevy::render::renderer::RenderDevice;
use bevy::render::{Render, RenderApp, RenderSystems};
use bevy::window::ExitCondition;
use bevy::winit::WinitPlugin;
use bevy_vello::VelloPlugin;
use bevy_vello::prelude::*;
use ch09_symbols::{
    DrawingPlugins, OutlineText, Symbol, VectorSymbol, VelloLabelFont, VelloSymbol,
    VelloSymbol2d, VelloSymbolPlugin, vello_label,
};

/// What each level draws, and how many.
#[derive(Clone, Copy, Debug)]
enum Drawn {
    Nothing,
    MeshSymbols,
    VelloSymbols,
    OutlineLabels,
    VelloLabels,
}

const LEVELS: [(Drawn, usize); 11] = [
    (Drawn::Nothing, 0),
    (Drawn::MeshSymbols, 100),
    (Drawn::VelloSymbols, 100),
    (Drawn::MeshSymbols, 1_000),
    (Drawn::VelloSymbols, 1_000),
    (Drawn::MeshSymbols, 5_000),
    (Drawn::VelloSymbols, 5_000),
    (Drawn::OutlineLabels, 100),
    (Drawn::VelloLabels, 100),
    (Drawn::OutlineLabels, 1_000),
    (Drawn::VelloLabels, 1_000),
];
const SYMBOLS: [&str; 5] = ["saw", "mill", "drill", "wash", "inspect"];
const INK: Color = Color::srgb(0.12, 0.14, 0.16);
/// Frames after a level's entities are spawned and before measuring:
/// outline labels are built and Vello's scenes encoded in the first ones.
const WARM_UP: u32 = 60;
/// Frames measured per level.
const MEASURE: u32 = 120;
/// The whole run stops after this much wall-clock time.
const WALL_CLOCK_LIMIT: Duration = Duration::from_secs(120);

#[derive(Resource)]
struct Bench {
    meshes: Vec<Handle<VectorSymbol>>,
    vello: Vec<Handle<VelloSymbol>>,
    /// The level being measured, once every symbol is loaded.
    level: Option<usize>,
    frame: u32,
    started: Instant,
    last_frame: Instant,
    total: Duration,
    worst: Duration,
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
                level: Level::ERROR,
                ..default()
            })
            .disable::<WinitPlugin>(),
    )
    .add_plugins((
        ScheduleRunnerPlugin::run_loop(Duration::ZERO),
        DrawingPlugins,
        VelloPlugin::default(),
        VelloSymbolPlugin,
    ))
    .add_systems(Startup, setup)
    .add_systems(Update, step);
    // Without a window nothing paces the frames: wait for the GPU at the end
    // of every frame, so that the frame time includes its work.
    app.sub_app_mut(RenderApp).add_systems(
        Render,
        (|device: Res<RenderDevice>| {
            let _ = device.poll(PollType::wait_indefinitely());
        })
        .in_set(RenderSystems::Cleanup),
    );
    app.run();
}

fn setup(
    asset_server: Res<AssetServer>,
    mut images: ResMut<Assets<Image>>,
    mut commands: Commands,
) {
    let mut target =
        Image::new_target_texture(1280, 720, TextureFormat::Rgba8UnormSrgb, None);
    target.asset_usage = RenderAssetUsages::RENDER_WORLD;
    commands.spawn((
        Camera2d,
        VelloView,
        Msaa::Sample4,
        RenderTarget::Image(images.add(target).into()),
    ));
    let path = |name: &str| format!("symbols/{name}.svg");
    let now = Instant::now();
    commands.insert_resource(Bench {
        meshes: SYMBOLS.iter().map(|n| asset_server.load(path(n))).collect(),
        vello: SYMBOLS.iter().map(|n| asset_server.load(path(n))).collect(),
        level: None,
        frame: 0,
        started: now,
        last_frame: now,
        total: Duration::ZERO,
        worst: Duration::ZERO,
    });
    println!("drawn              count   frame time: mean    worst");
}

/// `count` entities in a grid of 70-unit cells, the camera zoomed out to
/// show all of them.
fn spawn_level(
    drawn: Drawn,
    count: usize,
    bench: &Bench,
    font: &VelloLabelFont,
    projection: &mut Projection,
    commands: &mut Commands,
) {
    let columns = ((count as f32 * 16.0 / 9.0).sqrt().ceil() as usize).max(1);
    let rows = count.div_ceil(columns).max(1);
    let cell = 70.0;
    let size = Vec2::new(columns as f32, rows as f32) * cell;
    if let Projection::Orthographic(ortho) = projection {
        ortho.scale = (size.x / 1280.0).max(size.y / 720.0).max(1.0);
    }
    for i in 0..count {
        let (column, row) = (i % columns, i / columns);
        let at = Vec2::new(column as f32 + 0.5, -(row as f32 + 0.5)) * cell
            + Vec2::new(-size.x, size.y) / 2.0;
        let transform = Transform::from_translation(at.extend(0.0));
        let kind = i % SYMBOLS.len();
        let label = || format!("{} 87.5 %", SYMBOLS[kind]);
        let mut entity = commands.spawn((Measured, transform));
        match drawn {
            Drawn::Nothing => {}
            Drawn::MeshSymbols => {
                entity.insert(Symbol(bench.meshes[kind].clone()));
            }
            Drawn::VelloSymbols => {
                entity.insert(VelloSymbol2d {
                    symbol: bench.vello[kind].clone(),
                    ink: None,
                });
            }
            Drawn::OutlineLabels => {
                entity.insert(OutlineText::new(label(), 10.0));
            }
            Drawn::VelloLabels => {
                entity.insert(vello_label(label(), 10.0, INK, font));
            }
        }
    }
}

fn step(
    mut commands: Commands,
    mut bench: ResMut<Bench>,
    font: Res<VelloLabelFont>,
    asset_server: Res<AssetServer>,
    mut projection: Single<&mut Projection, With<Camera2d>>,
    measured: Query<Entity, With<Measured>>,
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
    let Some(level) = bench.level else {
        let loaded = |id: UntypedAssetId| asset_server.is_loaded_with_dependencies(id);
        let meshes = bench.meshes.iter().all(|h| loaded(h.into()));
        let vello = bench.vello.iter().all(|h| loaded(h.into()));
        if meshes && vello && loaded((&font.0).into()) {
            bench.level = Some(0);
        }
        return;
    };
    let (drawn, count) = LEVELS[level];
    if bench.frame == 0 {
        for entity in &measured {
            commands.entity(entity).despawn();
        }
        spawn_level(drawn, count, &bench, &font, &mut projection, &mut commands);
    }
    bench.frame += 1;
    if bench.frame > WARM_UP {
        bench.total += dt;
        bench.worst = bench.worst.max(dt);
    }
    if bench.frame == WARM_UP + MEASURE {
        let name = match drawn {
            Drawn::Nothing => "nothing",
            Drawn::MeshSymbols => "symbols, meshes",
            Drawn::VelloSymbols => "symbols, Vello",
            Drawn::OutlineLabels => "labels, outlines",
            Drawn::VelloLabels => "labels, Vello",
        };
        println!(
            "{name:<17} {count:>6}   {:9.2} ms {:8.2} ms",
            bench.total.as_secs_f64() * 1000.0 / f64::from(MEASURE),
            bench.worst.as_secs_f64() * 1000.0,
        );
        bench.level = Some(level + 1);
        bench.frame = 0;
        bench.total = Duration::ZERO;
        bench.worst = Duration::ZERO;
        if level + 1 == LEVELS.len() {
            exit.write(AppExit::Success);
        }
    }
}
