// harness: window frame=120
//! An instrument panel for five stations, drawn twice: on the left with
//! `bevy_vector_shapes`, on the right with Bevy's gizmos. Each station has
//! an arc gauge for its utilization and a bar for its buffer; the Wash, in
//! alarm, has a ring that pulses around its gauge. Nothing here is an
//! entity: both sides are drawn again every frame.
//!
//! Run with: `cargo run -p ch08-shapes --example ch08_gauges`

use std::f32::consts::{FRAC_PI_4, PI, TAU};

use bevy::prelude::*;
use bevy_vector_shapes::prelude::*;

fn main() {
    App::new()
        .add_plugins((
            DefaultPlugins.set(WindowPlugin {
                primary_window: Some(Window {
                    title: "Gauges: bevy_vector_shapes and gizmos".into(),
                    resolution: (1280, 720).into(),
                    ..default()
                }),
                ..default()
            }),
            // The 2D pipeline only: this panel has no 3D camera.
            Shape2dPlugin::default(),
        ))
        .insert_resource(ClearColor(Color::srgb(0.10, 0.11, 0.13)))
        .add_systems(Startup, setup)
        .add_systems(Update, (draw_with_painter, draw_with_gizmos))
        .run();
}

const NAMES: [&str; 5] = ["Saw", "Mill", "Drill", "Wash", "Inspect"];
const RADIUS: f32 = 38.0;
const ROW: f32 = 118.0;
const TRACK: Color = Color::srgb(0.25, 0.27, 0.31);
const ALARM: Color = Color::srgb(0.95, 0.20, 0.15);

/// What the panel shows, from the time: utilization and buffer filling,
/// both from 0 to 1, and which station is in alarm.
fn reading(station: usize, t: f32) -> (f32, f32, bool) {
    let i = station as f32;
    let utilization = 0.55 + 0.40 * (0.35 * t + 1.3 * i).sin();
    let buffer = 0.5 + 0.45 * (0.22 * t + 2.1 * i).cos();
    (utilization, buffer, NAMES[station] == "Wash")
}

fn value_color(utilization: f32) -> Color {
    Color::srgb(0.30, 0.55, 0.95).mix(&Color::srgb(0.30, 0.80, 0.55), utilization)
}

/// Where station `i`'s gauge stands, on the side whose center is `x`.
fn gauge_at(x: f32, i: usize) -> Vec2 {
    Vec2::new(x - 120.0, 236.0 - i as f32 * ROW)
}

fn setup(mut commands: Commands) {
    commands.spawn((Camera2d, Msaa::Sample4));
    for (x, title) in [(-320.0, "bevy_vector_shapes"), (320.0, "gizmos")] {
        commands.spawn((
            Text2d::new(title),
            TextFont::from_font_size(22.0),
            Transform::from_xyz(x, 322.0, 0.0),
        ));
        for (i, name) in NAMES.iter().enumerate() {
            let at = gauge_at(x, i);
            commands.spawn((
                Text2d::new(*name),
                TextFont::from_font_size(16.0),
                Transform::from_translation((at + Vec2::new(150.0, 22.0)).extend(0.0)),
            ));
        }
    }
}

// ANCHOR: painter
/// The painter keeps its settings between calls, like a pen: set the color,
/// thickness and position, then draw. Arcs are filled bands, antialiased in
/// the fragment shader; angles run clockwise from straight up.
fn draw_with_painter(time: Res<Time>, mut painter: ShapePainter) {
    let t = time.elapsed_secs();
    let sweep = 1.5 * PI;
    for station in 0..NAMES.len() {
        let (utilization, buffer, alarm) = reading(station, t);
        let at = gauge_at(-320.0, station);
        painter.reset();
        painter.set_translation(at.extend(0.0));
        painter.hollow = true;
        painter.thickness = 9.0;
        painter.cap = Cap::Round;
        painter.set_color(TRACK);
        painter.arc(RADIUS, -0.75 * PI, 0.75 * PI);
        painter.set_color(value_color(utilization));
        painter.arc(RADIUS, -0.75 * PI, -0.75 * PI + sweep * utilization);
        if alarm {
            // Twice a second: the ring grows and fades.
            let pulse = (TAU * 2.0 * t).sin() * 0.5 + 0.5;
            painter.thickness = 3.0;
            painter.set_color(ALARM.with_alpha(1.0 - 0.7 * pulse));
            painter.circle(RADIUS + 12.0 + 8.0 * pulse);
        }
        // The buffer: a frame and a bar, left aligned.
        painter.hollow = false;
        painter.corner_radii = Vec4::splat(3.0);
        painter.set_translation((at + Vec2::new(150.0, -8.0)).extend(0.0));
        painter.set_color(TRACK);
        painter.rect(Vec2::new(160.0, 14.0));
        painter.set_color(Color::srgb(0.85, 0.62, 0.30));
        let width = 160.0 * buffer;
        painter.translate(Vec3::new((width - 160.0) / 2.0, 0.0, 0.1));
        painter.rect(Vec2::new(width, 14.0));
    }
}
// ANCHOR_END: painter

// ANCHOR: gizmos
/// The same panel with gizmos: lines only, so a band is drawn as its
/// outline, and a bar as a frame with a line across it.
fn draw_with_gizmos(time: Res<Time>, mut gizmos: Gizmos) {
    let t = time.elapsed_secs();
    let sweep = 1.5 * PI;
    for station in 0..NAMES.len() {
        let (utilization, buffer, alarm) = reading(station, t);
        let at = gauge_at(320.0, station);
        // Gizmo arcs start at +Y and run counterclockwise: the empty end of
        // the gauge is at 135 degrees, the value runs clockwise from there.
        let start = 3.0 * FRAC_PI_4 - sweep;
        gizmos
            .arc_2d(
                Isometry2d::new(at, Rot2::radians(start)),
                sweep,
                RADIUS,
                TRACK,
            )
            .resolution(64);
        let value = sweep * utilization;
        let from = Rot2::radians(3.0 * FRAC_PI_4 - value);
        for r in [RADIUS - 4.0, RADIUS, RADIUS + 4.0] {
            gizmos
                .arc_2d(
                    Isometry2d::new(at, from),
                    value,
                    r,
                    value_color(utilization),
                )
                .resolution(64);
        }
        if alarm {
            let pulse = (TAU * 2.0 * t).sin() * 0.5 + 0.5;
            gizmos
                .circle_2d(
                    at,
                    RADIUS + 12.0 + 8.0 * pulse,
                    ALARM.with_alpha(1.0 - 0.7 * pulse),
                )
                .resolution(64);
        }
        let bar = at + Vec2::new(150.0, -8.0);
        gizmos.rect_2d(bar, Vec2::new(160.0, 14.0), TRACK);
        let left = bar.x - 80.0;
        let end = left + 160.0 * buffer;
        gizmos.line_2d(
            Vec2::new(left, bar.y),
            Vec2::new(end, bar.y),
            Color::srgb(0.85, 0.62, 0.30),
        );
    }
}
// ANCHOR_END: gizmos
