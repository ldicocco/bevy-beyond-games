// harness: window frame=600
//! Frame times of an operator panel, to measure on the board you will
//! install before you plan around one.
//!
//! Two views, one after the other: a 2D panel (the line's five stations as
//! tiles with their state, a trend of 300 points, text), and a 3D view of
//! the same stations (lit boxes on a floor, with shadows, and parts moving
//! between them). Each runs for 300 frames after 120 to warm up (Bevy
//! compiles its render pipelines in the background during the first ones),
//! with vsync, as an operator would see it: a panel that keeps up shows a
//! frame every refresh, and the frames that took longer are the ones that
//! count. Then the program prints both views' numbers and exits.
//!
//! Needs the crate's `panel` feature, which adds rendering to the slim Bevy:
//! `cargo run -p ch16-raspberry-pi --example ch16_panel_bench --features panel`
//!
//! Options: `--size WIDTHxHEIGHT` (physical pixels, default 800x480, the
//! Raspberry Pi Touch Display's), `--no-vsync` (frames as fast as they can
//! be made, where the window system allows it).

use std::collections::VecDeque;
use std::time::Instant;

use bevy::prelude::*;
use bevy::window::{PresentMode, WindowResolution};

const WARM_UP: u32 = 120;
const MEASURED: u32 = 300;
/// A frame that took longer than this missed a 60 Hz refresh.
const LATE_MS: f64 = 25.0;
const STATIONS: [&str; 5] = ["Saw", "Mill", "Drill", "Wash", "Inspect"];

#[derive(States, Default, Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum View {
    #[default]
    Panel2d,
    Scene3d,
}

// ANCHOR: frame_times
/// The time between one frame and the next, measured on the wall clock.
#[derive(Resource, Default)]
struct FrameTimes {
    last: Option<Instant>,
    frames: u32,
    samples_ms: Vec<f64>,
    results: Vec<(View, Stats)>,
}

struct Stats {
    mean_ms: f64,
    p95_ms: f64,
    worst_ms: f64,
    late: usize,
}

impl Stats {
    fn of(samples: &mut [f64]) -> Self {
        samples.sort_by(f64::total_cmp);
        let n = samples.len();
        Self {
            mean_ms: samples.iter().sum::<f64>() / n as f64,
            p95_ms: samples[(n * 95 / 100).min(n - 1)],
            worst_ms: samples[n - 1],
            late: samples.iter().filter(|&&ms| ms > LATE_MS).count(),
        }
    }
}

/// Runs first in every frame: one sample per frame, after the warm-up.
fn measure(
    mut times: ResMut<FrameTimes>,
    view: Res<State<View>>,
    mut next: ResMut<NextState<View>>,
    mut exit: MessageWriter<AppExit>,
) {
    let now = Instant::now();
    if let Some(last) = times.last.replace(now) {
        times.frames += 1;
        if times.frames > WARM_UP {
            let ms = (now - last).as_secs_f64() * 1e3;
            times.samples_ms.push(ms);
        }
    }
    if times.frames == WARM_UP + MEASURED {
        let stats = Stats::of(&mut times.samples_ms);
        times.results.push((*view.get(), stats));
        times.samples_ms.clear();
        times.frames = 0;
        match view.get() {
            View::Panel2d => next.set(View::Scene3d),
            View::Scene3d => {
                print_results(&times.results);
                exit.write(AppExit::Success);
            }
        }
    }
}
// ANCHOR_END: frame_times

fn print_results(results: &[(View, Stats)]) {
    for (view, s) in results {
        println!(
            "{:<8} mean {:6.2} ms ({:3.0} fps)  p95 {:6.2} ms  worst {:6.2} ms  late {}/{}",
            format!("{view:?}"),
            s.mean_ms,
            1000.0 / s.mean_ms,
            s.p95_ms,
            s.worst_ms,
            s.late,
            MEASURED
        );
    }
}

/// Marks the tiles whose color shows a station's state.
#[derive(Component)]
struct Tile(usize);

/// The trend: the last 300 values, one per frame, drawn with gizmos.
#[derive(Resource, Default)]
struct Trend(VecDeque<f32>);

// ANCHOR: panel_2d
fn spawn_panel(mut commands: Commands) {
    commands.spawn((Camera2d, DespawnOnExit(View::Panel2d)));
    let tiles: Vec<Entity> = STATIONS
        .iter()
        .enumerate()
        .map(|(i, name)| {
            commands
                .spawn((
                    Node {
                        width: px(130),
                        height: px(70),
                        margin: UiRect::all(px(6)),
                        justify_content: JustifyContent::Center,
                        align_items: AlignItems::Center,
                        ..default()
                    },
                    BackgroundColor(Color::srgb(0.2, 0.5, 0.3)),
                    Tile(i),
                    children![(Text::new(*name), TextFont::from_font_size(20.0))],
                ))
                .id()
        })
        .collect();
    commands
        .spawn((
            Node {
                flex_wrap: FlexWrap::Wrap,
                padding: UiRect::all(px(8)),
                ..default()
            },
            DespawnOnExit(View::Panel2d),
        ))
        .add_children(&tiles);
}

/// Every frame the stations change state and the trend gets a point, so
/// that the panel redraws what a live panel would.
fn update_panel(
    mut tiles: Query<(&Tile, &mut BackgroundColor)>,
    mut trend: ResMut<Trend>,
    times: Res<FrameTimes>,
    mut gizmos: Gizmos,
    window: Single<&Window>,
) {
    let f = times.frames as f32;
    for (Tile(i), mut color) in &mut tiles {
        let working = ((f / 20.0 + *i as f32).sin()) > -0.6;
        color.0 = if working {
            Color::srgb(0.2, 0.5, 0.3)
        } else {
            Color::srgb(0.7, 0.5, 0.1)
        };
    }
    trend
        .0
        .push_back((f / 9.0).sin() * 0.6 + (f / 3.7).cos() * 0.2);
    if trend.0.len() > 300 {
        trend.0.pop_front();
    }
    let (w, h) = (window.width(), window.height());
    let points = trend.0.iter().enumerate().map(|(i, v)| {
        Vec2::new(
            -w / 2.0 + 10.0 + i as f32 * (w - 20.0) / 300.0,
            -h / 4.0 + v * h / 6.0,
        )
    });
    gizmos.linestrip_2d(points, Color::srgb(0.9, 0.8, 0.2));
}
// ANCHOR_END: panel_2d

/// Marks the parts that travel along the line.
#[derive(Component)]
struct Part(f32);

// ANCHOR: scene_3d
fn spawn_scene(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let scoped = DespawnOnExit(View::Scene3d);
    commands.spawn((
        Camera3d::default(),
        Transform::from_xyz(0.0, 12.0, 25.0)
            .looking_at(Vec3::new(0.0, 0.0, 1.0), Vec3::Y),
        scoped.clone(),
    ));
    commands.spawn((
        DirectionalLight {
            shadow_maps_enabled: true,
            ..default()
        },
        Transform::from_xyz(4.0, 10.0, 6.0).looking_at(Vec3::ZERO, Vec3::Y),
        scoped.clone(),
    ));
    commands.spawn((
        Mesh3d(meshes.add(Plane3d::default().mesh().size(36.0, 12.0))),
        MeshMaterial3d(materials.add(Color::srgb(0.35, 0.35, 0.38))),
        scoped.clone(),
    ));
    let station = meshes.add(Cuboid::new(2.6, 1.8, 2.6));
    let steel = materials.add(Color::srgb(0.55, 0.6, 0.7));
    for i in 0..STATIONS.len() {
        commands.spawn((
            Mesh3d(station.clone()),
            MeshMaterial3d(steel.clone()),
            Transform::from_xyz(-14.0 + 7.0 * i as f32, 0.9, 0.0),
            scoped.clone(),
        ));
    }
    let part = meshes.add(Cuboid::new(0.4, 0.4, 0.4));
    let orange = materials.add(Color::srgb(0.9, 0.5, 0.1));
    for n in 0..24 {
        commands.spawn((
            Mesh3d(part.clone()),
            MeshMaterial3d(orange.clone()),
            Transform::default(),
            Part(n as f32 / 24.0),
            scoped.clone(),
        ));
    }
}

fn move_parts(mut parts: Query<(&mut Part, &mut Transform)>) {
    for (mut part, mut transform) in &mut parts {
        part.0 = (part.0 + 0.002) % 1.0;
        transform.translation = Vec3::new(-14.0 + 28.0 * part.0, 0.2, 2.2);
    }
}
// ANCHOR_END: scene_3d

fn main() -> AppExit {
    let mut size = (800, 480);
    let mut vsync = true;
    let mut args = std::env::args().skip(1);
    while let Some(flag) = args.next() {
        match flag.as_str() {
            "--no-vsync" => vsync = false,
            "--size" => {
                let value = args.next().expect("--size: WIDTHxHEIGHT");
                let (w, h) = value.split_once('x').expect("--size: WIDTHxHEIGHT");
                size = (w.parse().expect("width"), h.parse().expect("height"));
            }
            _ => panic!("unknown option {flag}"),
        }
    }
    // ANCHOR: window
    let window = Window {
        title: "ch16_panel_bench".into(),
        resolution: WindowResolution::new(size.0, size.1)
            .with_scale_factor_override(1.0),
        // With vsync a frame waits for the display's refresh; without it,
        // a frame starts as soon as the last one is done, if the window
        // system lets it (some pace frames anyway).
        present_mode: if vsync {
            PresentMode::AutoVsync
        } else {
            PresentMode::AutoNoVsync
        },
        ..default()
    };
    // ANCHOR_END: window
    App::new()
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(window),
            ..default()
        }))
        .init_state::<View>()
        .init_resource::<FrameTimes>()
        .init_resource::<Trend>()
        .add_systems(First, measure)
        .add_systems(OnEnter(View::Panel2d), spawn_panel)
        .add_systems(OnEnter(View::Scene3d), spawn_scene)
        .add_systems(Update, update_panel.run_if(in_state(View::Panel2d)))
        .add_systems(Update, move_parts.run_if(in_state(View::Scene3d)))
        .run()
}
