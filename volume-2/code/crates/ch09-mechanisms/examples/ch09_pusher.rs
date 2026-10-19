// harness: window frame=750
//! A sorter: a stop pin and a pusher, two pneumatic cylinders on a belt.
//!
//! Housings come along a belt; an upstream inspection has marked some of
//! them as rejects (red). A pin, raised from below the belt by a cylinder,
//! holds each part at the sorting spot. Rejects are pushed onto a chute by
//! a second cylinder, good parts pass when the pin goes down. Each cylinder
//! is a prismatic joint with limits and a motor, and reports its end
//! positions through two reed switches. The panel lists the sorter's
//! signals as Chapter 6's layer sees them, the sequence's step, and how
//! long the last push took.
//!
//! Controls:
//! - Space: feeder on or off
//! - `J`: jam the reject chute (the next push times out)
//! - `R`: reset the sorter after a fault
//! - `P`: supply pressure 6 or 3 bar
//! - `D`: Avian's debug rendering of the colliders on or off
//!
//! Run with: `cargo run -p ch09-mechanisms --example ch09_pusher`

use avian3d::prelude::*;
use bevy::color::palettes::tailwind;
use bevy::light::light_consts::lux;
use bevy::prelude::*;
use ch09_mechanisms::sorter::{
    Operator, Sort, Sorter, SorterPlugin, SorterSignals, SorterStats,
};
use ch09_mechanisms::{Look, Slab};
use twin2_physics::LENGTH_UNIT;
use twin2_physics::flow::{BeltHooks, FlowPlugin};
use twin2_physics::mechanisms::MechanismsPlugin;
use twin2_signals::prelude::*;

#[derive(Component)]
struct Panel;

fn main() {
    App::new()
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: "A sorter with two cylinders".into(),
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
            MechanismsPlugin,
            PhysicsDebugPlugin,
            SignalsPlugin::default(),
            SimulationSourcePlugin,
            SorterPlugin,
        ))
        .insert_gizmo_config(
            PhysicsGizmos::joints(Some(Color::WHITE), Some(tailwind::RED_500.into())),
            GizmoConfig::default(),
        )
        .add_systems(Startup, (spawn_view, spawn_panel))
        .add_systems(Update, (decorate, keys, show_panel))
        .run();
}

fn spawn_view(mut commands: Commands) {
    commands.spawn((
        Camera3d::default(),
        Transform::from_xyz(0.75, 1.45, 1.55)
            .looking_at(Vec3::new(-0.3, 0.62, 0.05), Vec3::Y),
    ));
    commands.spawn((
        DirectionalLight {
            illuminance: lux::OVERCAST_DAY * 4.0,
            shadow_maps_enabled: true,
            ..default()
        },
        Transform::from_xyz(-2.0, 6.0, -3.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));
    commands.insert_resource(GlobalAmbientLight {
        brightness: 500.0,
        ..default()
    });
}

/// Every new box gets a mesh of its size; parts glide between steps.
fn decorate(
    mut commands: Commands,
    slabs: Query<(Entity, &Slab, Has<RigidBody>), Added<Slab>>,
    dynamic: Query<&RigidBody>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    for (entity, slab, _) in &slabs {
        let color: Color = match slab.look {
            Look::Frame => tailwind::SLATE_500.into(),
            Look::Belt => tailwind::SLATE_700.into(),
            Look::Steel => tailwind::ZINC_400.into(),
            Look::Part => tailwind::ORANGE_500.into(),
            Look::Reject => tailwind::RED_600.into(),
            Look::Barrier => tailwind::RED_500.with_alpha(0.45).into(),
        };
        let barrier = slab.look == Look::Barrier;
        let mut entity_commands = commands.entity(entity);
        entity_commands.insert((
            Mesh3d(meshes.add(Cuboid::from_size(slab.size))),
            MeshMaterial3d(materials.add(StandardMaterial {
                base_color: color,
                unlit: barrier,
                alpha_mode: if barrier {
                    AlphaMode::Blend
                } else {
                    AlphaMode::Opaque
                },
                perceptual_roughness: 0.7,
                ..default()
            })),
        ));
        if dynamic.get(entity).is_ok_and(|body| body.is_dynamic()) {
            entity_commands.insert(TransformInterpolation);
        }
    }
}

fn keys(
    input: Res<ButtonInput<KeyCode>>,
    mut operator: ResMut<Operator>,
    mut gizmos: ResMut<GizmoConfigStore>,
) {
    if input.just_pressed(KeyCode::Space) {
        operator.feeding = !operator.feeding;
    }
    if input.just_pressed(KeyCode::KeyJ) {
        operator.jammed = !operator.jammed;
    }
    if input.just_pressed(KeyCode::KeyR) {
        operator.reset = true;
    }
    if input.just_pressed(KeyCode::KeyP) {
        operator.pressure_bar = if operator.pressure_bar > 4.0 {
            3.0
        } else {
            6.0
        };
    }
    if input.just_pressed(KeyCode::KeyD) {
        let (_, physics) = gizmos.config_mut::<PhysicsGizmos>();
        physics.collider_color = match physics.collider_color {
            Some(_) => None,
            None => Some(tailwind::ORANGE_300.into()),
        };
    }
}

fn spawn_panel(mut commands: Commands) {
    commands.spawn((
        Panel,
        Text::new(""),
        TextFont::from_font_size(FontSize::Px(14.0)),
        Node {
            position_type: PositionType::Absolute,
            top: px(12),
            right: px(12),
            padding: UiRect::all(px(10)),
            ..default()
        },
        BackgroundColor(Color::srgba(0.06, 0.07, 0.09, 0.85)),
    ));
}

fn show_panel(
    mut text: Single<&mut Text, With<Panel>>,
    signals: Res<SorterSignals>,
    rows: Query<(&Signal, &Reading, Option<&ActuatorCommand>)>,
    sorter: Res<Sorter>,
    stats: Res<SorterStats>,
    operator: Res<Operator>,
) {
    let mut panel = String::from("signal            value  true at [s]  quality\n");
    for entity in signals.all() {
        let Ok((signal, reading, command)) = rows.get(entity) else {
            continue;
        };
        let value = match reading.value {
            Value::Bool(b) => b.to_string(),
            Value::Number(x) => format!("{x:.0}"),
        };
        panel += &format!(
            "{:<17} {:>5}  {:>9.3}   {}",
            signal.tag, value, reading.at_s, reading.quality
        );
        if let Some(command) = command
            && let Some(wanted) = command.value
        {
            panel += &format!(", command {wanted} {}", command.state);
        }
        panel.push('\n');
    }
    let step = match sorter.step {
        Sort::Fault => format!(
            "Fault ({:?} timed out)",
            sorter.fault.unwrap_or(Sort::Fault)
        ),
        step => format!("{step:?}"),
    };
    let push = sorter
        .last_push_s
        .map_or("-".to_string(), |s| format!("{s:.2} s"));
    panel += &format!(
        "\nstep {step}; passed {}, rejected {}, last push {push}\n",
        sorter.passed, sorter.rejected
    );
    panel += &format!(
        "parts released {}, taken off {}, rejects out {}, fallen {}\n",
        stats.released, stats.taken_off, stats.rejects_out, stats.fallen
    );
    panel += &format!(
        "keys: Space feeder ({}), J jam ({}), R reset, P pressure ({} bar), D colliders",
        if operator.feeding { "on" } else { "off" },
        if operator.jammed { "yes" } else { "no" },
        operator.pressure_bar
    );
    text.0 = panel;
}
