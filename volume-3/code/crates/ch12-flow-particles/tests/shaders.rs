//! What Hanabi makes of the chapter's effects, without a GPU.

use bevy_hanabi::{
    Attribute, EffectShaderSources, EvalContext, ExprWriter, ModifierContext,
    ParticleLayout, PropertyLayout, ShaderWriter, TextureLayout,
};
use ch12_flow_particles::cylinder::CylinderFlow;
use ch12_flow_particles::effects::{cylinder_effect, room_effect, streakline_effect};
use ch12_flow_particles::room::{RoomLayout, RoomModel};

#[test]
fn every_effect_generates_its_shaders() {
    let room = RoomModel::new(RoomLayout::default());
    for effect in [
        cylinder_effect(&CylinderFlow::default(), 1024),
        streakline_effect(&CylinderFlow::default()),
        room_effect(&room, 1.2, 1024),
    ] {
        let sources = EffectShaderSources::generate(&effect, None, 0)
            .unwrap_or_else(|e| panic!("{}: {e}", effect.name));
        // The update pass reads the textures, so it binds them.
        assert!(sources.update_shader_source.contains("material_texture_0"));
        // Per particle: position, velocity, age, lifetime and color (and a
        // ribbon's ID), 36 or 40 bytes of data in 48: a vec3 is aligned to
        // 16 bytes in WGSL.
        assert_eq!(effect.particle_layout().size(), 48, "{}", effect.name);
    }
}

// ANCHOR: swizzle_test
/// At the pinned commit, a component of an arithmetic expression is written
/// without parentheses, so `.x` applies to the last operand only, and the
/// result is a vector where a scalar was meant. Where WGSL needs a scalar,
/// the shader fails to compile; where it accepts a vector, the value is
/// wrong without a word. When this test fails, Hanabi has fixed it.
#[test]
fn a_component_of_a_sum_applies_to_its_last_term() {
    let w = ExprWriter::new();
    let x = (w.attr(Attribute::POSITION) + w.attr(Attribute::VELOCITY))
        .x()
        .expr();
    let module = w.finish();
    let particles = ParticleLayout::new()
        .append(Attribute::POSITION)
        .append(Attribute::VELOCITY)
        .build();
    let (properties, textures) = (PropertyLayout::default(), TextureLayout::default());
    let mut writer =
        ShaderWriter::new(ModifierContext::Update, &properties, &particles, &textures);
    let code = writer.eval(&module, x).unwrap();
    assert_eq!(code, "(particle.position) + (particle.velocity).x");
}
// ANCHOR_END: swizzle_test
