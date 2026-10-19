//! The chapter's particle effects, built with Hanabi's expression API.

use bevy::prelude::*;
use bevy_egui::egui;
use bevy_hanabi::{
    Attribute, CompiledParticleEffect, CpuValue, EffectAsset, Expr, ExprHandle,
    ExprWriter, KillAabbModifier, KillSphereModifier, RoundModifier, ScalarType,
    SetAttributeModifier, SetPositionBoxModifier, SetSizeModifier, ShapeDimension,
    SimulationSpace, SlotDimension, SpawnerSettings, VectorType, WriterExpr,
    expr::TextureLoadExpr,
};

use crate::colormap::LUT_SIZE;
use crate::cylinder::CylinderFlow;
use crate::field::{cylinder_velocity, midpoint_velocity};
use crate::room::RoomModel;

/// Texture slot of the color map, in every effect of this crate.
pub const LUT_SLOT: u32 = 0;
/// Texture slot of the clean room's velocity field.
pub const VELOCITY_SLOT: u32 = 1;

/// Names of the properties the systems set every time the model changes.
pub mod property {
    /// Free-stream speed of the cylinder flow, m/s.
    pub const FREE_STREAM: &str = "free_stream";
    /// The speed at the top of the color map, m/s.
    pub const SPEED_MAX: &str = "speed_max";
    /// Particle lifetime, s.
    pub const LIFETIME: &str = "lifetime";
    /// Amplitude of random motion added to the computed velocity, m/s.
    pub const JITTER: &str = "jitter";
    /// Height of a streakline's release point, m.
    pub const SEED_Y: &str = "seed_y";
    /// 1 for midpoint steps, 0 for Hanabi's explicit Euler steps.
    pub const MIDPOINT: &str = "midpoint";
}

// ANCHOR: color_from_speed
/// The particle color for `speed`, looked up in the color map texture: the
/// map's index is the speed as a fraction of the property `speed_max`.
pub fn color_from_speed(
    w: &ExprWriter,
    speed: WriterExpr,
    speed_max: WriterExpr,
) -> ExprHandle {
    let t = (speed / speed_max).clamp(w.lit(0.0), w.lit(1.0));
    let index = (t * w.lit((LUT_SIZE - 1) as f32)).cast(ScalarType::Uint);
    let texel = index.vec2(w.lit(0u32)).expr();
    let rgba = w.push(Expr::TextureLoad(TextureLoadExpr {
        slot_index: LUT_SLOT,
        slot_dimension: SlotDimension::D2,
        coordinates: texel,
        array_index: None,
        mip_level: None,
    }));
    // COLOR is four 8-bit channels packed into a u32: 4 bytes per particle.
    rgba.pack4x8unorm().expr()
}
// ANCHOR_END: color_from_speed

/// Render modifiers for round dots of `size` meters.
fn dots(w: &ExprWriter, size: f32) -> (SetSizeModifier, RoundModifier) {
    let size = SetSizeModifier {
        size: CpuValue::Single(Vec3::splat(size)),
    };
    (
        size,
        RoundModifier {
            roundness: w.lit(1.0).expr(),
        },
    )
}

// ANCHOR: cylinder_effect
/// Particles carried by the cylinder flow, released evenly along the inlet
/// edge of the panel and colored by speed. Positions are in the effect's
/// local space, with the pipe's axis at the origin.
pub fn cylinder_effect(flow: &CylinderFlow, capacity: u32) -> EffectAsset {
    // ANCHOR: cylinder_properties
    let w = ExprWriter::new();
    let free_stream = w.add_property(property::FREE_STREAM, flow.free_stream.into());
    let speed_max = w.add_property(property::SPEED_MAX, flow.max_speed().into());
    let lifetime = w.add_property(property::LIFETIME, 1.0.into());
    let jitter = w.add_property(property::JITTER, 0.0.into());
    let midpoint = w.add_property(property::MIDPOINT, 1.0.into());
    // ANCHOR_END: cylinder_properties
    let h = flow.half_width;

    // ANCHOR: cylinder_init
    // Init: a random height on the inlet edge, age zero, the model's lifetime.
    // The particles of one frame are spread over the distance the free stream
    // covers in a frame; started on one line, they would march in columns.
    let y = (w.rand(ScalarType::Float) - w.lit(0.5)) * w.lit(2.0 * h);
    let x =
        w.lit(-h) + w.rand(ScalarType::Float) * w.prop(free_stream) * w.delta_time();
    let start = x.vec3(y, w.lit(0.0)).expr();
    let init_position = SetAttributeModifier::new(Attribute::POSITION, start);
    let init_age = SetAttributeModifier::new(Attribute::AGE, w.lit(0.0).expr());
    let init_lifetime =
        SetAttributeModifier::new(Attribute::LIFETIME, w.prop(lifetime).expr());
    // ANCHOR_END: cylinder_init

    // ANCHOR: cylinder_update
    // Update: the velocity is the formula at the particle's position, and
    // Hanabi moves the particle by velocity * dt (explicit Euler). With the
    // property `midpoint` at 1, the velocity is the field half a step ahead,
    // which makes the step a midpoint step.
    let field = |x, y| cylinder_velocity(&w, x, y, w.prop(free_stream), flow.radius);
    let p = w.attr(Attribute::POSITION);
    let (u, v) = field(p.clone().x(), p.clone().y());
    let (um, vm) = midpoint_velocity(&w, p.clone().x(), p.y(), w.delta_time(), field);
    let k = w.prop(midpoint);
    let step_u = u.clone() + (um - u.clone()) * k.clone();
    let step_v = v.clone() + (vm - v.clone()) * k;
    // Illustrative only: a random velocity of up to `jitter` m/s per axis,
    // drawn anew every frame. Zero unless the user asks for it. Two scalar
    // random numbers, not one vector: `.x()` on an arithmetic expression
    // generates invalid WGSL at this commit (see the chapter).
    let noise =
        || (w.rand(ScalarType::Float) - w.lit(0.5)) * w.lit(2.0) * w.prop(jitter);
    let velocity = (step_u + noise()).vec3(step_v + noise(), w.lit(0.0)).expr();
    let set_velocity = SetAttributeModifier::new(Attribute::VELOCITY, velocity);
    // The color shows the computed speed.
    let speed = (u.clone() * u + v.clone() * v).sqrt();
    let color = color_from_speed(&w, speed, w.prop(speed_max));
    let set_color = SetAttributeModifier::new(Attribute::COLOR, color);
    // ANCHOR_END: cylinder_update

    // ANCHOR: cylinder_rest
    // Kill particles that leave the panel, or that numerical error carried
    // into the pipe (where the formula does not hold).
    let panel = KillAabbModifier::new(
        w.lit(Vec3::ZERO).expr(),
        w.lit(Vec3::new(h + 0.01, h + 0.01, 1.0)).expr(),
    );
    let pipe = KillSphereModifier::new(
        w.lit(Vec3::ZERO).expr(),
        w.lit(flow.radius * flow.radius).expr(),
    )
    .with_kill_inside(true);
    let (size, round) = dots(&w, 0.008);

    let mut module = w.finish();
    module.add_texture_slot("color_map", SlotDimension::D2);

    let spawner = SpawnerSettings::rate(flow.spawn_rate().into());
    EffectAsset::new(capacity, spawner, module)
        .with_name("cylinder_flow")
        .with_simulation_space(SimulationSpace::Local)
        .init(init_position)
        .init(init_age)
        .init(init_lifetime)
        .update(set_velocity)
        .update(set_color)
        .update(panel)
        .update(pipe)
        .render(size)
        .render(round)
    // ANCHOR_END: cylinder_rest
}
// ANCHOR_END: cylinder_effect

// ANCHOR: streakline_effect
/// A streakline: particles released one after the other from one point on
/// the inlet edge, at the height in the property `seed_y`, joined into a
/// ribbon. All particles of an instance share one `RIBBON_ID`; Hanabi sorts
/// them by age and draws a quad from each to the one released before it.
pub fn streakline_effect(flow: &CylinderFlow) -> EffectAsset {
    let w = ExprWriter::new();
    let free_stream = w.add_property(property::FREE_STREAM, flow.free_stream.into());
    let speed_max = w.add_property(property::SPEED_MAX, flow.max_speed().into());
    let lifetime = w.add_property(property::LIFETIME, 1.0.into());
    let seed_y = w.add_property(property::SEED_Y, 0.0.into());
    let h = flow.half_width;

    let start = w.lit(-h).vec3(w.prop(seed_y), w.lit(0.0)).expr();
    let init_position = SetAttributeModifier::new(Attribute::POSITION, start);
    let init_age = SetAttributeModifier::new(Attribute::AGE, w.lit(0.0).expr());
    let init_lifetime =
        SetAttributeModifier::new(Attribute::LIFETIME, w.prop(lifetime).expr());
    let ribbon = SetAttributeModifier::new(Attribute::RIBBON_ID, w.lit(0u32).expr());

    // Midpoint steps, as for the dots; the color shows the speed where the
    // particle is.
    let field = |x, y| cylinder_velocity(&w, x, y, w.prop(free_stream), flow.radius);
    let p = w.attr(Attribute::POSITION);
    let (u, v) = field(p.clone().x(), p.clone().y());
    let (um, vm) = midpoint_velocity(&w, p.clone().x(), p.y(), w.delta_time(), field);
    let velocity = um.vec3(vm, w.lit(0.0)).expr();
    let speed = (u.clone() * u + v.clone() * v).sqrt();
    let color = color_from_speed(&w, speed, w.prop(speed_max));
    let panel = KillAabbModifier::new(
        w.lit(Vec3::ZERO).expr(),
        w.lit(Vec3::new(h + 0.01, h + 0.01, 1.0)).expr(),
    );

    let mut module = w.finish();
    module.add_texture_slot("color_map", SlotDimension::D2);
    // A ribbon's quads are as long as the gap between two particles, and as
    // wide as the size's y component: 5 mm.
    let width = SetSizeModifier {
        size: CpuValue::Single(Vec3::new(1.0, 0.005, 1.0)),
    };
    // One particle per frame at 60 frames per second: more would start at
    // the same point in the same frame, and draw nothing. 1,024 slots hold
    // 60 particles a second for the 16 s that the slowest speed, 0.2 m/s,
    // needs to cross the panel.
    EffectAsset::new(1024, SpawnerSettings::rate(60.0.into()), module)
        .with_name("streakline")
        .with_simulation_space(SimulationSpace::Local)
        .init(init_position)
        .init(init_age)
        .init(init_lifetime)
        .init(ribbon)
        .update(SetAttributeModifier::new(Attribute::VELOCITY, velocity))
        .update(SetAttributeModifier::new(Attribute::COLOR, color))
        .update(panel)
        .render(width)
}
// ANCHOR_END: streakline_effect

// ANCHOR: velocity_lookup
/// The clean room's velocity at the particle's position, bilinearly
/// interpolated between the four nearest cell centers of the velocity
/// texture. `textureLoad` reads one texel without filtering, so the
/// interpolation is written out.
fn room_velocity(w: &ExprWriter, room: &RoomModel) -> WriterExpr {
    let grid = room.grid();
    let p = w.attr(Attribute::POSITION);
    // Position in cell units, relative to the first cell's center.
    let g = p.clone().x().vec2(p.y()) / w.lit(grid.cell) - w.lit(0.5);
    let last = Vec2::new(grid.nx as f32 - 2.0, grid.ny as f32 - 2.0);
    let i0 = g.clone().floor().clamp(w.lit(Vec2::ZERO), w.lit(last));
    let f = (g - i0.clone()).clamp(w.lit(Vec2::ZERO), w.lit(Vec2::ONE));
    let load = |offset: Vec2| {
        let texel = (i0.clone() + w.lit(offset)).cast(VectorType::VEC2U).expr();
        w.push(Expr::TextureLoad(TextureLoadExpr {
            slot_index: VELOCITY_SLOT,
            slot_dimension: SlotDimension::D2,
            coordinates: texel,
            array_index: None,
            mip_level: None,
        }))
    };
    let bottom = load(Vec2::ZERO).mix(load(Vec2::X), f.clone().x());
    let top = load(Vec2::Y).mix(load(Vec2::ONE), f.clone().x());
    bottom.mix(top, f.y())
}
// ANCHOR_END: velocity_lookup

// ANCHOR: room_effect
/// Particles released evenly over the face of one fan filter unit (FFU) and
/// carried by the clean room's computed flow. Positions are global: the
/// room's floor starts at the world origin, and each FFU's effect entity
/// sits at the center of its face.
pub fn room_effect(room: &RoomModel, ffu_width: f32, capacity: u32) -> EffectAsset {
    let w = ExprWriter::new();
    let speed_max = w.add_property(property::SPEED_MAX, room.color_scale_max().into());
    let lifetime = w.add_property(property::LIFETIME, 1.0.into());

    let init_position = SetPositionBoxModifier {
        center: w.lit(Vec3::ZERO).expr(),
        extent: w.lit(Vec3::new(ffu_width, 0.0, 0.0)).expr(),
        dimension: ShapeDimension::Volume,
    };
    let init_age = SetAttributeModifier::new(Attribute::AGE, w.lit(0.0).expr());
    let init_lifetime =
        SetAttributeModifier::new(Attribute::LIFETIME, w.prop(lifetime).expr());

    let v = room_velocity(&w, room);
    let velocity = v.clone().x().vec3(v.clone().y(), w.lit(0.0)).expr();
    let set_velocity = SetAttributeModifier::new(Attribute::VELOCITY, velocity);
    let speed = (v.clone().x() * v.clone().x() + v.clone().y() * v.y()).sqrt();
    let color = color_from_speed(&w, speed, w.prop(speed_max));
    let set_color = SetAttributeModifier::new(Attribute::COLOR, color);

    // Particles leave through the return grilles in the walls: kill them
    // once they are outside the room. Kill any that drift into the machine.
    let half = room.size() / 2.0;
    let in_room = KillAabbModifier::new(
        w.lit(half.extend(0.0)).expr(),
        w.lit(half.extend(1.0)).expr(),
    );
    let machine = room.machine();
    let in_machine = KillAabbModifier::new(
        w.lit(machine.center().extend(0.0)).expr(),
        w.lit(machine.half_size().extend(1.0)).expr(),
    )
    .with_kill_inside(true);
    let (size, round) = dots(&w, 0.012);

    let mut module = w.finish();
    module.add_texture_slot("color_map", SlotDimension::D2);
    module.add_texture_slot("velocity", SlotDimension::D2);

    // The systems set each FFU's spawn rate from its flow.
    EffectAsset::new(capacity, SpawnerSettings::rate(0.0.into()), module)
        .with_name("clean_room")
        .with_simulation_space(SimulationSpace::Global)
        .init(init_position)
        .init(init_age)
        .init(init_lifetime)
        .update(set_velocity)
        .update(set_color)
        .update(in_room)
        .update(in_machine)
        .render(size)
        .render(round)
}
// ANCHOR_END: room_effect

// ANCHOR: effect_status
/// A status line for a panel: do the effects run? An effect whose init or
/// update shader failed to compile never becomes ready and draws nothing,
/// and the only other sign of it is an error in the log.
pub fn effect_status(
    ui: &mut egui::Ui,
    effects: &Query<&CompiledParticleEffect>,
    elapsed_s: f32,
) {
    let total = effects.iter().count();
    let ready = effects.iter().filter(|e| e.is_ready()).count();
    if ready == total {
        ui.label(format!("GPU effects: {ready} of {total} ready"));
    } else if elapsed_s < 5.0 {
        ui.label("GPU effects: compiling shaders");
    } else {
        let missing = total - ready;
        let text = format!("GPU effects: {missing} of {total} NOT READY, see the log");
        ui.colored_label(egui::Color32::from_rgb(230, 90, 70), text);
    }
}
// ANCHOR_END: effect_status
