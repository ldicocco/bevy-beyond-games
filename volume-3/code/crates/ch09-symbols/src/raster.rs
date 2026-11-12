//! What a tessellator cannot draw, a rasterizer can: `resvg` renders the
//! same parsed document with every SVG feature (gradients, filters, masks,
//! clipping, images) into pixels on the CPU, and the pixels become an image
//! for a sprite. The price is resolution: the image is sharp at one size.

use std::time::Instant;

use bevy::asset::RenderAssetUsages;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};

use crate::svg::VectorSymbol;

// ANCHOR: rasterize
/// Renders a document at `scale` pixels per unit into an sRGB image with
/// straight alpha, as Bevy's sprites expect. tiny-skia, resvg's canvas,
/// keeps premultiplied alpha, so every pixel is converted.
pub fn rasterize(tree: &usvg::Tree, scale: f32) -> Option<Image> {
    let size = tree.size().to_int_size().scale_by(scale)?;
    let mut pixmap = resvg::tiny_skia::Pixmap::new(size.width(), size.height())?;
    let transform = resvg::tiny_skia::Transform::from_scale(scale, scale);
    resvg::render(tree, transform, &mut pixmap.as_mut());
    let data = pixmap
        .pixels()
        .iter()
        .flat_map(|pixel| {
            let c = pixel.demultiply();
            [c.red(), c.green(), c.blue(), c.alpha()]
        })
        .collect();
    Some(Image::new(
        Extent3d {
            width: size.width(),
            height: size.height(),
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::default(),
    ))
}
// ANCHOR_END: rasterize

// ANCHOR: raster_symbol
/// A symbol shown as a sprite of its rasterized image, `pixels_per_unit`
/// pixels for each of the drawing's units; rasterized again when that
/// changes.
#[derive(Component, Clone, Debug)]
#[require(Sprite)]
pub struct RasterSymbol {
    pub symbol: Handle<VectorSymbol>,
    pub pixels_per_unit: f32,
}

/// The last rasterization: how many symbols, how long, and how many bytes
/// their images hold.
#[derive(Resource, Clone, Copy, Debug, Default)]
pub struct RasterCost {
    pub symbols: usize,
    pub ms: f64,
    pub bytes: usize,
}

fn rasterize_symbols(
    mut symbols: Query<(Ref<RasterSymbol>, &mut Sprite)>,
    vectors: Res<Assets<VectorSymbol>>,
    mut images: ResMut<Assets<Image>>,
    mut cost: ResMut<RasterCost>,
) {
    let started = Instant::now();
    let mut done = RasterCost::default();
    for (raster, mut sprite) in &mut symbols {
        // Until the symbol has loaded, the sprite has no image.
        let fresh = sprite.image == Handle::default();
        if !(raster.is_changed() || fresh) {
            continue;
        }
        let Some(vector) = vectors.get(&raster.symbol) else {
            continue;
        };
        let Some(image) = rasterize(&vector.tree, raster.pixels_per_unit) else {
            continue;
        };
        done.symbols += 1;
        done.bytes += image.data.as_ref().map_or(0, Vec::len);
        sprite.image = images.add(image);
        sprite.custom_size = Some(vector.size);
    }
    if done.symbols > 0 {
        done.ms = started.elapsed().as_secs_f64() * 1e3;
        *cost = done;
    }
}
// ANCHOR_END: raster_symbol

/// Rasterized symbols.
pub struct RasterPlugin;

impl Plugin for RasterPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<RasterCost>()
            .add_systems(PostUpdate, rasterize_symbols);
    }
}
