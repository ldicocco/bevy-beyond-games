// harness: window frame=2100
//! Filtered air in a clean room: fan filter units (FFUs) in the ceiling, a
//! machine on the floor, return grilles low in both side walls. The flow is
//! computed by a small potential-flow model in the app's systems; its
//! velocity field goes to the GPU as a texture, and Hanabi's particles follow
//! it. Spawn rates follow each FFU's flow, so that every particle stands for
//! the same volume of air.
//!
//! Controls: [1] to [4] switch an FFU on or off; the panel has the same
//! switches and the face velocity. `--switch-off N` switches FFU N off after
//! 5 s, for a run without input.
//!
//! Run with: `cargo run -p ch12-flow-particles --example ch12_cleanroom`

use bevy::asset::RenderAssetUsages;
use bevy::camera::ScalingMode;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy_egui::{EguiContexts, EguiPlugin, EguiPrimaryContextPass, egui};
use bevy_hanabi::{
    CompiledParticleEffect, EffectAsset, EffectMaterial, EffectProperties,
    EffectSpawner, HanabiPlugin, ParticleEffect, SpawnerSettings,
};
use ch12_flow_particles::colormap::{legend, lut_image};
use ch12_flow_particles::effects::{effect_status, property, room_effect};
use ch12_flow_particles::room::{RoomLayout, RoomModel, Transit};

/// Seeding density: particles per square meter of the section.
const PARTICLES_PER_M2: f32 = 1200.0;
/// Particles each FFU's effect can hold at once.
const CAPACITY: u32 = 16_384;

/// The velocity texture the particles read, written from the model.
#[derive(Resource)]
struct VelocityTexture(Handle<Image>);

/// What the model says the view needs, computed whenever the model changes.
#[derive(Resource, Default)]
struct ViewPlan {
    lifetime: f32,
    transits: Vec<Option<Transit>>,
    /// Particles alive in all FFUs' effects at once, by Little's law.
    alive: f32,
}

/// The effect entity of one FFU, by the FFU's index (counted from 0).
#[derive(Component)]
struct FfuEmitter(usize);

/// `--switch-off N`: the FFU (counted from 0) to switch off after 5 s.
#[derive(Resource)]
struct SwitchOff(Option<usize>);

fn main() {
    App::new()
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: "ch12 - clean room".into(),
                resolution: (1280, 720).into(),
                ..default()
            }),
            ..default()
        }))
        .add_plugins((HanabiPlugin, EguiPlugin::default()))
        .insert_resource(ClearColor(Color::srgb(0.06, 0.07, 0.09)))
        .insert_resource(RoomModel::new(RoomLayout::default()))
        .init_resource::<ViewPlan>()
        .insert_resource(SwitchOff(switch_off_arg()))
        .add_systems(Startup, setup)
        // ANCHOR: schedule
        .add_systems(
            Update,
            (
                (toggle_ffus, scripted_switch_off),
                (upload_velocity, plan_view, drive_emitters)
                    .chain()
                    .run_if(resource_changed::<RoomModel>),
                draw_room,
            )
                .chain(),
        )
        // ANCHOR_END: schedule
        .add_systems(EguiPrimaryContextPass, panel)
        .run();
}

fn setup(
    mut commands: Commands,
    model: Res<RoomModel>,
    mut images: ResMut<Assets<Image>>,
    mut effects: ResMut<Assets<EffectAsset>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<ColorMaterial>>,
) {
    let size = model.size();
    commands.spawn((
        Camera2d,
        Projection::Orthographic(OrthographicProjection {
            scaling_mode: ScalingMode::FixedVertical {
                viewport_height: 5.1,
            },
            ..OrthographicProjection::default_2d()
        }),
        // The room on the left, the panel on the right.
        Transform::from_xyz(4.05, 1.55, 0.0),
    ));

    // ANCHOR: velocity_texture
    // One texel per grid cell: (u, v) in m/s in the red and green channels.
    // Rgba16Float can be filtered, which Hanabi's texture slots require of a
    // float texture. The main world keeps the image (the default usages), so
    // that the model can rewrite it.
    let grid = model.grid();
    let velocity = images.add(Image::new_fill(
        Extent3d {
            width: grid.nx as u32,
            height: grid.ny as u32,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        &[0; 8],
        TextureFormat::Rgba16Float,
        RenderAssetUsages::default(),
    ));
    commands.insert_resource(VelocityTexture(velocity.clone()));
    // ANCHOR_END: velocity_texture

    // ANCHOR: emitters
    let lut = images.add(lut_image());
    let layout = model.layout();
    let width = layout.ffus[0].x.1 - layout.ffus[0].x.0;
    let effect = effects.add(room_effect(&model, width, CAPACITY));
    for (index, ffu) in layout.ffus.iter().enumerate() {
        let center = Vec2::new((ffu.x.0 + ffu.x.1) / 2.0, size.y - 0.5 * grid.cell);
        commands.spawn((
            FfuEmitter(index),
            ParticleEffect::new(effect.clone()),
            // Slot 0 is the color map, slot 1 the velocity field.
            EffectMaterial {
                images: vec![lut.clone(), velocity.clone()],
            },
            EffectSpawner::new(&SpawnerSettings::rate(0.0.into())),
            EffectProperties::default(),
            Transform::from_translation(center.extend(0.0)),
        ));
    }
    // ANCHOR_END: emitters

    // The machine, drawn behind the particles.
    let machine = model.machine();
    commands.spawn((
        Mesh2d(meshes.add(Rectangle::from_size(machine.size()))),
        MeshMaterial2d(materials.add(Color::srgb(0.30, 0.33, 0.38))),
        Transform::from_translation(machine.center().extend(-1.0)),
    ));
    let label = |text: &str, at: Vec2| {
        (
            Text2d::new(text),
            TextFont::from_font_size(FontSize::Px(14.0)),
            TextColor(Color::srgb(0.75, 0.78, 0.82)),
            Transform::from_translation(at.extend(1.0)).with_scale(Vec3::splat(0.0065)),
        )
    };
    commands.spawn(label("machine", machine.center()));
    commands.spawn(label("return", Vec2::new(-0.3, 0.35)));
    commands.spawn(label("return", Vec2::new(size.x + 0.3, 0.35)));
    for (i, ffu) in layout.ffus.iter().enumerate() {
        let x = (ffu.x.0 + ffu.x.1) / 2.0;
        commands.spawn(label(
            &format!("FFU {}", i + 1),
            Vec2::new(x, size.y + 0.18),
        ));
    }
}

// ANCHOR: upload_velocity
/// Write the model's cell velocities into the texture. Bevy 0.20 copies the
/// new pixels into the same GPU texture, so the bind group Hanabi made for
/// the effect stays valid.
fn upload_velocity(
    model: Res<RoomModel>,
    texture: Res<VelocityTexture>,
    mut images: ResMut<Assets<Image>>,
) -> Result {
    let grid = model.grid();
    let mut image = images.get_mut(&texture.0).ok_or("no velocity texture")?;
    for j in 0..grid.ny {
        for i in 0..grid.nx {
            let v = model.cell_velocity(i, j);
            let texel = Color::linear_rgba(v.x, v.y, 0.0, 1.0);
            image.set_color_at(i as u32, j as u32, texel)?;
        }
    }
    Ok(())
}
// ANCHOR_END: upload_velocity

// ANCHOR: plan_view
/// Ask the model how long the air from each FFU takes to leave. The slowest
/// pathline, plus 10 %, is the particles' lifetime; with it, Little's law
/// says how many particles are alive at once.
fn plan_view(model: Res<RoomModel>, mut plan: ResMut<ViewPlan>) {
    let ffus = &model.layout().ffus;
    plan.transits = ffus
        .iter()
        .enumerate()
        .map(|(i, ffu)| ffu.on.then(|| model.transit(i, 40, 60.0)))
        .collect();
    let slowest = plan
        .transits
        .iter()
        .flatten()
        .map(|t| t.max_s)
        .fold(0.0, f32::max);
    plan.lifetime = 1.1 * slowest;
    plan.alive = plan
        .transits
        .iter()
        .enumerate()
        .filter_map(|(i, &transit)| {
            let transit = transit?;
            let rate = PARTICLES_PER_M2 * model.ffu_section_flow(i);
            Some(rate * transit.mean_residence(plan.lifetime))
        })
        .sum();
}
// ANCHOR_END: plan_view

// ANCHOR: drive_emitters
/// Each FFU's spawn rate follows its flow, so that every particle stands for
/// the same volume of air; a stopped FFU spawns nothing.
fn drive_emitters(
    model: Res<RoomModel>,
    plan: Res<ViewPlan>,
    mut emitters: Query<(&FfuEmitter, &mut EffectSpawner, &mut EffectProperties)>,
) {
    for (emitter, mut spawner, mut properties) in &mut emitters {
        let rate = PARTICLES_PER_M2 * model.ffu_section_flow(emitter.0);
        spawner.settings = SpawnerSettings::rate(rate.into());
        spawner.reset();
        spawner.active = model.layout().ffus[emitter.0].on;
        properties.set(property::LIFETIME, plan.lifetime.into());
        properties.set(property::SPEED_MAX, model.color_scale_max().into());
        // Past its capacity, an effect stops spawning without a word, and
        // the picture thins out where it should not.
        if let Some(transit) = plan.transits[emitter.0] {
            let alive = rate * transit.mean_residence(plan.lifetime);
            if alive > 0.9 * CAPACITY as f32 {
                warn!("FFU {}: {alive:.0} particles near capacity", emitter.0 + 1);
            }
        }
    }
}
// ANCHOR_END: drive_emitters

fn switch_off_arg() -> Option<usize> {
    let args: Vec<String> = std::env::args().collect();
    let at = args.iter().position(|a| a == "--switch-off")?;
    let n: usize = args.get(at + 1)?.parse().ok()?;
    (1..=4).contains(&n).then(|| n - 1)
}

/// Switch an FFU off once, 5 s into the run: after the effects' bind groups
/// exist, so that the new field must reach them through the same texture.
fn scripted_switch_off(
    time: Res<Time>,
    mut switch_off: ResMut<SwitchOff>,
    mut model: ResMut<RoomModel>,
) {
    if time.elapsed_secs() > 5.0
        && let Some(i) = switch_off.0.take()
    {
        model.set_ffu(i, false);
    }
}

fn toggle_ffus(keys: Res<ButtonInput<KeyCode>>, mut model: ResMut<RoomModel>) {
    let digits = [
        KeyCode::Digit1,
        KeyCode::Digit2,
        KeyCode::Digit3,
        KeyCode::Digit4,
    ];
    for (i, key) in digits.into_iter().enumerate() {
        if keys.just_pressed(key) {
            let on = model.layout().ffus[i].on;
            model.set_ffu(i, !on);
        }
    }
}

/// Walls, FFU faces and return grilles.
fn draw_room(model: Res<RoomModel>, mut gizmos: Gizmos) {
    let size = model.size();
    let wall = Color::srgb(0.55, 0.58, 0.62);
    let grille = Color::srgb(0.90, 0.55, 0.25);
    let layout = model.layout();
    let (r0, r1) = layout.returns;
    gizmos.line_2d(Vec2::ZERO, Vec2::new(size.x, 0.0), wall);
    gizmos.line_2d(Vec2::new(0.0, size.y), Vec2::new(size.x, size.y), wall);
    for x in [0.0, size.x] {
        gizmos.line_2d(Vec2::new(x, 0.0), Vec2::new(x, r0), wall);
        gizmos.line_2d(Vec2::new(x, r1), Vec2::new(x, size.y), wall);
        for k in 0..6 {
            let y = r0 + (k as f32 + 0.5) / 6.0 * (r1 - r0);
            gizmos.line_2d(Vec2::new(x - 0.06, y), Vec2::new(x + 0.06, y), grille);
        }
    }
    for ffu in &layout.ffus {
        let color = if ffu.on {
            Color::srgb(0.35, 0.80, 0.45)
        } else {
            Color::srgb(0.40, 0.40, 0.40)
        };
        let y = size.y + 0.05;
        gizmos.rect_2d(
            Vec2::new((ffu.x.0 + ffu.x.1) / 2.0, y),
            Vec2::new(ffu.x.1 - ffu.x.0, 0.06),
            color,
        );
    }
}

fn panel(
    mut contexts: EguiContexts,
    mut model: ResMut<RoomModel>,
    plan: Res<ViewPlan>,
    effects: Query<&CompiledParticleEffect>,
    time: Res<Time>,
) -> Result {
    let ctx = contexts.ctx_mut()?;
    let mut root = egui::Ui::new(
        ctx.clone(),
        "root".into(),
        egui::UiBuilder::new()
            .layer_id(egui::LayerId::background())
            .max_rect(ctx.viewport_rect()),
    );
    egui::Panel::right("model")
        .exact_size(300.0)
        .show(&mut root, |ui| {
            ui.heading("Clean room");
            // ANCHOR: honest_label
            ui.label(
                "Computed: potential flow on a 5 cm grid. Inviscid: no \
                 turbulence and no wake behind the machine.",
            );
            // ANCHOR_END: honest_label
            ui.separator();
            let flows = model.flows().clone();
            let mut changed = None;
            for (i, ffu) in model.layout().ffus.iter().enumerate() {
                let mut on = ffu.on;
                let text = format!("FFU {}  {:5.0} m3/h", i + 1, flows.ffus[i]);
                if ui.checkbox(&mut on, text).changed() {
                    changed = Some((i, on));
                }
            }
            if let Some((i, on)) = changed {
                model.set_ffu(i, on);
            }
            let mut face = model.layout().ffus[0].face_velocity;
            let slider = egui::Slider::new(&mut face, 0.2..=0.6)
                .text("face velocity [m/s]")
                .step_by(0.05);
            if ui.add(slider).changed() {
                model.set_face_velocity(face);
            }
            ui.separator();
            let supply = flows.supply().max(1.0);
            ui.label(format!(
                "Supply {:.0} m3/h, {:.0} air changes per hour",
                flows.supply(),
                model.air_changes_per_hour()
            ));
            ui.label(format!(
                "Returns: left {:.0} %, right {:.0} %",
                100.0 * flows.left_return / supply,
                100.0 * flows.right_return / supply
            ));
            ui.label(format!(
                "Solved in {} iterations, {:.0} ms",
                model.stats().iterations,
                model.stats().millis
            ));
            ui.separator();
            legend(ui, "Air speed", "m/s", model.color_scale_max(), 3);
            ui.label("Faster air takes the top color.");
            ui.label(format!(
                "One particle per {:.1} L of air. Lifetime {:.0} s: the \
                 slowest pathline, plus 10 %. About {:.0} particles alive.",
                1000.0 * model.layout().depth / PARTICLES_PER_M2,
                plan.lifetime,
                plan.alive
            ));
            let on_machine: usize =
                plan.transits.iter().flatten().map(|t| t.on_machine).sum();
            if on_machine > 0 {
                ui.label(format!(
                    "{on_machine} of the model's pathlines end on the machine's top, \
                     at its stagnation point."
                ));
            }
            effect_status(ui, &effects, time.elapsed_secs());
        });
    Ok(())
}
