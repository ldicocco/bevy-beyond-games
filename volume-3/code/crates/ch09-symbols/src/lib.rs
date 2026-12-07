//! Symbols and annotations (Chapter 9).
//!
//! Vector drawings without a vector renderer: SVG files become meshes
//! through an asset loader of the chapter's own, over `usvg` and lyon's
//! tessellator (`svg`); text becomes outlines or is rasterized again for the
//! zoom (`text`); dimension lines and leaders are lyon shapes with labels
//! (`annotate`); `resvg` rasterizes what a tessellator cannot draw
//! (`raster`); and `bevy_vello` draws the same symbols and labels with Vello,
//! a vector renderer (`vello`).

pub mod annotate;
pub mod raster;
pub mod svg;
pub mod text;
pub mod vello;

use std::sync::Arc;

use bevy::prelude::*;

pub use annotate::{AnnotatePlugin, Dimension, Leader, ScaleBar, legend};
pub use raster::{RasterCost, RasterPlugin, RasterSymbol};
pub use svg::{
    Symbol, SymbolMesh, SymbolPart, SymbolPlugin, SymbolSettings, SymbolSpawned,
    SymbolStats, VectorSymbol,
};
pub use text::{
    OutlineCost, OutlineText, SharpText, TextPlugin, ZoomLevel, ZoomTarget,
};
pub use vello::{
    VelloLabelFont, VelloSymbol, VelloSymbol2d, VelloSymbolPlugin, symbol_scene,
    vello_label,
};

// ANCHOR: fonts
/// The book's font for drawings, Fira Mono (SIL Open Font License), compiled
/// into the program: usvg lays out SVG text with it, the outline labels use
/// it, and so does `Text2d` in the comparisons.
pub const FONT_BYTES: &[u8] = include_bytes!("../assets/fonts/FiraMono-Medium.ttf");

/// The family name SVG files use for it: `font-family="Fira Mono"`.
pub const FONT_FAMILY: &str = "Fira Mono";

/// A font database with the book's font and nothing else, so that every
/// machine lays text out the same way.
pub fn book_fonts() -> Arc<usvg::fontdb::Database> {
    let mut fonts = usvg::fontdb::Database::new();
    fonts.load_font_data(FONT_BYTES.to_vec());
    fonts.set_monospace_family(FONT_FAMILY);
    fonts.set_sans_serif_family(FONT_FAMILY);
    Arc::new(fonts)
}
// ANCHOR_END: fonts

/// The font database, shared by the loader and the outline labels.
#[derive(Resource, Clone)]
pub struct BookFonts(pub Arc<usvg::fontdb::Database>);

impl Default for BookFonts {
    fn default() -> Self {
        Self(book_fonts())
    }
}

/// Every plugin of the chapter's crate.
pub struct DrawingPlugins;

impl Plugin for DrawingPlugins {
    fn build(&self, app: &mut App) {
        app.add_plugins((SymbolPlugin, TextPlugin, AnnotatePlugin, RasterPlugin));
    }
}
