//! The color map that the particles, the arrows and the legends share.

use bevy::prelude::*;
use ch12_flow_particles::colormap::{LUT_SIZE, lut_image, scale_color, viridis};

fn luminance(color: Color) -> f32 {
    let c = color.to_linear();
    0.2126 * c.red + 0.7152 * c.green + 0.0722 * c.blue
}

#[test]
fn viridis_runs_from_dark_blue_to_bright_yellow() {
    // The polynomial is within 2 % of the published map's ends.
    let close = |a: Color, b: Color| {
        let (a, b) = (a.to_srgba(), b.to_srgba());
        (a.red - b.red).abs() < 0.02
            && (a.green - b.green).abs() < 0.02
            && (a.blue - b.blue).abs() < 0.02
    };
    assert!(close(viridis(0.0), Color::srgb(0.267, 0.005, 0.329)));
    assert!(close(viridis(1.0), Color::srgb(0.993, 0.906, 0.144)));
    // Out of range, the ends.
    assert_eq!(viridis(-0.5), viridis(0.0));
    assert_eq!(viridis(1.5), viridis(1.0));
    // Brighter all the way: a faster particle never looks darker.
    let steps: Vec<f32> = (0..=64)
        .map(|i| luminance(viridis(i as f32 / 64.0)))
        .collect();
    assert!(steps.windows(2).all(|w| w[0] < w[1]), "{steps:?}");
}

#[test]
fn the_lookup_texture_holds_the_map_end_to_end() {
    let image = lut_image();
    assert_eq!((image.width(), image.height()), (LUT_SIZE, 1));
    let data = image.data.as_ref().unwrap();
    assert_eq!(data.len(), 4 * LUT_SIZE as usize);
    let texel = |i: usize| <[u8; 4]>::try_from(&data[4 * i..4 * i + 4]).unwrap();
    assert_eq!(texel(0), viridis(0.0).to_srgba().to_u8_array());
    let last = LUT_SIZE as usize - 1;
    assert_eq!(texel(last), viridis(1.0).to_srgba().to_u8_array());
    // The arrows' scale: the top of the map at `max`.
    assert_eq!(scale_color(1.8, 1.8), viridis(1.0));
    assert_eq!(scale_color(0.45, 1.8), viridis(0.25));
}
