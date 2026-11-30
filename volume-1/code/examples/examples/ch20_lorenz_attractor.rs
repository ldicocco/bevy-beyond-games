// harness: window frame=600
//! Two Lorenz trajectories, started 1e-5 apart, drawn as growing line-strip meshes.
//!
//! Demonstrates: `PrimitiveTopology::LineStrip` meshes with per-vertex colors,
//! appending to meshes as data arrives (in fixed-size chunks so that finished
//! chunks are never uploaded again), keeping data in its own coordinate frame
//! under a parent `Transform`, RK4 integration in `FixedUpdate`, and the
//! `PanOrbitCamera` extensions `LookToTrigger` and `DollyZoomTrigger`.
//!
//! Controls: right drag orbit, left drag pan, wheel zoom; [1] [2] [3] look along
//! the data's x / y / z axis; [O] toggle orthographic; [Space] pause.
//!
//! Run with: `cargo run --example ch20_lorenz_attractor`

#[path = "ch20_support/pan_orbit_input.rs"]
mod pan_orbit_input;

use std::f32::consts::FRAC_PI_2;

use bevy::asset::RenderAssetUsages;
use bevy::camera_controller::pan_orbit_camera::extensions::dolly_zoom::DollyZoomTrigger;
use bevy::camera_controller::pan_orbit_camera::extensions::look_to::LookToTrigger;
use bevy::camera_controller::pan_orbit_camera::prelude::*;
use bevy::math::DVec3;
use bevy::mesh::{PrimitiveTopology, VertexAttributeValues};
use bevy::post_process::bloom::Bloom;
use bevy::prelude::*;

use pan_orbit_input::PanOrbitMouseInput;

// ANCHOR: lorenz
const SIGMA: f64 = 10.0;
const RHO: f64 = 28.0;
const BETA: f64 = 8.0 / 3.0;
const DT: f64 = 0.004;
const STEPS_PER_TICK: usize = 12;

fn lorenz(p: DVec3) -> DVec3 {
    DVec3::new(
        SIGMA * (p.y - p.x),
        p.x * (RHO - p.z) - p.y,
        p.x * p.y - BETA * p.z,
    )
}

/// One classic fourth-order Runge-Kutta step.
fn rk4_step(p: DVec3, h: f64) -> DVec3 {
    let k1 = lorenz(p);
    let k2 = lorenz(p + 0.5 * h * k1);
    let k3 = lorenz(p + 0.5 * h * k2);
    let k4 = lorenz(p + h * k3);
    p + h / 6.0 * (k1 + 2.0 * k2 + 2.0 * k3 + k4)
}
// ANCHOR_END: lorenz

// ANCHOR: trajectory
/// Vertices per mesh chunk. Only the newest chunk is ever modified.
const CHUNK_SIZE: usize = 2048;

/// One integrated trajectory and the mesh chunk it is currently appending to.
#[derive(Component)]
struct Trajectory {
    state: DVec3,
    /// Colors for slow and fast motion; vertices are colored by speed.
    slow: Color,
    fast: Color,
    material: Handle<StandardMaterial>,
    active_chunk: Handle<Mesh>,
    vertices_in_chunk: usize,
    last_point: Vec3,
}

/// The head of a trajectory: a small glowing sphere.
#[derive(Component)]
struct Head(Entity);

/// Parent entity whose Transform maps Lorenz coordinates (z up) to the world (y up).
#[derive(Component)]
struct DataFrame;

#[derive(Component)]
struct Status;

#[derive(Resource, Default)]
struct SimTime(f64);
// ANCHOR_END: trajectory

fn main() {
    App::new()
        .add_plugins((
            DefaultPlugins.set(WindowPlugin {
                primary_window: Some(Window {
                    title: "ch20 - Lorenz attractor".into(),
                    ..default()
                }),
                ..default()
            }),
            MeshPickingPlugin,
            DefaultPanOrbitCameraPlugins,
            PanOrbitMouseInput,
        ))
        .insert_resource(ClearColor(Color::srgb(0.02, 0.02, 0.03)))
        .init_resource::<SimTime>()
        .add_systems(Startup, setup)
        .add_systems(FixedUpdate, integrate)
        .add_systems(Update, (move_heads, draw_axes, update_status, handle_keys))
        .run();
}

// ANCHOR: new_chunk
/// An empty line strip with room for CHUNK_SIZE vertices.
fn new_chunk(meshes: &mut Assets<Mesh>, first: Vec3, color: [f32; 4]) -> Handle<Mesh> {
    let mut positions = Vec::with_capacity(CHUNK_SIZE);
    let mut colors = Vec::with_capacity(CHUNK_SIZE);
    positions.push(first.to_array());
    colors.push(color);
    meshes.add(
        Mesh::new(PrimitiveTopology::LineStrip, RenderAssetUsages::default())
            .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
            .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, colors),
    )
}
// ANCHOR_END: new_chunk

fn setup(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    asset_server: Res<AssetServer>,
) {
    // ANCHOR: camera
    let eye = Vec3::new(11.0, 3.0, 10.0);
    commands.spawn((
        Camera3d::default(),
        Transform::from_translation(eye).looking_at(Vec3::ZERO, Vec3::Y),
        PanOrbitCamera::default().with_initial_anchor_depth(f64::from(eye.length())),
        // Bloom (which requires an HDR camera) makes bright lines glow.
        Bloom::NATURAL,
    ));
    // ANCHOR_END: camera

    // ANCHOR: data_frame
    // Lorenz's z is "up"; Bevy's Y is up. Rotating by -90 degrees about X maps
    // data z to world Y (and data y to world -Z); then scale and center.
    let frame = commands
        .spawn((
            DataFrame,
            Transform::from_xyz(0.0, -5.0, 0.0)
                .with_rotation(Quat::from_rotation_x(-FRAC_PI_2))
                .with_scale(Vec3::splat(0.2)),
            Visibility::default(),
        ))
        .id();
    // ANCHOR_END: data_frame

    // ANCHOR: spawn_trajectories
    let starts = [DVec3::new(1.0, 1.0, 1.0), DVec3::new(1.0 + 1e-5, 1.0, 1.0)];
    let palettes = [
        (Color::srgb(0.9, 0.25, 0.05), Color::srgb(1.0, 0.85, 0.3)),
        (Color::srgb(0.05, 0.3, 0.9), Color::srgb(0.3, 0.95, 1.0)),
    ];
    let head_mesh = meshes.add(Sphere::new(0.6));
    for (start, (slow, fast)) in starts.into_iter().zip(palettes) {
        // Unlit: lines have no normals to light. A base color above 1.0 is
        // "brighter than white" in the HDR target and feeds the bloom.
        let material = materials.add(StandardMaterial {
            base_color: LinearRgba::rgb(2.0, 2.0, 2.0).into(),
            unlit: true,
            ..default()
        });
        let first = start.as_vec3();
        let chunk = new_chunk(&mut meshes, first, slow.to_linear().to_f32_array());
        let trajectory = commands
            .spawn((
                Trajectory {
                    state: start,
                    slow,
                    fast,
                    material: material.clone(),
                    active_chunk: chunk.clone(),
                    vertices_in_chunk: 1,
                    last_point: first,
                },
                Transform::default(),
                Visibility::default(),
                ChildOf(frame),
            ))
            .id();
        commands.spawn((Mesh3d(chunk), MeshMaterial3d(material), ChildOf(trajectory)));
        commands.spawn((
            Head(trajectory),
            Mesh3d(head_mesh.clone()),
            MeshMaterial3d(materials.add(StandardMaterial {
                base_color: Color::BLACK,
                emissive: (fast.to_linear() * 3.0).with_alpha(1.0),
                ..default()
            })),
            Transform::from_translation(first),
            ChildOf(frame),
        ));
    }
    // ANCHOR_END: spawn_trajectories

    commands.spawn((
        Status,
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

// ANCHOR: integrate
fn integrate(
    mut commands: Commands,
    mut sim_time: ResMut<SimTime>,
    mut trajectories: Query<(Entity, &mut Trajectory)>,
    mut meshes: ResMut<Assets<Mesh>>,
) {
    sim_time.0 += DT * STEPS_PER_TICK as f64;
    for (entity, mut trajectory) in &mut trajectories {
        let trajectory = &mut *trajectory; // plain &mut: borrow fields separately
        // 1. Integrate this tick's steps, coloring each new vertex by speed.
        let mut new_vertices = Vec::with_capacity(STEPS_PER_TICK);
        for _ in 0..STEPS_PER_TICK {
            trajectory.state = rk4_step(trajectory.state, DT);
            let speed = lorenz(trajectory.state).length() as f32;
            let t = (speed / 250.0).clamp(0.0, 1.0);
            let color =
                Oklaba::from(trajectory.slow).mix(&Oklaba::from(trajectory.fast), t);
            new_vertices.push((
                trajectory.state.as_vec3().to_array(),
                Color::from(color).to_linear().to_f32_array(),
            ));
        }

        // 2. Append them, filling the active chunk and starting new ones as needed.
        let mut pending = new_vertices.as_slice();
        while let Some(&(_, first_color)) = pending.first() {
            if trajectory.vertices_in_chunk == CHUNK_SIZE {
                // Freeze the full chunk (it will never change again) and start a
                // new one at its last point, so the strip stays continuous.
                let chunk = new_chunk(&mut meshes, trajectory.last_point, first_color);
                commands.spawn((
                    Mesh3d(chunk.clone()),
                    MeshMaterial3d(trajectory.material.clone()),
                    ChildOf(entity),
                ));
                trajectory.active_chunk = chunk;
                trajectory.vertices_in_chunk = 1;
            }
            let room = CHUNK_SIZE - trajectory.vertices_in_chunk;
            let (now, later) = pending.split_at(room.min(pending.len()));
            // One `get_mut` per chunk and tick: the chunk is marked modified, so it
            // is re-extracted and re-uploaded, but it never exceeds CHUNK_SIZE.
            if let Some(mut mesh) = meshes.get_mut(&trajectory.active_chunk) {
                if let Some(VertexAttributeValues::Float32x3(positions)) =
                    mesh.attribute_mut(Mesh::ATTRIBUTE_POSITION)
                {
                    positions.extend(now.iter().map(|(position, _)| *position));
                }
                if let Some(VertexAttributeValues::Float32x4(colors)) =
                    mesh.attribute_mut(Mesh::ATTRIBUTE_COLOR)
                {
                    colors.extend(now.iter().map(|(_, color)| *color));
                }
            }
            trajectory.vertices_in_chunk += now.len();
            trajectory.last_point = Vec3::from(now[now.len() - 1].0);
            pending = later;
        }
    }
}
// ANCHOR_END: integrate

fn move_heads(
    trajectories: Query<&Trajectory>,
    mut heads: Query<(&Head, &mut Transform)>,
) {
    for (head, mut transform) in &mut heads {
        if let Ok(trajectory) = trajectories.get(head.0) {
            transform.translation = trajectory.state.as_vec3();
        }
    }
}

// ANCHOR: axes
/// Axes drawn in the data frame: passing the parent's GlobalTransform makes
/// the gizmo use Lorenz coordinates, exactly like the meshes below it.
fn draw_axes(
    frame: Single<&GlobalTransform, With<DataFrame>>,
    camera: Single<&Transform, With<Camera3d>>,
    mut gizmos: Gizmos,
) {
    let frame = **frame;
    gizmos.axes(frame, 10.0);
    for (axis, label) in [(Vec3::X, "x"), (Vec3::Y, "y"), (Vec3::Z, "z")] {
        let tip = frame.transform_point(axis * 12.0);
        // Billboard: the camera's rotation keeps the labels facing the viewer.
        let placement = Isometry3d::new(tip, camera.rotation);
        gizmos.text(placement, label, 0.5, Vec2::ZERO, Color::WHITE);
    }
}
// ANCHOR_END: axes

fn update_status(
    sim_time: Res<SimTime>,
    time: Res<Time<Virtual>>,
    trajectories: Query<&Trajectory>,
    line_chunks: Query<(), (With<Mesh3d>, Without<Head>)>,
    mut text: Single<&mut Text, With<Status>>,
) {
    let states: Vec<DVec3> = trajectories.iter().map(|t| t.state).collect();
    let separation = states
        .first()
        .zip(states.get(1))
        .map_or(0.0, |(a, b)| a.distance(*b));
    let paused = if time.is_paused() { "  (paused)" } else { "" };
    text.0 = format!(
        "Lorenz system: sigma = 10, rho = 28, beta = 8/3 (RK4, dt = {DT}){paused}\n\
         t = {:.2}   separation of the two runs: {:.2e}   line chunks: {}\n\
         drag: orbit / pan   wheel: zoom   \
         1 2 3: look along x y z   O: ortho   Space: pause",
        sim_time.0,
        separation,
        line_chunks.iter().count(),
    );
}

// ANCHOR: keys
fn handle_keys(
    keys: Res<ButtonInput<KeyCode>>,
    camera: Single<(Entity, &Transform, &Projection, &PanOrbitCamera)>,
    frame: Single<&GlobalTransform, With<DataFrame>>,
    mut look_to: MessageWriter<LookToTrigger>,
    mut dolly: MessageWriter<DollyZoomTrigger>,
    mut time: ResMut<Time<Virtual>>,
) {
    let (entity, transform, projection, controller) = *camera;
    // Look along a data axis (converted to a world direction).
    for (key, axis) in [
        (KeyCode::Digit1, Vec3::X),
        (KeyCode::Digit2, Vec3::Y),
        (KeyCode::Digit3, Vec3::Z),
    ] {
        if keys.just_pressed(key) {
            let facing = frame.rotation() * -axis;
            look_to.write(LookToTrigger::auto_snap_up_direction(
                facing.as_dvec3(),
                entity,
                &transform.rotation.as_dquat(),
                controller,
            ));
        }
    }
    // Smoothly switch between perspective and orthographic ("dolly zoom").
    if keys.just_pressed(KeyCode::KeyO) {
        let target_projection = match projection {
            Projection::Perspective(_) => {
                Projection::Orthographic(OrthographicProjection::default_3d())
            }
            _ => Projection::Perspective(PerspectiveProjection::default()),
        };
        dolly.write(DollyZoomTrigger {
            target_projection,
            camera: entity,
        });
    }
    if keys.just_pressed(KeyCode::Space) {
        time.toggle();
    }
}
// ANCHOR_END: keys

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::ecs::system::RunSystemOnce;

    #[test]
    fn fixed_points_do_not_move() {
        // C+ and C- = (+-sqrt(beta (rho - 1)), +-sqrt(beta (rho - 1)), rho - 1).
        let a = (BETA * (RHO - 1.0)).sqrt();
        for p in [
            DVec3::ZERO,
            DVec3::new(a, a, RHO - 1.0),
            DVec3::new(-a, -a, RHO - 1.0),
        ] {
            assert!(lorenz(p).length() < 1e-12, "lorenz({p}) = {}", lorenz(p));
            assert!(rk4_step(p, DT).distance(p) < 1e-12);
        }
    }

    #[test]
    fn rk4_is_fourth_order() {
        // Halving the step size shrinks the error over a fixed time by about 2^4.
        let integrate = |h: f64, steps: usize| {
            (0..steps).fold(DVec3::new(1.0, 1.0, 1.0), |p, _| rk4_step(p, h))
        };
        let reference = integrate(0.000_2, 5000); // t = 1
        let coarse = integrate(DT, 250).distance(reference);
        let fine = integrate(DT / 2.0, 500).distance(reference);
        let ratio = coarse / fine;
        assert!((12.0..20.0).contains(&ratio), "error ratio {ratio}");
    }

    #[test]
    fn nearby_starts_diverge_but_stay_on_the_attractor() {
        let (mut a, mut b) =
            (DVec3::new(1.0, 1.0, 1.0), DVec3::new(1.0 + 1e-5, 1.0, 1.0));
        for _ in 0..10_000 {
            // t = 40
            a = rk4_step(a, DT);
            b = rk4_step(b, DT);
            assert!(a.length() < 60.0 && b.length() < 60.0);
        }
        assert!(a.distance(b) > 1.0, "separation {}", a.distance(b));
    }

    /// Runs `ticks` fixed ticks of `integrate` for one trajectory and returns the
    /// positions of its line chunks, oldest first.
    fn integrate_chunks(ticks: usize) -> Vec<Vec<[f32; 3]>> {
        let mut world = World::new();
        world.init_resource::<SimTime>();
        world.init_resource::<Assets<Mesh>>();
        let start = DVec3::new(1.0, 1.0, 1.0);
        let chunk = new_chunk(
            &mut world.resource_mut::<Assets<Mesh>>(),
            start.as_vec3(),
            [1.0; 4],
        );
        let trajectory = world
            .spawn(Trajectory {
                state: start,
                slow: Color::BLACK,
                fast: Color::WHITE,
                material: Handle::default(),
                active_chunk: chunk.clone(),
                vertices_in_chunk: 1,
                last_point: start.as_vec3(),
            })
            .id();
        world.spawn((Mesh3d(chunk), ChildOf(trajectory)));
        for _ in 0..ticks {
            world.run_system_once(integrate).unwrap();
        }
        // Children keep their spawn order: oldest chunk first.
        let chunks = world.get::<Children>(trajectory).unwrap().to_vec();
        chunks
            .into_iter()
            .map(|chunk| {
                let handle = &world.get::<Mesh3d>(chunk).unwrap().0;
                let mesh = world.resource::<Assets<Mesh>>().get(handle).unwrap();
                match mesh.attribute(Mesh::ATTRIBUTE_POSITION) {
                    Some(VertexAttributeValues::Float32x3(positions)) => {
                        positions.clone()
                    }
                    _ => panic!("chunk without positions"),
                }
            })
            .collect()
    }

    #[test]
    fn chunks_fill_up_and_stay_continuous() {
        let ticks = 400; // 4800 new vertices: two full chunks and a partial one
        let chunks = integrate_chunks(ticks);
        assert_eq!(chunks.len(), 3);
        assert_eq!(chunks[0].len(), CHUNK_SIZE);
        assert_eq!(chunks[1].len(), CHUNK_SIZE);
        // Each chunk after the first repeats the previous chunk's last point.
        for pair in chunks.windows(2) {
            assert_eq!(pair[1][0], pair[0][CHUNK_SIZE - 1]);
        }
        let total: usize = chunks.iter().map(Vec::len).sum();
        assert_eq!(total, 1 + ticks * STEPS_PER_TICK + chunks.len() - 1);
    }

    #[test]
    fn chunks_match_a_plain_integration() {
        let chunks = integrate_chunks(200);
        let strip: Vec<[f32; 3]> = chunks
            .iter()
            .enumerate()
            .flat_map(|(i, chunk)| chunk.iter().skip(usize::from(i > 0)).copied())
            .collect();
        let mut p = DVec3::new(1.0, 1.0, 1.0);
        let mut expected = vec![p.as_vec3().to_array()];
        for _ in 0..200 * STEPS_PER_TICK {
            p = rk4_step(p, DT);
            expected.push(p.as_vec3().to_array());
        }
        assert_eq!(strip, expected);
    }
}
