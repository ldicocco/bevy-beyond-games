//! The cell in 3D: a box per machine, colored by its state, a flat box per
//! belt, a small cube per part. Clicking a machine selects it.
//!
//! The model has no geometry. The view adds meshes and transforms to the
//! model's entities, so an inspector that shows a machine shows the view's
//! components next to the model's.

use bevy::camera::primitives::Aabb;
use bevy::prelude::*;

use crate::cell::{
    Conveyor, MACHINE_LENGTH_M, MachineState, OnConveyor, Oven, Part, Placement, Press,
    Travel, WorkSlot,
};

/// The machine whose details the tool shows.
#[derive(Resource, Default)]
pub struct Selected(pub Option<Entity>);

/// The 3D view of the cell, with selection by click.
pub struct CellViewPlugin;

impl Plugin for CellViewPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Selected>()
            .add_plugins(MeshPickingPlugin)
            .add_systems(Startup, spawn_hall)
            .add_systems(
                Update,
                (
                    add_bodies,
                    color_machines,
                    place_parts,
                    outline_selected,
                    deselect_on_escape,
                ),
            );
    }
}

const BELT_HEIGHT_M: f32 = 0.6;

fn spawn_hall(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    commands.spawn((
        Name::new("Camera"),
        Camera3d::default(),
        Transform::from_xyz(-2.0, 7.0, 12.0)
            .looking_at(Vec3::new(-2.0, 0.5, 0.0), Vec3::Y),
    ));
    commands.spawn((
        Name::new("Sun"),
        DirectionalLight {
            illuminance: 6_000.0,
            shadow_maps_enabled: true,
            ..default()
        },
        Transform::from_xyz(4.0, 9.0, 6.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));
    commands.insert_resource(GlobalAmbientLight {
        brightness: 500.0,
        ..default()
    });
    commands.spawn((
        Name::new("Floor"),
        Mesh3d(meshes.add(Plane3d::default().mesh().size(20.0, 8.0))),
        MeshMaterial3d(materials.add(Color::srgb(0.32, 0.34, 0.37))),
        Pickable::IGNORE,
    ));
}

/// A machine or belt, with what decides its body.
type BodyKind = (
    Entity,
    &'static Placement,
    Option<&'static Conveyor>,
    Has<Oven>,
    Has<Press>,
);

/// Gives every new machine and belt a body, and every machine a click
/// observer that selects it.
fn add_bodies(
    mut commands: Commands,
    new: Query<BodyKind, Added<Placement>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    for (entity, placement, conveyor, oven, press) in &new {
        if let Some(conveyor) = conveyor {
            commands.entity(entity).insert((
                Mesh3d(meshes.add(Cuboid::new(conveyor.length_m, 0.2, 0.8))),
                MeshMaterial3d(materials.add(Color::srgb(0.18, 0.19, 0.21))),
                Transform::from_xyz(
                    placement.x_m + conveyor.length_m / 2.0,
                    BELT_HEIGHT_M - 0.1,
                    0.0,
                ),
                Pickable::IGNORE,
            ));
        } else if oven || press {
            let height = if oven { 1.8 } else { 2.4 };
            commands
                .entity(entity)
                .insert((
                    Mesh3d(meshes.add(Cuboid::new(MACHINE_LENGTH_M, height, 1.6))),
                    MeshMaterial3d(materials.add(StandardMaterial::default())),
                    Transform::from_xyz(
                        placement.x_m + MACHINE_LENGTH_M / 2.0,
                        height / 2.0,
                        0.0,
                    ),
                ))
                .observe(select_on_click);
        }
    }
}

fn select_on_click(click: On<PointerClick>, mut selected: ResMut<Selected>) {
    if click.button == PointerButton::Primary {
        selected.0 = Some(click.entity);
    }
}

fn deselect_on_escape(keys: Res<ButtonInput<KeyCode>>, mut selected: ResMut<Selected>) {
    if keys.just_pressed(KeyCode::Escape) {
        selected.0 = None;
    }
}

/// The color of a machine in each state, in the scene and on the state badge.
pub fn state_color(state: MachineState) -> Color {
    match state {
        MachineState::Running => Color::srgb(0.20, 0.66, 0.33),
        MachineState::Heating => Color::srgb(0.85, 0.42, 0.12),
        MachineState::Starved => Color::srgb(0.55, 0.57, 0.60),
        MachineState::Blocked => Color::srgb(0.90, 0.75, 0.10),
    }
}

/// A machine whose state changed, or whose material just arrived.
type NeedsColor = Or<(
    Changed<MachineState>,
    Added<MeshMaterial3d<StandardMaterial>>,
)>;

fn color_machines(
    machines: Query<(&MachineState, &MeshMaterial3d<StandardMaterial>), NeedsColor>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    for (state, material) in &machines {
        if let Some(mut material) = materials.get_mut(&material.0) {
            material.base_color = state_color(*state);
        }
    }
}

/// A part, the belt it is on and how far along, and its transform once it
/// has one.
type PartPlace = (
    Entity,
    Option<&'static OnConveyor>,
    Option<&'static Travel>,
    Option<&'static mut Transform>,
);

/// Parts on a belt sit at their travel position; parts in a machine sit in
/// its middle, hidden inside the box.
fn place_parts(
    mut commands: Commands,
    mut parts: Query<PartPlace, With<Part>>,
    belts: Query<&Placement, With<Conveyor>>,
    machines: Query<(&WorkSlot, &Placement)>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut shared: Local<Option<(Handle<Mesh>, Handle<StandardMaterial>)>>,
) {
    let (mesh, material) = shared
        .get_or_insert_with(|| {
            (
                meshes.add(Cuboid::new(0.4, 0.3, 0.4)),
                materials.add(Color::srgb(0.55, 0.70, 0.90)),
            )
        })
        .clone();
    for (entity, on, travel, transform) in &mut parts {
        let x = match (on, travel) {
            (Some(on), Some(travel)) => {
                belts.get(on.0).ok().map(|b| b.x_m + travel.position_m)
            }
            _ => machines
                .iter()
                .find(|(slot, _)| slot.part == Some(entity))
                .map(|(_, p)| p.x_m + MACHINE_LENGTH_M / 2.0),
        };
        let Some(x) = x else { continue };
        let at = Vec3::new(x, BELT_HEIGHT_M + 0.15, 0.0);
        match transform {
            Some(mut transform) => transform.translation = at,
            None => {
                commands.entity(entity).insert((
                    Mesh3d(mesh.clone()),
                    MeshMaterial3d(material.clone()),
                    Transform::from_translation(at),
                    Pickable::IGNORE,
                ));
            }
        }
    }
}

fn outline_selected(
    selected: Res<Selected>,
    machines: Query<(&GlobalTransform, &Aabb)>,
    mut gizmos: Gizmos,
) {
    let Some((transform, aabb)) = selected.0.and_then(|e| machines.get(e).ok()) else {
        return;
    };
    let size = Vec3::from(aabb.half_extents) * 2.0 * 1.06;
    gizmos.cube(
        Transform::from_translation(transform.translation()).with_scale(size),
        Color::WHITE,
    );
}
