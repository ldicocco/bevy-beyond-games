// Gray-Scott reaction-diffusion on the GPU (example ch25_gpu_reaction_diffusion).
//
// Two chemicals A and B live on a grid, stored in the red and green channels of
// an rgba32float texture. Every `simulate` step reads the old state from `input` and
// writes the new state to `output`; the Rust side swaps the two textures
// ("ping-pong") between steps. `colorize` turns B into colors for display.

// ANCHOR: header
import super::colormaps::colormap;

// Must match `SimulationParams` in Rust.
struct SimulationParams {
    feed: f32,
    kill: f32,
    diffusion_a: f32,
    diffusion_b: f32,
    dt: f32,
    seed: u32,
    colormap: u32,
}

@group(0) @binding(0) var input: texture_storage_2d<rgba32float, read>;
@group(0) @binding(1) var output: texture_storage_2d<rgba32float, write>;
@group(0) @binding(2) var<uniform> params: SimulationParams;
@group(0) @binding(3) var display: texture_storage_2d<rgba16float, write>;

// `WORKGROUP_SIZE` comes from Rust as a shader def (see `init_pipelines`).
const WG: u32 = constants::WORKGROUP_SIZE;
// ANCHOR_END: header

fn hash(value: u32) -> u32 {
    var state = value;
    state = state ^ 2747636419u;
    state = state * 2654435769u;
    state = state ^ (state >> 16u);
    state = state * 2654435769u;
    state = state ^ (state >> 16u);
    state = state * 2654435769u;
    return state;
}

fn random(value: u32) -> f32 {
    return f32(hash(value)) / 4294967295.0;
}

// A = 1 and B = 0 everywhere, except in a few randomly chosen 32x32 blocks,
// whose central disc starts at A = 0.5, B = 0.25 plus a little noise.
@compute @workgroup_size(WG, WG, 1)
fn init(@builtin(global_invocation_id) id: vec3<u32>) {
    let size = textureDimensions(output);
    if id.x >= size.x || id.y >= size.y {
        return; // the last workgroups may stick out of the grid
    }
    let block = id.xy / 32u;
    let center = vec2<f32>(block * 32u + 16u);
    let seeded = random(((block.y << 16u) | block.x) ^ params.seed) > 0.8;
    let inside = seeded && distance(vec2<f32>(id.xy), center) < 12.0;
    let noise = 0.05 * random(((id.y << 16u) | id.x) ^ params.seed);
    let a = select(1.0, 0.5, inside);
    let b = select(0.0, 0.25 + noise, inside);
    textureStore(output, vec2<i32>(id.xy), vec4(a, b, 0.0, 1.0));
}

// ANCHOR: simulate
// Reads a cell with periodic (wrap-around) boundaries.
fn cell(p: vec2<i32>, size: vec2<i32>) -> vec2<f32> {
    return textureLoad(input, (p + size) % size).rg;
}

@compute @workgroup_size(WG, WG, 1)
fn simulate(@builtin(global_invocation_id) id: vec3<u32>) {
    let size = vec2<i32>(textureDimensions(input));
    let p = vec2<i32>(id.xy);
    if p.x >= size.x || p.y >= size.y {
        return;
    }
    let here = cell(p, size);
    // 3x3 Laplacian: weight 0.2 for edge neighbors, 0.05 for corners.
    let laplacian = 0.2 * (cell(p + vec2(1, 0), size) + cell(p - vec2(1, 0), size)
                         + cell(p + vec2(0, 1), size) + cell(p - vec2(0, 1), size))
                  + 0.05 * (cell(p + vec2(1, 1), size) + cell(p + vec2(-1, 1), size)
                          + cell(p + vec2(1, -1), size) + cell(p + vec2(-1, -1), size))
                  - here;
    let a = here.r;
    let b = here.g;
    let reaction = a * b * b;
    // dA/dt and dB/dt of the Gray-Scott model.
    let da = params.diffusion_a * laplacian.r - reaction + params.feed * (1.0 - a);
    let db = params.diffusion_b * laplacian.g + reaction
           - (params.kill + params.feed) * b;
    let next = clamp(here + params.dt * vec2(da, db), vec2(0.0), vec2(1.0));
    textureStore(output, p, vec4(next, 0.0, 1.0));
}

// ANCHOR_END: simulate

// ANCHOR: colorize
// Maps the concentration of B to a color in the display texture.
@compute @workgroup_size(WG, WG, 1)
fn colorize(@builtin(global_invocation_id) id: vec3<u32>) {
    let size = textureDimensions(input);
    if id.x >= size.x || id.y >= size.y {
        return;
    }
    let b = textureLoad(input, vec2<i32>(id.xy)).g;
    let rgb = colormap(params.colormap, b * 2.5);
    textureStore(display, vec2<i32>(id.xy), vec4(rgb, 1.0));
}
// ANCHOR_END: colorize
