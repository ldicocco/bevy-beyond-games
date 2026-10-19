// harness: window frame=90 args="--wireframe"
//! A small CAD viewer for the chapter's models: the station housing
//! (binary STL) and the shaft fixture (OBJ), both authored in millimeters
//! with Z up. They keep the file's numbers and stand in frames of their
//! own, so that the axes drawn at each origin and the coordinates under the
//! pointer are the drawing's.
//!
//! Controls: left drag orbit, right drag pan, wheel zoom (Chapter 4's input
//! for the built-in camera); [W] wireframe.
//!
//! Options: `--wireframe` starts with the wireframe on; `--heavy K` shows a
//! line of 30 detailed housings instead (every face split into K x K pairs
//! of triangles), prints the frame time of frames 100 to 400, and exits.
//!
//! Run with: `cargo run -p ch07-engineering-geometry --example ch07_cad_viewer`

use std::time::Instant;

use bevy::camera_controller::pan_orbit_camera::prelude::*;
use bevy::color::palettes::css;
use bevy::dev_tools::infinite_grid::{
    InfiniteGrid, InfiniteGridPlugin, InfiniteGridSettings,
};
use bevy::pbr::wireframe::{WireframeConfig, WireframePlugin};
use bevy::picking::events::PointerMove;
use bevy::prelude::*;
use bevy::render::RenderPlugin;
use bevy::render::settings::{WgpuFeatures, WgpuSettings};
use bevy::window::PresentMode;
use ch04_cameras::input::CameraInputPlugin;
use ch07_engineering_geometry::geometry::{build_mesh, merge_corners};
use ch07_engineering_geometry::samples::heavy_housing;
use ch07_engineering_geometry::{
    CadModel, CadModelRoot, CadPartIndex, CadPlugin, CadSettings, LengthUnit, UpAxis,
};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let heavy = args
        .iter()
        .position(|a| a == "--heavy")
        .and_then(|i| args.get(i + 1)?.parse::<usize>().ok());
    let mut app = App::new();
    app.add_plugins((
        DefaultPlugins
            .set(WindowPlugin {
                primary_window: Some(Window {
                    title: "CAD viewer".into(),
                    resolution: (1280, 720).into(),
                    // Measure the frame time, not the display's refresh.
                    present_mode: if heavy.is_some() {
                        PresentMode::AutoNoVsync
                    } else {
                        PresentMode::AutoVsync
                    },
                    ..default()
                }),
                ..default()
            })
            // Wireframes need two GPU features, requested up front
            // (Volume 1, Chapter 20).
            .set(RenderPlugin {
                render_creation: WgpuSettings {
                    features: WgpuFeatures::POLYGON_MODE_LINE
                        | WgpuFeatures::IMMEDIATES,
                    ..default()
                }
                .into(),
                ..default()
            }),
        WireframePlugin::default(),
        InfiniteGridPlugin,
        MeshPickingPlugin,
        DefaultPanOrbitCameraPlugins,
        CameraInputPlugin,
        CadPlugin,
    ))
    .insert_resource(WireframeConfig {
        global: args.iter().any(|a| a == "--wireframe"),
        default_color: css::BLACK.into(),
        ..default()
    })
    .init_resource::<Pointed>()
    .add_systems(Startup, (spawn_view, spawn_panel))
    .add_systems(Update, (toggle_wireframe, draw_frames, show_info))
    .add_observer(read_pointer);
    match heavy {
        Some(k) => {
            app.insert_resource(FrameTimes::default())
                .add_systems(
                    Startup,
                    move |commands: Commands, meshes: ResMut<Assets<Mesh>>| {
                        spawn_heavy_line(k, commands, meshes)
                    },
                )
                .add_systems(First, measure_frames);
        }
        None => {
            app.add_systems(Startup, spawn_models);
        }
    }
    app.run();
}

/// A model on view, with its name for the panel.
#[derive(Component)]
struct OnView(&'static str);

// ANCHOR: spawn_models
/// Both models keep the file's numbers: the `.meta` files say millimeters
/// and Z up, and this load asks the loader not to convert. Each part then
/// stands in the model's frame, scaled and turned into Bevy's.
fn spawn_models(mut commands: Commands, asset_server: Res<AssetServer>) {
    let models = [
        ("models/housing.stl", Vec3::new(-0.65, 0.0, 0.1)),
        ("models/fixture.obj", Vec3::new(0.22, 0.0, 0.25)),
    ];
    for (path, at) in models {
        let model = asset_server
            .load_builder()
            .with_settings(|settings: &mut CadSettings| settings.convert = false)
            .load(path);
        commands.spawn((
            OnView(path),
            CadModelRoot {
                model,
                material: None,
            },
            Transform::from_translation(at),
        ));
    }
}
// ANCHOR_END: spawn_models

fn spawn_view(mut commands: Commands) {
    let eye = Vec3::new(-0.05, 0.7, 1.2);
    commands.spawn((
        Camera3d::default(),
        Transform::from_translation(eye)
            .looking_at(Vec3::new(-0.15, 0.17, 0.0), Vec3::Y),
        PanOrbitCamera::default().with_initial_anchor_depth(eye.length() as f64),
    ));
    // A grid of 100 mm, with a major line every meter.
    commands.spawn((
        InfiniteGrid,
        InfiniteGridSettings {
            scale: 10.0,
            major_line_interval: 10,
            ..default()
        },
        Transform::from_xyz(0.0, -0.001, 0.0),
    ));
    commands.spawn((
        DirectionalLight {
            illuminance: 8_000.0,
            shadow_maps_enabled: true,
            ..default()
        },
        Transform::from_xyz(-1.0, 3.0, 2.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));
}

fn spawn_panel(mut commands: Commands) {
    commands.spawn((
        Text::default(),
        TextFont {
            font_size: FontSize::Px(15.0),
            ..default()
        },
        Node {
            position_type: PositionType::Absolute,
            top: px(10),
            left: px(12),
            ..default()
        },
    ));
}

fn toggle_wireframe(
    keys: Res<ButtonInput<KeyCode>>,
    mut config: ResMut<WireframeConfig>,
) {
    if keys.just_pressed(KeyCode::KeyW) {
        config.global = !config.global;
    }
}

// ANCHOR: draw_frames
/// The file's axes at each model's origin, 100 mm long: X red, Y green,
/// Z blue. The part's transform is the frame, so 100 is in millimeters.
fn draw_frames(mut gizmos: Gizmos, parts: Query<&GlobalTransform, With<CadPartIndex>>) {
    for frame in &parts {
        gizmos.axes(*frame, 100.0);
    }
}
// ANCHOR_END: draw_frames

/// The point under the pointer, in the drawing's coordinates.
#[derive(Resource, Default)]
struct Pointed(Option<(String, Vec3)>);

// ANCHOR: read_pointer
/// Mesh picking reports hits in world coordinates; the part's transform,
/// inverted, takes them back to the file's.
fn read_pointer(
    moved: On<PointerMove>,
    parts: Query<(&GlobalTransform, &Name), With<CadPartIndex>>,
    mut pointed: ResMut<Pointed>,
) {
    let (Ok((frame, name)), Some(world)) =
        (parts.get(moved.entity), moved.hit.position)
    else {
        return;
    };
    let in_file = frame.affine().inverse().transform_point3(world);
    pointed.0 = Some((name.to_string(), in_file));
}
// ANCHOR_END: read_pointer

fn show_info(
    mut text: Single<&mut Text>,
    on_view: Query<(&OnView, &CadModelRoot)>,
    models: Res<Assets<CadModel>>,
    pointed: Res<Pointed>,
    config: Res<WireframeConfig>,
) {
    let mut info = String::new();
    for (name, root) in &on_view {
        let Some(model) = models.get(&root.model) else {
            info.push_str(&format!("{}: loading\n", name.0));
            continue;
        };
        let s = &model.stats;
        let size = s.file_max - s.file_min;
        let unit = model.settings.unit.symbol();
        info.push_str(&format!(
            "{}: {}, {} parts, {} triangles, {} vertices\n  {} x {} x {} {unit}, \
             loaded in {:.2} ms\n",
            name.0,
            s.format,
            model.parts.len(),
            s.triangles,
            s.vertices,
            size.x,
            size.y,
            size.z,
            s.parse_ms + s.build_ms,
        ));
    }
    if let Some((part, p)) = &pointed.0 {
        info.push_str(&format!(
            "pointer: {part} at x {:.1}, y {:.1}, z {:.1} mm\n",
            p.x, p.y, p.z
        ));
    }
    let wireframe = if config.global { "on" } else { "off" };
    info.push_str(&format!(
        "[W] wireframe ({wireframe}); left drag orbit, right drag pan, wheel zoom"
    ));
    text.0 = info;
}

// ANCHOR: heavy_line
/// Thirty detailed housings in a row, as a line of stations of one type:
/// one mesh asset, thirty entities.
fn spawn_heavy_line(
    k: usize,
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
) {
    let settings = CadSettings {
        unit: LengthUnit::Millimeter,
        up: UpAxis::Z,
        convert: false,
        ..default()
    };
    let (triangles, _) = merge_corners(heavy_housing(k));
    let built = build_mesh(&triangles, None, &settings);
    println!(
        "heavy housing: {} triangles, {} vertices, {:.1} MB for the GPU, 30 copies",
        built.triangles,
        built.vertices,
        built.gpu_bytes as f64 / 1e6
    );
    let mesh = meshes.add(built.mesh);
    for i in 0..30 {
        commands.spawn((
            Transform::from_xyz(
                -4.5 + 0.8 * (i % 15) as f32,
                0.0,
                -1.0 * (i / 15) as f32,
            ),
            Visibility::default(),
            children![(Mesh3d(mesh.clone()), settings.to_bevy())],
        ));
    }
}
// ANCHOR_END: heavy_line

#[derive(Resource, Default)]
struct FrameTimes {
    last: Option<Instant>,
    samples: Vec<f64>,
    frame: u32,
}

/// The wall-clock time between frames 100 and 400, measured with `Instant`
/// (`Time<Real>` follows the screenshot tool's fixed frame time); then the
/// program exits.
fn measure_frames(mut times: ResMut<FrameTimes>, mut exit: MessageWriter<AppExit>) {
    let now = Instant::now();
    times.frame += 1;
    if let Some(last) = times.last
        && times.frame > 100
        && times.frame <= 400
    {
        times.samples.push((now - last).as_secs_f64() * 1e3);
    }
    times.last = Some(now);
    if times.frame == 400 {
        let mut samples = times.samples.clone();
        samples.sort_by(f64::total_cmp);
        let mean = samples.iter().sum::<f64>() / samples.len() as f64;
        println!(
            "frames 100 to 400: mean {mean:.2} ms, median {:.2} ms, 95th percentile {:.2} ms",
            samples[samples.len() / 2],
            samples[samples.len() * 95 / 100]
        );
        exit.write(AppExit::Success);
    }
}
