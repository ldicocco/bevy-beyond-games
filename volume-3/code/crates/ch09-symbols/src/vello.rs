//! The same symbols and labels drawn by Vello, through `bevy_vello`: a
//! vector renderer that rasterizes every drawing on the GPU in every frame,
//! at the size it covers.
//!
//! `bevy_vello`'s own SVG loader parses without fonts, so the text in a
//! symbol disappears; this module's loader parses with the book's font,
//! through the usvg that `vello_svg` brings (0.48, beside the chapter's
//! 0.51, which takes its fonts another way), and keeps the document. A
//! `VelloSymbol2d` gives its entity a `VelloSvg2d` with the symbol's scene
//! in its own colors or in one ink, one scene per symbol and ink. Vello
//! labels use the same font.

use std::collections::BTreeSet;
use std::sync::Arc;

use bevy::asset::io::Reader;
use bevy::asset::{AssetLoader, LoadContext};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy_vello::prelude::*;
use bevy_vello::vello::Scene;
use bevy_vello::vello_svg::{self, RenderSink, usvg};
use kurbo::{Affine, Shape, Stroke};
use peniko::{BlendMode, Brush, Fill};

use crate::{FONT_BYTES, FONT_FAMILY};

// ANCHOR: fontdb
/// The book's font as `vello_svg`'s usvg takes fonts: a fontdb database with
/// the font and nothing else, which stands for the generic `monospace` and
/// `sans-serif` too, as `BookFont` does for the chapter's usvg.
pub fn book_fontdb() -> Arc<usvg::fontdb::Database> {
    let mut fonts = usvg::fontdb::Database::new();
    fonts.load_font_data(FONT_BYTES.to_vec());
    fonts.set_monospace_family(FONT_FAMILY);
    fonts.set_sans_serif_family(FONT_FAMILY);
    Arc::new(fonts)
}
// ANCHOR_END: fontdb

// ANCHOR: asset
/// A symbol for Vello: the parsed document, which a scene is encoded from
/// for each ink, and what Vello will leave out.
#[derive(Asset, TypePath)]
pub struct VelloSymbol {
    /// The drawing's size, in its own units: one unit is one world unit.
    pub size: Vec2,
    pub tree: usvg::Tree,
    /// Features Vello does not draw, one line each.
    pub omissions: Vec<String>,
}

impl VelloSymbol {
    /// Parses an SVG document with the given fonts, as the mesh loader's
    /// `parse` does, with `vello_svg`'s usvg.
    pub fn from_data(
        bytes: &[u8],
        fonts: Arc<usvg::fontdb::Database>,
    ) -> Result<VelloSymbol, usvg::Error> {
        let options = usvg::Options {
            fontdb: fonts,
            font_family: FONT_FAMILY.into(),
            ..default()
        };
        let tree = usvg::Tree::from_data(bytes, &options)?;
        let mut omissions = BTreeSet::new();
        find_omissions(tree.root(), &mut omissions);
        Ok(VelloSymbol {
            size: Vec2::new(tree.size().width(), tree.size().height()),
            omissions: omissions.into_iter().map(String::from).collect(),
            tree,
        })
    }
}
// ANCHOR_END: asset

// ANCHOR: omissions
/// What `vello_svg` 0.12 does not draw: filters and masks it skips without
/// a word, embedded images it leaves to the sink, which a scene ignores,
/// and patterns it marks with a translucent red box.
fn find_omissions(group: &usvg::Group, notes: &mut BTreeSet<&'static str>) {
    if !group.filters().is_empty() {
        notes.insert("a filter (blur, shadow): left out");
    }
    if group.mask().is_some() {
        notes.insert("a mask: left out");
    }
    for node in group.children() {
        match node {
            usvg::Node::Group(group) => find_omissions(group, notes),
            usvg::Node::Text(text) => find_omissions(text.flattened(), notes),
            usvg::Node::Image(_) => {
                notes.insert("an embedded image: left out");
            }
            usvg::Node::Path(path) => {
                let paints = [
                    path.fill().map(usvg::Fill::paint),
                    path.stroke().map(usvg::Stroke::paint),
                ];
                if paints
                    .into_iter()
                    .flatten()
                    .any(|paint| matches!(paint, usvg::Paint::Pattern(_)))
                {
                    notes.insert("a pattern: drawn as a red box");
                }
            }
        }
    }
}
// ANCHOR_END: omissions

/// Why a Vello symbol did not load.
#[derive(Debug, thiserror::Error)]
pub enum VelloSymbolLoadError {
    #[error("could not read the file: {0}")]
    Io(#[from] std::io::Error),
    #[error("invalid SVG: {0}")]
    Svg(#[from] usvg::Error),
}

// ANCHOR: loader
/// Loads `.svg` files as `VelloSymbol`s. Three loaders now read `.svg`
/// (the mesh loader, `bevy_vello`'s and this one), each for its own asset
/// type, so the type of the handle chooses among them.
#[derive(TypePath)]
pub struct VelloSymbolLoader {
    fonts: Arc<usvg::fontdb::Database>,
}

impl AssetLoader for VelloSymbolLoader {
    type Asset = VelloSymbol;
    type Settings = ();
    type Error = VelloSymbolLoadError;

    async fn load(
        &self,
        reader: &mut dyn Reader,
        _settings: &(),
        load_context: &mut LoadContext<'_>,
    ) -> Result<VelloSymbol, VelloSymbolLoadError> {
        let mut bytes = Vec::new();
        reader.read_to_end(&mut bytes).await?;
        let symbol = VelloSymbol::from_data(&bytes, self.fonts.clone())?;
        for note in &symbol.omissions {
            warn!("{} (Vello): {note}", load_context.path());
        }
        Ok(symbol)
    }

    fn extensions(&self) -> &[&str] {
        &["svg"]
    }
}
// ANCHOR_END: loader

// ANCHOR: inked
/// A sink between `vello_svg` and a scene that draws every fill and stroke
/// in one ink, keeping each paint's opacity: what `monochrome` and a
/// material's color do for a mesh.
struct Inked<'a> {
    scene: &'a mut Scene,
    ink: peniko::Color,
}

/// The ink, as opaque as the paint it replaces; a gradient becomes the
/// ink itself.
pub fn inked(ink: peniko::Color, brush: &Brush) -> Brush {
    let opacity = match brush {
        Brush::Solid(color) => color.components[3],
        _ => 1.0,
    };
    Brush::Solid(ink.multiply_alpha(opacity))
}

impl RenderSink for Inked<'_> {
    fn push_layer(
        &mut self,
        blend: impl Into<BlendMode>,
        alpha: f32,
        transform: Affine,
        shape: &impl Shape,
    ) {
        RenderSink::push_layer(self.scene, blend, alpha, transform, shape);
    }

    fn pop_layer(&mut self) {
        RenderSink::pop_layer(self.scene);
    }

    fn fill(
        &mut self,
        fill: Fill,
        transform: Affine,
        brush: &Brush,
        brush_transform: Affine,
        shape: &impl Shape,
    ) {
        let brush = inked(self.ink, brush);
        RenderSink::fill(self.scene, fill, transform, &brush, brush_transform, shape);
    }

    fn stroke(
        &mut self,
        stroke: &Stroke,
        transform: Affine,
        brush: &Brush,
        brush_transform: Affine,
        shape: &impl Shape,
    ) {
        let brush = inked(self.ink, brush);
        RenderSink::stroke(
            self.scene,
            stroke,
            transform,
            &brush,
            brush_transform,
            shape,
        );
    }
}
// ANCHOR_END: inked

// ANCHOR: scene
/// A symbol's scene, in one ink or in the file's colors, in the drawing's
/// own coordinates: SVG's origin is its top left corner and its y points
/// down, as Vello's does.
pub fn symbol_scene(symbol: &VelloSymbol, ink: Option<Color>) -> Scene {
    let mut scene = Scene::new();
    match ink {
        None => vello_svg::append_tree(&mut scene, &symbol.tree),
        Some(ink) => {
            let mut sink = Inked {
                scene: &mut scene,
                ink: to_peniko(ink),
            };
            vello_svg::append_tree(&mut sink, &symbol.tree);
        }
    }
    scene
}

/// A Bevy color as Vello's, in sRGB.
pub fn to_peniko(color: Color) -> peniko::Color {
    let Srgba {
        red,
        green,
        blue,
        alpha,
    } = color.to_srgba();
    peniko::Color::new([red, green, blue, alpha])
}
// ANCHOR_END: scene

// ANCHOR: shared
/// A symbol placed in the world for Vello: the entity gets a `VelloSvg2d`
/// with the symbol's scene in its ink once the symbol is loaded, and
/// another when the file or the ink changes.
#[derive(Component, Clone, Debug)]
#[require(Transform, Visibility)]
pub struct VelloSymbol2d {
    pub symbol: Handle<VelloSymbol>,
    /// One color for the whole symbol, or `None` for the file's colors.
    pub ink: Option<Color>,
}

/// One scene per symbol and ink, encoded once and shared by every entity
/// that shows it, as meshes share a material. `bevy_vello` copies a
/// `VelloScene2d` into the render world in every frame, a `VelloSvg` only
/// by its handle.
#[derive(Resource, Default)]
pub struct InkedSymbols(HashMap<InkedSymbol, Handle<VelloSvg>>);

/// A symbol and its ink, as sRGB bytes; `None` for the file's colors.
type InkedSymbol = (AssetId<VelloSymbol>, Option<[u8; 4]>);

fn draw_vello_symbols(
    symbols: Query<(Entity, Ref<VelloSymbol2d>, Has<VelloSvg2d>)>,
    mut events: MessageReader<AssetEvent<VelloSymbol>>,
    assets: Res<Assets<VelloSymbol>>,
    mut scenes: ResMut<Assets<VelloSvg>>,
    mut inked: ResMut<InkedSymbols>,
    mut commands: Commands,
) {
    let modified: Vec<AssetId<VelloSymbol>> = events
        .read()
        .filter_map(|event| match event {
            AssetEvent::Modified { id } => Some(*id),
            _ => None,
        })
        .collect();
    // A changed file makes every scene made from it stale.
    inked.0.retain(|(id, _), _| !modified.contains(id));
    for (entity, symbol, drawn) in &symbols {
        let stale = symbol.is_changed() || modified.contains(&symbol.symbol.id());
        if drawn && !stale {
            continue;
        }
        let Some(asset) = assets.get(&symbol.symbol) else {
            continue;
        };
        let key: InkedSymbol = (
            symbol.symbol.id(),
            symbol.ink.map(|ink| ink.to_srgba().to_u8_array()),
        );
        let scene = inked.0.entry(key).or_insert_with(|| {
            scenes.add(VelloSvg {
                scene: Arc::new(symbol_scene(asset, symbol.ink)),
                width: asset.size.x,
                height: asset.size.y,
                alpha: 1.0,
            })
        });
        commands.entity(entity).insert(VelloSvg2d(scene.clone()));
    }
}
// ANCHOR_END: shared

// ANCHOR: label
/// The book's font for Vello's labels. It is loaded from the file, not made
/// from the compiled-in bytes: only `bevy_vello`'s font loader registers a
/// font with parley, and a `VelloFont` made with `new` draws nothing.
#[derive(Resource, Clone)]
pub struct VelloLabelFont(pub Handle<VelloFont>);

impl FromWorld for VelloLabelFont {
    fn from_world(world: &mut World) -> Self {
        Self(world.resource::<AssetServer>().load(FONT_PATH))
    }
}

/// The book's font in the crate's assets: the same file as `FONT_BYTES`.
pub const FONT_PATH: &str = "fonts/FiraMono-Medium.ttf";

/// A label that Vello lays out with parley and draws at the size it covers,
/// in every frame.
pub fn vello_label(
    text: impl Into<String>,
    size: f32,
    color: Color,
    font: &VelloLabelFont,
) -> VelloText2d {
    VelloText2d {
        value: text.into(),
        style: VelloTextStyle {
            font: font.0.clone(),
            brush: Brush::Solid(to_peniko(color)),
            font_size: size,
            ..default()
        },
        ..default()
    }
}
// ANCHOR_END: label

/// The loader, the asset, the system that draws `VelloSymbol2d`s, and the
/// labels' font. Add `bevy_vello::VelloPlugin` too, and `VelloView` to the
/// cameras that should show Vello's drawings.
pub struct VelloSymbolPlugin;

impl Plugin for VelloSymbolPlugin {
    fn build(&self, app: &mut App) {
        app.init_asset::<VelloSymbol>()
            .init_resource::<InkedSymbols>()
            .register_asset_loader(VelloSymbolLoader {
                fonts: book_fontdb(),
            })
            .add_systems(PostUpdate, draw_vello_symbols);
    }

    fn finish(&self, app: &mut App) {
        // `bevy_vello`'s text plugin owns the font assets and their loader.
        if app.world().contains_resource::<Assets<VelloFont>>() {
            app.init_resource::<VelloLabelFont>();
        }
    }
}
