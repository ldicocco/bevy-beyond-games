// harness: window frame=1432
//! A pick-and-place cell: a SCARA arm moves housings from one belt to
//! another.
//!
//! An infeed belt brings housings to the pick spot. The arm, two revolute
//! joints with motors and a pneumatic quill with a vacuum cup, picks each
//! one and sets it on a packing belt, in a sequence of steps that each wait
//! for a sensor. The panel lists the cell's signals as Chapter 6's layer
//! sees them and where the sequence is; the trace at the bottom plots the
//! shoulder's and the elbow's setpoints (thin) and encoders (thick) over
//! the last eight seconds. Avian's debug rendering draws the joints: a line
//! from each body's center to its joint's anchor.
//!
//! Controls:
//! - Space: feeder on or off
//! - `V`: a leaking vacuum cup (the next grip times out)
//! - `R`: reset the cell after a fault
//! - `D`: Avian's debug rendering of the colliders on or off (the joints
//!   are always drawn)
//!
//! Run with: `cargo run -p ch09-mechanisms --example ch09_scara_cell`

use std::collections::VecDeque;

use avian3d::prelude::*;
use bevy::camera::visibility::RenderLayers;
use bevy::color::palettes::tailwind;
use bevy::ecs::system::SystemParam;
use bevy::light::light_consts::lux;
use bevy::prelude::*;
use ch09_mechanisms::scara_cell::{Feeding, ScaraCell, ScaraCellPlugin, SceneStats};
use ch09_mechanisms::{Look, Slab};
use twin2_physics::LENGTH_UNIT;
use twin2_physics::cell::{CellFault, PickPlaceCell, ResetCell, Sequence, Step};
use twin2_physics::flow::{BeltHooks, FlowPlugin};
use twin2_physics::mechanisms::{
    ArmPart, ArmShape, MechanismSystems, MechanismsPlugin, Scara, VacuumCup,
};
use twin2_signals::prelude::*;

#[derive(Component)]
struct Panel;

/// The trace's gizmos, drawn by a 2D camera over the 3D view.
#[derive(Default, Reflect, GizmoConfigGroup)]
struct TraceGizmos;

/// The last eight seconds of setpoints and encoder angles, in degrees.
#[derive(Resource, Default)]
struct Trace(VecDeque<(f64, [f32; 2], [f32; 2])>);

const TRACE_S: f64 = 8.0;
/// The trace's plot area on the screen, in pixels from the center.
const PLOT: Rect = Rect {
    min: Vec2::new(-620.0, -340.0),
    max: Vec2::new(-120.0, -170.0),
};

/// The last fault, for the panel.
#[derive(Resource, Default)]
struct LastFault(Option<String>);

// ANCHOR: app
fn main() {
    App::new()
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: "A pick-and-place cell".into(),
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
            // Cylinders, the vacuum cup and the SCARA arm.
            MechanismsPlugin,
            PhysicsDebugPlugin,
            SignalsPlugin::default(),
            SimulationSourcePlugin,
            ScaraCellPlugin,
        ))
        // The joints only: a line from each body to its anchor, and one
        // between the anchors of a joint that has come apart. `D` adds the
        // colliders.
        .insert_gizmo_config(
            PhysicsGizmos::joints(Some(Color::WHITE), Some(tailwind::RED_500.into())),
            GizmoConfig::default(),
        )
        .insert_gizmo_config(
            TraceGizmos,
            GizmoConfig {
                render_layers: RenderLayers::layer(1),
                ..default()
            },
        )
        .init_resource::<Trace>()
        .init_resource::<LastFault>()
        .add_observer(note_fault)
        .add_systems(Startup, (spawn_view, spawn_panel))
        .add_systems(FixedPostUpdate, record_trace.after(MechanismSystems::Read))
        .add_systems(Update, (decorate, keys, show_panel, draw_trace))
        .run();
}
// ANCHOR_END: app

fn spawn_view(mut commands: Commands) {
    commands.spawn((
        Camera3d::default(),
        Transform::from_xyz(-1.75, 2.0, 1.9)
            .looking_at(Vec3::new(-0.05, 0.8, 0.05), Vec3::Y),
    ));
    // The trace: a 2D camera drawn over the 3D view, seeing only layer 1.
    commands.spawn((
        Camera2d,
        Camera {
            order: 1,
            clear_color: ClearColorConfig::None,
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
        Transform::from_xyz(-2.0, 6.0, 4.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));
    commands.insert_resource(GlobalAmbientLight {
        brightness: 500.0,
        ..default()
    });
}

/// Boxes of the scene and pieces of the arm get meshes of their size;
/// moving bodies glide between physics steps.
fn decorate(
    mut commands: Commands,
    slabs: Query<(Entity, &Slab), Added<Slab>>,
    arm: Query<(Entity, &ArmShape), Added<ArmShape>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    for (entity, slab) in &slabs {
        let color: Color = match slab.look {
            Look::Frame => tailwind::SLATE_500.into(),
            Look::Belt => tailwind::SLATE_700.into(),
            Look::Steel => tailwind::ZINC_400.into(),
            Look::Part => tailwind::ORANGE_500.into(),
            Look::Reject => tailwind::RED_600.into(),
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
    for (entity, shape) in &arm {
        let (mesh, color): (Mesh, Color) = match shape.part {
            ArmPart::Column => (
                Cuboid::from_size(shape.size).into(),
                tailwind::SLATE_400.into(),
            ),
            ArmPart::Upper | ArmPart::Fore => (
                Cuboid::from_size(shape.size).into(),
                tailwind::AMBER_400.into(),
            ),
            ArmPart::Quill => (
                Cuboid::from_size(shape.size).into(),
                tailwind::ZINC_300.into(),
            ),
            ArmPart::Cup => (
                Cylinder::new(shape.size.x / 2.0, shape.size.y).into(),
                tailwind::SKY_600.into(),
            ),
        };
        let mut entity = commands.entity(entity);
        entity.insert((
            Mesh3d(meshes.add(mesh)),
            MeshMaterial3d(materials.add(StandardMaterial {
                base_color: color,
                perceptual_roughness: 0.5,
                ..default()
            })),
        ));
        if matches!(shape.part, ArmPart::Upper | ArmPart::Fore | ArmPart::Quill) {
            entity.insert(TransformInterpolation);
        }
    }
}

fn keys(
    input: Res<ButtonInput<KeyCode>>,
    cell: Res<ScaraCell>,
    cells: Query<&PickPlaceCell>,
    mut cups: Query<&mut VacuumCup>,
    mut feeding: ResMut<Feeding>,
    mut gizmos: ResMut<GizmoConfigStore>,
    mut commands: Commands,
) {
    if input.just_pressed(KeyCode::Space) {
        feeding.0.toggle();
    }
    if input.just_pressed(KeyCode::KeyV)
        && let Ok(equipment) = cells.get(cell.0)
        && let Ok(mut cup) = cups.get_mut(equipment.bodies.cup)
    {
        cup.leaking.toggle();
    }
    if input.just_pressed(KeyCode::KeyR) {
        commands.trigger(ResetCell { entity: cell.0 });
    }
    if input.just_pressed(KeyCode::KeyD) {
        let (_, physics) = gizmos.config_mut::<PhysicsGizmos>();
        physics.collider_color = match physics.collider_color {
            Some(_) => None,
            None => Some(tailwind::ORANGE_300.into()),
        };
    }
}

fn note_fault(fault: On<CellFault>, mut last: ResMut<LastFault>) {
    last.0 = Some(format!(
        "fault at {:.1} s: {:?} timed out",
        fault.at_s, fault.step
    ));
}

fn spawn_panel(mut commands: Commands) {
    // The trace's legend, above its plot area (the window is 720 px tall).
    commands.spawn((
        Text::new("shoulder (amber) and elbow (blue), -120 to 120 deg: setpoint thin, encoder thick"),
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

/// What the panel shows of the cell: its equipment and sequence, its
/// signals, and the vacuum cup.
#[derive(SystemParam)]
struct CellView<'w, 's> {
    cell: Res<'w, ScaraCell>,
    cells: Query<'w, 's, (&'static PickPlaceCell, &'static Sequence)>,
    rows: Query<
        'w,
        's,
        (
            &'static Signal,
            &'static Reading,
            Option<&'static ActuatorCommand>,
        ),
    >,
    cups: Query<'w, 's, &'static VacuumCup>,
}

// ANCHOR: show_panel
fn show_panel(
    mut text: Single<&mut Text, With<Panel>>,
    view: CellView,
    stats: Res<SceneStats>,
    feeding: Res<Feeding>,
    last: Res<LastFault>,
) {
    let CellView {
        cell,
        cells,
        rows,
        cups,
    } = view;
    let Ok((equipment, sequence)) = cells.get(cell.0) else {
        return;
    };
    let mut panel = String::from("signal               value  true at [s]  quality\n");
    for entity in equipment.signals.all() {
        let Ok((signal, reading, command)) = rows.get(entity) else {
            continue;
        };
        let value = match reading.value {
            Value::Bool(b) => b.to_string(),
            Value::Number(x) if signal.unit == "deg" => format!("{x:.1}"),
            Value::Number(x) => format!("{x:.0}"),
        };
        panel += &format!(
            "{:<20} {:>6}  {:>9.3}   {}",
            signal.tag, value, reading.at_s, reading.quality
        );
        if let Some(command) = command
            && let Some(wanted) = command.value
        {
            panel += &format!(", command {wanted} {}", command.state);
        }
        panel.push('\n');
    }
    let step = match sequence.step {
        Step::Fault => format!(
            "Fault ({:?} timed out)",
            sequence.fault.unwrap_or(Step::Fault)
        ),
        step => format!("{step:?}"),
    };
    let cycle = sequence
        .cycle_s
        .map_or("-".to_string(), |s| format!("{s:.2} s"));
    panel += &format!(
        "\nstep {step}; picked {}, placed {}, cycle {cycle}\n",
        sequence.picked, sequence.placed
    );
    panel += &format!(
        "parts released {}, packed {}, fallen {}\n",
        stats.released, stats.packed, stats.fallen
    );
    if let Some(fault) = &last.0 {
        panel += &format!("last {fault}\n");
    }
    let leaking = cups.get(equipment.bodies.cup).is_ok_and(|cup| cup.leaking);
    panel += &format!(
        "keys: Space feeder ({}), V leaking cup ({}), R reset, D colliders",
        if feeding.0 { "on" } else { "off" },
        if leaking { "yes" } else { "no" },
    );
    text.0 = panel;
}
// ANCHOR_END: show_panel

/// After each step: the setpoints and the encoders, for the trace.
fn record_trace(
    physics: Res<Time<Physics>>,
    arms: Query<&Scara>,
    mut trace: ResMut<Trace>,
) {
    let Some(arm) = arms.iter().next() else {
        return;
    };
    let now = physics.elapsed_secs_f64();
    let setpoint = arm.path.map_or(arm.angles, |path| path.setpoint().0);
    trace.0.push_back((
        now,
        setpoint.map(f32::to_degrees),
        arm.angles.map(f32::to_degrees),
    ));
    while trace.0.front().is_some_and(|(t, ..)| *t < now - TRACE_S) {
        trace.0.pop_front();
    }
}

// ANCHOR: draw_trace
/// The shoulder (amber) and the elbow (sky): setpoints thin, encoders
/// thick, from -120 to +120 degrees over the last eight seconds.
fn draw_trace(trace: Res<Trace>, mut gizmos: Gizmos<TraceGizmos>) {
    let Some(&(now, ..)) = trace.0.back() else {
        return;
    };
    gizmos.rect_2d(PLOT.center(), PLOT.size(), tailwind::SLATE_500);
    let to_screen = |t: f64, degrees: f32| {
        let x = PLOT.min.x + PLOT.width() * (1.0 - ((now - t) / TRACE_S) as f32);
        let y =
            PLOT.center().y + PLOT.height() / 2.0 * (degrees / 120.0).clamp(-1.0, 1.0);
        Vec2::new(x, y)
    };
    gizmos.line_2d(
        to_screen(now - TRACE_S, 0.0),
        to_screen(now, 0.0),
        tailwind::SLATE_600,
    );
    let colors = [tailwind::AMBER_400, tailwind::SKY_400];
    for (axis, color) in colors.into_iter().enumerate() {
        let setpoints = trace.0.iter().map(|(t, sp, _)| to_screen(*t, sp[axis]));
        gizmos.linestrip_2d(setpoints, color.with_alpha(0.5));
        // The encoders, twice, a pixel apart: a thicker line.
        for offset in [Vec2::ZERO, Vec2::Y] {
            let angles = trace
                .0
                .iter()
                .map(|(t, _, angle)| to_screen(*t, angle[axis]) + offset);
            gizmos.linestrip_2d(angles, color);
        }
    }
}
// ANCHOR_END: draw_trace
