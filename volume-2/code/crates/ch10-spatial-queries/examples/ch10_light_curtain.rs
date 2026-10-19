// harness: window frame=960
//! A measuring gate: a light curtain, a laser distance sensor and a profile
//! scanner, all made of rays, measure the parts on a belt.
//!
//! A feeder sets covers, housings and pump bodies onto the belt, now and
//! then a housing lying on its side. At the gate, the curtain's beams are
//! drawn green, red while blocked; the laser's beam and the profile
//! scanner's fan end where they hit. The panel lists the gauge's signals
//! and the last parts it measured, with its verdict and, for checking, what
//! the part was; every measurement is also printed to the terminal. The
//! trace at the bottom plots the laser's height reading and the curtain's
//! highest beam over the last ten seconds.
//!
//! Controls:
//! - Space: feeder on or off
//! - `D`: Avian's debug rendering of the colliders on or off
//!
//! Run with: `cargo run -p ch10-spatial-queries --example ch10_light_curtain`

use std::collections::VecDeque;

use avian3d::prelude::*;
use bevy::camera::visibility::RenderLayers;
use bevy::color::palettes::tailwind;
use bevy::light::light_consts::lux;
use bevy::prelude::*;
use ch10_spatial_queries::gauge::{
    Feeder, GATE_X, Gauge, GaugePlugin, GaugeSignals, LASER_MOUNT_M, PROFILER_MOUNT_M,
    Truth, Verdict,
};
use ch10_spatial_queries::{BELT_TOP, Look, PartKind, Slab};
use twin2_physics::LENGTH_UNIT;
use twin2_physics::flow::{BeltHooks, FlowPlugin};
use twin2_physics::sensing::{DistanceSensor, LightCurtain, Scanner, SensingPlugin};
use twin2_signals::prelude::*;

#[derive(Component)]
struct Panel;

/// The trace's gizmos, drawn by a 2D camera over the 3D view.
#[derive(Default, Reflect, GizmoConfigGroup)]
struct TraceGizmos;

/// The last ten seconds: time, laser height [mm], height of the curtain's
/// highest blocked beam [mm].
#[derive(Resource, Default)]
struct Trace(VecDeque<(f64, f64, f64)>);

const TRACE_S: f64 = 10.0;
/// The trace's plot area on the screen, in pixels from the center.
const PLOT: Rect = Rect {
    min: Vec2::new(-620.0, -340.0),
    max: Vec2::new(-120.0, -190.0),
};

fn main() {
    App::new()
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: "A measuring gate made of rays".into(),
                resolution: (1280, 720).into(),
                ..default()
            }),
            ..default()
        }))
        .add_plugins((
            PhysicsPlugins::default()
                .with_length_unit(LENGTH_UNIT)
                .with_collision_hooks::<BeltHooks>(),
            FlowPlugin,
            // The curtain, the laser and the scanner read after every step.
            SensingPlugin,
            PhysicsDebugPlugin,
            SignalsPlugin::default(),
            SimulationSourcePlugin,
            GaugePlugin,
        ))
        .insert_gizmo_config(
            PhysicsGizmos::none(),
            GizmoConfig {
                enabled: false,
                ..default()
            },
        )
        .insert_gizmo_config(
            TraceGizmos,
            GizmoConfig {
                render_layers: RenderLayers::layer(1),
                ..default()
            },
        )
        .init_resource::<Trace>()
        .add_systems(Startup, (spawn_view, spawn_panel, spawn_gate_frame))
        .add_systems(FixedPostUpdate, record_trace)
        .add_systems(
            Update,
            (
                decorate,
                keys,
                draw_beams,
                show_panel,
                print_measurements,
                draw_trace,
            ),
        )
        .run();
}

fn spawn_view(mut commands: Commands) {
    commands.spawn((
        Camera3d::default(),
        Transform::from_xyz(GATE_X + 0.55, BELT_TOP + 0.62, 0.95)
            .looking_at(Vec3::new(GATE_X - 0.1, BELT_TOP + 0.05, 0.0), Vec3::Y),
    ));
    // The trace, over the 3D view.
    commands.spawn((
        Camera2d,
        Camera {
            order: 1,
            ..default()
        },
        RenderLayers::layer(1),
    ));
    commands.spawn((
        DirectionalLight {
            illuminance: lux::OVERCAST_DAY * 4.0,
            shadow_maps_enabled: true,
            ..default()
        },
        Transform::from_xyz(-2.0, 6.0, 3.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));
    commands.insert_resource(GlobalAmbientLight {
        brightness: 500.0,
        ..default()
    });
}

/// The gate's posts and the bridge that carries the laser and the
/// scanner: meshes only, without colliders, so no query sees them.
fn spawn_gate_frame(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let material = materials.add(StandardMaterial {
        base_color: tailwind::YELLOW_500.into(),
        perceptual_roughness: 0.6,
        ..default()
    });
    let post = Vec3::new(0.03, 0.22, 0.03);
    for z in [-0.145, 0.145] {
        commands.spawn((
            Mesh3d(meshes.add(Cuboid::from_size(post))),
            MeshMaterial3d(material.clone()),
            Transform::from_xyz(GATE_X, BELT_TOP + post.y / 2.0, z),
        ));
    }
    let bridge = Vec3::new(0.04, 0.03, 0.32);
    let top = BELT_TOP + LASER_MOUNT_M + 0.03;
    commands.spawn((
        Mesh3d(meshes.add(Cuboid::from_size(bridge))),
        MeshMaterial3d(material.clone()),
        Transform::from_xyz(GATE_X, top, 0.0),
    ));
    for (x_offset, height) in [(0.0, LASER_MOUNT_M), (0.0, PROFILER_MOUNT_M)] {
        let head = Vec3::new(0.05, top - BELT_TOP - height, 0.05);
        commands.spawn((
            Mesh3d(meshes.add(Cuboid::from_size(head))),
            MeshMaterial3d(material.clone()),
            Transform::from_xyz(
                GATE_X + x_offset,
                BELT_TOP + height + head.y / 2.0,
                0.0,
            ),
        ));
    }
}

/// Every new box gets a mesh of its size; parts glide between steps.
fn decorate(
    mut commands: Commands,
    slabs: Query<(Entity, &Slab, Option<&RigidBody>), Added<Slab>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    truths: Query<&Truth>,
) {
    for (entity, slab, body) in &slabs {
        let color: Color = match (slab.look, truths.get(entity)) {
            (_, Ok(Truth::OnItsSide)) => tailwind::RED_500.into(),
            (_, Ok(Truth::Upright(PartKind::Cover))) => tailwind::SKY_400.into(),
            (_, Ok(Truth::Upright(PartKind::PumpBody))) => tailwind::EMERALD_500.into(),
            (Look::Part | Look::Odd, _) => tailwind::ORANGE_500.into(),
            (Look::Frame, _) => tailwind::SLATE_500.into(),
            (Look::Belt, _) => tailwind::SLATE_700.into(),
            (Look::Steel, _) => tailwind::ZINC_400.into(),
        };
        let mut entity_commands = commands.entity(entity);
        entity_commands.insert((
            Mesh3d(meshes.add(Cuboid::from_size(slab.size))),
            MeshMaterial3d(materials.add(StandardMaterial {
                base_color: color,
                perceptual_roughness: 0.7,
                ..default()
            })),
        ));
        if body.is_some_and(|b| b.is_dynamic()) {
            entity_commands.insert(TransformInterpolation);
        }
    }
}

fn keys(
    input: Res<ButtonInput<KeyCode>>,
    mut feeder: ResMut<Feeder>,
    mut gizmos: ResMut<GizmoConfigStore>,
) {
    if input.just_pressed(KeyCode::Space) {
        feeder.on = !feeder.on;
    }
    if input.just_pressed(KeyCode::KeyD) {
        let (config, physics) = gizmos.config_mut::<PhysicsGizmos>();
        config.enabled = !config.enabled;
        *physics = PhysicsGizmos::default();
    }
}

// ANCHOR: draw_beams
/// The curtain's beams, green while clear and red while blocked; the laser
/// and the scanner's fan, each ending where it hit.
fn draw_beams(
    curtain: Single<&LightCurtain>,
    laser: Single<(&DistanceSensor, &RayCaster)>,
    profiler: Single<&Scanner>,
    mut gizmos: Gizmos,
) {
    for beam in 0..curtain.beams {
        let sender = curtain.sender(beam);
        let receiver = sender + curtain.across * curtain.length_m;
        let color = if curtain.is_blocked(beam) {
            tailwind::RED_500
        } else {
            tailwind::GREEN_400
        };
        gizmos.line(sender, receiver, color);
    }
    let (sensor, caster) = *laser;
    let reach = sensor.distance_m.unwrap_or(sensor.range_m);
    let origin = caster.global_origin();
    gizmos.line(
        origin,
        origin + caster.global_direction() * reach,
        tailwind::RED_400,
    );
    // The fan's beams that hit something; the others reach past the belt.
    for beam in 0..profiler.rays {
        if let Some(range) = profiler.ranges[beam as usize] {
            let end = profiler.origin + profiler.direction(beam) * range;
            gizmos.line(profiler.origin, end, tailwind::FUCHSIA_400.with_alpha(0.35));
        }
    }
}
// ANCHOR_END: draw_beams

fn record_trace(
    physics: Res<Time<Physics>>,
    signals: Option<Res<GaugeSignals>>,
    readings: Query<&Reading>,
    mut trace: ResMut<Trace>,
) {
    let Some(signals) = signals else {
        return;
    };
    let now = physics.elapsed_secs_f64();
    let (Ok(distance), Ok(curtain)) = (
        readings.get(signals.distance),
        readings.get(signals.curtain),
    ) else {
        return;
    };
    let height = f64::from(LASER_MOUNT_M) * 1000.0 - distance.value.to_f64();
    // Beam k (from 1) is 5 + 10 (k - 1) mm above the belt.
    let beam = curtain.value.to_f64();
    let beam_mm = if beam > 0.0 {
        5.0 + 10.0 * (beam - 1.0)
    } else {
        0.0
    };
    trace.0.push_back((now, height, beam_mm));
    while trace.0.front().is_some_and(|(t, ..)| *t < now - TRACE_S) {
        trace.0.pop_front();
    }
}

/// The curtain's highest blocked beam (sky blue) and, on top of it, the
/// laser's height (amber), both from 0 to 160 mm above the belt.
fn draw_trace(trace: Res<Trace>, mut gizmos: Gizmos<TraceGizmos>) {
    let Some(&(last, ..)) = trace.0.back() else {
        return;
    };
    gizmos.rect_2d(
        Isometry2d::from_translation(PLOT.center()),
        PLOT.size(),
        tailwind::SLATE_600,
    );
    let point = |t: f64, mm: f64| {
        let x = PLOT.min.x + PLOT.width() * ((t - (last - TRACE_S)) / TRACE_S) as f32;
        let y = PLOT.min.y + PLOT.height() * (mm / 160.0).clamp(0.0, 1.0) as f32;
        Vec2::new(x, y)
    };
    gizmos.linestrip_2d(
        trace.0.iter().map(|&(t, _, beam_mm)| point(t, beam_mm)),
        tailwind::SKY_400,
    );
    gizmos.linestrip_2d(
        trace.0.iter().map(|&(t, mm, _)| point(t, mm)),
        tailwind::AMBER_400,
    );
}

fn spawn_panel(mut commands: Commands) {
    commands.spawn((
        Text::new(
            "height above the belt, 0 to 160 mm: laser (amber), curtain's highest blocked beam (blue)",
        ),
        TextFont::from_font_size(FontSize::Px(12.0)),
        TextColor(tailwind::SLATE_200.into()),
        Node {
            position_type: PositionType::Absolute,
            left: px(20),
            top: px(360.0 - PLOT.max.y - 20.0),
            ..default()
        },
    ));
    commands.spawn((
        Panel,
        Text::new(""),
        TextFont::from_font_size(FontSize::Px(13.0)),
        Node {
            position_type: PositionType::Absolute,
            top: px(12),
            left: px(12),
            padding: UiRect::all(px(10)),
            ..default()
        },
        BackgroundColor(Color::srgba(0.06, 0.07, 0.09, 0.85)),
    ));
}

fn verdict_text(verdict: Verdict) -> &'static str {
    match verdict {
        Verdict::Cover => "cover",
        Verdict::Housing => "housing",
        Verdict::HousingOnItsSide => "housing on its side",
        Verdict::PumpBody => "pump body",
        Verdict::Unknown => "unknown",
    }
}

fn truth_text(truth: Truth) -> &'static str {
    match truth {
        Truth::Upright(PartKind::Cover) => "cover",
        Truth::Upright(PartKind::Housing) => "housing",
        Truth::Upright(PartKind::PumpBody) => "pump body",
        Truth::Upright(PartKind::Oversized) => "oversized",
        Truth::OnItsSide => "housing on its side",
    }
}

fn show_panel(
    mut text: Single<&mut Text, With<Panel>>,
    signals: Option<Res<GaugeSignals>>,
    rows: Query<(&Signal, &Reading)>,
    gauge: Res<Gauge>,
    feeder: Res<Feeder>,
) {
    let Some(signals) = signals else {
        return;
    };
    let mut panel = String::from("signal          value  true at [s]  quality\n");
    for entity in signals.all() {
        let Ok((signal, reading)) = rows.get(entity) else {
            continue;
        };
        panel += &format!(
            "{:<14} {:>6.1}  {:>9.3}   {}\n",
            signal.tag,
            reading.value.to_f64(),
            reading.at_s,
            reading.quality
        );
    }
    panel += "\n  #  beam  length  laser  width  verdict\n";
    for m in &gauge.measured {
        let mm = |v: Option<f64>| v.map_or("-".into(), |v| format!("{v:.1}"));
        panel += &format!(
            "{:>3}  {:>4}  {:>6.1}  {:>5}  {:>5}  {}{}\n",
            m.serial,
            m.beam,
            m.length_mm,
            mm(m.laser_mm),
            mm(m.width_mm),
            verdict_text(m.verdict),
            if m.verdict.agrees_with(m.truth) {
                String::new()
            } else {
                format!(" (was {})", truth_text(m.truth))
            }
        );
    }
    panel += &format!(
        "\n{} measured, {} named right; beams 10 mm apart\nkeys: Space feeder ({}), D colliders",
        gauge.count,
        gauge.right,
        if feeder.on { "on" } else { "off" }
    );
    text.0 = panel;
}

/// Every new measurement, to the terminal too.
fn print_measurements(gauge: Res<Gauge>, mut printed: Local<Option<u32>>) {
    let last = printed.get_or_insert_with(|| {
        println!("  #  beam  length [mm]  laser [mm]  width [mm]  verdict");
        0
    });
    let since = *last;
    for m in gauge.measured.iter().rev().filter(|m| m.serial > since) {
        let mm = |v: Option<f64>| v.map_or("-".into(), |v| format!("{v:.1}"));
        println!(
            "{:>3}  {:>4}  {:>11.1}  {:>10}  {:>10}  {}",
            m.serial,
            m.beam,
            m.length_mm,
            mm(m.laser_mm),
            mm(m.width_mm),
            verdict_text(m.verdict)
        );
        *last = m.serial;
    }
}
