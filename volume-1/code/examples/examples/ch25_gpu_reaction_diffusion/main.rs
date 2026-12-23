// harness: window frame=240
//! Gray-Scott reaction-diffusion computed entirely on the GPU.
//!
//! Two `rgba32float` storage textures hold the concentrations of two chemicals.
//! A compute shader advances the simulation many steps per frame, reading one
//! texture and writing the other ("ping-pong"). A third pass maps the result
//! through a colormap into a display texture that a `Sprite` shows. Every half
//! second the state is copied back to the CPU with `Readback` for statistics.
//!
//! Demonstrates: render-world systems in the `RenderStartup`, `Render` and
//! `RenderGraph` schedules, `ExtractResource`, compute pipelines from a WESL
//! shader with a shader-def constant, bind group layouts and bind groups,
//! storage textures, workgroups, ping-pong, `ReadbackOnce`, sharing state
//! between the worlds with an atomic.
//!
//! Controls: `1`-`3` choose a preset, `R` reseed, `Space` pause, `M` colormap.
//! Optional argument: `-- --preset <1-3>`.
//!
//! The main-world side (textures, display, input, statistics) is in this file;
//! the render-world side (pipelines, bind groups, compute pass) is in
//! `compute.rs`.
//!
//! Run with: `cargo run --example ch25_gpu_reaction_diffusion`

mod compute;

use std::sync::{
    Arc,
    atomic::{AtomicU32, Ordering},
};

use bevy::{
    asset::RenderAssetUsages,
    prelude::*,
    render::{
        RenderApp,
        extract_resource::ExtractResource,
        gpu_readback::{ReadbackComplete, ReadbackOnce},
        render_resource::{ShaderType, TextureFormat, TextureUsages},
    },
};

use compute::GrayScottComputePlugin;

const SHADER_PATH: &str = "ch25/gray_scott.wesl";
/// Simulation grid size in cells.
const GRID: UVec2 = UVec2::new(384, 384);
/// Each workgroup processes an 8 x 8 tile of cells.
const WORKGROUP_SIZE: u32 = 8;
/// Must be even, so the newest state always ends up in texture A.
const STEPS_PER_FRAME: u32 = 16;
const _: () = assert!(STEPS_PER_FRAME.is_multiple_of(2));
const DISPLAY_SCALE: f32 = 1.75;
const COLORMAP_NAMES: [&str; 4] = ["viridis", "inferno", "RdBu", "gray"];

/// (name, feed rate F, kill rate k) for the Gray-Scott model.
const PRESETS: [(&str, f32, f32); 3] = [
    ("coral", 0.0545, 0.062),
    ("spots", 0.030, 0.062),
    ("maze", 0.029, 0.057),
];

fn main() {
    let preset = preset_from_args(std::env::args());

    App::new()
        .add_plugins((
            DefaultPlugins.set(WindowPlugin {
                primary_window: Some(Window {
                    title: "Gray-Scott reaction-diffusion on the GPU".into(),
                    resolution: (1280, 720).into(),
                    ..default()
                }),
                ..default()
            }),
            GrayScottComputePlugin,
        ))
        .insert_resource(ClearColor(Color::srgb(0.07, 0.07, 0.09)))
        .insert_resource(SimulationParams::from_preset(preset))
        .insert_resource(SimulationControl {
            steps_per_frame: STEPS_PER_FRAME,
            preset,
        })
        .init_resource::<Statistics>()
        .add_systems(Startup, setup)
        .add_systems(Update, (handle_keys, request_statistics, show_status))
        .run();
}

/// The index of the preset chosen with `--preset <1-3>`; the first by default.
fn preset_from_args(args: impl IntoIterator<Item = String>) -> usize {
    args.into_iter()
        .skip_while(|arg| arg != "--preset")
        .nth(1)
        .and_then(|n| n.parse::<usize>().ok())
        .map_or(0, |n| n.clamp(1, PRESETS.len()) - 1)
}

// ---------------------------------------------------------------------------
// Data shared with the render world
// ---------------------------------------------------------------------------

// ANCHOR: shared_resources
/// The three GPU textures. Extracted (cloned) into the render world, where the
/// handles are used to look up the actual `GpuImage`s.
#[derive(Resource, Clone, ExtractResource)]
#[extract_app(RenderApp)]
struct SimulationImages {
    state_a: Handle<Image>,
    state_b: Handle<Image>,
    display: Handle<Image>,
}

/// Model parameters, uploaded as a uniform buffer. Field order and types must
/// match `SimulationParams` in `gray_scott.wesl`.
#[derive(Resource, Clone, ExtractResource, ShaderType)]
#[extract_app(RenderApp)]
struct SimulationParams {
    feed: f32,
    kill: f32,
    diffusion_a: f32,
    diffusion_b: f32,
    dt: f32,
    seed: u32,
    colormap: u32,
}

/// Settings that only the CPU side of the render world needs.
#[derive(Resource, Clone, ExtractResource)]
#[extract_app(RenderApp)]
struct SimulationControl {
    steps_per_frame: u32,
    preset: usize,
}

/// Total simulation steps, counted by the render world and read by the main
/// world. For a single number, a shared atomic is the simplest channel.
#[derive(Resource, Clone, Default)]
struct StepCounter(Arc<AtomicU32>);
// ANCHOR_END: shared_resources

impl SimulationParams {
    fn from_preset(preset: usize) -> Self {
        let (_, feed, kill) = PRESETS[preset];
        Self {
            feed,
            kill,
            diffusion_a: 1.0,
            diffusion_b: 0.5,
            dt: 1.0,
            seed: 1,
            colormap: 1, // inferno
        }
    }
}

// ---------------------------------------------------------------------------
// Main world: textures, display, interaction, statistics
// ---------------------------------------------------------------------------

// ANCHOR: setup
fn setup(mut commands: Commands, mut images: ResMut<Assets<Image>>) {
    // Simulation state: R = chemical A, G = chemical B. GPU-only.
    let mut state =
        Image::new_target_texture(GRID.x, GRID.y, TextureFormat::Rgba32Float, None);
    state.asset_usage = RenderAssetUsages::RENDER_WORLD;
    // Used by the compute shader, copied back to the CPU, and filled with the
    // initial (zeroed) data.
    state.texture_descriptor.usage = TextureUsages::STORAGE_BINDING
        | TextureUsages::COPY_SRC
        | TextureUsages::COPY_DST;
    let state_a = images.add(state.clone());
    let state_b = images.add(state);

    // Display texture: written by the compute shader, sampled by the sprite.
    let mut display =
        Image::new_target_texture(GRID.x, GRID.y, TextureFormat::Rgba16Float, None);
    display.asset_usage = RenderAssetUsages::RENDER_WORLD;
    display.texture_descriptor.usage = TextureUsages::STORAGE_BINDING
        | TextureUsages::TEXTURE_BINDING
        | TextureUsages::COPY_DST;
    let display = images.add(display);

    commands.spawn(Camera2d);
    commands.spawn((
        Sprite {
            image: display.clone(),
            custom_size: Some(GRID.as_vec2() * DISPLAY_SCALE),
            ..default()
        },
        Transform::from_xyz(-280.0, 0.0, 0.0),
    ));
    commands.insert_resource(SimulationImages {
        state_a,
        state_b,
        display,
    });
    // ANCHOR_END: setup

    commands.spawn((
        StatusText,
        Text::new(""),
        TextFont::from_font_size(FontSize::Px(18.0)),
        Node {
            position_type: PositionType::Absolute,
            left: px(730),
            top: px(40),
            ..default()
        },
    ));
}

fn handle_keys(
    keys: Res<ButtonInput<KeyCode>>,
    mut params: ResMut<SimulationParams>,
    mut control: ResMut<SimulationControl>,
) {
    let digits = [KeyCode::Digit1, KeyCode::Digit2, KeyCode::Digit3];
    for (preset, key) in digits.into_iter().enumerate() {
        if keys.just_pressed(key) {
            let (_, feed, kill) = PRESETS[preset];
            params.feed = feed;
            params.kill = kill;
            control.preset = preset;
        }
    }
    if keys.just_pressed(KeyCode::KeyR) {
        params.seed += 1; // the render world re-initializes when the seed changes
    }
    if keys.just_pressed(KeyCode::KeyM) {
        params.colormap = (params.colormap + 1) % COLORMAP_NAMES.len() as u32;
    }
    if keys.just_pressed(KeyCode::Space) {
        control.steps_per_frame = if control.steps_per_frame == 0 {
            STEPS_PER_FRAME
        } else {
            0
        };
    }
}

/// Results of the last GPU readback.
#[derive(Resource, Default)]
struct Statistics {
    mean_b: f32,
    covered: f32,
    readbacks: u32,
}

// ANCHOR: readback
/// Twice per second, ask for a copy of the current state texture.
fn request_statistics(
    mut commands: Commands,
    time: Res<Time>,
    mut timer: Local<Option<Timer>>,
    images: Res<SimulationImages>,
) {
    let timer =
        timer.get_or_insert_with(|| Timer::from_seconds(0.5, TimerMode::Repeating));
    if timer.tick(time.delta()).just_finished() {
        commands
            .spawn(ReadbackOnce::texture(images.state_a.clone()))
            .observe(compute_statistics);
    }
}

/// Runs when the bytes arrive. Each texel is four little-endian f32s (RGBA);
/// rows of 384 * 16 bytes are already a multiple of 256, so there is no padding.
fn compute_statistics(readback: On<ReadbackComplete>, mut stats: ResMut<Statistics>) {
    let texel_bytes = 16;
    debug_assert_eq!(
        readback.data.len(),
        (GRID.x * GRID.y) as usize * texel_bytes
    );
    let concentrations_b = readback
        .data
        .chunks_exact(texel_bytes)
        .map(|texel| f32::from_le_bytes(texel[4..8].try_into().unwrap()));
    let (mut sum, mut covered, mut count) = (0.0, 0, 0);
    for b in concentrations_b {
        sum += b;
        covered += usize::from(b > 0.1);
        count += 1;
    }
    stats.mean_b = sum / count as f32;
    stats.covered = covered as f32 / count as f32;
    stats.readbacks += 1;
}
// ANCHOR_END: readback

#[derive(Component)]
struct StatusText;

fn show_status(
    params: Res<SimulationParams>,
    control: Res<SimulationControl>,
    stats: Res<Statistics>,
    steps: Res<StepCounter>,
    mut text: Single<&mut Text, With<StatusText>>,
) {
    let (name, feed, kill) = PRESETS[control.preset];
    let state = if control.steps_per_frame == 0 {
        "paused"
    } else {
        "running"
    };
    text.0 = format!(
        "Gray-Scott reaction-diffusion\n\
         {}x{} cells, {STEPS_PER_FRAME} steps per frame on the GPU\n\n\
         preset     {name} (F = {feed:.4}, k = {kill:.4})\n\
         colormap   {}\n\
         steps      {} ({state})\n\n\
         Read back from the GPU ({} copies so far):\n\
         mean B     {:.4}\n\
         B > 0.1    {:.1} % of the cells\n\n\
         1-3  preset    R  reseed\n\
         Space  pause   M  colormap",
        GRID.x,
        GRID.y,
        COLORMAP_NAMES[params.colormap as usize],
        steps.0.load(Ordering::Relaxed),
        stats.readbacks,
        stats.mean_b,
        100.0 * stats.covered,
    );
}

#[cfg(test)]
mod tests {
    use bevy::ecs::system::RunSystemOnce;

    use super::*;

    #[test]
    fn statistics_read_chemical_b_from_the_green_channel() {
        let cells = (GRID.x * GRID.y) as usize;
        // A quarter of the cells hold B = 0.5, the rest B = 0; A = 1 everywhere.
        let data: Vec<u8> = (0..cells)
            .flat_map(|cell| {
                let b = if cell < cells / 4 { 0.5f32 } else { 0.0 };
                [1.0f32, b, 0.0, 1.0].into_iter().flat_map(f32::to_le_bytes)
            })
            .collect();
        let mut world = World::new();
        world.init_resource::<Statistics>();
        let entity = world.spawn_empty().observe(compute_statistics).id();
        world.trigger(ReadbackComplete { entity, data });

        let stats = world.resource::<Statistics>();
        assert_eq!(stats.mean_b, 0.125);
        assert_eq!(stats.covered, 0.25);
        assert_eq!(stats.readbacks, 1);
    }

    #[test]
    fn the_compute_plugin_builds_without_a_renderer() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, GrayScottComputePlugin));
        app.update();
        assert!(app.world().contains_resource::<StepCounter>());
    }

    #[test]
    fn the_preset_option_is_clamped_to_the_presets() {
        let preset =
            |line: &str| preset_from_args(line.split_whitespace().map(String::from));
        assert_eq!(preset("rd"), 0);
        assert_eq!(preset("rd --preset 2"), 1);
        assert_eq!(preset("rd --preset 9"), 2);
        assert_eq!(preset("rd --preset 0"), 0);
        assert_eq!(preset("rd --preset maze"), 0);
        assert_eq!(preset("rd --preset"), 0);
    }

    /// One frame in which only `key` was just pressed.
    fn press(world: &mut World, key: KeyCode) {
        let mut keys = world.resource_mut::<ButtonInput<KeyCode>>();
        keys.reset_all();
        keys.press(key);
        world.run_system_once(handle_keys).unwrap();
    }

    #[test]
    fn keys_choose_presets_reseed_recolor_and_pause() {
        let mut world = World::new();
        world.init_resource::<ButtonInput<KeyCode>>();
        world.insert_resource(SimulationParams::from_preset(0));
        world.insert_resource(SimulationControl {
            steps_per_frame: STEPS_PER_FRAME,
            preset: 0,
        });

        press(&mut world, KeyCode::Digit3);
        let params = world.resource::<SimulationParams>();
        assert_eq!((params.feed, params.kill), (0.029, 0.057));
        assert_eq!(world.resource::<SimulationControl>().preset, 2);

        press(&mut world, KeyCode::KeyR);
        assert_eq!(world.resource::<SimulationParams>().seed, 2);

        let colormaps: Vec<u32> = (0..4)
            .map(|_| {
                press(&mut world, KeyCode::KeyM);
                world.resource::<SimulationParams>().colormap
            })
            .collect();
        assert_eq!(colormaps, [2, 3, 0, 1]);

        press(&mut world, KeyCode::Space);
        assert_eq!(world.resource::<SimulationControl>().steps_per_frame, 0);
        press(&mut world, KeyCode::Space);
        let control = world.resource::<SimulationControl>();
        assert_eq!(control.steps_per_frame, STEPS_PER_FRAME);
    }
}
