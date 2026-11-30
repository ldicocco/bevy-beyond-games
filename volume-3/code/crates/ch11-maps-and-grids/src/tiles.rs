//! The models on tilemaps: a tile texture made in code, colors for cells and
//! zones, and the conversion from a point on the screen to a tile.

use bevy::asset::RenderAssetUsages;
use bevy::ecs::query::QueryData;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy_ecs_tilemap::prelude::*;

use crate::epidemic::CellCounts;
use crate::floor::{Location, Zone};

// ANCHOR: tile_image
/// A white square tile of `size` pixels with a transparent margin of
/// `margin` pixels. The map draws texture times `TileColor`, so a white tile
/// takes the tile's color; the shader discards transparent pixels, so the
/// margins show the background as grid lines.
pub fn tile_image(size: u32, margin: u32) -> Image {
    let mut image = Image::new_fill(
        Extent3d {
            width: size,
            height: size,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        &[255, 255, 255, 255],
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::default(),
    );
    for y in 0..size {
        for x in 0..size {
            let inside = (margin..size - margin).contains(&x)
                && (margin..size - margin).contains(&y);
            if !inside {
                image.set_color_at(x, y, Color::NONE).unwrap();
            }
        }
    }
    image
}
// ANCHOR_END: tile_image

// ANCHOR: tile_at
/// The tile under `world`, a point in world space (from
/// `Camera::viewport_to_world_2d`, for example), on the map whose
/// `GlobalTransform` is `map`. The crate's `TilePos::from_world_pos` expects
/// a point in the map's own space, so the map's transform is undone first.
pub fn tile_at(
    world: Vec2,
    map: &GlobalTransform,
    size: &TilemapSize,
    grid: &TilemapGridSize,
    tile: &TilemapTileSize,
    map_type: &TilemapType,
    anchor: &TilemapAnchor,
) -> Option<TilePos> {
    let local = map.affine().inverse().transform_point3(world.extend(0.0));
    TilePos::from_world_pos(&local.truncate(), size, grid, tile, map_type, anchor)
}
// ANCHOR_END: tile_at

// ANCHOR: map_shape
/// The components that place a map's tiles in the world, as one query item,
/// so that systems can write `Query<MapShape>` and ask it about tiles.
#[derive(QueryData)]
pub struct MapShape {
    pub transform: &'static GlobalTransform,
    pub size: &'static TilemapSize,
    pub grid: &'static TilemapGridSize,
    pub tile: &'static TilemapTileSize,
    pub map_type: &'static TilemapType,
    pub anchor: &'static TilemapAnchor,
}

impl MapShapeItem<'_, '_> {
    /// The tile under a point in world space, if the map has a cell there.
    pub fn tile_at(&self, world: Vec2) -> Option<TilePos> {
        tile_at(
            world,
            self.transform,
            self.size,
            self.grid,
            self.tile,
            self.map_type,
            self.anchor,
        )
    }

    /// The center of a tile in world space.
    pub fn tile_center(&self, pos: &TilePos) -> Vec2 {
        tile_center(
            pos,
            self.transform,
            self.size,
            self.grid,
            self.tile,
            self.map_type,
            self.anchor,
        )
    }
}
// ANCHOR_END: map_shape

/// The center of tile `pos` in world space: the inverse of `tile_at`.
pub fn tile_center(
    pos: &TilePos,
    map: &GlobalTransform,
    size: &TilemapSize,
    grid: &TilemapGridSize,
    tile: &TilemapTileSize,
    map_type: &TilemapType,
    anchor: &TilemapAnchor,
) -> Vec2 {
    let local = pos.center_in_world(size, grid, tile, map_type, anchor);
    map.transform_point(local.extend(0.0)).truncate()
}

// ANCHOR: cell_color
/// A cell's color: the mix of its agents' compartments, susceptible in pale
/// blue, infected in red, recovered in dark green; an empty cell is dark.
pub fn cell_color(counts: &CellCounts) -> Color {
    let n = f32::from(counts.total());
    if n == 0.0 {
        return Color::srgb(0.10, 0.11, 0.13);
    }
    let s =
        LinearRgba::from(Color::srgb(0.62, 0.72, 0.85)) * f32::from(counts.susceptible);
    let i =
        LinearRgba::from(Color::srgb(0.90, 0.16, 0.12)) * f32::from(counts.infected);
    let r =
        LinearRgba::from(Color::srgb(0.16, 0.42, 0.25)) * f32::from(counts.recovered);
    Color::from((s + i + r) * (1.0 / n))
}
// ANCHOR_END: cell_color

/// A floor cell's color: by zone, and rack locations by how full they are.
pub fn zone_color(zone: Zone, location: Option<&Location>) -> Color {
    match (zone, location) {
        (Zone::Rack, Some(l)) => {
            let fill = f32::from(l.pallets) / f32::from(l.capacity);
            Color::srgb(0.30, 0.34, 0.40).mix(&Color::srgb(0.95, 0.66, 0.20), fill)
        }
        (Zone::Wall, _) => Color::srgb(0.20, 0.21, 0.24),
        (Zone::Aisle, _) => Color::srgb(0.80, 0.81, 0.78),
        (Zone::Receiving, _) => Color::srgb(0.45, 0.62, 0.86),
        (Zone::Rack, None) => Color::srgb(0.30, 0.34, 0.40),
        (Zone::Picking, _) => Color::srgb(0.55, 0.78, 0.55),
        (Zone::Shipping, _) => Color::srgb(0.62, 0.52, 0.85),
        (Zone::Charging, _) => Color::srgb(0.30, 0.75, 0.80),
        (Zone::Restricted, _) => Color::srgb(0.88, 0.30, 0.30),
        (Zone::Office, _) => Color::srgb(0.70, 0.66, 0.58),
    }
}
