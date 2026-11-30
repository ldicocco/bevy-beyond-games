//! Drawing the data set with gizmos: one lane per column, a shared x axis.

use bevy::picking::cursor::EntityCursor;
use bevy::prelude::*;
use bevy::window::{PrimaryWindow, SystemCursorIcon};

use crate::ViewerSettings;
use crate::data::Dataset;

const REVEAL_SECS: f32 = 0.8;
const SERIES_COLORS: [Color; 5] = [
    Color::srgb(0.98, 0.57, 0.24),
    Color::srgb(0.29, 0.73, 0.98),
    Color::srgb(0.52, 0.85, 0.38),
    Color::srgb(0.85, 0.47, 0.96),
    Color::srgb(0.98, 0.84, 0.29),
];

pub struct PlotPlugin;

impl Plugin for PlotPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Reveal>()
            .init_resource::<Readout>()
            .init_gizmo_group::<SeriesGizmos>()
            .add_systems(Startup, spawn_plot_area)
            .add_systems(
                Update,
                (apply_line_width, fit_plot_area, draw_frames, draw_series),
            );
    }
}

/// The data lines get their own gizmo group, so their width can be changed
/// without touching the thin frame and grid lines.
#[derive(Default, Reflect, GizmoConfigGroup)]
struct SeriesGizmos;

/// When the current data set was loaded: the lines are revealed left to right.
#[derive(Resource, Default)]
pub struct Reveal {
    pub since: f32,
}

impl Reveal {
    pub fn is_running(&self, now: f32) -> bool {
        now - self.since < REVEAL_SECS
    }
}

/// The world x coordinate under the pointer, while it is over the plot.
#[derive(Resource, Default)]
pub struct Readout(pub Option<f32>);

#[derive(Component)]
struct PlotArea;

/// The rectangle the lanes are drawn in, in world units (= logical pixels).
fn plot_rect(window: &Window) -> Rect {
    let half = window.size() / 2.0;
    Rect::new(-half.x + 84.0, -half.y + 58.0, half.x - 28.0, half.y - 52.0)
}

// ANCHOR: plot_area
fn spawn_plot_area(mut commands: Commands) {
    commands
        .spawn((
            PlotArea,
            Sprite::from_color(Color::srgb_u8(26, 29, 36), Vec2::ONE),
            Transform::from_xyz(0.0, 0.0, -1.0),
            // The sprite backend only considers sprites that have `Pickable`.
            Pickable::default(),
            // `CursorIconPlugin` shows this cursor while the pointer is over us.
            EntityCursor::System(SystemCursorIcon::Crosshair),
        ))
        .observe(|movement: On<PointerMove>, mut readout: ResMut<Readout>| {
            // The sprite backend reports hit positions in world space.
            readout.0 = movement.hit.position.map(|position| position.x);
        })
        .observe(|_: On<PointerOut>, mut readout: ResMut<Readout>| readout.0 = None);
}
// ANCHOR_END: plot_area

fn fit_plot_area(
    window: Single<&Window, With<PrimaryWindow>>,
    mut area: Single<(&mut Sprite, &mut Transform), With<PlotArea>>,
) {
    let rect = plot_rect(&window);
    let (sprite, transform) = &mut *area;
    if sprite.custom_size != Some(rect.size()) {
        sprite.custom_size = Some(rect.size());
        transform.translation = rect.center().extend(-1.0);
    }
}

fn apply_line_width(
    settings: Res<ViewerSettings>,
    mut store: ResMut<GizmoConfigStore>,
) {
    if settings.is_changed() {
        store.config_mut::<SeriesGizmos>().0.line.width = settings.line_width;
    }
}

/// Lane `index` of `count`, top to bottom, with a small gap between lanes.
fn lane_rect(rect: Rect, index: usize, count: usize) -> Rect {
    let height = rect.height() / count as f32;
    let top = rect.max.y - height * index as f32;
    Rect::new(rect.min.x, top - height + 10.0, rect.max.x, top)
}

/// The vertical range inside a lane where data is drawn: a strip at the top
/// is kept free for the series name.
fn data_range(lane: Rect) -> (f32, f32) {
    (lane.min.y + 6.0, lane.max.y - 26.0)
}

fn draw_frames(
    dataset: Res<Dataset>,
    settings: Res<ViewerSettings>,
    window: Single<&Window, With<PrimaryWindow>>,
    mut gizmos: Gizmos,
) {
    let rect = plot_rect(&window);
    let frame = Color::srgb_u8(71, 80, 96);
    let grid = Color::srgb_u8(40, 45, 55);
    let label = Color::srgb_u8(148, 160, 178);
    if dataset.columns.is_empty() {
        gizmos.text_2d(
            rect.center(),
            "Drop a CSV file here",
            24.0,
            Vec2::ZERO,
            label,
        );
        return;
    }
    let count = dataset.columns.len();
    for (index, column) in dataset.columns.iter().enumerate() {
        let lane = lane_rect(rect, index, count);
        if settings.show_grid {
            for k in 1..4 {
                let y = lane.min.y + lane.height() * k as f32 / 4.0;
                gizmos.line_2d(vec2(lane.min.x, y), vec2(lane.max.x, y), grid);
            }
            for k in 1..10 {
                let x = lane.min.x + lane.width() * k as f32 / 10.0;
                gizmos.line_2d(vec2(x, lane.min.y), vec2(x, lane.max.y), grid);
            }
        }
        gizmos.rect_2d(lane.center(), lane.size(), frame);
        let color = SERIES_COLORS[index % SERIES_COLORS.len()];
        let name_at = vec2(lane.min.x + 10.0, lane.max.y - 7.0);
        gizmos.text_2d(name_at, &column.name, 13.0, vec2(-0.5, 0.5), color);
        let (bottom, top) = data_range(lane);
        let (max_at, min_at) =
            (vec2(lane.min.x - 8.0, top), vec2(lane.min.x - 8.0, bottom));
        gizmos.text_2d(
            max_at,
            &format!("{:.1}", column.max),
            11.0,
            vec2(0.5, 0.0),
            label,
        );
        gizmos.text_2d(
            min_at,
            &format!("{:.1}", column.min),
            11.0,
            vec2(0.5, 0.0),
            label,
        );
    }
    // Shared x axis below the last lane.
    let (x_min, x_max) = dataset.x_range();
    for k in 0..=5 {
        let t = k as f32 / 5.0;
        let x = rect.min.x + rect.width() * t;
        let value = x_min + (x_max - x_min) * f64::from(t);
        gizmos.text_2d(
            vec2(x, rect.min.y - 8.0),
            &format!("{value:.0}"),
            11.0,
            vec2(0.0, 0.5),
            label,
        );
    }
    let axis_label = vec2(rect.center().x, rect.min.y - 30.0);
    gizmos.text_2d(axis_label, &dataset.x_name, 12.0, vec2(0.0, 0.5), label);
}

// ANCHOR: draw_series
fn draw_series(
    dataset: Res<Dataset>,
    reveal: Res<Reveal>,
    readout: Res<Readout>,
    time: Res<Time>,
    window: Single<&Window, With<PrimaryWindow>>,
    mut series: Gizmos<SeriesGizmos>,
    mut gizmos: Gizmos,
) {
    let rect = plot_rect(&window);
    let (x_min, x_max) = dataset.x_range();
    let count = dataset.columns.len();
    // Reveal animation: draw only the first `shown` fraction of every series.
    let shown = ((time.elapsed_secs() - reveal.since) / REVEAL_SECS).clamp(0.0, 1.0);
    let points = (shown * dataset.x.len() as f32).ceil() as usize;
    let to_x =
        |x: f64| rect.min.x + ((x - x_min) / (x_max - x_min)) as f32 * rect.width();
    for (index, column) in dataset.columns.iter().enumerate() {
        let lane = lane_rect(rect, index, count);
        let span = (column.max - column.min).max(1e-9);
        let (bottom, top) = data_range(lane);
        let to_y = |v: f64| bottom + ((v - column.min) / span) as f32 * (top - bottom);
        let color = SERIES_COLORS[index % SERIES_COLORS.len()];
        let line = dataset.x.iter().zip(&column.values).take(points);
        series.linestrip_2d(line.map(|(x, v)| vec2(to_x(*x), to_y(*v))), color);
        // Readout: mark the sample nearest to the pointer.
        if let Some(cursor_x) = readout.0 {
            let data_x = x_min
                + f64::from((cursor_x - rect.min.x) / rect.width()) * (x_max - x_min);
            if let Some(i) = nearest_index(&dataset.x, data_x) {
                let point = vec2(to_x(dataset.x[i]), to_y(column.values[i]));
                gizmos.circle_2d(point, 4.0, Color::WHITE);
                let text = format!("{:.2}", column.values[i]);
                gizmos.text_2d(
                    point + vec2(8.0, 8.0),
                    &text,
                    12.0,
                    vec2(-0.5, -0.5),
                    Color::WHITE,
                );
            }
        }
    }
    if let Some(x) = readout.0 {
        gizmos.line_2d(
            vec2(x, rect.min.y),
            vec2(x, rect.max.y),
            Color::srgba(1.0, 1.0, 1.0, 0.4),
        );
    }
}
// ANCHOR_END: draw_series

fn nearest_index(xs: &[f64], x: f64) -> Option<usize> {
    (0..xs.len()).min_by(|&a, &b| (xs[a] - x).abs().total_cmp(&(xs[b] - x).abs()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nearest_index_picks_the_closest_sample() {
        let xs = [0.0, 1.0, 4.0, 10.0];
        assert_eq!(nearest_index(&xs, -3.0), Some(0));
        assert_eq!(nearest_index(&xs, 2.4), Some(1));
        assert_eq!(nearest_index(&xs, 2.6), Some(2));
        assert_eq!(nearest_index(&xs, 99.0), Some(3));
        assert_eq!(nearest_index(&[], 1.0), None);
    }

    #[test]
    fn lanes_split_the_plot_from_top_to_bottom() {
        let rect = Rect::new(0.0, 0.0, 200.0, 300.0);
        let lanes: Vec<Rect> = (0..3).map(|i| lane_rect(rect, i, 3)).collect();
        assert_eq!(lanes[0], Rect::new(0.0, 210.0, 200.0, 300.0));
        assert_eq!(lanes[2], Rect::new(0.0, 10.0, 200.0, 100.0));
        // A 10-unit gap separates neighboring lanes.
        assert_eq!(lanes[0].min.y - lanes[1].max.y, 10.0);
        assert_eq!(data_range(lanes[0]), (216.0, 274.0));
    }
}
