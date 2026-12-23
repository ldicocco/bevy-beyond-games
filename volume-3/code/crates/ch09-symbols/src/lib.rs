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
    VelloLabelFont, VelloSymbol, VelloSymbol2d, VelloSymbolPlugin, book_fontdb,
    symbol_scene, vello_label,
};

// ANCHOR: fonts
/// The book's font for drawings, Fira Mono (SIL Open Font License), compiled
/// into the program: usvg lays out SVG text with it, the outline labels use
/// it, and so does `Text2d` in the comparisons.
pub const FONT_BYTES: &[u8] = include_bytes!("../assets/fonts/FiraMono-Medium.ttf");

/// The family name SVG files use for it: `font-family="Fira Mono"`.
pub const FONT_FAMILY: &str = "Fira Mono";

/// The fonts usvg may use: the book's font and nothing else, so that every
/// machine lays text out the same way. It stands for its family and for the
/// generic `monospace` and `sans-serif`; text in any other family finds no
/// font, and usvg leaves it out with a warning.
#[derive(Clone, Copy, Debug, Default)]
pub struct BookFont;

impl BookFont {
    /// The key of the one face there is, which usvg hands back to `load`.
    const KEY: usvg::FontKey = usvg::FontKey(0);
}

impl usvg::FontResolver for BookFont {
    fn select_font(&self, font: &usvg::Font) -> Option<usvg::FontKey> {
        font.families()
            .iter()
            .any(|family| match family {
                usvg::FontFamily::Named(name) => name == FONT_FAMILY,
                usvg::FontFamily::Monospace | usvg::FontFamily::SansSerif => true,
                _ => false,
            })
            .then_some(Self::KEY)
    }

    fn select_fallback(
        &self,
        _: char,
        _: &usvg::Font,
        _: &[usvg::FontKey],
    ) -> Option<usvg::FontKey> {
        // A character the font lacks has no other font to come from.
        None
    }

    fn load(&self, key: usvg::FontKey) -> Option<usvg::FontData> {
        // The compiled-in bytes, shared, not copied.
        (key == Self::KEY).then(|| usvg::FontData::new(FONT_BYTES, 0))
    }
}
// ANCHOR_END: fonts

/// Every plugin of the chapter's crate.
pub struct DrawingPlugins;

impl Plugin for DrawingPlugins {
    fn build(&self, app: &mut App) {
        app.add_plugins((SymbolPlugin, TextPlugin, AnnotatePlugin, RasterPlugin));
    }
}
