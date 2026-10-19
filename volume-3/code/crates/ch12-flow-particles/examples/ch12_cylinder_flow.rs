// harness: window frame=360
//! Potential flow past a pipe in a cross flow, twice: on the left as a
//! lattice of arrows drawn with gizmos, on the right as GPU particles carried
//! by the same formula, evaluated per particle in Hanabi's update pass.
//!
//! Controls: the slider sets the free-stream speed; "Euler steps" moves the
//! particles with Hanabi's own integration instead of midpoint steps;
//! "jitter" adds random motion, and the view says that it is no longer
//! computed. With `--streaklines`, the right panel shows ribbons released
//! from 16 points; `--euler` starts with Euler steps.
//!
//! Run with: `cargo run -p ch12-flow-particles --example ch12_cylinder_flow`

use bevy::camera::ScalingMode;
use bevy::prelude::*;
use bevy_egui::{EguiContexts, EguiPlugin, EguiPrimaryContextPass, egui};
use bevy_hanabi::{
    CompiledParticleEffect, EffectAsset, EffectMaterial, EffectProperties,
    EffectSpawner, HanabiPlugin, ParticleEffect, SpawnerSettings,
};
use ch12_flow_particles::colormap::{legend, lut_image, scale_color};
use ch12_flow_particles::cylinder::CylinderFlow;
use ch12_flow_particles::effects::{
    cylinder_effect, effect_status, property, streakline_effect,
};

/// Panel centers: arrows on the left, particles on the right.
const ARROWS_AT: Vec2 = Vec2::new(-1.4, 0.0);
const PARTICLES_AT: Vec2 = Vec2::new(1.4, 0.0);
/// Particles released within this distance of the axis may take longer than
/// their lifetime to get around the pipe.
const AXIS_GAP: f32 = 0.01;
const CAPACITY: u32 = 65_536;
/// Release heights of the streaklines, m: denser near the pipe.
const SEEDS: [f32; 8] = [0.03, 0.1, 0.2, 0.32, 0.46, 0.62, 0.8, 1.0];

/// How the dots move: midpoint or Euler steps, and random motion added to
/// the computed velocity (m/s; zero means computed).
#[derive(Resource, Default)]
struct Motion {
    euler: bool,
    jitter: f32,
}

/// The effect of evenly seeded dots.
#[derive(Component)]
struct Dots;

/// One streakline's effect.
#[derive(Component)]
struct Streakline;

#[derive(Component)]
struct ParticlesTitle;

fn main() {
    let mut app = App::new();
    app.add_plugins(DefaultPlugins.set(WindowPlugin {
        primary_window: Some(Window {
            title: "ch12 - cylinder flow".into(),
            resolution: (1280, 720).into(),
            ..default()
        }),
        ..default()
    }))
    .add_plugins((HanabiPlugin, EguiPlugin::default()))
    .insert_resource(ClearColor(Color::srgb(0.06, 0.07, 0.09)))
    .init_resource::<CylinderFlow>()
    .insert_resource(Motion {
        euler: std::env::args().any(|arg| arg == "--euler"),
        jitter: 0.0,
    })
    .add_systems(Startup, setup)
    .add_systems(
        Update,
        (
            drive_effects.run_if(resource_changed::<CylinderFlow>),
            (draw_arrows, draw_frames),
            apply_motion.run_if(resource_changed::<Motion>),
        ),
    )
    .add_systems(EguiPrimaryContextPass, controls);
    if std::env::args().any(|arg| arg == "--streaklines") {
        app.add_systems(Startup, spawn_streaklines);
    } else {
        app.add_systems(Startup, spawn_dots);
    }
    app.run();
}

fn setup(
    mut commands: Commands,
    flow: Res<CylinderFlow>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<ColorMaterial>>,
) {
    commands.spawn((
        Camera2d,
        Projection::Orthographic(OrthographicProjection {
            scaling_mode: ScalingMode::FixedVertical {
                viewport_height: 3.5,
            },
            ..OrthographicProjection::default_2d()
        }),
        // Leave room below the panels for the controls.
        Transform::from_xyz(0.0, -0.1, 0.0),
    ));
    let pipe = meshes.add(Circle::new(flow.radius));
    let gray = materials.add(Color::srgb(0.32, 0.35, 0.40));
    for at in [ARROWS_AT, PARTICLES_AT] {
        commands.spawn((
            Mesh2d(pipe.clone()),
            MeshMaterial2d(gray.clone()),
            Transform::from_translation(at.extend(1.0)),
        ));
    }
    let title = |text: &str, at: Vec2| {
        let above = at + Vec2::Y * (flow.half_width + 0.12);
        (
            Text2d::new(text),
            TextFont::from_font_size(FontSize::Px(16.0)),
            TextColor(Color::srgb(0.80, 0.83, 0.87)),
            Transform::from_translation(above.extend(1.0))
                .with_scale(Vec3::splat(0.005)),
        )
    };
    commands.spawn(title("Arrows: the velocity at points", ARROWS_AT));
    commands.spawn((title("", PARTICLES_AT), ParticlesTitle));
}

// ANCHOR: spawn_dots
fn spawn_dots(
    mut commands: Commands,
    flow: Res<CylinderFlow>,
    mut images: ResMut<Assets<Image>>,
    mut effects: ResMut<Assets<EffectAsset>>,
) {
    let effect = effects.add(cylinder_effect(&flow, CAPACITY));
    commands.spawn((
        Dots,
        ParticleEffect::new(effect),
        // Texture slot 0: the color map.
        EffectMaterial {
            images: vec![images.add(lut_image())],
        },
        EffectSpawner::new(&SpawnerSettings::rate(flow.spawn_rate().into())),
        EffectProperties::default(),
        // The effect simulates in local space: the pipe's axis is its origin.
        Transform::from_translation(PARTICLES_AT.extend(0.0)),
    ));
}
// ANCHOR_END: spawn_dots

// ANCHOR: spawn_streaklines
/// One effect instance per release point; the instances share one asset, so
/// Hanabi updates them in one batch.
fn spawn_streaklines(
    mut commands: Commands,
    flow: Res<CylinderFlow>,
    mut images: ResMut<Assets<Image>>,
    mut effects: ResMut<Assets<EffectAsset>>,
) {
    let effect = effects.add(streakline_effect(&flow));
    let lut = images.add(lut_image());
    for y in SEEDS.iter().flat_map(|&y| [y, -y]) {
        let seed = EffectProperties::default()
            .with_properties([(property::SEED_Y.to_string(), y.into())]);
        commands.spawn((
            Streakline,
            ParticleEffect::new(effect.clone()),
            EffectMaterial {
                images: vec![lut.clone()],
            },
            EffectSpawner::new(&SpawnerSettings::rate(60.0.into())),
            seed,
            Transform::from_translation(PARTICLES_AT.extend(0.0)),
        ));
    }
}
// ANCHOR_END: spawn_streaklines

// ANCHOR: drive_effects
/// Give the effects what the model says for the current free-stream speed:
/// the speed itself, the top of the color map, the lifetime, and, for the
/// dots, the spawn rate that keeps the seeding density.
fn drive_effects(
    flow: Res<CylinderFlow>,
    mut effects: Query<(&mut EffectProperties, &mut EffectSpawner, Has<Dots>)>,
) {
    for (mut properties, mut spawner, is_dots) in &mut effects {
        properties.set(property::FREE_STREAM, flow.free_stream.into());
        properties.set(property::SPEED_MAX, flow.max_speed().into());
        properties.set(property::LIFETIME, flow.lifetime(AXIS_GAP).into());
        if is_dots {
            spawner.settings = SpawnerSettings::rate(flow.spawn_rate().into());
        }
    }
}
// ANCHOR_END: drive_effects

// ANCHOR: draw_arrows
/// The same field as arrows of fixed length, colored with the same map and
/// the same scale as the particles (Volume 1, Chapter 19 drew its dipole
/// this way).
fn draw_arrows(flow: Res<CylinderFlow>, mut gizmos: Gizmos) {
    let n = 15;
    let spacing = 2.0 * flow.half_width / n as f32;
    for i in 0..n {
        for j in 0..n {
            let p =
                Vec2::new(i as f32 + 0.5, j as f32 + 0.5) * spacing - flow.half_width;
            if p.length() < flow.radius + 0.05 {
                continue;
            }
            let v = flow.velocity(p);
            let half = v.normalize_or_zero() * 0.06;
            let color = scale_color(v.length(), flow.max_speed());
            gizmos
                .arrow_2d(ARROWS_AT + p - half, ARROWS_AT + p + half, color)
                .with_tip_length(0.035);
        }
    }
}
// ANCHOR_END: draw_arrows

fn draw_frames(flow: Res<CylinderFlow>, mut gizmos: Gizmos) {
    let side = Vec2::splat(2.0 * flow.half_width);
    for at in [ARROWS_AT, PARTICLES_AT] {
        gizmos.rect_2d(at, side, Color::srgb(0.35, 0.38, 0.42));
    }
}

// ANCHOR: apply_motion
/// Pass the motion settings to the dots, and say in the title what the
/// motion is: computed, or not.
fn apply_motion(
    motion: Res<Motion>,
    mut dots: Query<&mut EffectProperties, With<Dots>>,
    streaklines: Query<(), With<Streakline>>,
    mut title: Query<&mut Text2d, With<ParticlesTitle>>,
) -> Result {
    let text = if !streaklines.is_empty() {
        "Streaklines: ribbons from 16 points"
    } else if motion.jitter > 0.0 {
        "Particles: ILLUSTRATIVE, random jitter added"
    } else if motion.euler {
        "Particles: computed motion, Euler steps"
    } else {
        "Particles: computed motion"
    };
    title.single_mut()?.0 = text.into();
    for mut properties in &mut dots {
        properties.set(property::JITTER, motion.jitter.into());
        let midpoint = if motion.euler { 0.0 } else { 1.0 };
        properties.set(property::MIDPOINT, midpoint.into());
    }
    Ok(())
}
// ANCHOR_END: apply_motion

fn controls(
    mut contexts: EguiContexts,
    mut flow: ResMut<CylinderFlow>,
    mut motion: ResMut<Motion>,
    effects: Query<&CompiledParticleEffect>,
    streaklines: Query<(), With<Streakline>>,
    time: Res<Time>,
) -> Result {
    let released = if streaklines.is_empty() {
        format!("{:.0} particles/s on the left edge", flow.spawn_rate())
    } else {
        format!(
            "60 particles/s from each point, {:.1} cm apart",
            flow.free_stream * 100.0 / 60.0
        )
    };
    let ctx = contexts.ctx_mut()?;
    let mut root = egui::Ui::new(
        ctx.clone(),
        "root".into(),
        egui::UiBuilder::new()
            .layer_id(egui::LayerId::background())
            .max_rect(ctx.viewport_rect()),
    );
    egui::Panel::bottom("controls")
        .exact_size(118.0)
        .show(&mut root, |ui| {
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    let mut u = flow.free_stream;
                    let slider = egui::Slider::new(&mut u, 0.2..=2.0)
                        .step_by(0.1)
                        .text("free-stream speed U [m/s]");
                    if ui.add(slider).changed() {
                        flow.free_stream = u;
                    }
                    ui.horizontal(|ui| {
                        let mut euler = motion.euler;
                        if ui.checkbox(&mut euler, "Euler steps").changed() {
                            motion.euler = euler;
                        }
                        let mut on = motion.jitter > 0.0;
                        if ui.checkbox(&mut on, "jitter (illustrative)").changed() {
                            motion.jitter =
                                if on { 0.3 * flow.free_stream } else { 0.0 };
                        }
                    });
                    ui.label(format!(
                        "Pipe {:.0} mm, Re = {:.0}. Computed: potential flow, \
                         exact formula.",
                        2000.0 * flow.radius,
                        flow.reynolds()
                    ));
                    ui.label(
                        "Inviscid: a real pipe at this Reynolds number sheds a \
                         turbulent wake, which this picture does not show.",
                    );
                });
                ui.separator();
                ui.vertical(|ui| {
                    legend(ui, "Speed", "m/s", flow.max_speed(), 4);
                    ui.label(format!(
                        "Lifetime {:.1} s; {released}",
                        flow.lifetime(AXIS_GAP)
                    ));
                    ui.label(format!(
                        "Released within {:.0} cm of the axis: stall at the \
                         front of the pipe",
                        100.0 * AXIS_GAP
                    ));
                    effect_status(ui, &effects, time.elapsed_secs());
                });
            });
        });
    Ok(())
}
