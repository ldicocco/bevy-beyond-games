//! From a point in world space to a tile, on maps that are moved and scaled.

use bevy::prelude::*;
use bevy_ecs_tilemap::prelude::*;
use ch11_maps_and_grids::tiles::{tile_at, tile_center};

struct Map {
    transform: GlobalTransform,
    size: TilemapSize,
    grid: TilemapGridSize,
    tile: TilemapTileSize,
    map_type: TilemapType,
    anchor: TilemapAnchor,
}

fn map(transform: Transform, anchor: TilemapAnchor) -> Map {
    Map {
        transform: GlobalTransform::from(transform),
        size: TilemapSize::new(39, 18),
        grid: TilemapGridSize::new(11.0, 11.0),
        tile: TilemapTileSize::new(11.0, 11.0),
        map_type: TilemapType::Square,
        anchor,
    }
}

fn at(m: &Map, world: Vec2) -> Option<TilePos> {
    tile_at(
        world,
        &m.transform,
        &m.size,
        &m.grid,
        &m.tile,
        &m.map_type,
        &m.anchor,
    )
}

fn center(m: &Map, pos: TilePos) -> Vec2 {
    tile_center(
        &pos,
        &m.transform,
        &m.size,
        &m.grid,
        &m.tile,
        &m.map_type,
        &m.anchor,
    )
}

// ANCHOR: round_trip_test
#[test]
fn every_tile_center_maps_back_to_its_tile() {
    for transform in [
        Transform::IDENTITY,
        Transform::from_xyz(-104.5, 250.0, 0.0),
        Transform::from_xyz(300.0, -20.0, 0.0).with_scale(Vec3::splat(0.4)),
        Transform::from_rotation(Quat::from_rotation_z(0.3)),
    ] {
        for anchor in [
            TilemapAnchor::None,
            TilemapAnchor::Center,
            TilemapAnchor::TopLeft,
        ] {
            let m = map(transform, anchor);
            for y in 0..m.size.y {
                for x in 0..m.size.x {
                    let pos = TilePos::new(x, y);
                    assert_eq!(at(&m, center(&m, pos)), Some(pos));
                }
            }
        }
    }
}
// ANCHOR_END: round_trip_test

#[test]
fn edges_and_outside() {
    let m = map(
        Transform::from_xyz(-104.5, 250.0, 0.0),
        TilemapAnchor::TopLeft,
    );
    // The top-left corner of the map is the transform's translation.
    assert_eq!(at(&m, Vec2::new(-104.0, 249.5)), Some(TilePos::new(0, 17)));
    assert_eq!(at(&m, Vec2::new(-105.0, 249.5)), None);
    assert_eq!(at(&m, Vec2::new(-104.0, 250.5)), None);
    // 39 cells of 11 px to the right, 18 down.
    assert_eq!(
        at(&m, Vec2::new(-104.5 + 428.5, 250.0 - 197.5)),
        Some(TilePos::new(38, 0))
    );
    assert_eq!(at(&m, Vec2::new(-104.5 + 429.5, 249.5)), None);
}

// ANCHOR: trap_test
/// The crate's own conversion expects a point in the map's space. Given a
/// point in world space, it is wrong as soon as the map is moved.
#[test]
fn from_world_pos_ignores_the_maps_transform() {
    let m = map(
        Transform::from_xyz(-104.5, 250.0, 0.0),
        TilemapAnchor::TopLeft,
    );
    let world = center(&m, TilePos::new(9, 11));
    let direct = TilePos::from_world_pos(
        &world,
        &m.size,
        &m.grid,
        &m.tile,
        &m.map_type,
        &m.anchor,
    );
    assert_ne!(direct, Some(TilePos::new(9, 11)));
    assert_eq!(at(&m, world), Some(TilePos::new(9, 11)));
}
// ANCHOR_END: trap_test
