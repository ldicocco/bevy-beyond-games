// harness: window frame=180
//! A live three-channel "oscilloscope" for machine sensors, drawn with 2D gizmos.
//!
//! Demonstrates: the `Gizmos` system parameter in 2D (`linestrip_2d`, `rect_2d`,
//! `grid_2d`, `line_2d`, `text_2d`), custom gizmo config groups with their own
//! line width/style, toggling a group at runtime, ring buffers filled in
//! `FixedUpdate`, and auto-scaled axes with "nice" tick values.
//!
//! Controls: [Space] pause/resume acquisition, [G] toggle the grid layer.
//!
//! Run with: `cargo run --example ch19_oscilloscope`

use bevy::camera::ScalingMode;
use bevy::prelude::*;
use chacha20::ChaCha8Rng;
use rand::{RngExt, SeedableRng};

const SAMPLE_RATE_HZ: f64 = 100.0;
const WINDOW_SECONDS: usize = 10;
const CAPACITY: usize = WINDOW_SECONDS * SAMPLE_RATE_HZ as usize;

// ANCHOR: ring_buffer
/// A fixed-capacity ring buffer: pushing into a full buffer overwrites the
/// oldest sample, so memory use is constant however long the app runs.
struct RingBuffer {
    samples: Vec<f32>,
    head: usize, // index where the next sample goes
    len: usize,
}

impl RingBuffer {
    fn new(capacity: usize) -> Self {
        Self {
            samples: vec![0.0; capacity],
            head: 0,
            len: 0,
        }
    }

    fn push(&mut self, value: f32) {
        let capacity = self.samples.len();
        self.samples[self.head] = value;
        self.head = (self.head + 1) % capacity;
        self.len = (self.len + 1).min(capacity);
    }

    /// Samples from oldest to newest.
    fn iter(&self) -> impl Iterator<Item = f32> + '_ {
        let capacity = self.samples.len();
        let start = (self.head + capacity - self.len) % capacity;
        (0..self.len).map(move |i| self.samples[(start + i) % capacity])
    }

    fn latest(&self) -> Option<f32> {
        (self.len > 0).then(|| {
            self.samples[(self.head + self.samples.len() - 1) % self.samples.len()]
        })
    }
}
// ANCHOR_END: ring_buffer

// ANCHOR: scope_resource
struct Channel {
    name: &'static str,
    unit: &'static str,
    color: Color,
    buffer: RingBuffer,
    /// The displayed y range; follows the data smoothly (auto-scale).
    view: (f32, f32),
}

#[derive(Resource)]
struct Scope {
    channels: Vec<Channel>,
    rng: ChaCha8Rng,
}
// ANCHOR_END: scope_resource

// ANCHOR: config_groups
/// Thin dashed lines for the measurement grid.
#[derive(Default, Reflect, GizmoConfigGroup)]
struct GridGizmos;

/// Thicker, round-jointed lines for the signal traces.
#[derive(Default, Reflect, GizmoConfigGroup)]
struct TraceGizmos;

/// Stroke-font text for ticks, names and readouts.
#[derive(Default, Reflect, GizmoConfigGroup)]
struct LabelGizmos;
// ANCHOR_END: config_groups

/// Screen layout, in world units of the 1280 x 720 virtual canvas.
const PLOT_LEFT: f32 = -560.0;
const PLOT_RIGHT: f32 = 345.0;
const PANEL_HEIGHT: f32 = 170.0;
const PANEL_TOPS: [f32; 3] = [282.0, 66.0, -150.0];
const TEXT_COLOR: Color = Color::srgb(0.78, 0.80, 0.85);

fn main() {
    App::new()
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: "ch19 - oscilloscope".into(),
                ..default()
            }),
            ..default()
        }))
        .insert_resource(ClearColor(Color::srgb(0.04, 0.05, 0.06)))
        // ANCHOR: register_groups
        .insert_gizmo_config(
            GridGizmos,
            GizmoConfig {
                line: GizmoLineConfig {
                    width: 1.0,
                    style: GizmoLineStyle::Dashed {
                        gap_scale: 4.0,
                        line_scale: 4.0,
                    },
                    ..default()
                },
                ..default()
            },
        )
        .insert_gizmo_config(
            TraceGizmos,
            GizmoConfig {
                line: GizmoLineConfig {
                    width: 2.0,
                    joints: GizmoLineJoint::Round(4),
                    ..default()
                },
                ..default()
            },
        )
        .insert_gizmo_config(
            LabelGizmos,
            GizmoConfig {
                line: GizmoLineConfig {
                    width: 1.3,
                    ..default()
                },
                ..default()
            },
        )
        // ANCHOR_END: register_groups
        // Sample the sensors at a fixed 100 Hz, independent of the frame rate.
        .insert_resource(Time::<Fixed>::from_hz(SAMPLE_RATE_HZ))
        .insert_resource(new_scope())
        .add_systems(Startup, spawn_camera)
        .add_systems(FixedUpdate, acquire)
        .add_systems(Update, (handle_keys, autoscale, draw_scope).chain())
        .run();
}

fn spawn_camera(mut commands: Commands) {
    commands.spawn((
        Camera2d,
        Projection::Orthographic(OrthographicProjection {
            scaling_mode: ScalingMode::AutoMin {
                min_width: 1280.0,
                min_height: 720.0,
            },
            ..OrthographicProjection::default_2d()
        }),
    ));
}

// ANCHOR: signals
/// Synthetic sensor signals for channel `index` at time `t` (seconds).
fn sensor_value(index: usize, t: f64, rng: &mut ChaCha8Rng) -> f32 {
    use std::f64::consts::TAU;
    let noise = rng.random::<f64>() - 0.5;
    let value = match index {
        // Motor current: periodic load cycle (a step every 8 s) plus ripple.
        0 => {
            let load = if t.rem_euclid(8.0) < 3.0 { 6.0 } else { 0.0 };
            14.0 + load + 1.2 * (TAU * 0.7 * t).sin() + 0.6 * noise
        }
        // Vibration: a 2.3 Hz oscillation whose amplitude slowly breathes.
        1 => {
            let envelope = 1.0 + 0.6 * (TAU * 0.12 * t).sin();
            1.5 * envelope * (TAU * 2.3 * t).sin() + 0.25 * noise
        }
        // Bearing temperature: slow drifts (periods 20 s and 2 min) of a degree or
        // two; tiny compared to its offset.
        _ => {
            let drift = 0.8 * (TAU * 0.05 * t).sin() + (TAU * t / 120.0).sin();
            61.0 + drift + 0.08 * noise
        }
    };
    value as f32
}

fn new_scope() -> Scope {
    let specs = [
        ("Motor current", "A", Color::srgb(1.0, 0.80, 0.25)),
        ("Vibration", "mm/s", Color::srgb(0.35, 0.90, 0.55)),
        ("Bearing temperature", "C", Color::srgb(0.40, 0.70, 1.0)),
    ];
    let mut scope = Scope {
        channels: specs
            .iter()
            .map(|&(name, unit, color)| Channel {
                name,
                unit,
                color,
                buffer: RingBuffer::new(CAPACITY),
                view: (0.0, 1.0),
            })
            .collect(),
        rng: ChaCha8Rng::seed_from_u64(3),
    };
    // Pre-fill one window of history (t in [-10 s, 0 s)) so the plot starts full.
    for step in 0..CAPACITY {
        let t = (step as f64 - CAPACITY as f64) / SAMPLE_RATE_HZ;
        acquire_at(&mut scope, t);
    }
    for channel in &mut scope.channels {
        channel.view = target_range(&channel.buffer);
    }
    scope
}

fn acquire_at(scope: &mut Scope, t: f64) {
    let Scope { channels, rng } = scope;
    for (index, channel) in channels.iter_mut().enumerate() {
        channel.buffer.push(sensor_value(index, t, rng));
    }
}

/// Runs in `FixedUpdate`, so `Time` here is `Time<Fixed>`: exactly 10 ms per run.
fn acquire(time: Res<Time>, mut scope: ResMut<Scope>) {
    acquire_at(&mut scope, time.elapsed_secs_f64());
}
// ANCHOR_END: signals

// ANCHOR: autoscale
/// Data range of the buffer plus a 10% margin (never thinner than 0.1 units).
fn target_range(buffer: &RingBuffer) -> (f32, f32) {
    let (lo, hi) = buffer
        .iter()
        .fold((f32::MAX, f32::MIN), |(lo, hi), v| (lo.min(v), hi.max(v)));
    let margin = ((hi - lo) * 0.1).max(0.05);
    (lo - margin, hi + margin)
}

/// Eases each channel's view range toward its data range, so the axes glide
/// instead of jumping every time a new extreme value arrives.
fn autoscale(time: Res<Time>, mut scope: ResMut<Scope>) {
    let blend = 1.0 - (-3.0 * time.delta_secs()).exp();
    for channel in &mut scope.channels {
        let target = target_range(&channel.buffer);
        channel.view.0 += (target.0 - channel.view.0) * blend;
        channel.view.1 += (target.1 - channel.view.1) * blend;
    }
}

/// A "nice" tick spacing (1, 2 or 5 times a power of ten) giving about
/// `target_ticks` intervals over `span`.
fn nice_step(span: f32, target_ticks: f32) -> f32 {
    let raw = span / target_ticks;
    let magnitude = 10f32.powf(raw.log10().floor());
    let normalized = raw / magnitude;
    let nice = if normalized < 1.5 {
        1.0
    } else if normalized < 3.0 {
        2.0
    } else if normalized < 7.0 {
        5.0
    } else {
        10.0
    };
    nice * magnitude
}
// ANCHOR_END: autoscale

// ANCHOR: draw
// ANCHOR: draw_head
fn draw_scope(
    scope: Res<Scope>,
    mut frame: Gizmos, // default group
    mut grid: Gizmos<GridGizmos>,
    mut traces: Gizmos<TraceGizmos>,
    mut labels: Gizmos<LabelGizmos>,
    virtual_time: Res<Time<Virtual>>,
) {
    let width = PLOT_RIGHT - PLOT_LEFT;
    let frame_color = Color::srgb(0.45, 0.48, 0.55);
    let grid_color = Color::srgb(0.22, 0.25, 0.30);

    let state = if virtual_time.is_paused() {
        "PAUSED"
    } else {
        "LIVE"
    };
    let title = format!(
        "Spindle drive monitor - 100 Hz, 10 s window - {state}   \
         [Space] pause  [G] grid"
    );
    labels.text_2d(
        Vec2::new(PLOT_LEFT, 335.0),
        &title,
        15.0,
        Vec2::new(-0.5, 0.0), // anchor: left edge, vertically centered
        TEXT_COLOR,
    );
    // ANCHOR_END: draw_head

    // ANCHOR: draw_panel
    for (channel, &top) in scope.channels.iter().zip(&PANEL_TOPS) {
        let bottom = top - PANEL_HEIGHT;
        let center =
            Vec2::new((PLOT_LEFT + PLOT_RIGHT) / 2.0, top - PANEL_HEIGHT / 2.0);
        let (y_min, y_max) = channel.view;
        let to_y =
            |value: f32| bottom + (value - y_min) / (y_max - y_min) * PANEL_HEIGHT;

        // Frame, plus one vertical grid line per second (10 cells across).
        frame.rect_2d(center, Vec2::new(width, PANEL_HEIGHT), frame_color);
        grid.grid_2d(
            center,
            UVec2::new(WINDOW_SECONDS as u32, 1),
            Vec2::new(width / WINDOW_SECONDS as f32, PANEL_HEIGHT),
            grid_color,
        );

        // Horizontal grid lines and tick labels at "nice" values.
        let step = nice_step(y_max - y_min, 4.0);
        let decimals = (-step.log10().floor()).max(0.0) as usize;
        let mut tick = (y_min / step).ceil() * step;
        while tick <= y_max {
            let y = to_y(tick);
            grid.line_2d(
                Vec2::new(PLOT_LEFT, y),
                Vec2::new(PLOT_RIGHT, y),
                grid_color,
            );
            labels.text_2d(
                Vec2::new(PLOT_LEFT - 8.0, y),
                &format!("{tick:.decimals$}"),
                11.0,
                Vec2::new(0.5, 0.0), // anchor: right edge
                TEXT_COLOR,
            );
            tick += step;
        }

        // The trace: oldest sample at the left edge, newest at the right edge.
        let dx = width / (CAPACITY - 1) as f32;
        traces.linestrip_2d(
            channel
                .buffer
                .iter()
                .enumerate()
                .map(|(i, value)| Vec2::new(PLOT_LEFT + i as f32 * dx, to_y(value))),
            channel.color,
        );

        // ANCHOR_END: draw_panel
        // Channel name above the panel, live readout to the right of it.
        labels.text_2d(
            Vec2::new(PLOT_LEFT, top + 14.0),
            &format!("{} ({})", channel.name, channel.unit),
            13.0,
            Vec2::new(-0.5, 0.0),
            channel.color,
        );
        if let Some(latest) = channel.buffer.latest() {
            labels.text_2d(
                Vec2::new(PLOT_RIGHT + 20.0, center.y + 15.0),
                &format!("{latest:.2} {}", channel.unit),
                20.0,
                Vec2::new(-0.5, 0.0),
                channel.color,
            );
            let (lo, hi) = target_range(&channel.buffer);
            labels.text_2d(
                Vec2::new(PLOT_RIGHT + 20.0, center.y - 25.0),
                &format!("range {lo:.1} .. {hi:.1}"),
                11.0,
                Vec2::new(-0.5, 0.0),
                TEXT_COLOR,
            );
        }
    }

    // Shared time axis under the last panel.
    let axis_y = PANEL_TOPS[2] - PANEL_HEIGHT - 14.0;
    for second in (0..=WINDOW_SECONDS).step_by(2) {
        let x = PLOT_LEFT + second as f32 * width / WINDOW_SECONDS as f32;
        let label = format!("{} s", second as i32 - WINDOW_SECONDS as i32);
        labels.text_2d(Vec2::new(x, axis_y), &label, 11.0, Vec2::ZERO, TEXT_COLOR);
    }
}
// ANCHOR_END: draw

// ANCHOR: keys
fn handle_keys(
    keys: Res<ButtonInput<KeyCode>>,
    mut virtual_time: ResMut<Time<Virtual>>,
    mut config_store: ResMut<GizmoConfigStore>,
) {
    if keys.just_pressed(KeyCode::Space) {
        // Pausing virtual time also stops FixedUpdate, i.e. the acquisition.
        virtual_time.toggle();
    }
    if keys.just_pressed(KeyCode::KeyG) {
        let (config, _) = config_store.config_mut::<GridGizmos>();
        config.enabled = !config.enabled;
    }
}
// ANCHOR_END: keys

#[cfg(test)]
mod tests {
    use super::*;

    fn buffer_with(capacity: usize, values: &[f32]) -> RingBuffer {
        let mut buffer = RingBuffer::new(capacity);
        for &value in values {
            buffer.push(value);
        }
        buffer
    }

    #[test]
    fn ring_buffer_starts_empty() {
        let buffer = RingBuffer::new(4);
        assert_eq!(buffer.iter().count(), 0);
        assert_eq!(buffer.latest(), None);
    }

    #[test]
    fn ring_buffer_keeps_order_before_it_is_full() {
        let buffer = buffer_with(4, &[1.0, 2.0, 3.0]);
        assert_eq!(buffer.iter().collect::<Vec<_>>(), [1.0, 2.0, 3.0]);
        assert_eq!(buffer.latest(), Some(3.0));
    }

    #[test]
    fn ring_buffer_overwrites_the_oldest_samples() {
        let buffer = buffer_with(4, &[1.0, 2.0, 3.0, 4.0, 5.0, 6.0]);
        assert_eq!(buffer.iter().collect::<Vec<_>>(), [3.0, 4.0, 5.0, 6.0]);
        assert_eq!(buffer.latest(), Some(6.0));
        assert_eq!(buffer.samples.len(), 4, "memory use stays constant");
    }

    #[test]
    fn target_range_adds_a_ten_percent_margin() {
        let (lo, hi) = target_range(&buffer_with(8, &[2.0, 12.0, 7.0]));
        assert!((lo - 1.0).abs() < 1e-5, "{lo}");
        assert!((hi - 13.0).abs() < 1e-5, "{hi}");
    }

    #[test]
    fn target_range_of_a_flat_signal_is_not_empty() {
        let (lo, hi) = target_range(&buffer_with(8, &[61.0; 5]));
        assert!((hi - lo - 0.1).abs() < 1e-4, "{lo} .. {hi}");
        assert!(lo < 61.0 && hi > 61.0);
    }

    #[test]
    fn nice_step_picks_one_two_or_five_times_a_power_of_ten() {
        let cases = [
            (4.0, 1.0),     // raw 1.0
            (7.2, 2.0),     // raw 1.8
            (16.0, 5.0),    // raw 4.0
            (32.0, 10.0),   // raw 8.0
            (0.36, 0.1),    // raw 0.09
            (2.4, 0.5),     // raw 0.6
            (480.0, 100.0), // raw 120
        ];
        for (span, expected) in cases {
            let step = nice_step(span, 4.0);
            assert!(
                (step - expected).abs() < expected * 1e-5,
                "nice_step({span}, 4) = {step}, expected {expected}"
            );
        }
    }

    #[test]
    fn prefilled_scope_holds_one_full_window() {
        let scope = new_scope();
        assert_eq!(scope.channels.len(), 3);
        for channel in &scope.channels {
            assert_eq!(channel.buffer.iter().count(), CAPACITY);
            let (lo, hi) = channel.view;
            assert!(channel.buffer.iter().all(|v| (lo..=hi).contains(&v)));
        }
    }
}
