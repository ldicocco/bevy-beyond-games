// harness: window frame=240
//! Laser heating of a steel plate: the 2D heat equation as an animated surface.
//!
//! Demonstrates: building a `Mesh` from data (positions, normals, vertex colors,
//! indices), `RenderAssetUsages`, rewriting vertex attributes every frame through
//! `Assets<Mesh>::get_mut`, a viridis colormap, `WireframePlugin`, the built-in
//! `PanOrbitCamera` (0.20) and the `InfiniteGrid` from bevy_dev_tools. The
//! simulation (explicit finite differences) runs in `FixedUpdate`.
//!
//! Controls: right drag orbit, left drag pan, wheel zoom, [W] wireframe,
//! [Space] pause, [R] reset. Start with `-- --wireframe` to show the wireframe.
//!
//! Run with: `cargo run --example ch20_heat_surface`

#[path = "ch20_support/pan_orbit_input.rs"]
mod pan_orbit_input;

use bevy::asset::RenderAssetUsages;
use bevy::camera_controller::pan_orbit_camera::prelude::*;
use bevy::dev_tools::infinite_grid::{InfiniteGrid, InfiniteGridPlugin};
use bevy::mesh::{Indices, PrimitiveTopology, VertexAttributeValues};
use bevy::pbr::wireframe::{
    Wireframe, WireframeColor, WireframePlugin, WireframeTopology,
};
use bevy::prelude::*;
use bevy::render::{RenderPlugin, settings::WgpuFeatures, settings::WgpuSettings};

use pan_orbit_input::PanOrbitMouseInput;

/// Grid nodes per side, and the plate's edge length in meters.
const N: usize = 96;
const PLATE_SIZE: f32 = 8.0;
/// Vertical exaggeration: meters of height per unit of normalized temperature.
const HEIGHT_SCALE: f32 = 2.2;
/// Diffusion number r = alpha * dt / dx^2. Explicit 2D FTCS is stable for r <= 1/4.
const DIFFUSION_NUMBER: f32 = 0.2;
const SUBSTEPS_PER_TICK: usize = 8;
const COOLING_RATE: f32 = 0.0005;
const AMBIENT_C: f32 = 20.0;
const PEAK_C: f32 = 900.0; // temperature shown for u = 1

// ANCHOR: heat_field
/// Normalized temperature u (0 = ambient, 1 = 900 C) on an N x N grid,
/// stored row-major: index = row * N + column.
#[derive(Resource)]
struct HeatField {
    u: Vec<f32>,
    scratch: Vec<f32>,
    steps: u64,
}

impl HeatField {
    fn new() -> Self {
        Self {
            u: vec![0.0; N * N],
            scratch: vec![0.0; N * N],
            steps: 0,
        }
    }
}

/// Where the laser spot is after `steps` simulation steps (grid coordinates).
fn laser_position(steps: u64) -> Vec2 {
    let t = steps as f32 * 0.0012;
    let center = (N as f32 - 1.0) / 2.0;
    center + Vec2::new((1.3 * t).sin(), (2.0 * t).sin()) * 0.33 * N as f32
}
// ANCHOR_END: heat_field

/// Handle to the surface mesh, which we rewrite every frame.
#[derive(Resource)]
struct SurfaceMesh(Handle<Mesh>);

#[derive(Component)]
struct Surface;

#[derive(Component)]
struct StatusText;

fn main() {
    App::new()
        .add_plugins((
            // ANCHOR: plugins
            DefaultPlugins
                .set(WindowPlugin {
                    primary_window: Some(Window {
                        title: "ch20 - heat equation surface".into(),
                        ..default()
                    }),
                    ..default()
                })
                // Wireframes need two GPU features that must be requested up front.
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
            // The pan/orbit camera needs a picking backend to find the point
            // under the cursor, the controller plugins, and an input mapping.
            MeshPickingPlugin,
            DefaultPanOrbitCameraPlugins,
            PanOrbitMouseInput,
            // ANCHOR_END: plugins
        ))
        .insert_resource(ClearColor(Color::srgb(0.10, 0.11, 0.13)))
        .insert_resource(HeatField::new())
        .insert_resource(GlobalAmbientLight {
            brightness: 400.0,
            ..default()
        })
        .add_systems(Startup, setup)
        .add_systems(FixedUpdate, step_heat_equation)
        .add_systems(Update, (update_surface_mesh, update_status, handle_keys))
        .run();
}

// ANCHOR: build_mesh
/// World position of grid node (row, column) for a given temperature.
fn node_position(row: usize, column: usize, u: f32) -> [f32; 3] {
    let spacing = PLATE_SIZE / (N - 1) as f32;
    let half = PLATE_SIZE / 2.0;
    [
        column as f32 * spacing - half,
        u * HEIGHT_SCALE,
        row as f32 * spacing - half,
    ]
}

/// A flat N x N grid of vertices, two triangles per cell.
fn build_surface_mesh() -> Mesh {
    let mut positions = Vec::with_capacity(N * N);
    for row in 0..N {
        for column in 0..N {
            positions.push(node_position(row, column, 0.0));
        }
    }
    let normals = vec![[0.0, 1.0, 0.0]; N * N];
    let colors = vec![viridis(0.0); N * N];

    let mut indices = Vec::with_capacity((N - 1) * (N - 1) * 6);
    for row in 0..N - 1 {
        for column in 0..N - 1 {
            let i = (row * N + column) as u32;
            let (right, below) = (i + 1, i + N as u32);
            // Counterclockwise when seen from above (+Y): the front face.
            indices.extend_from_slice(&[i, below, right, right, below, below + 1]);
        }
    }

    // MAIN_WORLD | RENDER_WORLD (the default): keep the vertex data in the main
    // world too, because we modify it every frame and mesh picking reads it.
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
    .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, colors)
    .with_inserted_indices(Indices::U32(indices))
}
// ANCHOR_END: build_mesh

// ANCHOR: viridis
/// Polynomial approximation of the viridis colormap (t in [0, 1]), returned as a
/// *linear* RGBA color, which is what the COLOR vertex attribute expects.
fn viridis(t: f32) -> [f32; 4] {
    const C: [[f32; 3]; 7] = [
        [0.277_727_3, 0.005_407_3, 0.334_099_8],
        [0.105_093_0, 1.404_613_5, 1.384_590_2],
        [-0.330_861_8, 0.214_847_6, 0.095_095_2],
        [-4.634_230_5, -5.799_101_0, -19.332_441],
        [6.228_270_0, 14.179_933, 56.690_553],
        [4.776_385_0, -13.745_145, -65.353_033],
        [-5.435_456_0, 4.645_852_6, 26.312_435],
    ];
    let t = t.clamp(0.0, 1.0);
    // Horner's scheme, one channel at a time; the polynomial yields sRGB.
    let channel = |k: usize| {
        C.iter()
            .rev()
            .fold(0.0, |acc, c| acc * t + c[k])
            .clamp(0.0, 1.0)
    };
    Color::srgb(channel(0), channel(1), channel(2))
        .to_linear()
        .to_f32_array()
}
// ANCHOR_END: viridis

fn setup(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    asset_server: Res<AssetServer>,
) {
    // ANCHOR: spawn_surface
    let handle = meshes.add(build_surface_mesh());
    commands.insert_resource(SurfaceMesh(handle.clone()));
    let mut surface = commands.spawn((
        Surface,
        Mesh3d(handle),
        // White base color: the vertex colors provide the hue.
        MeshMaterial3d(materials.add(StandardMaterial {
            base_color: Color::WHITE,
            perceptual_roughness: 0.55,
            double_sided: true,
            cull_mode: None,
            ..default()
        })),
        // Used whenever the `Wireframe` component is present (toggle with W):
        // draw grid cells (quads) rather than every triangle edge.
        WireframeColor {
            color: Color::srgba(0.0, 0.0, 0.0, 0.5),
        },
        WireframeTopology::Quads,
    ));
    if std::env::args().any(|arg| arg == "--wireframe") {
        surface.insert(Wireframe);
    }
    // ANCHOR_END: spawn_surface

    // ANCHOR: camera
    let camera_position = Vec3::new(5.0, 5.2, 6.8);
    commands.spawn((
        Camera3d::default(),
        Transform::from_translation(camera_position)
            .looking_at(Vec3::new(0.0, 0.4, 0.0), Vec3::Y),
        // Until the first pick hits something, orbit about a point this far ahead.
        PanOrbitCamera::default()
            .with_initial_anchor_depth(camera_position.length() as f64),
    ));
    // ANCHOR_END: camera

    // ANCHOR: grid_and_light
    // An editor-style ground grid, slightly below the plate to avoid z-fighting.
    commands.spawn((InfiniteGrid, Transform::from_xyz(0.0, -0.05, 0.0)));
    // ANCHOR_END: grid_and_light
    commands.spawn((
        DirectionalLight {
            illuminance: 6_000.0,
            ..default()
        },
        Transform::from_xyz(-4.0, 10.0, 3.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));

    commands.spawn((
        StatusText,
        Text::default(),
        TextFont {
            font: FontSource::Handle(
                asset_server.load("fonts/MonaSans-VariableFont.ttf"),
            ),
            font_size: FontSize::Px(17.0),
            ..default()
        },
        Node {
            position_type: PositionType::Absolute,
            left: px(14),
            top: px(10),
            ..default()
        },
    ));
}

// ANCHOR: step
/// Explicit (FTCS) finite differences for du/dt = alpha * laplacian(u) + source - k u,
/// with the plate's edges held at ambient temperature (u = 0).
fn step_heat_equation(mut field: ResMut<HeatField>) {
    let field = &mut *field; // reborrow once so we can split the fields below
    for _ in 0..SUBSTEPS_PER_TICK {
        let laser = laser_position(field.steps);
        let (u, next) = (&field.u, &mut field.scratch);
        for row in 1..N - 1 {
            for column in 1..N - 1 {
                let i = row * N + column;
                let laplacian = u[i - 1] + u[i + 1] + u[i - N] + u[i + N] - 4.0 * u[i];
                // Gaussian laser spot with a standard deviation of 2 cells.
                let d2 = Vec2::new(column as f32, row as f32).distance_squared(laser);
                let source = 0.03 * (-d2 / 8.0).exp();
                next[i] =
                    u[i] + DIFFUSION_NUMBER * laplacian + source - COOLING_RATE * u[i];
            }
        }
        // Boundary nodes of `scratch` are never written: they stay 0.
        std::mem::swap(&mut field.u, &mut field.scratch);
        field.steps += 1;
    }
}
// ANCHOR_END: step

// ANCHOR: update_mesh
/// Rewrites positions, normals and colors in place whenever the field changed.
fn update_surface_mesh(
    field: Res<HeatField>,
    surface: Res<SurfaceMesh>,
    mut meshes: ResMut<Assets<Mesh>>,
) {
    // `FixedUpdate` may not have run since the last frame: nothing to do then.
    if !field.is_changed() {
        return;
    }
    // `get_mut` returns a guard that queues `AssetEvent::Modified` when we write
    // through it; that event is what makes the renderer re-upload the mesh.
    let Some(mut mesh) = meshes.get_mut(&surface.0) else {
        return;
    };
    let u = &field.u;
    let at = |row: usize, column: usize| u[row * N + column];

    if let Some(VertexAttributeValues::Float32x3(positions)) =
        mesh.attribute_mut(Mesh::ATTRIBUTE_POSITION)
    {
        for (i, position) in positions.iter_mut().enumerate() {
            position[1] = u[i] * HEIGHT_SCALE;
        }
    }
    // For a height field, normals follow from the gradient: n ~ (-dh/dx, 1, -dh/dz).
    let spacing = PLATE_SIZE / (N - 1) as f32;
    if let Some(VertexAttributeValues::Float32x3(normals)) =
        mesh.attribute_mut(Mesh::ATTRIBUTE_NORMAL)
    {
        for row in 0..N {
            for column in 0..N {
                let (c0, c1) = (column.saturating_sub(1), (column + 1).min(N - 1));
                let (r0, r1) = (row.saturating_sub(1), (row + 1).min(N - 1));
                let dh_dx = (at(row, c1) - at(row, c0)) * HEIGHT_SCALE
                    / ((c1 - c0) as f32 * spacing);
                let dh_dz = (at(r1, column) - at(r0, column)) * HEIGHT_SCALE
                    / ((r1 - r0) as f32 * spacing);
                normals[row * N + column] =
                    Vec3::new(-dh_dx, 1.0, -dh_dz).normalize().to_array();
            }
        }
    }
    if let Some(VertexAttributeValues::Float32x4(colors)) =
        mesh.attribute_mut(Mesh::ATTRIBUTE_COLOR)
    {
        for (color, &value) in colors.iter_mut().zip(u) {
            *color = viridis(value);
        }
    }
}
// ANCHOR_END: update_mesh

fn update_status(
    field: Res<HeatField>,
    time: Res<Time<Virtual>>,
    mut text: Single<&mut Text, With<StatusText>>,
) {
    let peak = field.u.iter().copied().fold(0.0, f32::max);
    let state = if time.is_paused() { "  (paused)" } else { "" };
    text.0 = format!(
        "Laser heating, 2D heat equation on a {N}\u{d7}{N} grid{state}\n\
         step {}   peak {:.0} \u{b0}C\n\
         right drag: orbit   left drag: pan   wheel: zoom   \
         W: wireframe   Space: pause   R: reset",
        field.steps,
        AMBIENT_C + peak * (PEAK_C - AMBIENT_C),
    );
}

fn handle_keys(
    keys: Res<ButtonInput<KeyCode>>,
    mut commands: Commands,
    surface: Single<(Entity, Has<Wireframe>), With<Surface>>,
    mut time: ResMut<Time<Virtual>>,
    mut field: ResMut<HeatField>,
) {
    let (entity, has_wireframe) = *surface;
    if keys.just_pressed(KeyCode::KeyW) {
        if has_wireframe {
            commands.entity(entity).remove::<Wireframe>();
        } else {
            commands.entity(entity).insert(Wireframe);
        }
    }
    if keys.just_pressed(KeyCode::Space) {
        if time.is_paused() {
            time.unpause();
        } else {
            time.pause();
        }
    }
    if keys.just_pressed(KeyCode::KeyR) {
        *field = HeatField::new();
    }
}
