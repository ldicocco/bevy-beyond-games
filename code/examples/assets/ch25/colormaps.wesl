// Colormaps shared by the Chapter 25 shaders. Other WESL files in this folder
// import them with `import super::colormaps::colormap;`.
//
// Each table holds sRGB-encoded samples of a well-known colormap (matplotlib's
// viridis and inferno, ColorBrewer's RdBu reversed). We interpolate between the
// samples in sRGB, like matplotlib does, and return *linear* RGB, which is what
// a shader must output when the target texture is sRGB.

const COLORMAP_VIRIDIS: u32 = 0u;
const COLORMAP_INFERNO: u32 = 1u;
const COLORMAP_DIVERGING: u32 = 2u;
const COLORMAP_GRAY: u32 = 3u;

// ANCHOR: tables
// All tables have 11 slots; 10-sample maps repeat their last color.
alias ColorTable = array<vec3<f32>, 11>;

const VIRIDIS = ColorTable(
    vec3(0.267, 0.004, 0.329), vec3(0.282, 0.157, 0.471), vec3(0.243, 0.290, 0.537),
    vec3(0.192, 0.408, 0.557), vec3(0.149, 0.510, 0.557), vec3(0.122, 0.620, 0.537),
    vec3(0.208, 0.718, 0.475), vec3(0.427, 0.804, 0.349), vec3(0.706, 0.871, 0.173),
    vec3(0.992, 0.906, 0.145), vec3(0.992, 0.906, 0.145),
);

const INFERNO = ColorTable(
    vec3(0.000, 0.000, 0.016), vec3(0.106, 0.047, 0.259), vec3(0.294, 0.047, 0.420),
    vec3(0.471, 0.110, 0.427), vec3(0.647, 0.173, 0.376), vec3(0.812, 0.267, 0.275),
    vec3(0.929, 0.412, 0.145), vec3(0.984, 0.604, 0.024), vec3(0.969, 0.816, 0.235),
    vec3(0.988, 1.000, 0.643), vec3(0.988, 1.000, 0.643),
);
// ANCHOR_END: tables

// Blue for negative, white for zero, red for positive values.
const DIVERGING = ColorTable(
    vec3(0.020, 0.188, 0.380), vec3(0.129, 0.400, 0.675), vec3(0.263, 0.576, 0.765),
    vec3(0.573, 0.773, 0.871), vec3(0.820, 0.898, 0.941), vec3(0.969, 0.969, 0.969),
    vec3(0.992, 0.859, 0.780), vec3(0.957, 0.647, 0.510), vec3(0.839, 0.376, 0.302),
    vec3(0.698, 0.094, 0.169), vec3(0.404, 0.000, 0.122),
);

fn srgb_to_linear(c: vec3<f32>) -> vec3<f32> {
    let low = c / 12.92;
    let high = pow((c + 0.055) / 1.055, vec3(2.4));
    return select(high, low, c <= vec3(0.04045));
}

// ANCHOR: lookup
// Piecewise-linear interpolation between the first `count` entries of `table`.
fn sample_table(table: ColorTable, count: u32, t: f32) -> vec3<f32> {
    // A function-local copy can be indexed with a run-time index.
    var stops = table;
    let x = clamp(t, 0.0, 1.0) * f32(count - 1u);
    let i = min(u32(x), count - 2u);
    return mix(stops[i], stops[i + 1u], x - f32(i));
}

// Maps `t` in [0, 1] to linear RGB using colormap number `which`.
fn colormap(which: u32, t: f32) -> vec3<f32> {
    var srgb: vec3<f32>;
    switch which {
        case COLORMAP_INFERNO: { srgb = sample_table(INFERNO, 10u, t); }
        case COLORMAP_DIVERGING: { srgb = sample_table(DIVERGING, 11u, t); }
        case COLORMAP_GRAY: { srgb = vec3(clamp(t, 0.0, 1.0)); }
        default: { srgb = sample_table(VIRIDIS, 10u, t); }
    }
    return srgb_to_linear(srgb);
}
// ANCHOR_END: lookup
