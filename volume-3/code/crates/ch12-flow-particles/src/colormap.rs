//! The color map, shared by the particles (as a lookup texture), the arrows
//! and the legend, so that all three show the same color for the same speed.

use bevy::asset::RenderAssetUsages;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy_egui::egui;

/// Number of entries of the lookup texture.
pub const LUT_SIZE: u32 = 256;

/// Polynomial approximation of the viridis color map (Volume 1, Chapter 20),
/// for `t` in [0, 1]. The polynomial yields sRGB components.
pub fn viridis(t: f32) -> Color {
    const C: [[f32; 3]; 7] = [
        [0.277_727_3, 0.005_407_3, 0.334_099_8],
        [0.105_093_0, 1.404_613_5, 1.384_590_2],
        [-0.330_861_8, 0.214_847_6, 0.095_095_2],
        [-4.634_230_5, -5.799_101_0, -19.332_441],
        [6.228_270_0, 14.179_933, 56.690_553],
        [4.776_385_0, -13.745_145, -65.353_033],
        [-5.435_456_0, 4.645_852_6, 26.312_435],
    ];
    let t = t.clamp(0.0, 1.0);
    let channel = |k: usize| {
        C.iter()
            .rev()
            .fold(0.0, |acc, c| acc * t + c[k])
            .clamp(0.0, 1.0)
    };
    Color::srgb(channel(0), channel(1), channel(2))
}

// ANCHOR: lut_image
/// The color map as a 256 x 1 texture, for the particles' update pass. The
/// format is sRGB, so the GPU converts every texel to linear color on load,
/// which is what Hanabi's `COLOR` attribute holds.
pub fn lut_image() -> Image {
    let data = (0..LUT_SIZE)
        .flat_map(|i| {
            let t = i as f32 / (LUT_SIZE - 1) as f32;
            viridis(t).to_srgba().to_u8_array()
        })
        .collect();
    Image::new(
        Extent3d {
            width: LUT_SIZE,
            height: 1,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    )
}
// ANCHOR_END: lut_image

/// The color of `value` on a scale from 0 to `max`.
pub fn scale_color(value: f32, max: f32) -> Color {
    viridis(value / max)
}

fn egui_color(color: Color) -> egui::Color32 {
    let [r, g, b, _] = color.to_srgba().to_u8_array();
    egui::Color32::from_rgb(r, g, b)
}

// ANCHOR: legend
/// A horizontal color bar with ticks, a quantity and its unit. `max` is the
/// value the particles' color map ends at: the same number the effect gets.
pub fn legend(ui: &mut egui::Ui, title: &str, unit: &str, max: f32, ticks: u32) {
    ui.label(format!("{title} [{unit}]"));
    let (rect, _) =
        ui.allocate_exact_size(egui::vec2(260.0, 14.0), egui::Sense::hover());
    let steps = 64;
    let width = rect.width() / steps as f32;
    for i in 0..steps {
        let t = (i as f32 + 0.5) / steps as f32;
        let x = rect.left() + i as f32 * width;
        let cell = egui::Rect::from_min_size(
            egui::pos2(x, rect.top()),
            egui::vec2(width + 0.5, rect.height()),
        );
        ui.painter().rect_filled(cell, 0.0, egui_color(viridis(t)));
    }
    let (ticks_rect, _) =
        ui.allocate_exact_size(egui::vec2(260.0, 14.0), egui::Sense::hover());
    for i in 0..=ticks {
        let t = i as f32 / ticks as f32;
        let x = rect.left() + t * rect.width();
        let align = match i {
            0 => egui::Align2::LEFT_TOP,
            i if i == ticks => egui::Align2::RIGHT_TOP,
            _ => egui::Align2::CENTER_TOP,
        };
        ui.painter().text(
            egui::pos2(x, ticks_rect.top()),
            align,
            format!("{:.2}", t * max),
            egui::FontId::proportional(11.0),
            ui.visuals().text_color(),
        );
    }
}
// ANCHOR_END: legend
