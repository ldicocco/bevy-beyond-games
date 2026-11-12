//! Annotations: what the drawing says about the line rather than what the
//! line is. Dimension lines and leaders are lyon shapes with outline labels
//! (`OutlineText`), so they zoom with the drawing; the legend and the scale
//! bar are Bevy UI, so they stay in pixels in a corner of the window.

use bevy::prelude::*;
use bevy_prototype_lyon::prelude::*;

use crate::text::OutlineText;

/// The color of annotations.
pub const ANNOTATION: Color = Color::srgb(0.20, 0.36, 0.55);

// ANCHOR: dimension
/// The distance between two points of the drawing, drawn as in a technical
/// drawing: extension lines from the points, a dimension line `offset`
/// beside them with an arrowhead at each end, and the value above it.
#[derive(Component, Clone, Debug)]
#[require(Transform, Visibility)]
pub struct Dimension {
    pub from: Vec2,
    pub to: Vec2,
    /// How far beside the points the dimension line runs, to the left of
    /// the direction from `from` to `to`.
    pub offset: f32,
    pub label: String,
}

/// An arrowhead with its tip at `tip`, pointing along `direction`.
fn arrowhead(tip: Vec2, direction: Vec2) -> shapes::Polygon {
    let along = direction.normalize_or(Vec2::X);
    let across = along.perp() * 3.0;
    let base = tip - along * 10.0;
    shapes::Polygon {
        points: vec![tip, base + across, base - across],
        closed: true,
    }
}

fn line(points: Vec<Vec2>) -> shapes::Polygon {
    shapes::Polygon {
        points,
        closed: false,
    }
}

fn draw_dimensions(
    dimensions: Query<(Entity, &Dimension), Changed<Dimension>>,
    mut commands: Commands,
) {
    for (entity, dimension) in &dimensions {
        let (a, b) = (dimension.from, dimension.to);
        let along = (b - a).normalize_or(Vec2::X);
        let side = along.perp();
        let (a_line, b_line) =
            (a + side * dimension.offset, b + side * dimension.offset);
        // Extension lines start a little off the element and end a little
        // past the dimension line, as drawing standards ask.
        let gap = side * 4.0 * dimension.offset.signum();
        let past = side * 5.0 * dimension.offset.signum();
        let thin = ShapeBuilder::with(&line(vec![a + gap, a_line + past]))
            .add(&line(vec![b + gap, b_line + past]))
            .add(&line(vec![a_line, b_line]))
            .stroke((ANNOTATION, 1.0))
            .build();
        let heads = ShapeBuilder::with(&arrowhead(a_line, a_line - b_line))
            .add(&arrowhead(b_line, b_line - a_line))
            .fill(ANNOTATION)
            .build();
        // The value stands above the line's middle and reads from below or
        // from the right, never upside down.
        let mut angle = along.to_angle();
        if angle > std::f32::consts::FRAC_PI_2 || angle <= -std::f32::consts::FRAC_PI_2
        {
            angle += std::f32::consts::PI;
        }
        let label_at = (a_line + b_line) / 2.0 + Vec2::from_angle(angle).perp() * 9.0;
        commands
            .entity(entity)
            .despawn_children()
            .with_children(|parts| {
                parts.spawn((thin, Pickable::IGNORE));
                parts.spawn((heads, Pickable::IGNORE));
                parts.spawn((
                    OutlineText::new(dimension.label.clone(), 11.0).colored(ANNOTATION),
                    Transform::from_translation(label_at.extend(0.01))
                        .with_rotation(Quat::from_rotation_z(angle)),
                    Pickable::IGNORE,
                ));
            });
    }
}
// ANCHOR_END: dimension

// ANCHOR: leader
/// A note pointing at something: a dot on it, a line to the note, a short
/// horizontal shoulder, and the note's text beside the shoulder.
#[derive(Component, Clone, Debug)]
#[require(Transform, Visibility)]
pub struct Leader {
    /// The point the note is about.
    pub at: Vec2,
    /// Where the line ends and the shoulder begins.
    pub bend: Vec2,
    pub note: String,
}

fn draw_leaders(
    leaders: Query<(Entity, &Leader), Changed<Leader>>,
    mut commands: Commands,
) {
    for (entity, leader) in &leaders {
        // The shoulder points away from the annotated point.
        let toward = if leader.bend.x >= leader.at.x {
            1.0
        } else {
            -1.0
        };
        let shoulder = leader.bend + Vec2::new(14.0 * toward, 0.0);
        let path = ShapeBuilder::with(&line(vec![leader.at, leader.bend, shoulder]))
            .stroke((ANNOTATION, 1.0))
            .build();
        let dot = ShapeBuilder::with(&shapes::Circle {
            radius: 2.5,
            center: leader.at,
        })
        .fill(ANNOTATION)
        .build();
        let text_at = shoulder + Vec2::new(4.0 * toward, 0.0);
        commands
            .entity(entity)
            .despawn_children()
            .with_children(|parts| {
                parts.spawn((path, Pickable::IGNORE));
                parts.spawn((dot, Pickable::IGNORE));
                parts.spawn((
                    OutlineText::new(leader.note.clone(), 11.0)
                        .anchored(-0.5 * toward)
                        .colored(ANNOTATION),
                    Transform::from_translation(text_at.extend(0.01)),
                    Pickable::IGNORE,
                ));
            });
    }
}
// ANCHOR_END: leader

// ANCHOR: legend
/// A legend in a corner of the window: a swatch and a name for each entry,
/// in Bevy UI, so it neither pans nor zooms.
pub fn legend(title: &str, entries: &[(Color, &str)], font: TextFont) -> impl Bundle {
    let rows: Vec<_> = entries
        .iter()
        .map(|(color, name)| {
            (
                Node {
                    column_gap: px(8),
                    align_items: AlignItems::Center,
                    ..default()
                },
                children![
                    (
                        Node {
                            width: px(14),
                            height: px(14),
                            ..default()
                        },
                        BackgroundColor(*color),
                        BorderColor::all(Color::srgb(0.16, 0.18, 0.21)),
                    ),
                    (Text::new(*name), font.clone(), TextColor(LEGEND_INK)),
                ],
            )
        })
        .collect();
    (
        Node {
            position_type: PositionType::Absolute,
            left: px(12),
            bottom: px(12),
            flex_direction: FlexDirection::Column,
            row_gap: px(4),
            padding: UiRect::all(px(8)),
            border: UiRect::all(px(1)),
            ..default()
        },
        BackgroundColor(Color::srgba(1.0, 1.0, 1.0, 0.85)),
        BorderColor::all(Color::srgb(0.6, 0.62, 0.65)),
        Children::spawn((
            Spawn((Text::new(title), font.clone(), TextColor(LEGEND_INK))),
            SpawnIter(rows.into_iter()),
        )),
    )
}

const LEGEND_INK: Color = Color::srgb(0.16, 0.18, 0.21);
// ANCHOR_END: legend

// ANCHOR: scale_bar
/// A scale bar in Bevy UI whose length follows the camera's zoom: `meters`
/// long at `units_per_meter` world units to the meter.
#[derive(Component, Clone, Copy, Debug)]
pub struct ScaleBar {
    pub meters: f32,
    pub units_per_meter: f32,
}

fn fit_scale_bars(
    camera: Single<&Projection, With<Camera2d>>,
    mut bars: Query<(&ScaleBar, &mut Node)>,
) {
    let Projection::Orthographic(ortho) = *camera else {
        return;
    };
    for (bar, mut node) in &mut bars {
        // World units per logical pixel is the projection's scale.
        let width = px(bar.meters * bar.units_per_meter / ortho.scale);
        if node.width != width {
            node.width = width;
        }
    }
}
// ANCHOR_END: scale_bar

/// Dimension lines, leaders and scale bars. Needs lyon's
/// `ShapePlugin` and the chapter's `TextPlugin`.
pub struct AnnotatePlugin;

impl Plugin for AnnotatePlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, (draw_dimensions, draw_leaders, fit_scale_bars));
    }
}
