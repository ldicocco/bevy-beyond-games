//! The tile texture and the colors of cells and zones.

use bevy::prelude::*;
use ch11_maps_and_grids::epidemic::CellCounts;
use ch11_maps_and_grids::floor::{Location, Zone};
use ch11_maps_and_grids::tiles::{cell_color, tile_image, zone_color};

#[test]
fn the_tile_is_white_inside_its_transparent_margin() {
    let image = tile_image(11, 1);
    let alpha = |x, y| image.get_color_at(x, y).unwrap().alpha();
    for (x, y) in [(0, 0), (5, 0), (10, 5), (10, 10), (0, 7)] {
        assert_eq!(alpha(x, y), 0.0, "({x}, {y})");
    }
    for (x, y) in [(1, 1), (5, 5), (9, 9), (1, 9)] {
        let color = image.get_color_at(x, y).unwrap().to_srgba();
        assert_eq!(color, Srgba::WHITE, "({x}, {y})");
    }
    // Without a margin, the whole tile is white.
    let solid = tile_image(5, 0);
    assert_eq!(solid.get_color_at(0, 4).unwrap().alpha(), 1.0);
}

#[test]
fn a_cell_has_the_mean_color_of_its_agents() {
    let counts = |susceptible, infected, recovered| CellCounts {
        susceptible,
        infected,
        recovered,
    };
    let linear = |c: &CellCounts| LinearRgba::from(cell_color(c));
    let empty = cell_color(&counts(0, 0, 0));
    assert_eq!(empty, Color::srgb(0.10, 0.11, 0.13));
    // One compartment alone: its own color, however many agents.
    let red = linear(&counts(0, 1, 0));
    assert!(red.red > 0.5 && red.green < 0.05, "{red:?}");
    assert!((linear(&counts(0, 7, 0)).red - red.red).abs() < 1e-6);
    // Half and half: halfway between, in linear color.
    let s = linear(&counts(1, 0, 0));
    let mix = linear(&counts(3, 3, 0));
    assert!((mix.red - (s.red + red.red) / 2.0).abs() < 1e-6);
    assert!((mix.blue - (s.blue + red.blue) / 2.0).abs() < 1e-6);
}

#[test]
fn a_rack_location_shows_how_full_it_is() {
    let location = |pallets| Location {
        code: "A01".into(),
        pallets,
        capacity: 4,
    };
    let empty = zone_color(Zone::Rack, Some(&location(0)));
    assert_eq!(empty, zone_color(Zone::Rack, None));
    let full = zone_color(Zone::Rack, Some(&location(4)));
    assert_eq!(full, Color::srgb(0.95, 0.66, 0.20));
    let half = zone_color(Zone::Rack, Some(&location(2)));
    assert_ne!(half, empty);
    assert_ne!(half, full);
    // Other zones ignore a location.
    let aisle = zone_color(Zone::Aisle, None);
    assert_eq!(zone_color(Zone::Aisle, Some(&location(4))), aisle);
}
