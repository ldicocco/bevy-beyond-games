// harness: window frame=290
//! A gravity chute between two levels of a line, in a window: housings leave
//! an upper belt, slide down a sheet-metal chute and come to rest on a
//! run-out table, where they are taken off.
//!
//! The physics model is `ch07_physics::chute`, the same plugin that
//! `ch07_chute_batch` runs headless; this program adds meshes, a camera,
//! Avian's debug rendering and diagnostics, and keys that change the step,
//! the substeps and interpolation while it runs.
//!
//! Controls:
//! - `1` `2` `3` `4`: fixed step of 16, 32, 64 or 128 Hz
//! - Up / Down: one substep more or less
//! - `I`: transform interpolation on or off
//! - `S`: slow motion (the virtual clock at a quarter of real time)
//! - `D`: debug rendering on or off; `C`: contact points and normals
//! - `T`: Avian's diagnostics panel on or off
//!
//! Run with: `cargo run -p ch07-physics --example ch07_chute`

use avian3d::prelude::*;
use bevy::color::palettes::tailwind;
use bevy::ecs::system::SystemParam;
use bevy::light::light_consts::lux;
use bevy::prelude::*;
use ch07_physics::LENGTH_UNIT;
use ch07_physics::chute::{ChutePlugin, ChuteStats, Look, Part, Slab};

/// Whether new parts get `TransformInterpolation`.
#[derive(Resource)]
struct Interpolate(bool);

#[derive(Component)]
struct SettingsText;

// ANCHOR: app
fn main() {
    App::new()
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: "Gravity chute".into(),
                resolution: (1280, 720).into(),
                ..default()
            }),
            ..default()
        }))
        .add_plugins((
            PhysicsPlugins::default().with_length_unit(LENGTH_UNIT),
            // Colliders, contacts and joints as gizmos (`debug-plugin`).
            PhysicsDebugPlugin,
            // Timers and counters in the `DiagnosticsStore`, and a panel
            // that shows them (`bevy_diagnostic`, `diagnostic_ui`).
            PhysicsDiagnosticsPlugin,
            PhysicsDiagnosticsUiPlugin,
            ChutePlugin,
        ))
        .insert_gizmo_config(
            PhysicsGizmos::default()
                .without_axes()
                .with_contact_point_color(tailwind::LIME_400.into())
                .with_contact_normal_color(tailwind::SKY_400.into()),
            GizmoConfig::default(),
        )
        .insert_resource(Interpolate(true))
        .add_systems(Startup, (spawn_view, spawn_settings_text))
        .add_systems(
            Update,
            (decorate_slabs, interpolate_new_parts, keys, show_settings),
        )
        .run();
}
// ANCHOR_END: app

fn spawn_view(mut commands: Commands) {
    commands.spawn((
        Camera3d::default(),
        Transform::from_xyz(0.25, 2.3, 2.5)
            .looking_at(Vec3::new(0.25, 0.8, 0.0), Vec3::Y),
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

// ANCHOR: decorate_slabs
/// The view: a box mesh of the collider's size for every new slab.
fn decorate_slabs(
    mut commands: Commands,
    slabs: Query<(Entity, &Slab), Added<Slab>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    for (entity, slab) in &slabs {
        let color = match slab.look {
            Look::Frame => tailwind::SLATE_500,
            Look::Belt => tailwind::SLATE_700,
            Look::Sheet => tailwind::ZINC_500,
            Look::Rubber => tailwind::STONE_800,
            Look::Part => tailwind::ORANGE_500,
        };
        commands.entity(entity).insert((
            Mesh3d(meshes.add(Cuboid::from_size(slab.size))),
            MeshMaterial3d(materials.add(StandardMaterial {
                base_color: color.into(),
                perceptual_roughness: 0.7,
                ..default()
            })),
        ));
    }
}
// ANCHOR_END: decorate_slabs

// ANCHOR: interpolation
fn interpolate_new_parts(
    mut commands: Commands,
    parts: Query<Entity, Added<Part>>,
    interpolate: Res<Interpolate>,
) {
    if interpolate.0 {
        for entity in &parts {
            commands.entity(entity).insert(TransformInterpolation);
        }
    }
}
// ANCHOR_END: interpolation

/// The settings of the physics step that the keys change.
#[derive(SystemParam)]
struct StepSettings<'w> {
    fixed: ResMut<'w, Time<Fixed>>,
    virt: ResMut<'w, Time<Virtual>>,
    substeps: ResMut<'w, SubstepCount>,
    interpolate: ResMut<'w, Interpolate>,
}

/// The debug layers the keys switch: Avian's gizmos and diagnostics panel.
#[derive(SystemParam)]
struct DebugLayers<'w> {
    gizmos: ResMut<'w, GizmoConfigStore>,
    diagnostics_ui: ResMut<'w, PhysicsDiagnosticsUiSettings>,
}

// ANCHOR: keys
fn keys(
    mut commands: Commands,
    input: Res<ButtonInput<KeyCode>>,
    settings: StepSettings,
    layers: DebugLayers,
    mut stats: ResMut<ChuteStats>,
    parts: Query<Entity, With<Part>>,
) {
    let StepSettings {
        mut fixed,
        mut virt,
        mut substeps,
        mut interpolate,
    } = settings;
    let DebugLayers {
        mut gizmos,
        mut diagnostics_ui,
    } = layers;
    for (key, hz) in [
        (KeyCode::Digit1, 16.0),
        (KeyCode::Digit2, 32.0),
        (KeyCode::Digit3, 64.0),
        (KeyCode::Digit4, 128.0),
    ] {
        if input.just_pressed(key) {
            fixed.set_timestep_hz(hz);
            *stats = ChuteStats::default();
        }
    }
    if input.just_pressed(KeyCode::ArrowUp) {
        substeps.0 = (substeps.0 + 1).min(24);
        *stats = ChuteStats::default();
    }
    if input.just_pressed(KeyCode::ArrowDown) {
        substeps.0 = (substeps.0 - 1).max(1);
        *stats = ChuteStats::default();
    }
    if input.just_pressed(KeyCode::KeyI) {
        interpolate.0 = !interpolate.0;
        for entity in &parts {
            if interpolate.0 {
                commands.entity(entity).insert(TransformInterpolation);
            } else {
                commands.entity(entity).remove::<TransformInterpolation>();
            }
        }
    }
    if input.just_pressed(KeyCode::KeyS) {
        let speed = if virt.relative_speed() < 1.0 {
            1.0
        } else {
            0.25
        };
        virt.set_relative_speed(speed);
    }
    let (config, physics) = gizmos.config_mut::<PhysicsGizmos>();
    if input.just_pressed(KeyCode::KeyD) {
        config.enabled = !config.enabled;
    }
    if input.just_pressed(KeyCode::KeyC) {
        let on = physics.contact_point_color.is_none();
        physics.contact_point_color = on.then_some(tailwind::LIME_400.into());
        physics.contact_normal_color = on.then_some(tailwind::SKY_400.into());
    }
    if input.just_pressed(KeyCode::KeyT) {
        diagnostics_ui.enabled = !diagnostics_ui.enabled;
    }
}
// ANCHOR_END: keys

fn spawn_settings_text(mut commands: Commands) {
    commands.spawn((
        SettingsText,
        Text::new(""),
        TextFont::from_font_size(FontSize::Px(16.0)),
        Node {
            position_type: PositionType::Absolute,
            bottom: px(16),
            right: px(20),
            ..default()
        },
    ));
}

fn show_settings(
    mut text: Single<&mut Text, With<SettingsText>>,
    fixed: Res<Time<Fixed>>,
    virt: Res<Time<Virtual>>,
    substeps: Res<SubstepCount>,
    interpolate: Res<Interpolate>,
    stats: Res<ChuteStats>,
) {
    let on_off = |on: bool| if on { "on" } else { "off" };
    text.0 = format!(
        "step {:.0} Hz, {} substeps, interpolation {}, speed {}x\n\
         parts released {}, taken off {}, lost {}\n\
         mean time on the chute {:.3} s, came to rest at x = {:.3} m\n\
         deepest contact overlap {:.2} mm (mean per step {:.3} mm)\n\
         keys: 1-4 step, Up/Down substeps, I interpolation, S slow motion,\n\
         D debug rendering, C contacts, T diagnostics",
        1.0 / fixed.timestep().as_secs_f64(),
        substeps.0,
        on_off(interpolate.0),
        virt.relative_speed(),
        stats.released,
        stats.taken_off,
        stats.lost,
        stats.mean_chute_time_s(),
        stats.mean_rest_x(),
        stats.max_penetration * 1e3,
        stats.mean_step_penetration() * 1e3,
    );
}
