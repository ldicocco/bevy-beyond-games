// harness: window frame=1500
//! Belts, barriers and a stop, in a window: Chapter 6's cell with Avian as
//! the plant.
//!
//! Housings arrive on an infeed belt at random intervals, turn onto an
//! outfeed belt at a right-angle transfer, queue at a pin stop, and are
//! taken off the outfeed's end by an operator. Three barriers (sensor
//! colliders, red) watch the infeed's end, the stop and the outfeed's end.
//! The panel lists the cell's signals as Chapter 6's layer sees them: value,
//! device time and quality, and for the actuators, their commands.
//!
//! Controls:
//! - Space: hold parts at the stop, or let them pass
//! - `B`: outfeed drive on or off (it ramps)
//! - `L`: a dirty lens on the stop's barrier (its reading freezes)
//! - `D`: Avian's debug rendering on or off
//!
//! Run with: `cargo run -p ch08-material-flow --example ch08_belt_sensors`

use avian3d::prelude::*;
use bevy::color::palettes::tailwind;
use bevy::light::light_consts::lux;
use bevy::prelude::*;
use ch08_material_flow::cell::{CellSignals, CellStats, Requests, TransferCellPlugin};
use ch08_material_flow::{Look, Slab};
use twin2_physics::LENGTH_UNIT;
use twin2_physics::flow::{BeltHooks, FlowPlugin};
use twin2_signals::prelude::*;

#[derive(Component)]
struct Panel;

// ANCHOR: app
fn main() {
    App::new()
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: "Belts and barriers".into(),
                resolution: (1280, 720).into(),
                ..default()
            }),
            ..default()
        }))
        .add_plugins((
            // The belts' surfaces move through collision hooks.
            PhysicsPlugins::default()
                .with_length_unit(LENGTH_UNIT)
                .with_collision_hooks::<BeltHooks>(),
            FlowPlugin,
            PhysicsDebugPlugin,
            // Chapter 6's signal layer, with the simulation as source.
            SignalsPlugin::default(),
            SimulationSourcePlugin,
            TransferCellPlugin,
        ))
        .insert_gizmo_config(
            PhysicsGizmos::default().without_axes(),
            GizmoConfig::default(),
        )
        .add_systems(Startup, (spawn_view, spawn_panel))
        .add_systems(Update, (decorate_slabs, keys, show_panel))
        .run();
}
// ANCHOR_END: app

fn spawn_view(mut commands: Commands) {
    commands.spawn((
        Camera3d::default(),
        Transform::from_xyz(0.9, 2.7, 3.7)
            .looking_at(Vec3::new(-0.85, 0.35, 0.75), Vec3::Y),
    ));
    commands.spawn((
        DirectionalLight {
            illuminance: lux::OVERCAST_DAY * 4.0,
            shadow_maps_enabled: true,
            ..default()
        },
        Transform::from_xyz(-2.0, 6.0, 4.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));
    commands.insert_resource(GlobalAmbientLight {
        brightness: 500.0,
        ..default()
    });
}

/// Every new box of the scene gets a mesh of its collider's size; parts
/// also glide between physics steps.
fn decorate_slabs(
    mut commands: Commands,
    slabs: Query<(Entity, &Slab), Added<Slab>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    for (entity, slab) in &slabs {
        let color: Color = match slab.look {
            Look::Frame => tailwind::SLATE_500.into(),
            Look::Belt => tailwind::SLATE_700.into(),
            Look::Steel => tailwind::ZINC_400.into(),
            Look::Part => tailwind::ORANGE_500.into(),
            // Barriers: translucent red, so what they see shows through.
            Look::Barrier => tailwind::RED_500.with_alpha(0.45).into(),
        };
        let barrier = slab.look == Look::Barrier;
        let mut entity = commands.entity(entity);
        entity.insert((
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
        if slab.look == Look::Part {
            entity.insert(TransformInterpolation);
        }
    }
}

// ANCHOR: keys
fn keys(
    input: Res<ButtonInput<KeyCode>>,
    mut requests: ResMut<Requests>,
    signals: Res<CellSignals>,
    mut sensors: Query<&mut SimulatedSignal>,
    mut gizmos: ResMut<GizmoConfigStore>,
) {
    if input.just_pressed(KeyCode::Space) {
        requests.hold = !requests.hold;
    }
    if input.just_pressed(KeyCode::KeyB) {
        requests.run_outfeed = !requests.run_outfeed;
    }
    // A dirty lens: the barrier's reading freezes, for about a minute at a
    // time, and keeps its good quality. Nothing in the signal says so.
    if input.just_pressed(KeyCode::KeyL)
        && let Ok(mut sensor) = sensors.get_mut(signals.at_stop)
    {
        let dirty = sensor.imperfections.stuck > 0.0;
        sensor.imperfections.stuck = if dirty { 0.0 } else { 1.0 };
        sensor.imperfections.stuck_mean_s = 60.0;
    }
    if input.just_pressed(KeyCode::KeyD) {
        let (config, _) = gizmos.config_mut::<PhysicsGizmos>();
        config.enabled = !config.enabled;
    }
}
// ANCHOR_END: keys

fn spawn_panel(mut commands: Commands) {
    commands.spawn((
        Panel,
        Text::new(""),
        TextFont::from_font_size(FontSize::Px(15.0)),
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

// ANCHOR: show_panel
/// The signals as the control logic sees them: values with the device time
/// at which they were true, and their quality.
fn show_panel(
    mut text: Single<&mut Text, With<Panel>>,
    signals: Res<CellSignals>,
    rows: Query<(&Signal, &Reading, Option<&ActuatorCommand>)>,
    stats: Res<CellStats>,
    parts: Query<(), With<Mass>>,
    requests: Res<Requests>,
) {
    let mut panel = String::from("signal            value   true at [s]  quality\n");
    for entity in signals.all() {
        let Ok((signal, reading, command)) = rows.get(entity) else {
            continue;
        };
        let value = match reading.value {
            Value::Bool(b) => b.to_string(),
            Value::Number(x) if signal.unit == "mm" => format!("{x:.0}"),
            Value::Number(x) => format!("{x:.3}"),
        };
        panel += &format!(
            "{:<17} {:>6}   {:>9.3}  {}",
            signal.tag, value, reading.at_s, reading.quality
        );
        if let Some(command) = command
            && let Some(wanted) = command.value
        {
            panel += &format!(", command {wanted} {}", command.state);
        }
        panel.push('\n');
    }
    let on_belts = parts.iter().count();
    panel += &format!(
        "\nparts released {}, on the belts {on_belts}, taken off {}, fallen {}\n",
        stats.released, stats.taken_off, stats.fallen
    );
    let hold = if requests.hold { "hold" } else { "pass" };
    panel += &format!(
        "keys: Space stop ({hold}), B outfeed drive, L dirty lens, D colliders"
    );
    text.0 = panel;
}
// ANCHOR_END: show_panel
