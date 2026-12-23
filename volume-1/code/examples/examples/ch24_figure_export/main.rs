// harness: headless timeout=120
//! Batch-render a series of scientific figures to PNG files, without a window.
//!
//! The vibration modes of a square membrane are drawn as lit 3D surfaces with a
//! diverging colormap, a title and a colorbar. Each figure is rendered into an
//! offscreen `Image`, copied back to the CPU with the `Readback` component, and
//! written to disk as a PNG. When the last file is saved, the app exits.
//!
//! Demonstrates: a window-less rendering `App` (no winit, `ScheduleRunnerPlugin`),
//! `RenderTarget::Image`, `IsDefaultUiCamera`, `ReadbackOnce::texture` and the
//! `ReadbackComplete` event, removing GPU row padding, saving PNGs.
//!
//! The figure content (mesh, colormap, labels) is in `scene.rs`; this file holds
//! the headless app and the export machinery.
//!
//! Run with: `cargo run --example ch24_figure_export`
//! Options:  `-- --out <DIR>` (default: a folder in the system temp directory)
//!           `-- --frames <N>` (render an N-frame animation instead of the modes)

mod scene;

use std::path::PathBuf;
use std::time::Duration;

use bevy::{
    app::ScheduleRunnerPlugin,
    asset::RenderAssetUsages,
    camera::RenderTarget,
    log::{Level, LogPlugin},
    prelude::*,
    render::{
        RenderPlugin,
        gpu_readback::{ReadbackComplete, ReadbackOnce},
        render_resource::{Extent3d, TextureDimension, TextureFormat, TextureUsages},
        renderer::RenderDevice,
        view::Tonemapping,
    },
    window::ExitCondition,
    winit::WinitPlugin,
};

use scene::{
    FigureSpec, MembraneSurface, SubtitleText, TitleText, animation_frames,
    draw_frame_gizmos, membrane_mesh, mode_figures, spawn_labels,
};

/// Size of every exported figure in pixels.
const WIDTH: u32 = 1200;
const HEIGHT: u32 = 800;
/// Frames rendered before the first capture, so shaders and pipelines are ready.
const WARMUP_FRAMES: u32 = 10;
/// Frames between changing the scene and capturing it.
const SETTLE_FRAMES: u32 = 2;

fn main() {
    let job = ExportJob::from_args();
    println!(
        "Rendering {} figures at {WIDTH}x{HEIGHT} into {}",
        job.figures.len(),
        job.out_dir.display()
    );
    std::fs::create_dir_all(&job.out_dir).expect("cannot create the output directory");

    // ANCHOR: headless_app
    App::new()
        .add_plugins(
            DefaultPlugins
                // No primary window, and do not quit just because no window is open.
                .set(WindowPlugin {
                    primary_window: None,
                    exit_condition: ExitCondition::DontExit,
                    ..default()
                })
                // Compile pipelines before the frame that needs them (no pop-in).
                .set(RenderPlugin {
                    synchronous_pipeline_compilation: true,
                    ..default()
                })
                // Keep the console quiet: only our own println! output.
                .set(LogPlugin {
                    level: Level::WARN,
                    ..default()
                })
                // No winit: no event loop, no display server needed.
                .disable::<WinitPlugin>(),
        )
        // Without winit, something else must drive the main loop.
        .add_plugins(ScheduleRunnerPlugin::run_loop(Duration::ZERO))
        // ANCHOR_END: headless_app
        .insert_resource(ClearColor(Color::srgb(0.965, 0.968, 0.976)))
        .insert_resource(job)
        .add_systems(Startup, setup_scene)
        .add_systems(Update, (drive_export, draw_frame_gizmos))
        .run();
}

// ---------------------------------------------------------------------------
// What to export
// ---------------------------------------------------------------------------

/// Where the export currently is. Driven by `drive_export`, advanced by observers.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Phase {
    WarmingUp(u32),
    Settling { figure: usize, frames_left: u32 },
    WaitingForReadback { figure: usize },
    Saved { figure: usize },
}

// ANCHOR: export_job
#[derive(Resource)]
struct ExportJob {
    figures: Vec<FigureSpec>,
    out_dir: PathBuf,
    phase: Phase,
    /// The offscreen texture the camera renders into.
    target: Handle<Image>,
    frames: u32,
}
// ANCHOR_END: export_job

impl ExportJob {
    fn from_args() -> Self {
        let args: Vec<String> = std::env::args().collect();
        let value_of = |flag: &str| {
            args.iter()
                .position(|a| a == flag)
                .and_then(|i| args.get(i + 1))
                .cloned()
        };
        let out_dir = value_of("--out").map_or_else(
            || std::env::temp_dir().join("bevy-beyond-games-ch24"),
            PathBuf::from,
        );
        let figures = match value_of("--frames").and_then(|n| n.parse().ok()) {
            Some(frames) => animation_frames(frames),
            None => mode_figures(),
        };
        Self {
            figures,
            out_dir,
            phase: Phase::WarmingUp(WARMUP_FRAMES),
            target: Handle::default(),
            frames: 0,
        }
    }
}

// ---------------------------------------------------------------------------
// Scene setup
// ---------------------------------------------------------------------------

fn setup_scene(
    mut commands: Commands,
    mut job: ResMut<ExportJob>,
    mut images: ResMut<Assets<Image>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    // ANCHOR: render_target
    // The texture the camera renders into. COPY_SRC lets us copy it to a buffer.
    let mut target =
        Image::new_target_texture(WIDTH, HEIGHT, TextureFormat::Rgba8UnormSrgb, None);
    target.texture_descriptor.usage |= TextureUsages::COPY_SRC;
    // The CPU never needs the (empty) pixel data: keep it in the render world only.
    target.asset_usage = RenderAssetUsages::RENDER_WORLD;
    job.target = images.add(target);

    commands.spawn((
        Camera3d::default(),
        RenderTarget::Image(job.target.clone().into()),
        // No tone curve: keep the colormap colors as close as possible.
        Tonemapping::Linear,
        // There is no window, so tell bevy_ui which camera to draw the UI on.
        IsDefaultUiCamera,
        Transform::from_xyz(1.9, 1.7, 2.4)
            .looking_at(Vec3::new(0.0, -0.2, 0.0), Vec3::Y),
    ));
    // ANCHOR_END: render_target

    commands.spawn((
        DirectionalLight {
            illuminance: 2_500.0,
            ..default()
        },
        Transform::from_xyz(1.0, 3.0, 2.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));
    commands.insert_resource(GlobalAmbientLight {
        brightness: 500.0,
        ..default()
    });

    // The surface starts flat; `apply_figure` replaces the mesh for every figure.
    commands.spawn((
        MembraneSurface,
        Mesh3d(meshes.add(membrane_mesh(&[]))),
        MeshMaterial3d(materials.add(StandardMaterial {
            base_color: Color::WHITE, // multiplied by the vertex colors
            perceptual_roughness: 0.8,
            double_sided: true,
            cull_mode: None,
            ..default()
        })),
    ));

    spawn_labels(&mut commands);
}

// ---------------------------------------------------------------------------
// The export state machine
// ---------------------------------------------------------------------------

// ANCHOR: drive_export
fn drive_export(
    mut commands: Commands,
    mut job: ResMut<ExportJob>,
    mut meshes: ResMut<Assets<Mesh>>,
    surface: Single<&Mesh3d, With<MembraneSurface>>,
    mut title: Single<&mut Text, (With<TitleText>, Without<SubtitleText>)>,
    mut subtitle: Single<&mut Text, (With<SubtitleText>, Without<TitleText>)>,
    mut exit: MessageWriter<AppExit>,
) {
    job.frames += 1;
    let next_figure = match job.phase {
        Phase::WarmingUp(0) => Some(0),
        Phase::WarmingUp(n) => {
            job.phase = Phase::WarmingUp(n - 1);
            None
        }
        Phase::Settling {
            figure,
            frames_left: 0,
        } => {
            // The scene for `figure` has been on screen for a few frames:
            // ask the render world to copy the target texture back to us.
            commands
                .spawn(ReadbackOnce::texture(job.target.clone()))
                .observe(save_figure);
            job.phase = Phase::WaitingForReadback { figure };
            None
        }
        Phase::Settling {
            figure,
            frames_left,
        } => {
            job.phase = Phase::Settling {
                figure,
                frames_left: frames_left - 1,
            };
            None
        }
        // `save_figure` moves us on to `Saved` when the pixels arrive.
        Phase::WaitingForReadback { .. } => None,
        Phase::Saved { figure } if figure + 1 < job.figures.len() => Some(figure + 1),
        Phase::Saved { .. } => {
            println!(
                "Done: {} files in {} frames.",
                job.figures.len(),
                job.frames
            );
            exit.write(AppExit::Success);
            None
        }
    };

    if let Some(index) = next_figure {
        // Change the scene: new surface mesh and new labels.
        let spec = &job.figures[index];
        if let Some(mut mesh) = meshes.get_mut(&surface.0) {
            *mesh = membrane_mesh(&spec.modes);
        }
        title.0 = spec.title.clone();
        subtitle.0 = spec.subtitle.clone();
        job.phase = Phase::Settling {
            figure: index,
            frames_left: SETTLE_FRAMES,
        };
    }
}
// ANCHOR_END: drive_export

// ANCHOR: save_figure
/// Observer: runs when the GPU -> CPU copy requested by `ReadbackOnce` is done.
fn save_figure(readback: On<ReadbackComplete>, mut job: ResMut<ExportJob>) {
    let Phase::WaitingForReadback { figure } = job.phase else {
        return;
    };
    // Rows in the copied buffer are padded to a multiple of 256 bytes.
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
    let path = job.out_dir.join(&job.figures[figure].file_name);
    let rgba = image
        .try_into_dynamic()
        .expect("Rgba8UnormSrgb converts to an RGBA8 image")
        .to_rgba8();
    rgba.save(&path).expect("cannot write the PNG file");

    let kib = std::fs::metadata(&path).map_or(0, |m| m.len() / 1024);
    println!(
        "  [{}/{}] {}  {}  ({kib} KiB)",
        figure + 1,
        job.figures.len(),
        job.figures[figure].file_name,
        job.figures[figure].title,
    );
    job.phase = Phase::Saved { figure };
}
// ANCHOR_END: save_figure

// ANCHOR: row_padding
/// Copies from a texture to a buffer must use rows whose length is a multiple of
/// `COPY_BYTES_PER_ROW_ALIGNMENT` (256 bytes). Strip that padding again.
fn remove_row_padding(
    data: &[u8],
    width: u32,
    height: u32,
    bytes_per_pixel: u32,
) -> Vec<u8> {
    let row_bytes = (width * bytes_per_pixel) as usize;
    let padded_row_bytes = RenderDevice::align_copy_bytes_per_row(row_bytes);
    if padded_row_bytes == row_bytes {
        return data.to_vec();
    }
    data.chunks(padded_row_bytes)
        .take(height as usize)
        .flat_map(|row| &row[..row_bytes])
        .copied()
        .collect()
}
// ANCHOR_END: row_padding

#[cfg(test)]
mod tests {
    use bevy::ecs::system::SystemId;

    use super::*;

    #[test]
    fn row_padding_is_removed() {
        // 3 RGBA pixels = 12 bytes per row, padded to 256 bytes in the buffer.
        let (width, height) = (3, 2);
        let padded = RenderDevice::align_copy_bytes_per_row(12);
        assert_eq!(padded, 256);
        let mut data = vec![0xEE; padded * height];
        for (row, chunk) in data.chunks_mut(padded).enumerate() {
            for (i, byte) in chunk[..12].iter_mut().enumerate() {
                *byte = (row * 12 + i) as u8;
            }
        }
        let pixels = remove_row_padding(&data, width, height as u32, 4);
        assert_eq!(pixels, (0..24).collect::<Vec<u8>>());
    }

    #[test]
    fn aligned_rows_are_copied_unchanged() {
        // 64 RGBA pixels = 256 bytes: no padding at all.
        let data: Vec<u8> = (0..=255).cycle().take(256 * 3).collect();
        assert_eq!(remove_row_padding(&data, 64, 3, 4), data);
    }

    #[test]
    fn exported_figures_have_the_expected_size() {
        // The figures are 1200 px wide: 4800 bytes per row, padded to 4864.
        let row_bytes = (WIDTH * 4) as usize;
        let padded = RenderDevice::align_copy_bytes_per_row(row_bytes);
        assert_eq!(padded, 4864);
        let data = vec![7; padded * HEIGHT as usize];
        let pixels = remove_row_padding(&data, WIDTH, HEIGHT, 4);
        assert_eq!(pixels.len(), row_bytes * HEIGHT as usize);
    }

    /// A world with everything `drive_export` touches and a job of two figures.
    fn export_world(out_dir: PathBuf) -> World {
        let mut world = World::new();
        world.init_resource::<Assets<Mesh>>();
        world.init_resource::<Messages<AppExit>>();
        let mesh = world.resource_mut::<Assets<Mesh>>().add(membrane_mesh(&[]));
        world.spawn((MembraneSurface, Mesh3d(mesh)));
        world.spawn((TitleText, Text::default()));
        world.spawn((SubtitleText, Text::default()));
        world.insert_resource(ExportJob {
            figures: mode_figures().into_iter().take(2).collect(),
            out_dir,
            phase: Phase::WarmingUp(WARMUP_FRAMES),
            target: Handle::default(),
            frames: 0,
        });
        world
    }

    /// Runs `drive_export` for one frame and returns the phase it left.
    fn frame(world: &mut World, drive: SystemId) -> Phase {
        world.run_system(drive).unwrap();
        world.resource::<ExportJob>().phase
    }

    #[test]
    fn the_export_walks_through_its_phases() {
        let mut world = export_world(PathBuf::new());
        let drive = world.register_system(drive_export);
        for frames_left in (0..WARMUP_FRAMES).rev() {
            assert_eq!(frame(&mut world, drive), Phase::WarmingUp(frames_left));
        }
        for figure in 0..2 {
            // The figure goes on screen, settles, and a copy is requested.
            for frames_left in (0..=SETTLE_FRAMES).rev() {
                let settling = Phase::Settling {
                    figure,
                    frames_left,
                };
                assert_eq!(frame(&mut world, drive), settling);
            }
            let mut title = world.query_filtered::<&Text, With<TitleText>>();
            let title = &title.single(&world).unwrap().0;
            assert_eq!(*title, mode_figures()[figure].title);
            let waiting = Phase::WaitingForReadback { figure };
            assert_eq!(frame(&mut world, drive), waiting);
            // Nothing happens until the pixels arrive (`save_figure`'s job).
            assert_eq!(frame(&mut world, drive), waiting);
            world.resource_mut::<ExportJob>().phase = Phase::Saved { figure };
        }
        // After the last figure the app is told to exit.
        assert_eq!(frame(&mut world, drive), Phase::Saved { figure: 1 });
        assert_eq!(world.resource::<Messages<AppExit>>().len(), 1);
        let mut copies = world.query_filtered::<(), With<ReadbackOnce>>();
        assert_eq!(copies.iter(&world).count(), 2);
        // Per figure: three frames settling, one requesting, one waiting.
        assert_eq!(
            world.resource::<ExportJob>().frames,
            WARMUP_FRAMES + 2 * 5 + 1
        );
    }

    #[test]
    fn a_readback_is_saved_as_a_png_of_the_figure_size() {
        let out_dir =
            std::env::temp_dir().join(format!("ch24-test-{}", std::process::id()));
        std::fs::create_dir_all(&out_dir).unwrap();
        let mut world = export_world(out_dir.clone());
        let copy = world.spawn_empty().observe(save_figure).id();
        let padded = RenderDevice::align_copy_bytes_per_row((WIDTH * 4) as usize);
        let data = vec![200; padded * HEIGHT as usize];

        // A copy that arrives while no figure waits for one is ignored.
        world.trigger(ReadbackComplete {
            entity: copy,
            data: data.clone(),
        });
        assert_eq!(
            world.resource::<ExportJob>().phase,
            Phase::WarmingUp(WARMUP_FRAMES)
        );

        world.resource_mut::<ExportJob>().phase =
            Phase::WaitingForReadback { figure: 1 };
        world.trigger(ReadbackComplete { entity: copy, data });
        assert_eq!(
            world.resource::<ExportJob>().phase,
            Phase::Saved { figure: 1 }
        );
        let png = std::fs::read(out_dir.join("figure_01.png")).unwrap();
        std::fs::remove_dir_all(&out_dir).unwrap();
        // The PNG signature, then the IHDR chunk with width and height.
        assert_eq!(png[..8], *b"\x89PNG\r\n\x1a\n");
        assert_eq!(png[16..20], WIDTH.to_be_bytes());
        assert_eq!(png[20..24], HEIGHT.to_be_bytes());
    }
}
