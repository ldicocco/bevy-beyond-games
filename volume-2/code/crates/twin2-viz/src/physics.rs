//! The physical mode in the 3D view (Volume 2, Chapter 8): the belts as
//! the physics sees them, parts that glide between physics steps, and
//! Avian's debug rendering as a layer that `P` switches on and off.
//!
//! Required: `TwinVizPlugin`, and `twin2_physics::TwinPhysicsPlugin` and
//! `PhysicalTransportPlugin` in the app. Insert `PartLook` with the physical parts' size before
//! `TwinVizPlugin`, so the view draws parts at the size of their bodies.

use avian3d::prelude::*;
use bevy::camera_controller::pan_orbit_camera::prelude::*;
use bevy::color::palettes::tailwind;
use bevy::prelude::*;
use twin2_physics::transport::{Fixture, FixtureKind, OnBelt, PhysicalBelt};

use crate::scene3d::PartLook;

/// The physical mode's view.
pub struct TwinPhysicsViewPlugin;

impl Plugin for TwinPhysicsViewPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(PartLook {
            size: twin2_physics::transport::PART_SIZE,
        })
        // Colliders, contacts and joints as gizmos, off until `P`.
        .add_plugins(PhysicsDebugPlugin)
        .insert_gizmo_config(
            PhysicsGizmos::default().without_axes(),
            GizmoConfig {
                enabled: false,
                ..default()
            },
        )
        .add_systems(
            Update,
            (
                decorate_fixtures,
                interpolate_parts,
                toggle_debug_layer,
                look_at_first_belt,
            ),
        );
    }
}

// ANCHOR: decorate_fixtures
/// Every new fixture of a belt gets a box mesh of its collider's size.
/// The floor needs none: the scene has one.
fn decorate_fixtures(
    mut commands: Commands,
    fixtures: Query<(Entity, &Fixture), Added<Fixture>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    for (entity, fixture) in &fixtures {
        let (color, unlit) = match fixture.kind {
            FixtureKind::Belt => (tailwind::SLATE_600, false),
            FixtureKind::Guide | FixtureKind::Stop => (tailwind::ZINC_400, false),
            // A barrier's beam, drawn as a thin red line across the belt.
            FixtureKind::Barrier => (tailwind::RED_500, true),
            FixtureKind::Floor => continue,
        };
        commands.entity(entity).insert((
            Mesh3d(meshes.add(Cuboid::from_size(fixture.size))),
            MeshMaterial3d(materials.add(StandardMaterial {
                base_color: color.into(),
                unlit,
                perceptual_roughness: 0.6,
                ..default()
            })),
            Pickable::IGNORE,
        ));
    }
}
// ANCHOR_END: decorate_fixtures

/// Parts on belts move with the physics step; interpolation smooths them
/// between steps (Volume 2, Chapter 7).
fn interpolate_parts(mut commands: Commands, parts: Query<Entity, Added<OnBelt>>) {
    for part in &parts {
        commands.entity(part).insert(TransformInterpolation);
    }
}

/// `P`: Avian's debug rendering on or off.
fn toggle_debug_layer(
    input: Res<ButtonInput<KeyCode>>,
    mut store: ResMut<GizmoConfigStore>,
) {
    if input.just_pressed(KeyCode::KeyP) {
        let (config, _) = store.config_mut::<PhysicsGizmos>();
        config.enabled = !config.enabled;
    }
}

/// Parts ten centimeters long are lost in a view of the whole hall. The
/// physical mode starts next to the line's first belt; the wheel zooms out.
fn look_at_first_belt(
    belts: Query<&PhysicalBelt>,
    mut camera: Single<(&mut Transform, &mut PanOrbitCamera)>,
    mut done: Local<bool>,
) {
    let first = belts
        .iter()
        .min_by(|a, b| a.path.start.x.total_cmp(&b.path.start.x));
    let Some(belt) = first.filter(|_| !*done) else {
        return;
    };
    *done = true;
    let target = belt.path.at(belt.path.length() * 0.5);
    let eye = target + Vec3::new(0.0, 3.4, 2.6);
    let (transform, controller) = &mut *camera;
    **transform = Transform::from_translation(eye).looking_at(target, Vec3::Y);
    controller.last_anchor_depth = -f64::from(eye.distance(target));
}
