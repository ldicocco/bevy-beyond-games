# bevy_hanabi: two bug reports, drafted

**Not filed.** Two bugs of Volume 3, Chapter 12, found on the port's merge commit
`77630ff1` (19 and 22 October) and checked again on main at `d277555d` on 25 October,
after the maintainer merged the fixes of #577, #578 and #582 (Appendix C of the plan):
both still reproduce there. Both are in the release, 0.20.0 of 1 November, whose
source is `d277555d`'s but for documentation, so the line numbers below hold for it
(checked on 2 November). Filing them is the author's decision. The texts below are
ready to paste as two issues of [djeedai/bevy_hanabi](https://github.com/djeedai/bevy_hanabi);
on GitHub, paragraphs are unwrapped.

Neither affects the chapter's programs: no expression takes a component of an
arithmetic expression (a test pins the generated code), and no two effects with the
same texture slots have different images. The chapter's pitfalls describe both.

## The swizzle

**Title:** A component of an arithmetic expression applies to its last operand only: `(a) + (b).x`

**Version:** 0.20.0 (Bevy 0.20; found on `main` at 77630ff and d277555). 0.19.0 has the same code.

**What happens:** `.x()` (and `.y()`, `.z()`, `.w()`) on a binary expression is written as the
expression followed by `.x`, without parentheses. A binary operator writes `(a) + (b)`, so the
component access binds to the right operand only.

**Repro**, without a GPU:

```rust
use bevy_hanabi::{
    Attribute, EvalContext, ExprWriter, ModifierContext, ParticleLayout, PropertyLayout,
    ShaderWriter, TextureLayout,
};

#[test]
fn component_of_a_sum() {
    let w = ExprWriter::new();
    let x = (w.attr(Attribute::POSITION) + w.attr(Attribute::VELOCITY)).x().expr();
    let module = w.finish();
    let particles = ParticleLayout::new()
        .append(Attribute::POSITION)
        .append(Attribute::VELOCITY)
        .build();
    let (properties, textures) = (PropertyLayout::default(), TextureLayout::default());
    let mut writer =
        ShaderWriter::new(ModifierContext::Update, &properties, &particles, &textures);
    let code = writer.eval(&module, x).unwrap();
    // Expected: "((particle.position) + (particle.velocity)).x"
    assert_eq!(code, "(particle.position) + (particle.velocity).x");
}
```

**Effects:**

- Where the operand is a scalar, the shader fails to compile. For example, with a scalar
  property `jitter`, `((w.rand(VectorType::VEC2F) - w.lit(0.5)) * w.lit(2.) * w.prop(jitter)).x()`
  gives `... * (properties[properties_array_index].jitter).x`, and the log shows:

  ```text
  ERROR bevy_render::render_resource::pipeline_cache: failed to create shader module: ...
  Shader '' parsing error: invalid field accessor `x`
  ```

  The effect is then not drawn, with nothing else reported.
- Where the operand is a vector, the result is a vector where a scalar was meant
  (`vec3 + f32` is valid WGSL), so the value is wrong without any error.

**Cause:** `Expr::eval`, `src/graph/expr.rs:1199`, for non-functional unary operators:

```rust
format!("{}.{}", expr, op.to_wgsl_string())
```

**Possible fix:** parenthesize the operand, `format!("({}).{}", expr, op.to_wgsl_string())`.
`(particle.position).x` and `(vec4<f32>(0.,0.,0.,1.)).x` are valid WGSL. The test at
`src/graph/expr.rs:4911` asserts the current form and would need the parentheses too.

**Workaround:** take components only of attributes, properties and function results, and
never of an arithmetic expression (for example, draw two random scalars instead of a
`vec2` and its components).

## The material bind group

> **12 November 2026:** a contributor opened
> [#586](https://github.com/djeedai/bevy_hanabi/pull/586) on 4 November, "Fix
> PropertyBindGroupKey not including bound textures", independently: it adds the bound
> images' `AssetId`s to `PropertyBindGroupKey` (`new` and `texture_only` take the
> effect's textures), which fixes problem 1 below. Problem 2 is not fixed by it: an
> image replaced through `Assets::get_mut` keeps its `AssetId`, so the key is unchanged
> and the stale bind group stays. Not merged and not reviewed on 12 November. If the
> issue is filed, it would be problem 2 alone, pointing at #586 for problem 1; or a
> comment on #586 could describe problem 2. Either is the author's call.

**Title:** Effects with the same texture slots share one material bind group, and draw each other's images (since #560)

**Version:** 0.20.0 (Bevy 0.20; found on `main` at 77630ff and d277555, unchanged by #583), macOS, Metal (Apple M4 Pro).

**What happens:**

1. Two effects with the same texture layout (one 2D slot) and different images in their
   `EffectMaterial` both draw the images of one of them.
2. An image replaced by one of another size (same handle, through `Assets::get_mut`) is
   never rebound: the effect goes on drawing the old texture.

**Repro:** the example below, `examples/material_cache.rs` (plus `[[example]] name =
"material_cache"` in `Cargo.toml`). Each run takes a screenshot at frame 300 and exits.

| Mode | Setup | Expected | Seen |
|---|---|---|---|
| `two` | left: red, 8x8 disc; right: green, 8x8 white square | red discs, green squares | **both draw discs** |
| `square` | the green effect alone | squares | squares |
| `resize` | the green effect alone; at frame 60 its image becomes a 32x32 disc | discs | **still squares** |
| `same` | as `resize`, with an 8x8 disc | discs | discs |

`same` works because Bevy's `GpuImage::prepare_asset` writes the new pixels into the
existing texture when size, format and usage are unchanged, so the stale bind group
happens to see them.

**Cause, I think:** since #560 the material textures are bound in the `spawner@2` bind
group, which `PropertyBindGroups::make_bind_group` creates (`src/render/property.rs:875`,
textures at `:952`) and caches in `property_bind_groups: HashMap<PropertyBindGroupKey,
[BindGroup; 2]>` (`:854`). `PropertyBindGroupKey` (`:804`) holds the property buffer
index, the binding size and the `TextureLayout`, but not the images. Effects without
properties all get `PropertyBindGroupKey::texture_only(layout)` with buffer index 0
(`src/render/mod.rs:4761`), so the first bind group made for a layout is used for every
batch with that layout. The cache is only cleared when the spawner, batch info or prefix
sum buffer is reallocated (`src/render/mod.rs:4888`, `:4898`, `:4909`). The image-change
handling at `src/render/mod.rs:5865` removes entries from `EffectBindGroups::images`,
which nothing inserts into any more, so it no longer invalidates anything.

The first problem is new with #560: 0.19.0 cached material bind groups by `Material`, the
layout and the images' `AssetId`s (`material_bind_groups`, `src/render/mod.rs:5030` at
v0.19.0), and it is the symptom of #167 (2023), fixed then as a batching bug. The second
one probably predates it: reading 0.19.0, nothing removes `material_bind_groups` entries
when an image changes either (not run on 0.19.0).

**Possible fix:** put the images' `AssetId`s (the `Material` built in `make_bind_group`)
into the cache key, or cache the material part separately by `Material` as before #560;
and drop the entries that use an image on `AssetEvent::Modified` and
`AssetEvent::Removed`. #583, the fix for #582, changed the same function but not the key.

<details><summary><code>examples/material_cache.rs</code></summary>

```rust
//! Repro: the spawner@2 bind group, which holds an effect's material textures,
//! is cached by property buffer, binding size and texture layout, not by the
//! images bound.
//!
//! - `two`: two effects with the same texture layout and different images.
//!   Left: red particles with a disc texture. Right: green particles with a
//!   square (all white) texture. Expected: red discs, green squares.
//! - `resize`: one effect with a square 8x8 texture; at frame 60 the image is
//!   replaced, same handle, by a 32x32 disc. Expected: discs after frame 60.
//! - `same`: as `resize`, but the disc is 8x8, the size of the square.
//! - `square`: the square effect alone, as a control.
//!
//! cargo run --example material_cache -- two|resize|same|square <out.png>

use bevy::{
    asset::RenderAssetUsages,
    core_pipeline::tonemapping::Tonemapping,
    prelude::*,
    render::{
        render_resource::{Extent3d, TextureDimension, TextureFormat},
        view::screenshot::{save_to_disk, Screenshot},
    },
};
use bevy_hanabi::prelude::*;

#[derive(Resource)]
struct Repro {
    mode: String,
    out: String,
    right: Handle<Image>,
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let mode = args.get(1).cloned().unwrap_or_else(|| "two".into());
    let out = args
        .get(2)
        .cloned()
        .unwrap_or_else(|| format!("material_cache_{mode}.png"));
    App::new()
        .insert_resource(ClearColor(Color::srgb(0.1, 0.1, 0.1)))
        .add_plugins((DefaultPlugins, HanabiPlugin))
        .insert_resource(Repro {
            mode,
            out,
            right: Handle::default(),
        })
        .add_systems(Startup, setup)
        .add_systems(Update, frames)
        .run();
}

/// An RGBA8 image whose red channel is 255 inside a disc and 0 outside.
fn disc(size: u32) -> Image {
    let r = size as f32 / 2.0;
    let mut data = Vec::with_capacity((size * size * 4) as usize);
    for y in 0..size {
        for x in 0..size {
            let (dx, dy) = (x as f32 + 0.5 - r, y as f32 + 0.5 - r);
            let v = if dx * dx + dy * dy <= r * r { 255 } else { 0 };
            data.extend_from_slice(&[v, v, v, 255]);
        }
    }
    image(size, data)
}

/// An RGBA8 image that is white everywhere.
fn square(size: u32) -> Image {
    image(size, vec![255; (size * size * 4) as usize])
}

fn image(size: u32, data: Vec<u8>) -> Image {
    Image::new(
        Extent3d {
            width: size,
            height: size,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba8Unorm,
        RenderAssetUsages::default(),
    )
}

fn effect(color: Vec4) -> EffectAsset {
    let w = ExprWriter::new();
    let init_pos = SetPositionSphereModifier {
        center: w.lit(Vec3::ZERO).expr(),
        radius: w.lit(1.0).expr(),
        dimension: ShapeDimension::Volume,
    };
    let init_age = SetAttributeModifier::new(Attribute::AGE, w.lit(0.).expr());
    let init_lifetime = SetAttributeModifier::new(Attribute::LIFETIME, w.lit(4.).expr());
    let init_color =
        SetAttributeModifier::new(Attribute::COLOR, w.lit(color).pack4x8unorm().expr());
    let cutoff = w.lit(0.5).expr();
    let mut module = w.finish();
    module.add_texture_slot("shape", SlotDimension::D2);
    EffectAsset::new(4096, SpawnerSettings::rate(5.0.into()), module)
        .with_alpha_mode(bevy_hanabi::AlphaMode::Mask(cutoff))
        .init(init_pos)
        .init(init_age)
        .init(init_lifetime)
        .init(init_color)
        .render(ParticleTextureModifier {
            texture_slot: 0,
            sample_mapping: ImageSampleMapping::ModulateOpacityFromR,
        })
        .render(OrientModifier {
            mode: OrientMode::FaceCameraPosition,
            rotation: None,
        })
        .render(SetSizeModifier {
            size: Vec3::splat(0.4).into(),
        })
}

fn setup(
    mut commands: Commands,
    mut effects: ResMut<Assets<EffectAsset>>,
    mut images: ResMut<Assets<Image>>,
    mut repro: ResMut<Repro>,
) {
    commands.spawn((
        Camera3d::default(),
        Tonemapping::None,
        Transform::from_xyz(0.0, 0.0, 6.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));
    let right = images.add(square(8));
    repro.right = right.clone();
    if repro.mode == "two" {
        let left = images.add(disc(8));
        commands.spawn((
            ParticleEffect::new(effects.add(effect(Vec4::new(1.0, 0.2, 0.2, 1.0)))),
            EffectMaterial { images: vec![left] },
            Transform::from_xyz(-1.6, 0.0, 0.0),
        ));
    }
    commands.spawn((
        ParticleEffect::new(effects.add(effect(Vec4::new(0.2, 1.0, 0.2, 1.0)))),
        EffectMaterial {
            images: vec![right],
        },
        Transform::from_xyz(if repro.mode == "two" { 1.6 } else { 0.0 }, 0.0, 0.0),
    ));
}

fn frames(
    mut frame: Local<u32>,
    mut commands: Commands,
    mut images: ResMut<Assets<Image>>,
    repro: Res<Repro>,
    mut exit: MessageWriter<AppExit>,
) {
    *frame += 1;
    match *frame {
        60 if repro.mode == "resize" || repro.mode == "same" => {
            let size = if repro.mode == "resize" { 32 } else { 8 };
            *images.get_mut(&repro.right).unwrap() = disc(size);
            info!("frame 60: image replaced by a {size}x{size} disc");
        }
        300 => {
            commands
                .spawn(Screenshot::primary_window())
                .observe(save_to_disk(repro.out.clone()));
        }
        330 => {
            exit.write(AppExit::Success);
        }
        _ => {}
    }
}
```

</details>
