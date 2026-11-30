// harness: window frame=1260
//! A jam in a funnel, noticed twice, and parts picked by their colliders.
//!
//! Housings ride a wide lane into a funnel that centers them into a narrow
//! one; every sixth part is oversized and wedges in the funnel, and the
//! parts behind it queue up. The control logic notices from a light barrier
//! in the funnel's throat that stays blocked; the model's diagnosis finds
//! the part at rest with a fixture ahead of it, and names both. Every alarm
//! is printed to the terminal too.
//!
//! Click a part to see its speed, how long it has been at rest and what it
//! touches: Avian's collider picking backend tests the pointer's ray
//! against colliders. A part found stuck is selected if nothing else is.
//!
//! Controls:
//! - Left click: select a part (Escape: none)
//! - `C`: pull the stuck parts out of the funnel
//! - Space: feeder on or off
//! - `D`: Avian's debug rendering of the colliders on or off
//!
//! Run with: `cargo run -p ch10-spatial-queries --example ch10_jam_watch`

use avian3d::prelude::*;
use bevy::color::palettes::tailwind;
use bevy::ecs::system::SystemParam;
use bevy::light::light_consts::lux;
use bevy::picking::pointer::PointerButton;
use bevy::prelude::*;
use ch10_spatial_queries::jams::{
    Alarms, AtRest, EYE_X, EyeLogic, JamCellPlugin, JamDetected, JamFeeder, Operator,
    Stuck,
};
use ch10_spatial_queries::{BELT_TOP, Look, PartKind, Slab};
use twin2_physics::LENGTH_UNIT;
use twin2_physics::flow::{BeltHooks, FlowPlugin};
use twin2_physics::sensing::{RayBarrier, SensingPlugin};
use twin2_signals::prelude::*;

#[derive(Component)]
struct Panel;

/// The part shown in the panel.
#[derive(Resource, Default)]
struct Selected(Option<Entity>);

// ANCHOR: app
fn main() {
    App::new()
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: "A jam in a funnel".into(),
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
            SensingPlugin,
            // Picking against colliders, not triangles. It is not part of
            // `PhysicsPlugins`; `DefaultPlugins` bring `bevy_picking`.
            PhysicsPickingPlugin,
            PhysicsDebugPlugin,
            SignalsPlugin::default(),
            SimulationSourcePlugin,
            JamCellPlugin,
        ))
        // ANCHOR_END: app
        .insert_gizmo_config(
            PhysicsGizmos::default(),
            GizmoConfig {
                enabled: false,
                ..default()
            },
        )
        .init_resource::<Selected>()
        .add_observer(select_stuck_part)
        .add_systems(Startup, (spawn_view, spawn_panel))
        .add_systems(
            Update,
            (decorate, keys, draw_marks, show_panel, print_alarms),
        )
        .run();
}

fn spawn_view(mut commands: Commands) {
    commands.spawn((
        Camera3d::default(),
        Transform::from_xyz(0.05, BELT_TOP + 1.25, 0.85)
            .looking_at(Vec3::new(-0.45, BELT_TOP - 0.05, -0.12), Vec3::Y),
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

/// Every new box gets a mesh of its size. Parts glide between steps and
/// select themselves when clicked.
fn decorate(
    mut commands: Commands,
    slabs: Query<(Entity, &Slab, Option<&PartKind>), Added<Slab>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    for (entity, slab, kind) in &slabs {
        let color: Color = match slab.look {
            Look::Part => tailwind::ORANGE_500.into(),
            Look::Odd => tailwind::RED_600.into(),
            Look::Frame => tailwind::SLATE_500.into(),
            Look::Belt => tailwind::SLATE_700.into(),
            Look::Steel => tailwind::ZINC_400.into(),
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
        if kind.is_some() {
            entity_commands
                .insert(TransformInterpolation)
                .observe(select_on_click);
        }
    }
}

// ANCHOR: select_on_click
/// A click on a part's collider, reported by the collider picking backend
/// like any other pointer event.
fn select_on_click(click: On<PointerClick>, mut selected: ResMut<Selected>) {
    if click.button == PointerButton::Primary {
        selected.0 = Some(click.entity);
    }
}
// ANCHOR_END: select_on_click

/// The first part the model finds stuck is shown, if nothing else is.
fn select_stuck_part(jam: On<JamDetected>, mut selected: ResMut<Selected>) {
    if selected.0.is_none() {
        selected.0 = jam.part;
    }
}

fn keys(
    input: Res<ButtonInput<KeyCode>>,
    mut operator: ResMut<Operator>,
    mut feeder: ResMut<JamFeeder>,
    mut selected: ResMut<Selected>,
    mut gizmos: ResMut<GizmoConfigStore>,
) {
    if input.just_pressed(KeyCode::KeyC) {
        operator.clear = true;
        selected.0 = None;
    }
    if input.just_pressed(KeyCode::Space) {
        feeder.on = !feeder.on;
    }
    if input.just_pressed(KeyCode::Escape) {
        selected.0 = None;
    }
    if input.just_pressed(KeyCode::KeyD) {
        let (config, _) = gizmos.config_mut::<PhysicsGizmos>();
        config.enabled = !config.enabled;
    }
}

/// The barrier's beam, red while blocked; stuck parts in red, the selected
/// part in white.
fn draw_marks(
    eye: Single<(&RayBarrier, &RayCaster)>,
    stuck: Query<(&Transform, &Slab), With<Stuck>>,
    parts: Query<(&Transform, &Slab)>,
    selected: Res<Selected>,
    mut gizmos: Gizmos,
) {
    let (barrier, caster) = *eye;
    let origin = caster.global_origin();
    let color = if barrier.interrupted {
        tailwind::RED_500
    } else {
        tailwind::GREEN_400
    };
    gizmos.line(
        origin,
        origin + caster.global_direction() * caster.max_distance,
        color,
    );
    let outline = |transform: &Transform, slab: &Slab, grow: f32| {
        Transform::from_translation(transform.translation)
            .with_rotation(transform.rotation)
            .with_scale(slab.size + Vec3::splat(grow))
    };
    for (transform, slab) in &stuck {
        gizmos.cube(outline(transform, slab, 0.01), tailwind::RED_400);
    }
    if let Some((transform, slab)) = selected.0.and_then(|e| parts.get(e).ok()) {
        gizmos.cube(outline(transform, slab, 0.02), Color::WHITE);
    }
}

fn spawn_panel(mut commands: Commands) {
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

/// The funnel's side of the panel: the light barrier and its reading, the
/// alarms, and the feeder.
#[derive(SystemParam)]
struct JamState<'w, 's> {
    eye: Res<'w, EyeLogic>,
    readings: Query<'w, 's, &'static Reading>,
    alarms: Res<'w, Alarms>,
    feeder: Res<'w, JamFeeder>,
}

// ANCHOR: show_panel
fn show_panel(
    mut text: Single<&mut Text, With<Panel>>,
    physics: Res<Time<Physics>>,
    selected: Res<Selected>,
    parts: Query<(
        &Name,
        &PartKind,
        &LinearVelocity,
        Option<&AtRest>,
        Option<&Stuck>,
    )>,
    collisions: Collisions,
    names: Query<&Name>,
    jam: JamState,
) {
    let JamState {
        eye,
        readings,
        alarms,
        feeder,
    } = jam;
    let now = physics.elapsed_secs_f64();
    let mut panel = String::new();
    if let Ok(reading) = readings.get(eye.signal) {
        panel += &format!(
            "funnel.eye at x = {EYE_X:.2} m: {} since {:.2} s ({})\n",
            reading.value, reading.at_s, reading.quality
        );
    }
    panel += "\nalarms, newest first:\n";
    for (at_s, alarm) in &alarms.0 {
        panel += &format!("  {at_s:>6.2} s  {alarm}\n");
    }
    panel += "\nselected part:\n";
    match selected.0.and_then(|e| parts.get(e).ok().map(|p| (e, p))) {
        Some((entity, (name, kind, velocity, at_rest, stuck))) => {
            panel += &format!("  {name} ({kind:?}), {:.3} m/s\n", velocity.length());
            if let Some(AtRest(since)) = at_rest {
                panel += &format!("  at rest for {:.1} s\n", now - since);
            }
            if let Some(stuck) = stuck {
                let by = names
                    .get(stuck.by)
                    .map_or("nothing".into(), ToString::to_string);
                panel += &format!("  stuck, held by {by}\n");
            }
            // Avian's contact graph: every collider this part touches now.
            let mut touching: Vec<String> = collisions
                .entities_colliding_with(entity)
                .map(|other| names.get(other).map_or("?".into(), ToString::to_string))
                .collect();
            touching.sort();
            touching.dedup();
            panel += &format!("  touches: {}\n", touching.join(", "));
        }
        None => panel += "  none: click a part\n",
    }
    panel += &format!(
        "\nparts released {}\nkeys: click select, C clear the jam, Space feeder ({}), D colliders",
        feeder.released,
        if feeder.on { "on" } else { "off" }
    );
    text.0 = panel;
}
// ANCHOR_END: show_panel

/// Every new alarm, to the terminal too.
fn print_alarms(alarms: Res<Alarms>, mut printed: Local<f64>) {
    for (at_s, alarm) in alarms.0.iter().rev() {
        if *at_s > *printed {
            println!("{at_s:>7.2} s  {alarm}");
            *printed = *at_s;
        }
    }
}
