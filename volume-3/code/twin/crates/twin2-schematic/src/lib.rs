//! # twin2-schematic: the twin as a drawing
//!
//! The 2D schematic of Volume 3, Chapters 8 and 9, built without Vello:
//! lyon draws what the model has (stations in their status colors, belts
//! with their buffers), and Chapter 9's loader turns each station type's
//! SVG symbol into meshes, with labels as glyph outlines and a dimension
//! line between neighboring stations (`draw`). A camera of its own on a
//! render layer of its own shows it, in a window or in a workbench tab
//! (`camera`); a click on a station selects it for every view.
//!
//! `SchematicDrawingPlugin` is the drawing alone, which runs headless;
//! `SchematicPlugin` adds the camera, its input and picking.

use bevy::camera::visibility::RenderLayers;
use bevy::picking::mesh_picking::{MeshPickingPlugin, MeshPickingSettings};
use bevy::prelude::*;
use bevy_prototype_lyon::prelude::ShapePlugin;
use twin2_viz::SelectedStation;
use twin2_viz_extras::prelude::PointerGate;

pub mod camera;
pub mod draw;
pub mod svg;
pub mod text;

pub mod prelude {
    pub use crate::camera::{SchematicView, TwinSchematicCamera};
    pub use crate::draw::{
        ConveyorDrawing, DimensionDrawing, DrawingOf, Drawings, Frame, KpiLabel,
        QueueFill, StationDrawing, StationSymbol,
    };
    pub use crate::svg::{
        Symbol, SymbolMesh, SymbolSettings, SymbolSpawned, VectorSymbol,
    };
    pub use crate::text::OutlineText;
    pub use crate::{
        SCHEMATIC, SchematicDrawingPlugin, SchematicPlugin, UNITS_PER_METER,
    };
}

// ANCHOR: constants
/// The schematic's render layer: the 3D view uses 0 and Chapter 13's looks
/// 1 and 2, so the drawing's meshes and its camera meet on a layer of their
/// own.
pub const SCHEMATIC: usize = 3;

/// The drawing's scale: a meter of the hall is 40 world units, so a 2.6 m
/// station is 104 units wide, about as large on screen as Chapter 8's.
pub const UNITS_PER_METER: f32 = 40.0;
// ANCHOR_END: constants

/// The schematic's render layer, for every entity of the drawing: render
/// layers are not inherited.
pub fn on_schematic() -> RenderLayers {
    RenderLayers::layer(SCHEMATIC)
}

/// The book's font for drawings, Fira Mono (SIL Open Font License),
/// compiled in, as in Chapter 9.
pub const FONT_BYTES: &[u8] = include_bytes!("../assets/fonts/FiraMono-Medium.ttf");

/// The family name for it.
pub const FONT_FAMILY: &str = "Fira Mono";

/// The fonts usvg may use: the book's font and nothing else, for its family
/// and the generic `monospace` and `sans-serif`, as in Chapter 9.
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
        None
    }

    fn load(&self, key: usvg::FontKey) -> Option<usvg::FontData> {
        (key == Self::KEY).then(|| usvg::FontData::new(FONT_BYTES, 0))
    }
}

/// The drawing: shapes, symbols and labels on the model's stations and
/// belts, kept up to date. Needs the twin's core, `Assets<ColorMaterial>`
/// (before it is added, for lyon's plugin) and, for the symbols, the view
/// configuration of `twin2-viz-extras`.
pub struct SchematicDrawingPlugin;

impl Plugin for SchematicDrawingPlugin {
    fn build(&self, app: &mut App) {
        if !app.is_plugin_added::<ShapePlugin>() {
            app.add_plugins(ShapePlugin);
        }
        app.init_resource::<SelectedStation>()
            .add_plugins((svg::SymbolPlugin, draw::DrawPlugin))
            .add_systems(PostUpdate, text::build_outline_text);
    }
}

// ANCHOR: plugin
/// The drawing with its camera, input and picking. Mesh picking sees only
/// what carries a marker: the schematic's camera and shapes, not the 3D
/// view's meshes, which the twin picks by their colliders (Chapter 10).
pub struct SchematicPlugin;

impl Plugin for SchematicPlugin {
    fn build(&self, app: &mut App) {
        if !app.is_plugin_added::<MeshPickingPlugin>() {
            app.add_plugins(MeshPickingPlugin);
        }
        app.insert_resource(MeshPickingSettings {
            require_markers: true,
            ..default()
        })
        .init_resource::<PointerGate>()
        .add_plugins((SchematicDrawingPlugin, camera::SchematicCameraPlugin));
    }
}
// ANCHOR_END: plugin
