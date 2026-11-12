//! Text in a drawing that is zoomed. `Text2d` rasterizes its glyphs once,
//! at its font size times the window's scale factor, and a zoomed camera
//! magnifies those pixels. Two ways keep labels sharp:
//!
//! - `OutlineText`: the glyphs' outlines, laid out by usvg with the book's
//!   font and filled by lyon. A mesh, as sharp at any zoom as the symbols.
//! - `SharpText`: a `Text2d` whose font size follows the camera's zoom in
//!   powers of two, with the transform scaled down to match. Bevy lays it
//!   out again and rasterizes new glyphs at each level.

use std::sync::Arc;
use std::time::Instant;

use bevy::prelude::*;
use bevy::sprite_render::{ColorMaterial, MeshMaterial2d};

use crate::svg::{self, SymbolSettings};
use crate::{BookFonts, FONT_FAMILY};

// ANCHOR: outline_text
/// A label drawn as glyph outlines, rebuilt whenever it changes.
#[derive(Component, Clone, Debug)]
#[require(Mesh2d, Transform, Visibility)]
pub struct OutlineText {
    pub text: String,
    /// The font size, in world units.
    pub size: f32,
    /// Horizontal anchor: -0.5 puts the text's left edge at the entity,
    /// 0 its middle, 0.5 its right edge. Capitals are centered vertically.
    pub anchor: f32,
    /// The color of the label's material, which tints its white outlines.
    pub color: Color,
}

impl OutlineText {
    pub fn new(text: impl Into<String>, size: f32) -> Self {
        Self {
            text: text.into(),
            size,
            anchor: 0.0,
            color: Color::srgb(0.12, 0.14, 0.16),
        }
    }

    pub fn anchored(mut self, anchor: f32) -> Self {
        self.anchor = anchor;
        self
    }

    pub fn colored(mut self, color: Color) -> Self {
        self.color = color;
        self
    }
}

/// A one-line SVG document with the text, for usvg to lay out.
fn label_document(text: &str, size: f32) -> String {
    let escaped = text
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="2" height="2">
        <text x="1" y="1" font-family="{FONT_FAMILY}" font-size="{size}">{escaped}</text>
        </svg>"#
    )
}

/// The label's outlines as a white mesh: usvg shapes the text (kerning,
/// ligatures, any script the font covers) and converts the glyphs to paths,
/// and the symbol loader's tessellation fills them.
pub fn outline_mesh(
    label: &OutlineText,
    fonts: Arc<usvg::fontdb::Database>,
) -> Option<Mesh> {
    let tree =
        svg::parse(label_document(&label.text, label.size).as_bytes(), fonts).ok()?;
    let settings = SymbolSettings {
        // A twentieth of a percent of the size: invisible at 8x.
        tolerance: label.size * 0.0005,
        monochrome: true,
    };
    let mut mesh = svg::tessellate(&tree, &settings).body;
    // The baseline is at the document's middle, which the tessellation put
    // at the origin. Move the ink box to the anchor, and the baseline to
    // 0.35 of the size below the origin, which centers Fira Mono's capitals.
    let (min, max) = ink_bounds(&mesh)?;
    let x = -min.x - (max.x - min.x) * (label.anchor + 0.5);
    mesh.translate_by(Vec3::new(x, -0.35 * label.size, 0.0));
    Some(mesh)
}
// ANCHOR_END: outline_text

fn ink_bounds(mesh: &Mesh) -> Option<(Vec2, Vec2)> {
    let positions = mesh.attribute(Mesh::ATTRIBUTE_POSITION)?.as_float3()?;
    let mut bounds: Option<(Vec2, Vec2)> = None;
    for p in positions {
        let p = Vec2::new(p[0], p[1]);
        bounds = Some(match bounds {
            Some((min, max)) => (min.min(p), max.max(p)),
            None => (p, p),
        });
    }
    bounds
}

/// The time the last frame spent building outline labels, and how many.
#[derive(Resource, Clone, Copy, Debug, Default)]
pub struct OutlineCost {
    pub labels: usize,
    pub ms: f64,
}

// ANCHOR: build_outline_text
#[allow(clippy::type_complexity)]
fn build_outline_text(
    mut labels: Query<
        (
            Entity,
            &OutlineText,
            &mut Mesh2d,
            Option<&MeshMaterial2d<ColorMaterial>>,
        ),
        Changed<OutlineText>,
    >,
    fonts: Res<BookFonts>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<ColorMaterial>>,
    mut cost: ResMut<OutlineCost>,
    mut commands: Commands,
) {
    let started = Instant::now();
    let mut count = 0;
    for (entity, label, mut mesh, material) in &mut labels {
        count += 1;
        if let Some(outlines) = outline_mesh(label, fonts.0.clone()) {
            mesh.0 = meshes.add(outlines);
        }
        // White outlines; the label's own material gives the color.
        if let Some(material) = material {
            if let Some(mut material) = materials.get_mut(&material.0) {
                material.color = label.color;
            }
        } else {
            let material = materials.add(label.color);
            commands.entity(entity).insert(MeshMaterial2d(material));
        }
    }
    *cost = OutlineCost {
        labels: count,
        ms: started.elapsed().as_secs_f64() * 1e3,
    };
}
// ANCHOR_END: build_outline_text

// ANCHOR: sharp_text
/// A `Text2d` label in world space whose glyphs are rasterized again for
/// the zoom level: its font size is `size` times the level, and its
/// transform's scale the inverse, so it covers the same part of the world.
#[derive(Component, Clone, Copy, Debug)]
#[require(Text2d)]
pub struct SharpText {
    /// The font size in world units.
    pub size: f32,
}

/// The camera whose zoom `SharpText` follows.
#[derive(Component, Default)]
pub struct ZoomTarget;

/// The current level, a power of two between 1 and `max`: the smallest
/// that is at least the camera's zoom.
#[derive(Resource, Clone, Copy, Debug, PartialEq)]
pub struct ZoomLevel {
    pub level: f32,
    pub max: f32,
}

impl Default for ZoomLevel {
    fn default() -> Self {
        Self {
            level: 1.0,
            max: 8.0,
        }
    }
}

fn follow_zoom(
    camera: Option<Single<&Projection, With<ZoomTarget>>>,
    mut zoom: ResMut<ZoomLevel>,
) {
    let Some(camera) = camera else { return };
    let Projection::Orthographic(ortho) = *camera else {
        return;
    };
    // An orthographic scale of 0.25 shows the world four times as large.
    let magnification = 1.0 / ortho.scale;
    let level = magnification.log2().ceil().exp2().clamp(1.0, zoom.max);
    if zoom.level != level {
        zoom.level = level;
    }
}

fn sharpen(
    zoom: Res<ZoomLevel>,
    mut labels: Query<(Ref<SharpText>, &mut TextFont, &mut Transform)>,
) {
    for (label, mut font, mut transform) in &mut labels {
        if !(zoom.is_changed() || label.is_added()) {
            continue;
        }
        // Writing the font starts a new layout: only when it changes.
        let wanted = FontSize::Px(label.size * zoom.level);
        if font.font_size != wanted {
            font.font_size = wanted;
        }
        transform.scale = Vec3::new(1.0 / zoom.level, 1.0 / zoom.level, 1.0);
    }
}
// ANCHOR_END: sharp_text

/// Outline labels and sharp `Text2d`.
pub struct TextPlugin;

impl Plugin for TextPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<BookFonts>()
            .init_resource::<ZoomLevel>()
            .init_resource::<OutlineCost>()
            // In `Update`, before `PostUpdate` lays text out.
            .add_systems(Update, (follow_zoom, sharpen).chain())
            .add_systems(PostUpdate, build_outline_text);
    }
}
