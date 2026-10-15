// Fragment shader of `ColormapMaterial` (example ch25_colormap_material).
// It reads a scalar field from a storage buffer, interpolates it bilinearly,
// normalizes it with the range from the uniform and looks up a colormap.

// Engine module: the data the 2D mesh vertex shader passes to us.
import bevy_sprite_render::mesh2d::vertex_output::VertexOutput;
// Our own module, next to this file in the assets folder.
import super::colormaps::colormap;

// Must match `ColormapSettings` in Rust, field by field.
struct ColormapSettings {
    range_min: f32,
    range_max: f32,
    colormap: u32,
    contour_levels: f32,
    grid_size: vec2<u32>,
}

// Bevy sets the material bind group index; WESL exposes it as a constant.
@group(constants::MATERIAL_BIND_GROUP) @binding(0)
var<uniform> settings: ColormapSettings;
@group(constants::MATERIAL_BIND_GROUP) @binding(1)
var<storage, read> field: array<f32>;

fn value_at(cell: vec2<u32>) -> f32 {
    return field[cell.y * settings.grid_size.x + cell.x];
}

// Interpolate the *data*, then color it: the result is a smooth field that
// stays faithful to the colormap, whatever the zoom level.
fn sample_field(uv: vec2<f32>) -> f32 {
    let size = vec2<f32>(settings.grid_size);
    let p = clamp(uv * size - 0.5, vec2(0.0), size - 1.0);
    let c0 = vec2<u32>(floor(p));
    let c1 = min(c0 + 1u, settings.grid_size - 1u);
    let f = p - floor(p);
    let top = mix(value_at(c0), value_at(vec2(c1.x, c0.y)), f.x);
    let bottom = mix(value_at(vec2(c0.x, c1.y)), value_at(c1), f.x);
    return mix(top, bottom, f.y);
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let value = sample_field(in.uv);
    let t = (value - settings.range_min) / (settings.range_max - settings.range_min);
    var rgb = colormap(settings.colormap, t);

    // Compiled in only for materials whose pipeline was specialized with the
    // CONTOURS shader def (see `ColormapMaterial::specialize`).
    @if(CONTOURS) {
        // Distance to the nearest contour, measured in pixels thanks to fwidth
        // (how much `level` changes from one pixel to the next).
        let level = t * settings.contour_levels;
        let pixels = abs(fract(level + 0.5) - 0.5) / max(fwidth(level), 1e-5);
        let line = 1.0 - clamp(pixels - 0.5, 0.0, 1.0);
        // No lines where the value is clipped to the ends of the range.
        let inside = t > 0.0 && t < 1.0;
        rgb = mix(rgb, vec3(0.0), select(0.0, 0.65 * line, inside));
    }

    return vec4(rgb, 1.0);
}
