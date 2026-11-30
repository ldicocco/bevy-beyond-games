//! Labels as glyph outlines (Chapter 9's `OutlineText`, copied): usvg lays
//! the text out with the book's font and turns the glyphs into paths, and
//! the symbol loader's tessellation fills them, so a label is as sharp at
//! any zoom as the drawing around it.

use std::sync::Arc;

use bevy::prelude::*;
use bevy::sprite_render::{ColorMaterial, MeshMaterial2d};

use crate::svg::{self, SymbolSettings};
use crate::{BookFonts, FONT_FAMILY};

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
    pub fn new(text: impl Into<String>, size: f32, color: Color) -> Self {
        Self {
            text: text.into(),
            size,
            anchor: 0.0,
            color,
        }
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

/// The label's outlines as a white mesh, anchored as the label asks.
pub fn outline_mesh(
    label: &OutlineText,
    fonts: Arc<usvg::fontdb::Database>,
) -> Option<Mesh> {
    let document = label_document(&label.text, label.size);
    let tree = svg::parse(document.as_bytes(), fonts).ok()?;
    let settings = SymbolSettings {
        tolerance: label.size * 0.0005,
        monochrome: true,
    };
    let mut mesh = svg::tessellate(&tree, &settings).body;
    let (min, max) = ink_bounds(&mesh)?;
    let x = -min.x - (max.x - min.x) * (label.anchor + 0.5);
    mesh.translate_by(Vec3::new(x, -0.35 * label.size, 0.0));
    Some(mesh)
}

fn ink_bounds(mesh: &Mesh) -> Option<(Vec2, Vec2)> {
    let positions = mesh.attribute(Mesh::ATTRIBUTE_POSITION)?.as_float3()?;
    let mut points = positions.iter().map(|&[x, y, _]| Vec2::new(x, y));
    let first = points.next()?;
    Some(points.fold((first, first), |(min, max), p| (min.min(p), max.max(p))))
}

/// An outline label, its mesh and visibility, and its material once it has
/// one.
type OutlineLabel = (
    Entity,
    &'static OutlineText,
    &'static mut Mesh2d,
    &'static mut Visibility,
    Option<&'static MeshMaterial2d<ColorMaterial>>,
);

/// A changed label gets new outlines, and its material its color. An empty
/// label has no outlines and keeps its old mesh, hidden.
pub(crate) fn build_outline_text(
    mut labels: Query<OutlineLabel, Changed<OutlineText>>,
    fonts: Res<BookFonts>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<ColorMaterial>>,
    mut commands: Commands,
) {
    for (entity, label, mut mesh, mut visibility, material) in &mut labels {
        match outline_mesh(label, fonts.0.clone()) {
            Some(outlines) => {
                mesh.0 = meshes.add(outlines);
                *visibility = Visibility::Inherited;
            }
            None => *visibility = Visibility::Hidden,
        }
        match material {
            Some(material) => {
                if let Some(mut material) = materials.get_mut(&material.0) {
                    material.color = label.color;
                }
            }
            None => {
                let material = materials.add(label.color);
                commands.entity(entity).insert(MeshMaterial2d(material));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const INK: Color = Color::srgb(0.16, 0.18, 0.21);

    #[test]
    fn markup_characters_are_text() {
        let label = OutlineText::new("<A & B>", 12.0, INK);
        assert!(outline_mesh(&label, crate::book_fonts()).is_some());
    }

    #[test]
    fn an_empty_label_is_hidden_until_it_has_text() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Mesh>()
            .init_asset::<ColorMaterial>()
            .init_resource::<BookFonts>()
            .add_systems(Update, build_outline_text);
        let name = app
            .world_mut()
            .spawn(OutlineText::new("Mill", 15.0, INK))
            .id();
        let kpi = app.world_mut().spawn(OutlineText::new("", 12.0, INK)).id();
        app.update();
        let state = |app: &App, label: Entity| {
            let world = app.world();
            let mesh = &world.get::<Mesh2d>(label).unwrap().0;
            let material =
                &world.get::<MeshMaterial2d<ColorMaterial>>(label).unwrap().0;
            (
                *world.get::<Visibility>(label).unwrap(),
                world.resource::<Assets<Mesh>>().contains(mesh),
                world
                    .resource::<Assets<ColorMaterial>>()
                    .get(material)
                    .unwrap()
                    .color,
            )
        };
        assert_eq!(state(&app, name), (Visibility::Inherited, true, INK));
        assert_eq!(state(&app, kpi), (Visibility::Hidden, false, INK));

        app.world_mut().get_mut::<OutlineText>(kpi).unwrap().text =
            "87.5 % busy".into();
        app.update();
        assert_eq!(state(&app, kpi), (Visibility::Inherited, true, INK));
    }
}
