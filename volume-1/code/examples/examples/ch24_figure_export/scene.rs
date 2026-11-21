//! Scene content of `ch24_figure_export`: what each figure shows (a vibrating
//! square membrane), the surface mesh, its colormap and the labels.

use std::f32::consts::PI;

use bevy::{
    asset::RenderAssetUsages,
    mesh::{Indices, PrimitiveTopology},
    prelude::*,
};

/// Grid resolution of the membrane surface (vertices per side).
const GRID: usize = 81;

/// ColorBrewer "RdBu" (11 classes), reversed: blue = negative, red = positive.
const DIVERGING: [[u8; 3]; 11] = [
    [5, 48, 97],
    [33, 102, 172],
    [67, 147, 195],
    [146, 197, 222],
    [209, 229, 240],
    [247, 247, 247],
    [253, 219, 199],
    [244, 165, 130],
    [214, 96, 77],
    [178, 24, 43],
    [103, 0, 31],
];

/// One figure: a displacement field z(x, y) on the unit square plus its labels.
pub struct FigureSpec {
    pub file_name: String,
    pub title: String,
    pub subtitle: String,
    /// Pairs of (amplitude, (m, n)) mode shapes that are summed.
    pub modes: Vec<(f32, (u32, u32))>,
}

/// Natural frequency of mode (m, n) relative to the fundamental (1, 1).
fn relative_frequency(m: u32, n: u32) -> f32 {
    ((m * m + n * n) as f32 / 2.0).sqrt()
}

pub fn mode_figures() -> Vec<FigureSpec> {
    let modes = [(1, 1), (2, 1), (2, 2), (3, 1), (3, 2), (3, 3)];
    modes
        .iter()
        .enumerate()
        .map(|(i, &(m, n))| FigureSpec {
            file_name: format!("figure_{i:02}.png"),
            title: format!("Square membrane, mode ({m}, {n})"),
            subtitle: format!("f / f(1,1) = {:.3}", relative_frequency(m, n)),
            modes: vec![(1.0, (m, n))],
        })
        .collect()
}

/// A superposition of modes (1,1) and (2,1) sampled over one slow period.
pub fn animation_frames(count: usize) -> Vec<FigureSpec> {
    (0..count)
        .map(|i| {
            let t = i as f32 / count as f32; // in units of the (1,1) period
            let phase_11 = 2.0 * PI * t;
            let phase_21 = 2.0 * PI * t * relative_frequency(2, 1);
            FigureSpec {
                file_name: format!("frame_{i:03}.png"),
                title: "Square membrane, modes (1,1) + (2,1)".into(),
                subtitle: format!("t = {t:.3} T(1,1)"),
                modes: vec![
                    (0.6 * phase_11.cos(), (1, 1)),
                    (0.4 * phase_21.cos(), (2, 1)),
                ],
            }
        })
        .collect()
}

// ---------------------------------------------------------------------------
// Scene entities
// ---------------------------------------------------------------------------

#[derive(Component)]
pub struct MembraneSurface;

#[derive(Component)]
pub struct TitleText;

#[derive(Component)]
pub struct SubtitleText;

/// Title, subtitle and a colorbar drawn with bevy_ui on top of the 3D view.
pub fn spawn_labels(commands: &mut Commands) {
    let text_color = TextColor(Color::srgb(0.1, 0.1, 0.12));
    commands.spawn((
        Node {
            position_type: PositionType::Absolute,
            top: px(28),
            left: px(36),
            flex_direction: FlexDirection::Column,
            row_gap: px(6),
            ..default()
        },
        children![
            (
                TitleText,
                Text::new(""),
                TextFont::from_font_size(FontSize::Px(34.0)),
                text_color,
            ),
            (
                SubtitleText,
                Text::new(""),
                TextFont::from_font_size(FontSize::Px(22.0)),
                TextColor(Color::srgb(0.35, 0.35, 0.4)),
            ),
        ],
    ));

    // Colorbar: a vertical gradient with the same stops as the vertex colors.
    let stops: Vec<ColorStop> = DIVERGING
        .iter()
        .enumerate()
        .map(|(i, &[r, g, b])| {
            let at = percent(100.0 * i as f32 / (DIVERGING.len() - 1) as f32);
            (Color::srgb_u8(r, g, b), at).into()
        })
        .collect();
    let mut gradient = LinearGradient::to_top(stops);
    gradient.color_space = InterpolationColorSpace::Srgba;
    let label = |text: &str| {
        (
            Text::new(text),
            TextFont::from_font_size(FontSize::Px(18.0)),
            text_color,
        )
    };
    commands.spawn((
        Node {
            position_type: PositionType::Absolute,
            right: px(48),
            top: px(200),
            column_gap: px(10),
            ..default()
        },
        children![
            (
                Node {
                    width: px(26),
                    height: px(400),
                    border: UiRect::all(px(1)),
                    ..default()
                },
                BorderColor::all(Color::srgb(0.4, 0.4, 0.45)),
                BackgroundGradient::from(gradient),
            ),
            (
                Node {
                    height: px(400),
                    flex_direction: FlexDirection::Column,
                    justify_content: JustifyContent::SpaceBetween,
                    ..default()
                },
                children![label("+1"), label(" 0"), label("-1")],
            ),
        ],
    ));
}

/// Light-gray outline of the membrane frame, drawn every frame as gizmos.
pub fn draw_frame_gizmos(mut gizmos: Gizmos) {
    let corners = [
        Vec3::new(-1.0, 0.0, -1.0),
        Vec3::new(1.0, 0.0, -1.0),
        Vec3::new(1.0, 0.0, 1.0),
        Vec3::new(-1.0, 0.0, 1.0),
        Vec3::new(-1.0, 0.0, -1.0),
    ];
    gizmos.linestrip(corners, Color::srgb(0.3, 0.3, 0.35));
}

// ---------------------------------------------------------------------------
// The surface mesh
// ---------------------------------------------------------------------------

/// Builds the membrane z = sum a * sin(m pi x) sin(n pi y) on the unit square,
/// mapped to [-1, 1] x [-1, 1] in the XZ plane, with diverging vertex colors.
pub fn membrane_mesh(modes: &[(f32, (u32, u32))]) -> Mesh {
    const HEIGHT_SCALE: f32 = 0.45;
    let mut positions = Vec::with_capacity(GRID * GRID);
    let mut colors = Vec::with_capacity(GRID * GRID);
    for j in 0..GRID {
        for i in 0..GRID {
            let (x, y) = (i as f32 / (GRID - 1) as f32, j as f32 / (GRID - 1) as f32);
            let z: f32 = modes
                .iter()
                .map(|&(a, (m, n))| {
                    a * (m as f32 * PI * x).sin() * (n as f32 * PI * y).sin()
                })
                .sum();
            positions.push([2.0 * x - 1.0, HEIGHT_SCALE * z, 2.0 * y - 1.0]);
            colors.push(diverging_color(z).to_linear().to_f32_array());
        }
    }
    let mut indices = Vec::with_capacity((GRID - 1) * (GRID - 1) * 6);
    for j in 0..GRID - 1 {
        for i in 0..GRID - 1 {
            let a = (j * GRID + i) as u32;
            let (b, c, d) = (a + 1, a + GRID as u32, a + GRID as u32 + 1);
            indices.extend_from_slice(&[a, c, b, b, c, d]);
        }
    }
    let mut mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, colors)
    .with_inserted_indices(Indices::U32(indices));
    mesh.compute_smooth_normals();
    mesh
}

/// Maps a value in [-1, 1] to the diverging colormap (interpolated in sRGB).
fn diverging_color(value: f32) -> Color {
    let t = ((value + 1.0) / 2.0).clamp(0.0, 1.0) * (DIVERGING.len() - 1) as f32;
    let i = (t.floor() as usize).min(DIVERGING.len() - 2);
    let f = t - i as f32;
    let [a, b] = [DIVERGING[i], DIVERGING[i + 1]];
    let mix = |k: usize| {
        let (a, b) = (f32::from(a[k]), f32::from(b[k]));
        (a + f * (b - a)) / 255.0
    };
    Color::srgb(mix(0), mix(1), mix(2))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_figure_per_mode_with_numbered_files() {
        let figures = mode_figures();
        let names: Vec<_> = figures.iter().map(|f| f.file_name.as_str()).collect();
        assert_eq!(
            names,
            [
                "figure_00.png",
                "figure_01.png",
                "figure_02.png",
                "figure_03.png",
                "figure_04.png",
                "figure_05.png"
            ]
        );
        assert_eq!(figures[0].subtitle, "f / f(1,1) = 1.000");
        assert_eq!(figures[1].title, "Square membrane, mode (2, 1)");
        assert_eq!(figures[1].subtitle, "f / f(1,1) = 1.581");
        assert_eq!(figures[5].modes, [(1.0, (3, 3))]);
    }

    #[test]
    fn animation_frames_cover_one_period() {
        let frames = animation_frames(4);
        assert_eq!(frames.len(), 4);
        assert_eq!(frames[3].file_name, "frame_003.png");
        assert_eq!(frames[2].subtitle, "t = 0.500 T(1,1)");
        // At t = 0 both modes are at their full amplitude.
        assert_eq!(frames[0].modes, [(0.6, (1, 1)), (0.4, (2, 1))]);
        // Half a period later, mode (1,1) has flipped sign.
        assert!((frames[2].modes[0].0 + 0.6).abs() < 1e-6);
    }

    #[test]
    fn colormap_ends_and_center() {
        let srgb = |value| diverging_color(value).to_srgba().to_u8_array_no_alpha();
        assert_eq!(srgb(-1.0), DIVERGING[0]);
        assert_eq!(srgb(0.0), DIVERGING[5]);
        assert_eq!(srgb(1.0), DIVERGING[10]);
        // Values outside [-1, 1] are clamped.
        assert_eq!(srgb(-3.0), DIVERGING[0]);
        assert_eq!(srgb(3.0), DIVERGING[10]);
    }

    #[test]
    fn membrane_mesh_is_a_full_grid() {
        let mesh = membrane_mesh(&[(1.0, (1, 1))]);
        assert_eq!(mesh.count_vertices(), GRID * GRID);
        let triangles = 2 * (GRID - 1) * (GRID - 1);
        assert_eq!(mesh.indices().unwrap().len(), 3 * triangles);
        // The edges are clamped (z = 0); the center of mode (1,1) is the peak.
        let positions = mesh
            .attribute(Mesh::ATTRIBUTE_POSITION)
            .and_then(|p| p.as_float3())
            .unwrap();
        assert!(positions[0][1].abs() < 1e-6);
        let center = positions[GRID * GRID / 2];
        assert_eq!([center[0], center[2]], [0.0, 0.0]);
        assert!((center[1] - 0.45).abs() < 1e-6);
    }
}
