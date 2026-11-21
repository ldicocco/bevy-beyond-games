// harness: window frame=60
//! A 2D scatter plot with fitted trend lines, built from meshes and Text2d.
//!
//! Demonstrates: Camera2d with an orthographic projection and `ScalingMode::AutoMin`,
//! Mesh2d + ColorMaterial (circles, rectangles), 2D transforms (rotation about Z,
//! z-order), Text2d with a bundled font and `Anchor`, and mapping the cursor back
//! into the world with `Camera::viewport_to_world_2d`.
//!
//! Controls: move the mouse over the plot to inspect the nearest sample;
//! mouse wheel zooms.
//!
//! Run with: `cargo run --example ch18_scatter_2d`

use bevy::camera::ScalingMode;
use bevy::input::mouse::AccumulatedMouseScroll;
use bevy::prelude::*;
use bevy::sprite::Anchor;
use bevy::window::PrimaryWindow;
use chacha20::ChaCha8Rng;
use rand::{RngExt, SeedableRng};

// ANCHOR: plot_area
/// Maps data coordinates (degrees C, mm/s) to world coordinates.
#[derive(Resource)]
struct PlotArea {
    /// World position of the lower-left corner of the plot.
    origin: Vec2,
    /// World size of the plot.
    size: Vec2,
    x_range: (f32, f32),
    y_range: (f32, f32),
}

impl PlotArea {
    fn to_world(&self, data: Vec2) -> Vec2 {
        let tx = (data.x - self.x_range.0) / (self.x_range.1 - self.x_range.0);
        let ty = (data.y - self.y_range.0) / (self.y_range.1 - self.y_range.0);
        self.origin + Vec2::new(tx, ty) * self.size
    }
}
// ANCHOR_END: plot_area

/// One measured sample: spindle temperature and vibration level.
#[derive(Component, Clone, Copy)]
struct Sample {
    machine: usize,
    data: Vec2,
}

/// The ring that highlights the inspected sample, and its tooltip.
#[derive(Component)]
struct Highlight;
#[derive(Component)]
struct Tooltip;

const MACHINES: [(&str, Color); 2] = [
    ("M1 (new bearing)", Color::srgb(0.35, 0.65, 0.95)),
    ("M2 (worn bearing)", Color::srgb(0.98, 0.55, 0.25)),
];
const FONT: &str = "fonts/MonaSans-VariableFont.ttf";

// Z layers: background, grid, trend lines, points, highlight, text.
const Z_GRID: f32 = 0.0;
const Z_TREND: f32 = 1.0;
const Z_POINTS: f32 = 2.0;
const Z_HIGHLIGHT: f32 = 3.0;
const Z_TEXT: f32 = 4.0;

fn main() {
    App::new()
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: "ch18 - 2D scatter plot".into(),
                ..default()
            }),
            ..default()
        }))
        .insert_resource(ClearColor(Color::srgb(0.07, 0.08, 0.10)))
        .insert_resource(PlotArea {
            origin: Vec2::new(-420.0, -250.0),
            size: Vec2::new(880.0, 500.0),
            x_range: (30.0, 80.0),
            y_range: (0.0, 6.0),
        })
        .add_systems(Startup, (spawn_camera, spawn_axes, spawn_samples))
        .add_systems(Update, (zoom, inspect_nearest_sample))
        .run();
}

// ANCHOR: camera
fn spawn_camera(mut commands: Commands) {
    commands.spawn((
        Camera2d,
        // Whatever the window size, show at least 1150 x 720 world units:
        // the chart is laid out in this fixed "virtual canvas".
        Projection::Orthographic(OrthographicProjection {
            scaling_mode: ScalingMode::AutoMin {
                min_width: 1150.0,
                min_height: 720.0,
            },
            ..OrthographicProjection::default_2d()
        }),
    ));
}
// ANCHOR_END: camera

// ANCHOR: segment
/// A transform that stretches a 1x1 rectangle into a line segment from `a` to `b`.
fn segment(a: Vec2, b: Vec2, thickness: f32, z: f32) -> Transform {
    let delta = b - a;
    Transform {
        translation: ((a + b) / 2.0).extend(z),
        rotation: Quat::from_rotation_z(delta.to_angle()),
        scale: Vec3::new(delta.length(), thickness, 1.0),
    }
}
// ANCHOR_END: segment

// ANCHOR: axes
fn spawn_axes(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<ColorMaterial>>,
    plot: Res<PlotArea>,
    asset_server: Res<AssetServer>,
) {
    let unit_square = meshes.add(Rectangle::new(1.0, 1.0));
    let grid_color = materials.add(Color::srgb(0.20, 0.22, 0.26));
    let axis_color = materials.add(Color::srgb(0.65, 0.67, 0.72));
    let font = TextFont {
        font: FontSource::Handle(asset_server.load(FONT)),
        font_size: FontSize::Px(18.0),
        ..default()
    };
    let label_color = TextColor(Color::srgb(0.75, 0.77, 0.82));

    // Vertical grid lines and x tick labels every 10 degrees.
    for i in 0..=5 {
        let x = 30.0 + 10.0 * i as f32;
        let bottom = plot.to_world(Vec2::new(x, 0.0));
        let top = plot.to_world(Vec2::new(x, 6.0));
        commands.spawn((
            Mesh2d(unit_square.clone()),
            MeshMaterial2d(grid_color.clone()),
            segment(bottom, top, 1.5, Z_GRID),
        ));
        commands.spawn((
            Text2d::new(format!("{x:.0}")),
            font.clone(),
            label_color,
            Anchor::TOP_CENTER, // the text hangs below its position
            Transform::from_translation((bottom - Vec2::Y * 10.0).extend(Z_TEXT)),
        ));
    }
    // Horizontal grid lines and y tick labels every 1 mm/s.
    for i in 0..=6 {
        let y = i as f32;
        let left = plot.to_world(Vec2::new(30.0, y));
        let right = plot.to_world(Vec2::new(80.0, y));
        commands.spawn((
            Mesh2d(unit_square.clone()),
            MeshMaterial2d(grid_color.clone()),
            segment(left, right, 1.5, Z_GRID),
        ));
        commands.spawn((
            Text2d::new(format!("{y:.0}")),
            font.clone(),
            label_color,
            Anchor::CENTER_RIGHT, // the text ends at its position
            Transform::from_translation((left - Vec2::X * 12.0).extend(Z_TEXT)),
        ));
    }
    // The two axes on top of the grid.
    let corner = plot.origin;
    for end in [
        corner + Vec2::X * plot.size.x,
        corner + Vec2::Y * plot.size.y,
    ] {
        commands.spawn((
            Mesh2d(unit_square.clone()),
            MeshMaterial2d(axis_color.clone()),
            segment(corner, end, 2.5, Z_GRID + 0.5),
        ));
    }

    // Axis titles. The y title is rotated a quarter turn about Z.
    let title_font = font.clone().with_font_size(FontSize::Px(20.0));
    commands.spawn((
        Text2d::new("Spindle temperature (°C)"),
        title_font.clone(),
        label_color,
        Transform::from_translation(
            (plot.origin + Vec2::new(plot.size.x / 2.0, -55.0)).extend(Z_TEXT),
        ),
    ));
    commands.spawn((
        Text2d::new("Vibration RMS (mm/s)"),
        title_font.clone(),
        label_color,
        Transform::from_translation(
            (plot.origin + Vec2::new(-65.0, plot.size.y / 2.0)).extend(Z_TEXT),
        )
        .with_rotation(Quat::from_rotation_z(std::f32::consts::FRAC_PI_2)),
    ));
    commands.spawn((
        Text2d::new("Bearing wear shows up as vibration rising with temperature"),
        title_font.with_font_size(FontSize::Px(24.0)),
        TextColor(Color::WHITE),
        Transform::from_translation(
            (plot.origin + Vec2::new(plot.size.x / 2.0, plot.size.y + 45.0))
                .extend(Z_TEXT),
        ),
    ));
}
// ANCHOR_END: axes

/// A normally distributed random number (Box-Muller transform).
fn gaussian(rng: &mut ChaCha8Rng, mean: f32, std_dev: f32) -> f32 {
    let u1: f32 = rng.random::<f32>().max(1e-7);
    let u2: f32 = rng.random();
    mean + std_dev * (-2.0 * u1.ln()).sqrt() * (std::f32::consts::TAU * u2).cos()
}

/// Least-squares fit y = a + b x.
fn fit_line(points: &[Vec2]) -> (f32, f32) {
    let n = points.len() as f32;
    let mean = points.iter().copied().sum::<Vec2>() / n;
    let (mut sxy, mut sxx) = (0.0, 0.0);
    for p in points {
        sxy += (p.x - mean.x) * (p.y - mean.y);
        sxx += (p.x - mean.x) * (p.x - mean.x);
    }
    let b = sxy / sxx;
    (mean.y - b * mean.x, b)
}

// ANCHOR: samples
fn spawn_samples(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<ColorMaterial>>,
    plot: Res<PlotArea>,
    asset_server: Res<AssetServer>,
) {
    let mut rng = ChaCha8Rng::seed_from_u64(7);
    let dot = meshes.add(Circle::new(5.0));
    let unit_square = meshes.add(Rectangle::new(1.0, 1.0));

    for (machine, (name, color)) in MACHINES.iter().enumerate() {
        // Semi-transparent dots make overlapping clusters readable.
        let dot_material = materials.add(ColorMaterial {
            color: color.with_alpha(0.75),
            alpha_mode: bevy::sprite_render::AlphaMode2d::Blend,
            ..default()
        });
        // Synthetic data: the worn bearing runs hotter and vibrates more per degree.
        let (t_mean, t_std, slope, offset) = match machine {
            0 => (47.0, 5.0, 0.035, 0.3),
            _ => (60.0, 6.0, 0.085, -1.6),
        };
        let mut points = Vec::new();
        for _ in 0..120 {
            let t = gaussian(&mut rng, t_mean, t_std);
            let v = (offset + slope * t + gaussian(&mut rng, 0.0, 0.25)).max(0.05);
            points.push(Vec2::new(t, v));
            commands.spawn((
                Sample {
                    machine,
                    data: Vec2::new(t, v),
                },
                Mesh2d(dot.clone()),
                MeshMaterial2d(dot_material.clone()),
                Transform::from_translation(
                    plot.to_world(Vec2::new(t, v)).extend(Z_POINTS),
                ),
            ));
        }

        // The fitted trend line, clipped to the data's temperature span.
        let (a, b) = fit_line(&points);
        let x0 = points.iter().map(|p| p.x).fold(f32::MAX, f32::min);
        let x1 = points.iter().map(|p| p.x).fold(f32::MIN, f32::max);
        let start = plot.to_world(Vec2::new(x0, a + b * x0));
        let end = plot.to_world(Vec2::new(x1, a + b * x1));
        commands.spawn((
            Mesh2d(unit_square.clone()),
            MeshMaterial2d(materials.add(*color)),
            segment(start, end, 3.0, Z_TREND),
        ));

        // Legend entry in the top-left corner of the plot.
        let legend =
            plot.origin + Vec2::new(25.0, plot.size.y - 25.0 - 30.0 * machine as f32);
        commands.spawn((
            Mesh2d(dot.clone()),
            MeshMaterial2d(materials.add(*color)),
            Transform::from_translation(legend.extend(Z_POINTS)),
        ));
        commands.spawn((
            Text2d::new(format!("{name}: {b:.3} mm/s per °C")),
            TextFont {
                font: FontSource::Handle(asset_server.load(FONT)),
                font_size: FontSize::Px(18.0),
                ..default()
            },
            Anchor::CENTER_LEFT,
            Transform::from_translation((legend + Vec2::X * 15.0).extend(Z_TEXT)),
        ));
    }

    // Highlight ring and tooltip, positioned by `inspect_nearest_sample`.
    commands.spawn((
        Highlight,
        Mesh2d(meshes.add(Annulus::new(8.0, 10.5))),
        MeshMaterial2d(materials.add(Color::WHITE)),
        Transform::from_xyz(0.0, 0.0, Z_HIGHLIGHT),
    ));
    commands.spawn((
        Tooltip,
        Text2d::default(),
        TextFont {
            font: FontSource::Handle(asset_server.load(FONT)),
            font_size: FontSize::Px(17.0),
            ..default()
        },
        Anchor::BOTTOM_LEFT,
        Transform::from_xyz(0.0, 0.0, Z_TEXT),
    ));
}
// ANCHOR_END: samples

// ANCHOR: inspect
/// Finds the sample nearest to the cursor (or the most extreme one when the
/// cursor is outside the window) and moves the highlight and tooltip there.
fn inspect_nearest_sample(
    window: Single<&Window, With<PrimaryWindow>>,
    camera: Single<(&Camera, &GlobalTransform)>,
    samples: Query<(&Sample, &Transform), Without<Highlight>>,
    mut highlight: Single<&mut Transform, (With<Highlight>, Without<Tooltip>)>,
    mut tooltip: Single<
        (&mut Text2d, &mut Transform),
        (With<Tooltip>, Without<Sample>),
    >,
) {
    let (camera, camera_transform) = *camera;
    // Window (logical pixels, origin top-left) -> world (origin center, Y up).
    let cursor_world = window
        .cursor_position()
        .and_then(|cursor| camera.viewport_to_world_2d(camera_transform, cursor).ok());

    let nearest = match cursor_world {
        Some(cursor) => samples.iter().min_by(|(_, a), (_, b)| {
            let da = a.translation.truncate().distance_squared(cursor);
            let db = b.translation.truncate().distance_squared(cursor);
            da.total_cmp(&db)
        }),
        None => samples
            .iter()
            .max_by(|(a, _), (b, _)| a.data.y.total_cmp(&b.data.y)),
    };
    let Some((sample, sample_transform)) = nearest else {
        return;
    };

    let position = sample_transform.translation.truncate();
    highlight.translation = position.extend(Z_HIGHLIGHT);
    let (text, transform) = &mut *tooltip;
    text.0 = format!(
        "{}\n{:.1} °C, {:.2} mm/s",
        MACHINES[sample.machine].0, sample.data.x, sample.data.y
    );
    transform.translation = (position + Vec2::new(12.0, 10.0)).extend(Z_TEXT);
}
// ANCHOR_END: inspect

// ANCHOR: zoom
/// Mouse wheel zoom: scale the orthographic projection (smaller = closer).
fn zoom(
    scroll: Res<AccumulatedMouseScroll>,
    mut projection: Single<&mut Projection, With<Camera2d>>,
) {
    if scroll.delta.y == 0.0 {
        return;
    }
    if let Projection::Orthographic(ortho) = &mut **projection {
        ortho.scale =
            (ortho.scale * (1.0 - 0.1 * scroll.delta.y.signum())).clamp(0.25, 2.0);
    }
}
// ANCHOR_END: zoom

#[cfg(test)]
mod tests {
    use super::*;

    fn plot() -> PlotArea {
        PlotArea {
            origin: Vec2::new(-420.0, -250.0),
            size: Vec2::new(880.0, 500.0),
            x_range: (30.0, 80.0),
            y_range: (0.0, 6.0),
        }
    }

    #[test]
    fn plot_area_maps_the_data_range_onto_the_plot_rectangle() {
        let plot = plot();
        assert_eq!(plot.to_world(Vec2::new(30.0, 0.0)), plot.origin);
        assert_eq!(plot.to_world(Vec2::new(80.0, 6.0)), plot.origin + plot.size);
        assert_eq!(plot.to_world(Vec2::new(55.0, 3.0)), Vec2::new(20.0, 0.0));
    }

    #[test]
    fn segment_stretches_the_unit_square_from_a_to_b() {
        let (a, b) = (Vec2::new(-3.0, 1.0), Vec2::new(5.0, 7.0));
        let transform = segment(a, b, 2.0, 4.0);
        assert_eq!(transform.scale, Vec3::new(10.0, 2.0, 1.0));
        assert_eq!(transform.translation, Vec3::new(1.0, 4.0, 4.0));
        // The unit square's right and left edge centers land on b and a.
        let right = transform.transform_point(Vec3::new(0.5, 0.0, 0.0));
        let left = transform.transform_point(Vec3::new(-0.5, 0.0, 0.0));
        assert!(right.truncate().abs_diff_eq(b, 1e-4), "{right}");
        assert!(left.truncate().abs_diff_eq(a, 1e-4), "{left}");
    }

    #[test]
    fn fit_line_recovers_an_exact_line() {
        let points: Vec<Vec2> = (0..10)
            .map(|i| {
                let x = 30.0 + 5.0 * i as f32;
                Vec2::new(x, 0.3 + 0.035 * x)
            })
            .collect();
        let (a, b) = fit_line(&points);
        assert!((a - 0.3).abs() < 1e-4, "intercept {a}");
        assert!((b - 0.035).abs() < 1e-6, "slope {b}");
    }

    #[test]
    fn fit_line_balances_symmetric_noise() {
        // Points alternately 1 above and 1 below y = 2x: the fit ignores them.
        let points = [
            Vec2::new(0.0, 1.0),
            Vec2::new(0.0, -1.0),
            Vec2::new(4.0, 9.0),
            Vec2::new(4.0, 7.0),
        ];
        assert_eq!(fit_line(&points), (0.0, 2.0));
    }

    #[test]
    fn gaussian_is_reproducible_and_roughly_normal() {
        let draw = |seed| {
            let mut rng = ChaCha8Rng::seed_from_u64(seed);
            (0..4000)
                .map(|_| gaussian(&mut rng, 60.0, 6.0))
                .collect::<Vec<f32>>()
        };
        let samples = draw(7);
        assert_eq!(samples, draw(7), "same seed, same samples");
        let n = samples.len() as f32;
        let mean = samples.iter().sum::<f32>() / n;
        let variance = samples.iter().map(|s| (s - mean).powi(2)).sum::<f32>() / n;
        assert!((mean - 60.0).abs() < 0.5, "mean {mean}");
        assert!(
            (variance.sqrt() - 6.0).abs() < 0.5,
            "std dev {}",
            variance.sqrt()
        );
    }
}
