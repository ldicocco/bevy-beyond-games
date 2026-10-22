// harness: headless timeout=240
//! What a grid costs per frame as tile entities and as a texture. For square
//! grids of 100 to 1000 cells a side: the frame that spawns the tilemap, and
//! the frame time when no tile changes, when every tile changes color each
//! frame, when 1 % of them do, spread over the map (one tile in a hundred) or
//! together (a band of rows), and when the same grid is a texture whose every
//! pixel changes each frame. Renders offscreen at 1280 x 720, without a
//! window, and waits for the GPU at the end of every frame, so that a frame's
//! time includes the GPU's work (as Chapter 12's `ch12_particle_budget` does).
//! Prints the median of 60 frames per case, which other programs on the
//! machine disturb less than the mean, and stops after 150 s of wall-clock
//! time whatever happens.
//!
//! Run with: `cargo run -p ch11-maps-and-grids --example ch11_tile_budget`

use std::time::{Duration, Instant};

use bevy::app::ScheduleRunnerPlugin;
use bevy::asset::RenderAssetUsages;
use bevy::camera::{RenderTarget, ScalingMode};
use bevy::log::{Level, LogPlugin};
use bevy::prelude::*;
use bevy::render::render_resource::{
    Extent3d, PollType, TextureDimension, TextureFormat,
};
use bevy::render::renderer::RenderDevice;
use bevy::render::{Render, RenderApp, RenderSystems};
use bevy::window::ExitCondition;
use bevy::winit::WinitPlugin;
use bevy_ecs_tilemap::prelude::*;
use ch11_maps_and_grids::tiles::tile_image;

/// Cells per side of each grid.
const SIDES: [u32; 4] = [100, 250, 500, 1000];
/// Frames after a case starts and before measuring.
const WARM_UP: u32 = 10;
/// Frames measured per case.
const MEASURE: u32 = 60;
/// The whole run stops after this much wall-clock time.
const WALL_CLOCK_LIMIT: Duration = Duration::from_secs(150);

/// The cases of each grid, in order.
#[derive(Clone, Copy, PartialEq)]
enum Case {
    Static,
    AllTiles,
    OnePercent,
    OneBand,
    Texture,
}

#[derive(Resource)]
struct Bench {
    level: usize,
    case: Case,
    frame: u32,
    started: Instant,
    last_frame: Instant,
    frames: Vec<Duration>,
    /// The frame that spawned the tilemap, and the median frame times of the
    /// cases, for the current grid.
    spawn: Duration,
    medians: Vec<Duration>,
    tile: Handle<Image>,
    texture: Option<Handle<Image>>,
}

/// The tilemap or the sprite being measured.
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
    .add_plugins((
        ScheduleRunnerPlugin::run_loop(Duration::ZERO),
        TilemapPlugin,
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

fn setup(mut commands: Commands, mut images: ResMut<Assets<Image>>) {
    let mut target =
        Image::new_target_texture(1280, 720, TextureFormat::Rgba8UnormSrgb, None);
    target.asset_usage = RenderAssetUsages::RENDER_WORLD;
    // Every grid is scaled to one world unit, the height of the view.
    commands.spawn((
        Camera2d,
        RenderTarget::Image(images.add(target).into()),
        Projection::Orthographic(OrthographicProjection {
            scaling_mode: ScalingMode::FixedVertical {
                viewport_height: 1.05,
            },
            ..OrthographicProjection::default_2d()
        }),
    ));
    let now = Instant::now();
    commands.insert_resource(Bench {
        level: 0,
        case: Case::Static,
        frame: 0,
        started: now,
        last_frame: now,
        frames: Vec::new(),
        spawn: Duration::ZERO,
        medians: Vec::new(),
        tile: images.add(tile_image(4, 0)),
        texture: None,
    });
    println!(
        "cells         spawn    no change  every tile  1 %, spread  1 %, a band  texture"
    );
}

/// A color that moves across the grid from frame to frame.
fn wave(x: u32, y: u32, frame: u32) -> [f32; 3] {
    let v = 0.5 + 0.5 * ((x + y) as f32 * 0.07 + frame as f32 * 0.3).sin();
    [v, 0.3 + 0.4 * v, 1.0 - v]
}

fn spawn_tilemap(commands: &mut Commands, side: u32, tile: Handle<Image>) {
    let size = TilemapSize::new(side, side);
    let map = commands.spawn(Measured).id();
    let mut storage = TileStorage::empty(size);
    for y in 0..side {
        for x in 0..side {
            let position = TilePos::new(x, y);
            let entity = commands
                .spawn((
                    TileBundle {
                        position,
                        tilemap_id: TilemapId(map),
                        ..default()
                    },
                    ChildOf(map),
                ))
                .id();
            storage.set(&position, entity);
        }
    }
    let tile_size = TilemapTileSize::new(4.0, 4.0);
    commands.entity(map).insert(TilemapBundle {
        size,
        storage,
        tile_size,
        grid_size: tile_size.into(),
        texture: TilemapTexture::Single(tile),
        anchor: TilemapAnchor::Center,
        transform: Transform::from_scale(Vec3::splat(1.0 / (4.0 * side as f32))),
        ..default()
    });
}

fn grid_image(side: u32) -> Image {
    Image::new_fill(
        Extent3d {
            width: side,
            height: side,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        &[0, 0, 0, 255],
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::default(),
    )
}

#[allow(clippy::too_many_arguments)]
fn step(
    mut commands: Commands,
    mut bench: ResMut<Bench>,
    mut images: ResMut<Assets<Image>>,
    measured: Query<Entity, With<Measured>>,
    mut tiles: Query<(&TilePos, &mut TileColor)>,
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
    let side = SIDES[bench.level];
    let frame = bench.frame;
    if frame == 0 {
        match bench.case {
            Case::Static => spawn_tilemap(&mut commands, side, bench.tile.clone()),
            Case::AllTiles | Case::OnePercent | Case::OneBand => {}
            Case::Texture => {
                for entity in &measured {
                    commands.entity(entity).despawn();
                }
                let image = images.add(grid_image(side));
                commands.spawn((
                    Measured,
                    Sprite {
                        image: image.clone(),
                        custom_size: Some(Vec2::ONE),
                        ..default()
                    },
                ));
                bench.texture = Some(image);
            }
        }
    }
    // The frame after the spawn: what spawning the tilemap cost.
    if frame == 1 && bench.case == Case::Static {
        bench.spawn = dt;
    }
    // ANCHOR: change
    match bench.case {
        Case::Static => {}
        Case::AllTiles => {
            for (position, mut color) in &mut tiles {
                let [r, g, b] = wave(position.x, position.y, frame);
                color.0 = Color::srgb(r, g, b);
            }
        }
        Case::OnePercent => {
            // One tile in a hundred, a different one each frame: every chunk
            // has some.
            for (position, mut color) in &mut tiles {
                if (position.x + position.y * side) % 100 == frame % 100 {
                    let [r, g, b] = wave(position.x, position.y, frame);
                    color.0 = Color::srgb(r, g, b);
                }
            }
        }
        Case::OneBand => {
            // The same number of tiles as a band of rows, which moves each
            // frame: one or two rows of chunks.
            let rows = side / 100;
            let first = (frame * rows) % side;
            for (position, mut color) in &mut tiles {
                if (first..first + rows).contains(&position.y) {
                    let [r, g, b] = wave(position.x, position.y, frame);
                    color.0 = Color::srgb(r, g, b);
                }
            }
        }
        Case::Texture => {
            // `get_mut` marks the image as modified: the whole texture is
            // uploaded again.
            let handle = bench.texture.clone().unwrap();
            if let Some(mut image) = images.get_mut(&handle)
                && let Some(data) = image.data.as_mut()
            {
                for (i, pixel) in data.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                    let (x, y) = (i as u32 % side, i as u32 / side);
                    let [r, g, b] = wave(x, y, frame);
                    pixel[..3].copy_from_slice(&[
                        (r * 255.0) as u8,
                        (g * 255.0) as u8,
                        (b * 255.0) as u8,
                    ]);
                }
            }
        }
    }
    // ANCHOR_END: change
    bench.frame += 1;
    if bench.frame > WARM_UP {
        bench.frames.push(dt);
    }
    if bench.frame < WARM_UP + MEASURE {
        return;
    }
    bench.frames.sort();
    let median = bench.frames[bench.frames.len() / 2];
    bench.medians.push(median);
    bench.frames.clear();
    bench.frame = 0;
    bench.case = match bench.case {
        Case::Static => Case::AllTiles,
        Case::AllTiles => Case::OnePercent,
        Case::OnePercent => Case::OneBand,
        Case::OneBand => Case::Texture,
        Case::Texture => {
            let ms = |d: &Duration| d.as_secs_f64() * 1000.0;
            println!(
                "{side:>4} x {side:<4} {:>6.0} ms {:>8.2} ms {:>8.2} ms {:>9.2} ms {:>9.2} ms {:>5.2} ms",
                ms(&bench.spawn),
                ms(&bench.medians[0]),
                ms(&bench.medians[1]),
                ms(&bench.medians[2]),
                ms(&bench.medians[3]),
                ms(&bench.medians[4]),
            );
            bench.medians.clear();
            for entity in &measured {
                commands.entity(entity).despawn();
            }
            bench.level += 1;
            if bench.level == SIDES.len() {
                println!(
                    "{} frames in {:.1} s",
                    SIDES.len() as u32 * 5 * (WARM_UP + MEASURE),
                    (now - bench.started).as_secs_f64()
                );
                exit.write(AppExit::Success);
            }
            Case::Static
        }
    };
}
